/**
 * ATLAS HUD Frontend - Bridge Unificato Notifiche OS Native
 *
 * Instrada le notifiche OS native verso:
 * 1. Android Nativo (`window.AtlasAndroid.showNotification`, Android 13+ POST_NOTIFICATIONS)
 * 2. Desktop Tauri 2 (`sendNativeNotification` IPC su Windows / macOS / Linux)
 * 3. Web / PWA (`Notification` API o `ServiceWorkerRegistration.showNotification`)
 */

import { getTransport } from "./transport";

// ============================================================================
// 1. Tipi & Rilevamento Bridge Android
// ============================================================================

export type NativeNotifPermissionStatus =
  | "granted"
  | "denied"
  | "prompt"
  | "native"
  | "unsupported";

interface AtlasAndroidNotifBridge {
  getNotificationPermission?: () => string;
  requestNotificationPermission?: () => boolean;
  showNotification?: (title: string, body: string, tag: string) => boolean;
}

function getAndroidNotifBridge(): AtlasAndroidNotifBridge | undefined {
  if (typeof window === "undefined") return undefined;
  return (window as unknown as { AtlasAndroid?: AtlasAndroidNotifBridge }).AtlasAndroid;
}

// ============================================================================
// 2. Stato Permessi, Richiesta & Invio Notifica Multipiattaforma
// ============================================================================

/** Restituisce lo stato corrente dei permessi notifiche per la piattaforma attiva. */
export function getNativeNotificationStatus(): NativeNotifPermissionStatus {
  const android = getAndroidNotifBridge();
  if (android?.showNotification) {
    const raw = android.getNotificationPermission?.() || "prompt";
    if (raw === "granted" || raw === "denied" || raw === "prompt") {
      return raw;
    }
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

/** Richiede il permesso notifiche OS all'utente quando richiesto da Android 13+ o PWA. */
export async function requestNativeNotificationPermission(): Promise<NativeNotifPermissionStatus> {
  const android = getAndroidNotifBridge();
  if (android?.requestNotificationPermission) {
    const current = getNativeNotificationStatus();
    if (current === "granted") return "granted";
    return new Promise((resolve) => {
      const win = window as unknown as {
        __atlasAndroidNotifPermission?: (state: string) => void;
      };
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

/** Invia una notifica nativa OS utilizzando il canale migliore disponibile sul dispositivo. */
export async function dispatchNativeNotification(
  title: string,
  body: string,
  tag = "atlas-proactive",
): Promise<boolean> {
  const cleanTitle = title.trim() || "ATLAS";
  const cleanBody = body.trim();
  if (!cleanBody) return false;

  const android = getAndroidNotifBridge();
  if (android?.showNotification) {
    try {
      if (android.showNotification(cleanTitle, cleanBody, tag)) {
        return true;
      }
    } catch { }
  }

  const transport = getTransport();
  if (transport.isDesktopNative?.() && transport.sendNativeNotification) {
    try {
      const ok = await transport.sendNativeNotification(cleanTitle, cleanBody);
      if (ok) return true;
    } catch { }
  }

  if (typeof window !== "undefined" && "Notification" in window && window.Notification.permission === "granted") {
    try {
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
