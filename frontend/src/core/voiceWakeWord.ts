/**
 * ATLAS HUD Frontend - Motore Locale di Attivazione Vocale (Wake Word & Hands-Free)
 *
 * Ruolo del modulo:
 * Gestisce l'ascolto continuo a basso impatto tramite la Web Speech API locale
 * (`SpeechRecognition` / `webkitSpeechRecognition`) esposta dal browser o WebView.
 * Permette di attivare ATLAS a mani libere pronunciando varianti naturali come
 * `"Hey ATLAS"`, `"Ehi ATLAS"`, `"OK ATLAS"` oppure una parola chiave personalizzata.
 *
 * Flusso dati:
 * Microfono locale -> `SpeechRecognition` (risultati parziali e finali)
 * -> `extractWakeWordCommand()` -> deduplica temporale (1800 ms)
 * -> callback `onWakeWord(command, fullTranscript)`.
 *
 * Dipendenze: `window.SpeechRecognition` / `webkitSpeechRecognition`, `localStorage`, `CustomEvent`.
 * Vincoli, privacy & fallback:
 * - Zero costi e nessun audio grezzo trasmesso verso backend ATLAS finché la Wake Word
 *   non viene riconosciuta nella trascrizione locale.
 * - Riavvia automaticamente il riconoscimento dopo `onend` (ritardo 450 ms) per aggirare
 *   la chiusura spontanea tipica di Chrome/WebView dopo pause prolungate di silenzio.
 * - Si mette in pausa su `setPaused(true)` (es. durante la risposta vocale TTS) per
 *   evitare auto-attivazioni (feedback loop acustico microfono -> altoparlante).
 * - Se il permesso microfono viene negato (`not-allowed`/`service-not-allowed`), imposta
 *   `blocked = true` interrompendo i riavvii in loop.
 */

// ============================================================================
// 1. Configurazione, Tipi e Persistenza Locale
// ============================================================================

/** Chiave `localStorage` dove è salvata la configurazione JSON del motore Wake Word. */
export const WAKEWORD_STORAGE_KEY = "atlas_wakeword_cfg";
/** Nome dell'evento DOM `CustomEvent` emesso su `window` al cambio configurazione. */
export const WAKEWORD_EVENT_NAME = "atlas:wakeword-config-changed";

/**
 * Parametri persistenti del riconoscimento a mani libere.
 * @property enabled - Se `true`, mantiene attivo il motore Wake Word.
 * @property keyword - Parola di attivazione in minuscolo (es. `"atlas"`).
 * @property continuousMode - Se `true`, rimane in ascolto continuo dopo ogni comando.
 * @property autoSpeakReply - Preferenza per leggere automaticamente ad alta voce le risposte attivate.
 * @property lang - Tag lingua BCP-47 per `SpeechRecognition` (default `"it-IT"`).
 */
export interface WakeWordConfig {
  enabled: boolean;
  keyword: string;
  continuousMode: boolean;
  autoSpeakReply: boolean;
  lang: string;
}

/**
 * Stato operativo del motore Wake Word esposto alla UI.
 * - `"idle"`: disattivato o in attesa.
 * - `"listening"`: microfono locale in ascolto attivo.
 * - `"paused"`: sospeso temporaneamente (es. mentre ATLAS sta parlando in TTS).
 * - `"unsupported"`: runtime privo di `SpeechRecognition`.
 * - `"blocked"`: permesso microfono negato dall'utente o dalla policy OS.
 */
export type WakeWordStatus = "idle" | "listening" | "paused" | "unsupported" | "blocked";

/**
 * Esito dell'analisi lessicale della trascrizione rispetto alla parola chiave.
 * @property matched - `true` se la frase contiene la Wake Word valida.
 * @property command - Eventuale comando estratto dopo la Wake Word (già ripulito).
 */
export interface WakeWordMatch {
  matched: boolean;
  command: string;
}

/** Interfaccia strutturale minima per la singola alternativa trascritta. */
interface SpeechRecognitionAlt {
  transcript?: string;
}

/** Interfaccia strutturale minima per un elemento risultato (parziale o finale). */
interface SpeechRecognitionRes {
  isFinal?: boolean;
  0?: SpeechRecognitionAlt;
}

/** Interfaccia strutturale minima per l'evento `onresult`. */
interface SpeechRecognitionEvt {
  resultIndex?: number;
  results?: ArrayLike<SpeechRecognitionRes>;
}

/** Interfaccia strutturale minima per l'evento `onerror`. */
interface SpeechRecognitionErrEvt {
  error?: string;
}

