/**
 * ATLAS HUD Frontend - Motore Locale di Attivazione Vocale (Wake Word & Hands-Free)
 *
 * Gestisce l'ascolto continuo a basso impatto tramite Web Speech API locale del browser/WebView
 * (zero costi, nessun audio inviato finché non viene pronunciata la parola di attivazione).
 * Supporta "Hey ATLAS" / "Ehi ATLAS" / "OK ATLAS" o parola chiave personalizzata dall'utente.
 */

// ============================================================================
// 1. Configurazione, Tipi e Persistenza Locale
// ============================================================================

export const WAKEWORD_STORAGE_KEY = "atlas_wakeword_cfg";
export const WAKEWORD_EVENT_NAME = "atlas:wakeword-config-changed";

export interface WakeWordConfig {
  enabled: boolean;
  keyword: string;
  continuousMode: boolean;
  autoSpeakReply: boolean;
  lang: string;
}

export type WakeWordStatus = "idle" | "listening" | "paused" | "unsupported" | "blocked";

export interface WakeWordMatch {
  matched: boolean;
  command: string;
}

interface SpeechRecognitionAlt {
  transcript?: string;
}

interface SpeechRecognitionRes {
  isFinal?: boolean;
  0?: SpeechRecognitionAlt;
}

interface SpeechRecognitionEvt {
  resultIndex?: number;
  results?: ArrayLike<SpeechRecognitionRes>;
}

interface SpeechRecognitionErrEvt {
  error?: string;
}

interface SpeechRecognitionLike {
  continuous: boolean;
  interimResults: boolean;
  lang: string;
  onresult: ((event: SpeechRecognitionEvt) => void) | null;
  onerror: ((event: SpeechRecognitionErrEvt) => void) | null;
  onend: (() => void) | null;
  start(): void;
  stop(): void;
  abort?(): void;
}

type SpeechRecognitionCtor = new () => SpeechRecognitionLike;

export const DEFAULT_WAKEWORD_CONFIG: WakeWordConfig = {
  enabled: false,
  keyword: "atlas",
  continuousMode: true,
  autoSpeakReply: true,
  lang: "it-IT",
};

/** Carica la configurazione Wake Word dal `localStorage` con fallback sicuri. */
export function loadWakeWordConfig(): WakeWordConfig {
  try {
    const raw = localStorage.getItem(WAKEWORD_STORAGE_KEY);
    if (!raw) return { ...DEFAULT_WAKEWORD_CONFIG };
    const parsed = JSON.parse(raw) as Partial<WakeWordConfig>;
    return {
      enabled: Boolean(parsed.enabled),
      keyword:
        typeof parsed.keyword === "string" && parsed.keyword.trim()
          ? parsed.keyword.trim().toLowerCase()
          : DEFAULT_WAKEWORD_CONFIG.keyword,
      continuousMode: parsed.continuousMode ?? DEFAULT_WAKEWORD_CONFIG.continuousMode,
      autoSpeakReply: parsed.autoSpeakReply ?? DEFAULT_WAKEWORD_CONFIG.autoSpeakReply,
      lang:
        typeof parsed.lang === "string" && parsed.lang.trim()
          ? parsed.lang.trim()
          : DEFAULT_WAKEWORD_CONFIG.lang,
    };
  } catch {
    return { ...DEFAULT_WAKEWORD_CONFIG };
  }
}

/** Salva la configurazione Wake Word e notifica tutti i componenti interessati. */
export function saveWakeWordConfig(next: WakeWordConfig): WakeWordConfig {
  const sanitized: WakeWordConfig = {
    enabled: Boolean(next.enabled),
    keyword: next.keyword.trim().toLowerCase() || DEFAULT_WAKEWORD_CONFIG.keyword,
    continuousMode: Boolean(next.continuousMode),
    autoSpeakReply: Boolean(next.autoSpeakReply),
    lang: next.lang.trim() || DEFAULT_WAKEWORD_CONFIG.lang,
  };
  try {
    localStorage.setItem(WAKEWORD_STORAGE_KEY, JSON.stringify(sanitized));
    window.dispatchEvent(new CustomEvent(WAKEWORD_EVENT_NAME, { detail: sanitized }));
  } catch {
    // Ignora errori storage in contesti ristretti
  }
  return sanitized;
}

// ============================================================================
// 2. Helper Puri di Riconoscimento Keyword
// ============================================================================

function getSpeechRecognitionCtor(): SpeechRecognitionCtor | null {
  if (typeof window === "undefined") return null;
  const win = window as unknown as {
    SpeechRecognition?: SpeechRecognitionCtor;
    webkitSpeechRecognition?: SpeechRecognitionCtor;
  };
  return win.SpeechRecognition || win.webkitSpeechRecognition || null;
}

/** Verifica se la WebView o il browser supportano il riconoscimento vocale locale. */
export function isWakeWordSupported(): boolean {
  return getSpeechRecognitionCtor() !== null;
}

