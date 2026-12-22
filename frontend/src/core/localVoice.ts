/**
 * ATLAS HUD Frontend - Helper Trascrizione Audio Locale (Whisper Offline, Fase 24)
 *
 * Converte un `Blob` registrato dal microfono in base64 e lo invia al backend
 * `atlas-core` (`Whisper` HTTP / `whisper-cli`) per la trascrizione 100% offline.
 */

import { getTransport } from "./transport";
import type { LocalSttResult } from "./types";

// ============================================================================
// 1. Conversione Blob & Trascrizione Locale Whisper
// ============================================================================

/** Converte un `Blob` audio in stringa base64 priva del prefisso `data:`. */
export function audioBlobToBase64(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      const result = typeof reader.result === "string" ? reader.result : "";
      const b64 = result.includes(",") ? result.split(",")[1] : result;
      resolve(b64);
    };
    reader.onerror = () => reject(new Error("Impossibile leggere il buffer audio."));
    reader.readAsDataURL(blob);
  });
}

/** Esegue la trascrizione locale tramite `Whisper` configurato sul backend attivo. */
export async function transcribeWithLocalWhisper(
  blob: Blob,
  language = "it",
): Promise<LocalSttResult> {
  const transport = getTransport();
  if (!transport.transcribeLocalAudio) {
    return {
      ok: false,
      text: "",
      engine: "none",
      language,
      elapsed_ms: 0,
      error: "Trasporto corrente privo del supporto Whisper locale.",
    };
  }
  const ext = blob.type.includes("webm")
    ? "webm"
    : blob.type.includes("ogg")
      ? "ogg"
      : blob.type.includes("mpeg")
        ? "mp3"
        : "wav";
  const b64 = await audioBlobToBase64(blob);
  return transport.transcribeLocalAudio(b64, `recording.${ext}`, language);
}