/** Interfaccia strutturale ridotta dell'istanza browser `SpeechRecognition`. */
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

/** Costruttore dell'API `SpeechRecognition` (standard o prefissata `webkit`). */
type SpeechRecognitionCtor = new () => SpeechRecognitionLike;

/**
 * Configurazione di default sicura (disabilitata al primo avvio per rispetto privacy).
 */
export const DEFAULT_WAKEWORD_CONFIG: WakeWordConfig = {
  enabled: false,
  keyword: "atlas",
  continuousMode: true,
  autoSpeakReply: true,
  lang: "it-IT",
};

/**
 * Carica e sanitizza la configurazione Wake Word dal `localStorage`.
 *
 * Ogni campo mancante o di tipo errato ricade sui valori di `DEFAULT_WAKEWORD_CONFIG`.
 * Non solleva eccezioni in caso di storage non disponibile o JSON corrotto.
 *
 * @returns Configurazione Wake Word pronta all'uso.
 */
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

/**
 * Persiste la configurazione Wake Word e notifica gli altri componenti dell'HUD.
 *
 * Effetti collaterali: scrive in `localStorage` ed emette `WAKEWORD_EVENT_NAME` su `window`.
 *
 * @param next - Nuova configurazione desiderata.
 * @returns Configurazione sanitizzata effettivamente salvata.
 */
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
    // Propaga la modifica in tempo reale tra modale impostazioni e motore attivo in `App.tsx`.
    window.dispatchEvent(new CustomEvent(WAKEWORD_EVENT_NAME, { detail: sanitized }));
  } catch {
    // Ignora errori storage in contesti ristretti
  }
  return sanitized;
}

// ============================================================================
// 2. Helper Puri di Riconoscimento Keyword
// ============================================================================

/**
 * Individua il costruttore `SpeechRecognition` standard o prefissato `webkitSpeechRecognition`.
 * Restituisce `null` in SSR o in WebView/browser privi dell'API.
 */
function getSpeechRecognitionCtor(): SpeechRecognitionCtor | null {
  if (typeof window === "undefined") return null;
  const win = window as unknown as {
    SpeechRecognition?: SpeechRecognitionCtor;
    webkitSpeechRecognition?: SpeechRecognitionCtor;
  };
  return win.SpeechRecognition || win.webkitSpeechRecognition || null;
}

/**
 * Verifica se la WebView o il browser corrente supportano l'ascolto Wake Word locale.
 */
export function isWakeWordSupported(): boolean {
  return getSpeechRecognitionCtor() !== null;
}

/**
 * Esegue l'escaping dei metacaratteri RegExp in una parola chiave personalizzata dall'utente
 * per prevenire errori di compilazione regex o comportamenti imprevisti.
 */
