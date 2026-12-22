/**
 * ATLAS HUD Frontend - Bridge Unificato Notifiche OS Native
 *
 * Ruolo del modulo:
 * Astrarre verifica permessi, richiesta di autorizzazione e invio di notifiche native
 * del sistema operativo dietro un'unica API asincrona multipiattaforma.
 *
 * Catena di priorità di instradamento:
 * 1. Android Nativo (`window.AtlasAndroid.showNotification`, compatibile con
 *    il permesso runtime `POST_NOTIFICATIONS` introdotto in Android 13+).
 * 2. Desktop Tauri 2 (`transport.sendNativeNotification` via IPC su Windows/macOS/Linux).
 * 3. Web / PWA (`ServiceWorkerRegistration.showNotification` preferita per supportare
 *    notifiche persistenti in background, oppure fallback `new Notification(...)`).
 *
 * Dipendenze: `getTransport` da `./transport`.
 * Vincoli & sicurezza:
 * - Tutte le chiamate ai bridge nativi e alle Web API sono protette da controlli di
 *   esistenza e blocchi `try/catch` per non bloccare mai l'HUD in WebView ristrette.
 * - Su Android gestisce la callback globale temporanea con timeout di 15s per evitare
 *   Promise pendenti qualora il dialog di sistema venga ignorato o annullato.
 */

import { getTransport } from "./transport";

// ============================================================================
// 1. Tipi & Rilevamento Bridge Android
// ============================================================================

/**
 * Stato normalizzato del permesso notifiche OS sulla piattaforma corrente.
 * - `"granted"`: notifiche autorizzate dall'utente (Android/Web).
 * - `"denied"`: permesso negato esplicitamente o bloccato dalle impostazioni OS.
 * - `"prompt"`: permesso non ancora richiesto.
 * - `"native"`: shell desktop Tauri 2 (notifiche gestite direttamente dal SO senza prompt Web).
 * - `"unsupported"`: ambiente privo di API notifiche (es. SSR o WebView bloccata).
 */
export type NativeNotifPermissionStatus =
  | "granted"
  | "denied"
  | "prompt"
  | "native"
  | "unsupported";

/**
 * Contratto minimo del bridge JavaScript iniettato dal wrapper nativo Android (`window.AtlasAndroid`).
 */
interface AtlasAndroidNotifBridge {
  /** Ritorna lo stato corrente del permesso (`"granted"`, `"denied"` o `"prompt"`). */
  getNotificationPermission?: () => string;
  /** Avvia la richiesta nativa `POST_NOTIFICATIONS` e notifica l'esito tramite callback su `window`. */
  requestNotificationPermission?: () => boolean;
  /** Visualizza una notifica di sistema nativa e ritorna `true` in caso di successo. */
  showNotification?: (title: string, body: string, tag: string) => boolean;
}

/**
 * Recupera in sicurezza il riferimento al bridge Android `window.AtlasAndroid`, se presente.
 * Restituisce `undefined` fuori dal browser (SSR/test Node) o su piattaforme non Android.
 */
function getAndroidNotifBridge(): AtlasAndroidNotifBridge | undefined {
  if (typeof window === "undefined") return undefined;
  return (window as unknown as { AtlasAndroid?: AtlasAndroidNotifBridge }).AtlasAndroid;
}

// ============================================================================
// 2. Stato Permessi, Richiesta & Invio Notifica Multipiattaforma
// ============================================================================

/**
 * Restituisce lo stato corrente dei permessi notifiche per la piattaforma attiva.
 *
 * Ordine di ispezione: bridge Android nativo -> shell desktop Tauri 2 -> Web Notification API.
 * Non ha effetti collaterali e non apre finestre di dialogo.
 *
 * @returns Uno dei valori di `NativeNotifPermissionStatus`.
 */
export function getNativeNotificationStatus(): NativeNotifPermissionStatus {
  const android = getAndroidNotifBridge();
  if (android?.showNotification) {
    const raw = android.getNotificationPermission?.() || "prompt";
    if (raw === "granted" || raw === "denied" || raw === "prompt") {
      return raw;
    }
    // Qualsiasi valore inatteso del bridge viene trattato prudentemente come `"prompt"`.
    return "prompt";
  }

  const transport = getTransport();
  if (transport.isDesktopNative?.() && transport.sendNativeNotification) {
    return "native";
  }

  if (typeof window !== "undefined" && "Notification" in window) {
    const perm = window.Notification.permission;
    if (perm === "granted") return "granted";
    if (perm === "denied") return "denied";
    return "prompt";
  }

  return "unsupported";
}

