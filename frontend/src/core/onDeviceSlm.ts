/**
 * ATLAS HUD Frontend - Orchestrazione Livello 3 SLM On-Device (Android / iOS)
 *
 * Interroga i bridge nativi OS (`AtlasAndroid` per Gemini Nano / AICore / MediaPipe LLM
 * e `AtlasIos` / `webkit.messageHandlers.atlasSlm` per CoreML / Foundation Models)
 * come stadio 4 nella catena `Cloud -> Localhost -> Mesh LAN -> SLM On-Device -> Offline deterministico`.
 */

// ============================================================================
// 1. Tipi & Interfacce Bridge Nativo OS
// ============================================================================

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

export interface NativeSlmGenerationResult {
  ok: boolean;
  text: string;
  backend?: string;
  reason?: string;
}

interface AtlasAndroidSlmBridge {
  getOnDeviceLlmStatus?: () => string;
  generateOnDeviceLlm?: (prompt: string, systemPrompt: string) => string;
}

interface AtlasIosSlmBridge {
  getOnDeviceLlmStatus?: () => Promise<string> | string;
  generateOnDeviceLlm?: (prompt: string, systemPrompt: string) => Promise<string> | string;
}

// ============================================================================
// 2. Helper Rilevamento & Inferenza On-Device
// ============================================================================

function getAndroidBridge(): AtlasAndroidSlmBridge | undefined {
  return (window as unknown as { AtlasAndroid?: AtlasAndroidSlmBridge }).AtlasAndroid;
}

function getIosBridge(): AtlasIosSlmBridge | undefined {
  return (window as unknown as { AtlasIos?: AtlasIosSlmBridge }).AtlasIos;
}

/** Rileva eventuali capacità SLM native esposte dal sistema operativo ospite (Android / iOS). */
export async function detectNativeOsSlmStatus(): Promise<NativeSlmDeviceInfo> {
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

/** Esegue un tentativo di generazione offline on-device via bridge Android o iOS se supportato. */
export async function tryGenerateOnDeviceSlm(
  prompt: string,
  systemPrompt = "Sei ATLAS, assistente personale sintetico in italiano. Rispondi in modo chiaro.",
): Promise<NativeSlmGenerationResult> {
  const android = getAndroidBridge();
  if (android?.generateOnDeviceLlm) {
    try {
      const raw = android.generateOnDeviceLlm(prompt, systemPrompt);
      const parsed = JSON.parse(raw) as { ok?: boolean; text?: string; backend?: string; reason?: string };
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
