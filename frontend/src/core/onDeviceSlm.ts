/**
 * ATLAS HUD Frontend - Orchestrazione Livello 3 SLM On-Device (Android / iOS)
 *
 * Ruolo del modulo:
 * Interroga i bridge nativi esposti dal sistema operativo mobile ospite
 * (`window.AtlasAndroid` per Gemini Nano / AICore / MediaPipe LLM / ML Kit GenAI e
 * `window.AtlasIos` / `webkit.messageHandlers.atlasSlm` per CoreML / Foundation Models).
 *
 * Posizione nell'architettura AI ibrida di ATLAS:
 * `Cloud -> Localhost (Ollama/LM Studio) -> Mesh LAN -> SLM On-Device -> Offline deterministico`.
 * Questo modulo rappresenta il 4° stadio (esecuzione locale gratuita sul chip mobile/NPU).
 *
 * Dipendenze: nessuna dipendenza esterna (solo accesso protetto agli oggetti bridge su `window`).
 * Vincoli & fallback:
 * - Ogni chiamata `JSON.parse` e ogni invocazione nativa è racchiusa in `try/catch`.
 * - Se nessun bridge è presente o il modello non è ancora scaricato/pronto, restituisce
 *   sempre un risultato strutturato con `supported: false` o `ok: false` senza interrompere
 *   la catena di fallback superiore.
 */

// ============================================================================
// 1. Tipi & Interfacce Bridge Nativo OS
// ============================================================================

/**
 * Diagnosi delle capacità Small Language Model (SLM) rilevate sul dispositivo mobile.
 * @property supported - `true` se il SO dispone di un runtime SLM utilizzabile.
 * @property backend - Identificativo del motore nativo (`android_bridge`, `ios_coreml_foundation`, ecc.).
 * @property ramTotalGb - Quantità stimata di RAM di sistema in gigabyte (se esposta dal bridge).
 * @property eligibleForSlm - Indica se l'hardware soddisfa i requisiti minimi per l'inferenza locale.
 * @property hasAiCore - Presenza di Google AICore / Gemini Nano su Android.
 * @property hasMediaPipe - Presenza di runtime MediaPipe LLM Inference su Android.
 * @property hasMlKitGenAi - Presenza di ML Kit GenAI API su Android.
 * @property localModelPath - Percorso locale di un modello pesi già scaricato, o `null`.
 */
export interface NativeSlmDeviceInfo {
  supported: boolean;
  backend: string;
  ramTotalGb?: number;
  eligibleForSlm?: boolean;
  hasAiCore?: boolean;
  hasMediaPipe?: boolean;
  hasMlKitGenAi?: boolean;
  localModelPath?: string | null;
}

/**
 * Esito normalizzato di un tentativo di generazione testuale on-device.
 * @property ok - `true` solo se il modello ha prodotto testo non vuoto.
 * @property text - Risposta generata già ripulita con `trim()` (vuota se `ok === false`).
 * @property backend - Nome del backend che ha effettuato l'inferenza.
 * @property reason - Spiegazione leggibile dell'eventuale fallimento o indisponibilità.
 */
export interface NativeSlmGenerationResult {
  ok: boolean;
  text: string;
  backend?: string;
  reason?: string;
}

/**
 * Interfaccia sincrona tipica dei `@JavascriptInterface` iniettati su Android WebView.
 */
interface AtlasAndroidSlmBridge {
  /** Restituisce una stringa JSON con lo stato delle API SLM locali (snake_case). */
  getOnDeviceLlmStatus?: () => string;
  /** Esegue la generazione on-device e restituisce una stringa JSON con `{ ok, text, backend, reason }`. */
  generateOnDeviceLlm?: (prompt: string, systemPrompt: string) => string;
}

/**
 * Interfaccia sincrona o asincrona esposta dal wrapper nativo iOS (WKWebView).
 */
interface AtlasIosSlmBridge {
  /** Restituisce stato SLM come JSON serializzato o oggetto JS (sincrono o Promise). */
  getOnDeviceLlmStatus?: () => Promise<string> | string;
  /** Esegue inferenza CoreML / Foundation Models (sincrona o Promise). */
  generateOnDeviceLlm?: (prompt: string, systemPrompt: string) => Promise<string> | string;
}

// ============================================================================
// 2. Helper Rilevamento & Inferenza On-Device
// ============================================================================

/** Restituisce il bridge SLM Android se esposto sull'oggetto globale `window`. */
function getAndroidBridge(): AtlasAndroidSlmBridge | undefined {
  return (window as unknown as { AtlasAndroid?: AtlasAndroidSlmBridge }).AtlasAndroid;
}

/** Restituisce il bridge SLM iOS se esposto sull'oggetto globale `window`. */
function getIosBridge(): AtlasIosSlmBridge | undefined {
  return (window as unknown as { AtlasIos?: AtlasIosSlmBridge }).AtlasIos;
}