function escapeRegex(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/**
 * Analizza una frase trascritta e verifica se contiene la Wake Word
 * (es. "Hey ATLAS che tempo fa?", "Ehi ATLAS leggi appunti", "ATLAS...").
 */
export function extractWakeWordCommand(transcript: string, keyword: string): WakeWordMatch {
  const cleanText = transcript.trim();
  const cleanKey = keyword.trim().toLowerCase() || "atlas";
  if (!cleanText) return { matched: false, command: "" };

  const kwEsc = escapeRegex(cleanKey);
  const pattern = new RegExp(
    `(?:^|\\s)(?:(?:hey|ehi|hei|ok|okay|ciao)\\s+)?${kwEsc}(?:[\\s,:;.!?]+(.*))?$`,
    "i",
  );
  const match = cleanText.match(pattern);
  if (!match) return { matched: false, command: "" };

  const command = (match[1] || "").trim().replace(/^[,:;.\-!?\s]+/, "").trim();
  return { matched: true, command };
}

// ============================================================================
// 3. Motore Ascolto Continuo (WakeWordEngine)
// ============================================================================

export interface WakeWordEngineCallbacks {
  onWakeWord: (command: string, fullTranscript: string) => void;
  onStatusChange?: (status: WakeWordStatus, error?: string) => void;
}

export class WakeWordEngine {
  private recognition: SpeechRecognitionLike | null = null;
  private config: WakeWordConfig;
  private callbacks: WakeWordEngineCallbacks;
  private running = false;
  private paused = false;
  private blocked = false;
  private restartTimer: number | null = null;
  private lastTriggerAt = 0;
  private lastTriggerText = "";

  constructor(config: WakeWordConfig, callbacks: WakeWordEngineCallbacks) {
    this.config = { ...config };
    this.callbacks = callbacks;
  }

  /** Aggiorna la configurazione riavviando o fermando il riconoscimento se necessario. */
  updateConfig(config: WakeWordConfig): void {
    const wasRunning = this.running;
    const changed =
      this.config.keyword !== config.keyword ||
      this.config.lang !== config.lang ||
      this.config.continuousMode !== config.continuousMode;
    this.config = { ...config };

    if (!config.enabled) {
      this.stop();
      return;
    }

    if (!wasRunning || changed) {
      this.blocked = false;
      this.stop();
      this.start();
    }
  }

  /** Sospende temporaneamente l'ascolto (es. mentre ATLAS sta rispondendo o parlando in TTS). */
  setPaused(paused: boolean): void {
    if (this.paused === paused) return;
    this.paused = paused;
    if (!this.config.enabled || this.blocked) return;
    if (paused) {
      this.teardownRecognition();
      this.callbacks.onStatusChange?.("paused");
    } else {
      this.start();
    }
  }

  start(): void {
    if (!this.config.enabled || this.blocked) return;
    const Ctor = getSpeechRecognitionCtor();
    if (!Ctor) {
      this.callbacks.onStatusChange?.(
        "unsupported",
        "Riconoscimento vocale continuo non supportato su questa WebView.",
      );
      return;
    }

    if (this.paused) {
      this.callbacks.onStatusChange?.("paused");
      return;
    }

    if (this.recognition) return;
    this.running = true;

    const rec = new Ctor();
    rec.continuous = this.config.continuousMode;
    rec.interimResults = true;
    rec.lang = this.config.lang || "it-IT";

    rec.onresult = (event) => {
      const results = event.results;
      if (!results || results.length === 0) return;
      const idx = Math.max(0, event.resultIndex ?? results.length - 1);
      const item = results[idx] || results[results.length - 1];
      const transcript = String(item?.[0]?.transcript || "").trim();
      if (!transcript) return;

      const parsed = extractWakeWordCommand(transcript, this.config.keyword);
      if (!parsed.matched) return;

      // Attendi il risultato finale se il comando e' ancora parziale, a meno che non sia un solo richiamo
      if (!item?.isFinal && parsed.command.length > 0 && parsed.command.length < 4) {
        return;
      }

      const now = Date.now();
      const dedupKey = `${parsed.command.toLowerCase()}::${Boolean(item?.isFinal)}`;
      if (now - this.lastTriggerAt < 1800 && this.lastTriggerText === dedupKey) {
        return;
      }

      if (item?.isFinal || parsed.command.split(/\s+/).length >= 3) {
        this.lastTriggerAt = now;
        this.lastTriggerText = dedupKey;
        this.callbacks.onWakeWord(parsed.command, transcript);
        if (!this.config.continuousMode) {
          this.stop();
        }
      }
    };

    rec.onerror = (evt) => {
      const err = String(evt?.error || "");
      if (err === "not-allowed" || err === "service-not-allowed") {
        this.blocked = true;
        this.running = false;
        this.teardownRecognition();
        this.callbacks.onStatusChange?.(
          "blocked",
          "Permesso microfono negato per l'attivazione vocale.",
        );
      }
    };

    rec.onend = () => {
      this.recognition = null;
      if (this.running && !this.paused && !this.blocked && this.config.enabled) {
        this.clearRestartTimer();
        this.restartTimer = window.setTimeout(() => {
          this.restartTimer = null;
          this.start();
        }, 450);
      } else if (!this.paused && !this.blocked) {
        this.callbacks.onStatusChange?.("idle");
      }
    };

    this.recognition = rec;
    try {
      rec.start();
      this.callbacks.onStatusChange?.("listening");
    } catch {
      this.recognition = null;
      this.running = false;
      this.callbacks.onStatusChange?.("idle");
    }
  }

  stop(): void {
    this.running = false;
    this.clearRestartTimer();
    this.teardownRecognition();
    this.callbacks.onStatusChange?.(this.blocked ? "blocked" : "idle");
  }

  private teardownRecognition(): void {
    if (!this.recognition) return;
    const rec = this.recognition;
    this.recognition = null;
    rec.onresult = null;
    rec.onerror = null;
    rec.onend = null;
    try {
      rec.stop();
    } catch {
      // Ignora eventuale chiusura già avvenuta
    }
  }

  private clearRestartTimer(): void {
    if (this.restartTimer !== null) {
      window.clearTimeout(this.restartTimer);
      this.restartTimer = null;
    }
  }
}