/**
 * Richiede il permesso notifiche OS all'utente quando necessario (Android 13+ o Web/PWA).
 *
 * Effetti collaterali:
 * - Su Android registra temporaneamente `window.__atlasAndroidNotifPermission` per ricevere
 *   la risposta asincrona dall'Activity nativa, ripulendola su risposta, errore o timeout (15s).
 * - Su browser/PWA invoca `window.Notification.requestPermission()`.
 * - Su desktop Tauri 2 ritorna immediatamente `"native"`.
 *
 * @returns Promise risolta con lo stato permesso aggiornato.
 */
export async function requestNativeNotificationPermission(): Promise<NativeNotifPermissionStatus> {
  const android = getAndroidNotifBridge();
  if (android?.requestNotificationPermission) {
    const current = getNativeNotificationStatus();
    if (current === "granted") return "granted";
    return new Promise((resolve) => {
      const win = window as unknown as {
        __atlasAndroidNotifPermission?: (state: string) => void;
      };
      // Timeout difensivo di 15s: evita Promise bloccate se la WebView non invoca la callback.
      const timer = window.setTimeout(() => {
        delete win.__atlasAndroidNotifPermission;
        resolve(getNativeNotificationStatus());
      }, 15_000);
      win.__atlasAndroidNotifPermission = (state: string) => {
        window.clearTimeout(timer);
        delete win.__atlasAndroidNotifPermission;
        resolve(state === "granted" ? "granted" : "denied");
      };
      try {
        android.requestNotificationPermission?.();
      } catch {
        // In caso di eccezione sincrona del bridge, pulisce subito timer e callback globale.
        window.clearTimeout(timer);
        delete win.__atlasAndroidNotifPermission;
        resolve("denied");
      }
    });
  }

  const transport = getTransport();
  if (transport.isDesktopNative?.() && transport.sendNativeNotification) {
    return "native";
  }

  if (typeof window !== "undefined" && "Notification" in window) {
    if (window.Notification.permission === "granted") return "granted";
    if (window.Notification.permission === "denied") return "denied";
    try {
      const res = await window.Notification.requestPermission();
      return res === "granted" ? "granted" : "denied";
    } catch {
      return "denied";
    }
  }

  return "unsupported";
}

/**
 * Invia una notifica nativa OS instradandola sul canale migliore disponibile.
 *
 * Tenta in sequenza: Android nativo -> Desktop Tauri 2 -> Service Worker PWA -> Notification API.
 * Se il canale superiore fallisce o solleva un'eccezione, prosegue automaticamente al successivo.
 *
 * @param title - Titolo della notifica (se vuoto viene sostituito con `"ATLAS"`).
 * @param body - Corpo testuale obbligatorio; se vuoto dopo `trim()` la notifica non viene inviata.
 * @param tag - Identificativo logico di raggruppamento/sostituzione notifica (default `"atlas-proactive"`).
 * @returns `true` se almeno un canale ha consegnato la notifica, altrimenti `false`.
 */
export async function dispatchNativeNotification(
  title: string,
  body: string,
  tag = "atlas-proactive",
): Promise<boolean> {
  const cleanTitle = title.trim() || "ATLAS";
  const cleanBody = body.trim();
  // Evita di mostrare banner vuoti o privi di contenuto informativo.
  if (!cleanBody) return false;

  // 1) Canale preferenziale Android nativo (funziona anche con notifiche di sistema raggruppate per `tag`).
  const android = getAndroidNotifBridge();
  if (android?.showNotification) {
    try {
      if (android.showNotification(cleanTitle, cleanBody, tag)) {
        return true;
      }
    } catch { }
  }

  // 2) Canale nativo Desktop Tauri 2 via comando IPC.
  const transport = getTransport();
  if (transport.isDesktopNative?.() && transport.sendNativeNotification) {
    try {
      const ok = await transport.sendNativeNotification(cleanTitle, cleanBody);
      if (ok) return true;
    } catch { }
  }

  // 3) Canale Web/PWA: richiede permesso esplicito già concesso dall'utente.
  if (typeof window !== "undefined" && "Notification" in window && window.Notification.permission === "granted") {
    try {
      // Preferisce `ServiceWorkerRegistration.showNotification` (più affidabile su Android Chrome/PWA).
      if ("serviceWorker" in navigator) {
        const reg = await navigator.serviceWorker.getRegistration();
        if (reg?.showNotification) {
          await reg.showNotification(cleanTitle, {
            body: cleanBody,
            tag,
            icon: "/static/icon-192.png",
            badge: "/static/icon-192.png",
          });
          return true;
        }
      }
      // Fallback finale con Notification API standard nella finestra attiva.
      new window.Notification(cleanTitle, {
        body: cleanBody,
        tag,
        icon: "/static/icon-192.png",
      });
      return true;
    } catch { }
  }

  return false;
}