function escapeRegex(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/**
 * Analizza una frase trascritta verificando la presenza della Wake Word e separando
 * l'eventuale comando vocale successivo.
 *
 * Esempi riconosciuti (con `keyword = "atlas"`):
 * - `"Hey ATLAS che tempo fa?"` -> `{ matched: true, command: "che tempo fa?" }`
 * - `"Ehi ATLAS, leggi appunti"` -> `{ matched: true, command: "leggi appunti" }`
 * - `"ATLAS"` -> `{ matched: true, command: "" }`
 *
 * @param transcript - Testo prodotto dal riconoscitore vocale locale.
 * @param keyword - Parola di attivazione configurata (default fallback `"atlas"`).
 * @returns Oggetto `WakeWordMatch` con esito e comando ripulito da punteggiatura iniziale.
 */
export function extractWakeWordCommand(transcript: string, keyword: string): WakeWordMatch {
  const cleanText = transcript.trim();
  const cleanKey = keyword.trim().toLowerCase() || "atlas";
  if (!cleanText) return { matched: false, command: "" };

  const kwEsc = escapeRegex(cleanKey);
  // Richiede inizio stringa o spazio prima di un prefisso opzionale (hey/ehi/ok/ciao) e della keyword;
  // cattura il comando dopo un separatore di punteggiatura/spazio per evitare match dentro parole più lunghe.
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

/**
 * Callback emesse dal motore `WakeWordEngine` verso il controller vocale dell'HUD.
 */
export interface WakeWordEngineCallbacks {
  /** Invocata quando la Wake Word viene rilevata e superata la guardia di deduplica. */
  onWakeWord: (command: string, fullTranscript: string) => void;
  /** Invocata ad ogni transizione di stato operativo o errore bloccante. */
  onStatusChange?: (status: WakeWordStatus, error?: string) => void;
}

/**
 * State machine dell'ascolto continuo Wake Word con auto-riavvio, pausa anti-eco
 * e deduplica temporale dei risultati parziali/finali.
 */
export class WakeWordEngine {
  /** Istanza attiva di `SpeechRecognition`, oppure `null` quando ferma o in pausa. */
  private recognition: SpeechRecognitionLike | null = null;
  private config: WakeWordConfig;
  private callbacks: WakeWordEngineCallbacks;
  /** Flag logico che esprime la volontà di mantenere l'ascolto attivo. */
  private running = false;
  /** Flag di sospensione temporanea (es. durante riproduzione audio TTS). */
  private paused = false;
  /** Diventa `true` dopo un errore di permesso negato per evitare loop infiniti di riavvio. */
  private blocked = false;
  /** Handle del timer di riavvio automatico (450 ms) dopo `onend`. */
  private restartTimer: number | null = null;
  /** Timestamp Epoch (ms) dell'ultimo trigger inviato per la finestra di deduplica (1800 ms). */
  private lastTriggerAt = 0;
  /** Chiave dell'ultimo trigger (`comando::isFinal`) per scartare duplicati ravvicinati. */
  private lastTriggerText = "";

  /**
   * Inizializza il motore con una copia della configurazione e le callback di notifica.
   */
  constructor(config: WakeWordConfig, callbacks: WakeWordEngineCallbacks) {
    this.config = { ...config };
    this.callbacks = callbacks;
  }

  /**
   * Aggiorna la configurazione a caldo, riavviando o fermando il riconoscitore solo se necessario.
   *
   * @param config - Nuova configurazione Wake Word.
   */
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

    // Riavvia anche se era stato precedentemente bloccato, permettendo un nuovo tentativo dopo la concessione del permesso.
    if (!wasRunning || changed) {
      this.blocked = false;
      this.stop();
      this.start();
    }
  }

  /**
   * Sospende o riprende temporaneamente l'ascolto (es. mentre ATLAS sta rispondendo o parlando in TTS)
   * per evitare che il microfono catturi la voce stessa dell'assistente.
   */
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

  /**
   * Avvia una sessione `SpeechRecognition` locale collegando i handler `onresult`, `onerror` e `onend`.
   * È idempotente: non crea doppie istanze se `this.recognition` è già attivo.
   */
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
    // Abilita i risultati parziali (`interimResults`) per reagire subito appena il comando è chiaro.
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

      // Attendi il risultato finale se il comando è ancora parziale e cortissimo (1-3 caratteri),
      // evitando di inviare frammenti incompleti come "Hey Atlas c".
      if (!item?.isFinal && parsed.command.length > 0 && parsed.command.length < 4) {
        return;
      }

      // Finestra di deduplica di 1800 ms per evitare doppie attivazioni tra interim/final identici.
      const now = Date.now();
      const dedupKey = `${parsed.command.toLowerCase()}::${Boolean(item?.isFinal)}`;
      if (now - this.lastTriggerAt < 1800 && this.lastTriggerText === dedupKey) {
        return;
      }

      // Attiva subito al risultato finale, oppure già in interim se il comando ha almeno 3 parole.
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
      // Errori di autorizzazione sono permanenti fino all'intervento utente: blocca il riavvio automatico.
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
      // Riavvio elastico dopo 450 ms quando il motore è ancora previsto attivo e non bloccato/in pausa.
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
      // Gestisce errori sincroni di `start()` (es. risorsa microfono occupata da altra scheda/app).
      this.recognition = null;
      this.running = false;
      this.callbacks.onStatusChange?.("idle");
    }
  }

  /**
   * Arresta completamente il motore Wake Word annullando eventuali riavvii programmati.
   */
  stop(): void {
    this.running = false;
    this.clearRestartTimer();
    this.teardownRecognition();
    this.callbacks.onStatusChange?.(this.blocked ? "blocked" : "idle");
  }

  /**
   * Scollega i listener e ferma in sicurezza l'istanza corrente di `SpeechRecognition`.
   * Scollegare `onend` impedisce l'innesco spurio del timer di riavvio automatico.
   */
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

  /** Cancella l'eventuale timer pendente di riavvio automatico. */
  private clearRestartTimer(): void {
    if (this.restartTimer !== null) {
      window.clearTimeout(this.restartTimer);
      this.restartTimer = null;
    }
  }
}
