/**
 * ATLAS HUD Frontend - Helper Trascrizione Audio Locale (Whisper Offline, Fase 24)
 *
 * Ruolo del modulo:
 * Fornisce l'adattatore frontend per il riconoscimento vocale locale 100% offline.
 * Converte il `Blob` audio registrato dal microfono (`MediaRecorder`) in stringa
 * base64 pura e la inoltra al backend `atlas-core` tramite il trasporto attivo
 * (`Whisper` HTTP locale o eseguibile `whisper-cli`).
 *
 * Flusso dati:
 * `Blob` audio -> `FileReader.readAsDataURL` -> rimozione prefisso `data:...;base64,`
 * -> deduzione estensione dal MIME type -> `transport.transcribeLocalAudio(...)`.
 *
 * Dipendenze: `getTransport` da `./transport` e `LocalSttResult` da `./types`.
 * Vincoli & fallback:
 * - Nessun audio esce mai dal dispositivo verso servizi cloud.
 * - Se il trasporto attivo (es. `BrowserPreviewTransport` o client privo di STT locale)
 *   non implementa `transcribeLocalAudio`, ritorna un oggetto `LocalSttResult` strutturato
 *   con `ok: false` ed `engine: "none"` anziché lanciare eccezioni.
 */

import { getTransport } from "./transport";
import type { LocalSttResult } from "./types";

// ============================================================================
// 1. Conversione Blob & Trascrizione Locale Whisper
// ============================================================================

/**
 * Converte un `Blob` binario (tipicamente audio) in una stringa base64 pura.
 *
 * Utilizza `FileReader.readAsDataURL` per compatibilità uniforme su WebView desktop,
 * Android, iOS e browser standard, quindi rimuove l'intestazione `data:<mime>;base64,`.
 *
 * @param blob - Buffer audio binario da codificare.
 * @returns Promise risolta con il payload base64 puro (privo di prefisso `data:`).
 * @throws `Error` se `FileReader` fallisce la lettura del buffer audio.
 */
export function audioBlobToBase64(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      const result = typeof reader.result === "string" ? reader.result : "";
      // Isola la parte base64 dopo la prima virgola dell'URL dati (`data:audio/webm;base64,...`).
      const b64 = result.includes(",") ? result.split(",")[1] : result;
      resolve(b64);
    };
    reader.onerror = () => reject(new Error("Impossibile leggere il buffer audio."));
    reader.readAsDataURL(blob);
  });
}

/**
 * Invia un buffer audio registrato al motore `Whisper` locale del backend attivo.
 *
 * Deduce un'estensione file coerente (`webm`, `ogg`, `mp3` o fallback `wav`) dal MIME
 * type del `Blob` affinché il backend/CLI `whisper` possa decodificare correttamente
 * il contenitore audio.
 *
 * Effetti collaterali: lettura asincrona del `Blob` in memoria e chiamata IPC/HTTP
 * verso il trasporto corrente (`transport.transcribeLocalAudio`).
 *
 * @param blob - Registrazione audio catturata dal microfono.
 * @param language - Codice lingua ISO-639-1 suggerito a Whisper (default `"it"`).
 * @returns Risultato strutturato con testo trascritto, motore usato e tempo in ms.
 */
export async function transcribeWithLocalWhisper(
  blob: Blob,
  language = "it",
): Promise<LocalSttResult> {
  const transport = getTransport();
  // Guardia di capacità: alcuni trasporti (preview browser / web client ridotti) non hanno STT locale.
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
  // Mappa il MIME type al suffisso file atteso da ffmpeg / whisper-cli (fallback sicuro: `.wav`).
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