/**
 * Rileva le capacità SLM native esposte dal sistema operativo ospite (Android o iOS).
 *
 * Converte i payload `snake_case` restituiti dai bridge nativi nello schema TypeScript
 * `camelCase` (`NativeSlmDeviceInfo`). Qualsiasi errore di parsing o assenza del bridge
 * ripiega in modo trasparente su `{ supported: false, backend: "unavailable" }`.
 *
 * @returns Promise risolta con la diagnosi hardware/software SLM del dispositivo.
 */
export async function detectNativeOsSlmStatus(): Promise<NativeSlmDeviceInfo> {
  // Controlla prima Android (chiamata sincrona verso `@JavascriptInterface`).
  const android = getAndroidBridge();
  if (android?.getOnDeviceLlmStatus) {
    try {
      const raw = android.getOnDeviceLlmStatus();
      const parsed = JSON.parse(raw) as {
        supported?: boolean;
        backend?: string;
        ram_total_gb?: number;
        eligible_for_slm?: boolean;
        has_aicore?: boolean;
        has_mediapipe?: boolean;
        has_mlkit_genai?: boolean;
        local_model_path?: string | null;
      };
      return {
        supported: Boolean(parsed.supported),
        backend: parsed.backend || "android_bridge",
        ramTotalGb: parsed.ram_total_gb,
        eligibleForSlm: parsed.eligible_for_slm,
        hasAiCore: parsed.has_aicore,
        hasMediaPipe: parsed.has_mediapipe,
        hasMlKitGenAi: parsed.has_mlkit_genai,
        localModelPath: parsed.local_model_path ?? null,
      };
    } catch { }
  }

  // Controlla poi iOS (può restituire sia stringa JSON sia oggetto già deserializzato).
  const ios = getIosBridge();
  if (ios?.getOnDeviceLlmStatus) {
    try {
      const raw = await ios.getOnDeviceLlmStatus();
      const parsed = typeof raw === "string" ? (JSON.parse(raw) as Record<string, unknown>) : (raw as Record<string, unknown>);
      return {
        supported: Boolean(parsed.supported),
        backend: String(parsed.backend || "ios_coreml_foundation"),
        ramTotalGb: typeof parsed.ram_total_gb === "number" ? parsed.ram_total_gb : undefined,
        eligibleForSlm: typeof parsed.eligible_for_slm === "boolean" ? parsed.eligible_for_slm : undefined,
      };
    } catch { }
  }

  return { supported: false, backend: "unavailable" };
}

/**
 * Esegue un tentativo di generazione offline tramite SLM nativo Android o iOS.
 *
 * Effetti collaterali: invoca inferenza su NPU/CPU locale tramite bridge nativo.
 * Non invia alcun dato in rete.
 *
 * @param prompt - Richiesta dell'utente da inviare al modello locale.
 * @param systemPrompt - Istruzione di sistema concisa (default: persona sintetica ATLAS in italiano).
 * @returns Esito normalizzato; in caso di assenza bridge o risposta vuota ritorna `ok: false` con `reason`.
 */
export async function tryGenerateOnDeviceSlm(
  prompt: string,
  systemPrompt = "Sei ATLAS, assistente personale sintetico in italiano. Rispondi in modo chiaro.",
): Promise<NativeSlmGenerationResult> {
  // Percorso Android nativo (AICore / MediaPipe / ML Kit GenAI).
  const android = getAndroidBridge();
  if (android?.generateOnDeviceLlm) {
    try {
      const raw = android.generateOnDeviceLlm(prompt, systemPrompt);
      const parsed = JSON.parse(raw) as { ok?: boolean; text?: string; backend?: string; reason?: string };
      // Richiede esplicitamente testo non vuoto oltre al flag `ok`.
      if (parsed.ok && parsed.text?.trim()) {
        return {
          ok: true,
          text: parsed.text.trim(),
          backend: parsed.backend || "android_slm",
        };
      }
      return {
        ok: false,
        text: "",
        reason: parsed.reason || "Modello SLM Android non pronto.",
      };
    } catch (err) {
      return {
        ok: false,
        text: "",
        reason: err instanceof Error ? err.message : "Errore bridge SLM Android.",
      };
    }
  }

  // Percorso iOS nativo (CoreML / Foundation Models).
  const ios = getIosBridge();
  if (ios?.generateOnDeviceLlm) {
    try {
      const raw = await ios.generateOnDeviceLlm(prompt, systemPrompt);
      const parsed = (typeof raw === "string" ? JSON.parse(raw) : raw) as {
        ok?: boolean;
        text?: string;
        backend?: string;
        reason?: string;
      };
      if (parsed.ok && parsed.text?.trim()) {
        return {
          ok: true,
          text: parsed.text.trim(),
          backend: parsed.backend || "ios_coreml_foundation",
        };
      }
      return {
        ok: false,
        text: "",
        reason: parsed.reason || "Modello CoreML/Foundation non disponibile.",
      };
    } catch (err) {
      return {
        ok: false,
        text: "",
        reason: err instanceof Error ? err.message : "Errore bridge SLM iOS.",
      };
    }
  }

  return { ok: false, text: "", reason: "Bridge SLM OS non presente su questa piattaforma." };
}
