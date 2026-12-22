/**
 * ATLAS HUD Frontend - Motore Voce Streaming a Bassa Latenza & Barge-in (Fase 17)
 *
 * Ruolo del modulo:
 * Fornisce la pipeline vocale progressiva di ATLAS durante lo streaming SSE delle risposte
 * AI e gestisce la cronologia locale dei comandi rapidi recenti per l'Overlay Rapido.
 *
 * Architettura & flusso dati:
 * 1. `extractReadySentences` isola frasi sintatticamente complete dal buffer SSE
 *    appena superata la soglia `MIN_SENTENCE_CHARS`, riducendo il tempo al primo audio.
 * 2. `StreamingTtsQueue.enqueue` accoda le frasi e avvia un ciclo sequenziale `drain()`.
 * 3. Per ogni frase tenta prima il backend TTS ad alta qualità (`transport.synthesizeTts`,
 *    con eventuale hook standalone `ATLAS_SPEAK_STANDALONE`); in caso di errore o assenza
 *    chiave ripiega sulla Web Speech API scegliendo una voce italiana coerente col profilo.
 * 4. `interrupt()` incrementa un token generazionale (`generation`) così tutte le Promise
 *    in volo diventano obsolete e si interrompono istantaneamente ("Barge-in").
 *
 * Dipendenze: `getTransport` da `./transport`, `window.localStorage`, `Audio`, `URL`, `speechSynthesis`.
 * Vincoli & sicurezza:
 * - Revoca sempre gli object URL `blob:` creati per evitare memory leak audio.
 * - Gestisce con `try/catch` ambienti privi di `localStorage` o `speechSynthesis`.
 */

import { getTransport } from "./transport";

// ============================================================================
// 1. Costanti & Cronologia Comandi Rapidi
// ============================================================================

/** Chiave `localStorage` usata per salvare gli ultimi prompt rapidi dell'utente. */
const RECENT_COMMANDS_KEY = "atlas_recent_prompts_v1";
/** Numero massimo di comandi recenti mantenuti in cronologia. */
const MAX_RECENT_COMMANDS = 5;
/** Soglia minima di caratteri prima di spezzare una frase in streaming per evitare micro-chunk innaturali. */
const MIN_SENTENCE_CHARS = 24;

/**
 * Legge gli ultimi comandi inviati dall'utente dal `localStorage` (massimo 5).
 *
 * Filtra eventuali valori non stringa o composti da soli spazi in caso di dati corrotti.
 * Se lo storage è inaccessibile o il JSON non è valido, ripiega su array vuoto.
 *
 * @returns Elenco ordinato dal più recente al meno recente.
 */
export function loadRecentCommands(): string[] {
  try {
    const raw = window.localStorage.getItem(RECENT_COMMANDS_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed)
      ? parsed.filter((x): x is string => typeof x === "string" && x.trim().length > 0).slice(0, MAX_RECENT_COMMANDS)
      : [];
  } catch {
    return [];
  }
}

/**
 * Inserisce un nuovo prompt in testa alla cronologia recente deduplicata (case-insensitive).
 *
 * Ignora stringhe vuote o troppo brevi (< 3 caratteri) per evitare voci accidentali.
 * Effetti collaterali: scrive la nuova lista JSON in `localStorage`.
 *
 * @param prompt - Testo del comando inviato dall'utente.
 */
export function recordRecentCommand(prompt: string): void {
  const clean = prompt.trim();
  if (!clean || clean.length < 3) return;
  try {
    // Rimuove eventuali duplicati indipendentemente da maiuscole/minuscole prima di reinserire in cima.
    const current = loadRecentCommands().filter((c) => c.toLowerCase() !== clean.toLowerCase());
    const next = [clean, ...current].slice(0, MAX_RECENT_COMMANDS);
    window.localStorage.setItem(RECENT_COMMANDS_KEY, JSON.stringify(next));
  } catch {
    // Ignora storage non disponibile
  }
}

// ============================================================================
// 2. Helper Puro Estrazione Frasi Progressive
// ============================================================================

/**
 * Estrae tutte le frasi complete disponibili nel buffer testuale oltre l'indice `emittedLen`.
 *
 * Funzione pura senza side effect, progettata per essere invocata ad ogni chunk SSE:
 * - richiede almeno `MIN_SENTENCE_CHARS` caratteri residui prima di cercare un punto di taglio;
 * - riconosce punteggiatura forte (`.`, `!`, `?`) seguita da spazio o fine stringa (evitando
 *   così di spezzare numeri decimali, sigle o URL incompleti come `3.14` o `atlas.db`);
 * - riconosce un doppio a-capo (`\n\n`) oppure un singolo `\n` se il blocco supera i 120 caratteri,
 *   migliorando la reattività vocale sugli elenchi lunghi.
 *
 * @param fullText - Testo completo accumulato finora dallo stream SSE.
 * @param emittedLen - Offset di caratteri già estratti e inviati alla coda TTS.
 * @returns Oggetto con le nuove `sentences` pronte e il nuovo cursore `nextLen`.
 */
export function extractReadySentences(
  fullText: string,
  emittedLen: number,
): { sentences: string[]; nextLen: number } {
  const sentences: string[] = [];
  // Clamp difensivo del cursore dentro `[0, fullText.length]`.
  let cursor = Math.max(0, Math.min(emittedLen, fullText.length));

  while (cursor < fullText.length) {
    const slice = fullText.slice(cursor);
    if (slice.length < MIN_SENTENCE_CHARS) break;

    let cutRel = -1;
    // Parte da `MIN_SENTENCE_CHARS - 1` così ogni segmento estratto abbia una lunghezza minima prosodica.
    for (let i = MIN_SENTENCE_CHARS - 1; i < slice.length; i += 1) {
      const ch = slice[i];
      const next = i + 1 < slice.length ? slice[i + 1] : "";
      const isStrongPunct = (ch === "." || ch === "!" || ch === "?") && (next === "" || /\s/.test(next));
      const isParagraphBreak = ch === "\n" && (next === "\n" || i >= 120);
      if (isStrongPunct || isParagraphBreak) {
        cutRel = i + 1;
        break;
      }
    }

    if (cutRel < 0) break;
    const chunk = slice.slice(0, cutRel).trim();
    if (chunk) {
      sentences.push(chunk);
    }
    cursor += cutRel;
  }

  return { sentences, nextLen: cursor };
}

// ============================================================================
// 3. Helper Selezione Voce & Prosodia Fallback Web Speech
// ============================================================================

/**
 * Profilo acustico usato per differenziare le voci locali Web Speech quando il TTS
 * cloud/backend non è raggiungibile, mantenendo coerenza col timbro scelto dall'utente.
 */
interface FallbackVoiceProfile {
  /** Genere atteso della voce (`"female"` o `"male"`). */
  gender: "female" | "male";
  /** Indice preferito nel pool di voci ordinate per distinguere varianti dello stesso genere. */
  variantIndex: number;
  /** Moltiplicatore di intonazione per `SpeechSynthesisUtterance.pitch`. */
  pitch: number;
  /** Moltiplicatore di velocità per `SpeechSynthesisUtterance.rate`. */
  rate: number;
  /** Parole chiave (minuscole) per premiare voci di sistema più naturali. */
  preferredKeywords: string[];
}

/**
 * Mappatura tra gli ID vocali Gemini (`Kore`, `Zephyr`, `Charon`, `Fenrir`, `Puck`)
 * e i parametri prosodici di ripiego per `window.speechSynthesis`.
 */
const FALLBACK_VOICE_PROFILES: Record<string, FallbackVoiceProfile> = {
  Kore: {
    gender: "female",
    variantIndex: 0,
    pitch: 1.06,
    rate: 1.0,
    preferredKeywords: ["isabella", "alice", "federica", "elsa", "female", "donna"],
  },
  Zephyr: {
    gender: "female",
    variantIndex: 1,
    pitch: 1.15,
    rate: 0.96,
    preferredKeywords: ["elsa", "paola", "silvia", "fiona", "natural", "female"],
  },
  Charon: {
    gender: "male",
    variantIndex: 0,
    pitch: 0.85,
    rate: 0.94,
    preferredKeywords: ["diego", "luca", "cosimo", "giuseppe", "male", "uomo"],
  },
  Fenrir: {
    gender: "male",
    variantIndex: 1,
    pitch: 0.76,
    rate: 1.02,
    preferredKeywords: ["giuseppe", "cosimo", "marco", "diego", "male", "uomo"],
  },
  Puck: {
    gender: "male",
    variantIndex: 2,
    pitch: 1.02,
    rate: 1.08,
    preferredKeywords: ["florian", "luca", "matteo", "google italiano", "male"],
  },
};

/**
 * Risolve il profilo di ripiego Web Speech associato a `voiceId`, usando `Kore` come default.
 */
function resolveFallbackProfile(voiceId: string | null): FallbackVoiceProfile {
  const clean = (voiceId || "").trim();
  return FALLBACK_VOICE_PROFILES[clean] || FALLBACK_VOICE_PROFILES.Kore;
}

/**
 * Carica l'elenco delle voci locali `SpeechSynthesis` gestendo l'inizializzazione asincrona.
 *
 * Alcuni browser (soprattutto Chrome/Edge) restituiscono un array vuoto alla prima chiamata
 * di `synth.getVoices()` finché non scatta l'evento `voiceschanged`. Un timeout di 260 ms
 * impedisce attese indefinite sulle piattaforme dove l'evento non viene mai emesso.
 */
async function loadSpeechVoices(synth: SpeechSynthesis): Promise<SpeechSynthesisVoice[]> {
  const initial = synth.getVoices();
  if (initial.length > 0) return initial;
  return await new Promise<SpeechSynthesisVoice[]>((resolve) => {
    let done = false;
    const finish = () => {
      if (done) return;
      done = true;
      synth.removeEventListener?.("voiceschanged", finish);
      resolve(synth.getVoices());
    };
    synth.addEventListener?.("voiceschanged", finish);
    // Timeout breve: meglio parlare con voce di default OS che ritardare il fallback TTS.
    window.setTimeout(finish, 260);
  });
}

/**
 * Seleziona la migliore voce italiana (`it*`) disponibile per il profilo richiesto.
 *
 * Attribuisce un punteggio euristico che premia voci `natural`/`neural`/`google` (+30),
 * voci `microsoft` (+10), coerenza di genere (+18) e parole chiave preferite (+12),
 * penalizzando fortemente sintetizzatori legacy come `espeak` (-25).
 */
function pickBestItalianVoice(
  voices: SpeechSynthesisVoice[],
  profile: FallbackVoiceProfile,
): SpeechSynthesisVoice | null {
  const itVoices = voices.filter((v) => v.lang.toLowerCase().startsWith("it"));
  if (itVoices.length === 0) return null;

  const isFemaleName = (name: string) =>
    /(elsa|isabella|alice|federica|paola|silvia|cosima|sofia|giulia|female|woman)/i.test(name);
  const isMaleName = (name: string) =>
    /(cosimo|diego|luca|giuseppe|marco|matteo|florian|male|man)/i.test(name);

  // Ordina dando priorità alle voci naturali/Google/Microsoft rispetto a voci robotiche di base.
  const scored = [...itVoices].sort((a, b) => {
    const score = (v: SpeechSynthesisVoice) => {
      let s = 0;
      const n = v.name.toLowerCase();
      if (n.includes("natural") || n.includes("neural") || n.includes("google")) s += 30;
      if (n.includes("microsoft")) s += 10;
      if (n.includes("espeak")) s -= 25;
      if (profile.gender === "female" && isFemaleName(n)) s += 18;
      if (profile.gender === "male" && isMaleName(n)) s += 18;
      if (profile.preferredKeywords.some((k) => n.includes(k))) s += 12;
      return s;
    };
    return score(b) - score(a);
  });

  // Filtra il pool per escludere esplicitamente il genere opposto, mantenendo fallback completo se vuoto.
  const genderPool = scored.filter((v) =>
    profile.gender === "female" ? !isMaleName(v.name) : !isFemaleName(v.name),
  );
  const pool = genderPool.length > 0 ? genderPool : scored;
  // L'operatore modulo su `variantIndex` distribuisce voci diverse tra i profili dello stesso genere.
  return pool[profile.variantIndex % pool.length] || scored[0];
}

// ============================================================================
// 4. Coda Audio Streaming `StreamingTtsQueue` con Barge-in Istantaneo
// ============================================================================

/**
 * Callback osservabili emesse da `StreamingTtsQueue` per sincronizzare animazioni HUD e badge.
 */
export interface StreamingTtsCallbacks {
  /** Invocata all'avvio del drenaggio quando l'HUD deve passare allo stato "parlando". */
  onStart?: () => void;
  /** Invocata quando la coda è vuota o interrotta (eccetto se `interrupt(true)`). */
  onIdle?: () => void;
  /** Invocata dopo ogni frase riprodotta correttamente tramite backend/Gemini TTS. */
  onGeminiPlayed?: (voiceId: string | null) => void;
  /** Invocata quando il TTS principale fallisce e si attiva il ripiego locale Web Speech. */
  onFallback?: (reason: string, voiceId: string | null) => void;
}

/**
 * Orchestra la riproduzione sequenziale di frasi mentre il testo continua ad arrivare,
 * garantendo interruzione immediata su Barge-in tramite token generazionale (`generation`).
 */
export class StreamingTtsQueue {
  /** Coda FIFO delle frasi in attesa di sintesi e riproduzione. */
  private queue: Array<{ text: string; voiceId: string | null }> = [];
  /** Flag che indica se il ciclo `drain()` è attualmente in esecuzione. */
  private playing = false;
  /** Contatore monotonico incrementato ad ogni `interrupt()` per invalidare task asincroni pendenti. */
  private generation = 0;
  /** Elemento `<audio>` attualmente in riproduzione, se presente. */
  private activeAudio: HTMLAudioElement | null = null;
  /** Object URL `blob:` associato ad `activeAudio`, tracciato per la revoca pulita. */
  private activeAudioUrl: string | null = null;
  private readonly callbacks: StreamingTtsCallbacks;

  /**
   * Crea una nuova coda TTS streaming.
   * @param callbacks - Listener opzionali per stato UI ed eventi di fallback.
   */
  constructor(callbacks: StreamingTtsCallbacks = {}) {
    this.callbacks = callbacks;
  }

  /**
   * Accoda una nuova frase pronta per la sintesi vocale progressiva.
   * Se la coda è inattiva avvia automaticamente il drenaggio asincrono.
   *
   * @param text - Frase da pronunciare (ignorata se vuota dopo `trim()`).
   * @param voiceId - ID voce opzionale (es. `"Kore"`, `"Charon"`).
   */
  enqueue(text: string, voiceId: string | null = null): void {
    const clean = text.trim();
    if (!clean) return;
    this.queue.push({ text: clean, voiceId });
    if (!this.playing) {
      void this.drain();
    }
  }

  /**
   * Accoda l'ultima parte residua del testo al termine dello stream SSE (anche senza punto finale).
   *
   * @param fullText - Buffer testuale completo ricevuto.
   * @param alreadyEmittedLen - Numero di caratteri già inviati tramite `extractReadySentences`.
   * @param voiceId - ID voce opzionale.
   */
  flushRemainder(fullText: string, alreadyEmittedLen: number, voiceId: string | null = null): void {
    const rem = fullText.slice(Math.max(0, alreadyEmittedLen)).trim();
    if (rem) {
      this.enqueue(rem, voiceId);
    }
  }

  /**
   * Interrompe all'istante la frase corrente e svuota la coda ("Barge-in").
   *
   * Incrementando `this.generation`, qualsiasi `await` in corso dentro `drain()` o
   * `playOneSentence()` rileva la discrepanza e termina senza riprodurre la frase successiva.
   * Effetti collaterali: ferma `HTMLAudioElement`, revoca URL `blob:` e cancella `speechSynthesis`.
   *
   * @param silent - Se `true`, sopprime la notifica `onIdle` (utile prima di un nuovo avvio immediato).
   */
  interrupt(silent = false): void {
    this.generation += 1;
    this.queue = [];
    this.playing = false;

    if (this.activeAudio) {
      try {
        // Scollega i listener prima di `pause()` per evitare risoluzioni spurie.
        this.activeAudio.onended = null;
        this.activeAudio.onerror = null;
        this.activeAudio.pause();
      } catch {
        // Ignora errori cleanup audio
      }
      this.activeAudio = null;
    }
    if (this.activeAudioUrl) {
      try {
        URL.revokeObjectURL(this.activeAudioUrl);
      } catch {
        // Ignora URL già revocato
      }
      this.activeAudioUrl = null;
    }
    if (typeof window !== "undefined" && "speechSynthesis" in window) {
      try {
        window.speechSynthesis.cancel();
      } catch {
        // Ignora runtime senza SpeechSynthesis
      }
    }
    if (!silent) {
      this.callbacks.onIdle?.();
    }
  }

  /**
   * Restituisce `true` se una frase è in riproduzione o ci sono elementi ancora in coda.
   */
  isSpeaking(): boolean {
    return this.playing || this.queue.length > 0;
  }

  /**
   * Loop sequenziale che consuma la coda finché ci sono frasi e il token generazionale
   * corrisponde ancora alla sessione attiva (`myGen === this.generation`).
   */
  private async drain(): Promise<void> {
    if (this.playing) return;
    const myGen = this.generation;
    this.playing = true;
    this.callbacks.onStart?.();

    while (this.queue.length > 0 && myGen === this.generation) {
      const next = this.queue.shift();
      if (!next) break;
      await this.playOneSentence(next.text, next.voiceId, myGen);
    }

    // Notifica `onIdle` solo se questa esecuzione non è stata soppiantata da un `interrupt()`.
    if (myGen === this.generation) {
      this.playing = false;
      this.callbacks.onIdle?.();
    }
  }

  /**
   * Sintetizza e riproduce una singola frase con priorità:
   * 1. hook globale standalone (`window.ATLAS_SPEAK_STANDALONE`) se presente;
   * 2. backend TTS WAV ad alta qualità tramite `getTransport().synthesizeTts`;
   * 3. fallback locale tramite Web Speech API con profilo acustico abbinato.
   */
  private async playOneSentence(text: string, voiceId: string | null, myGen: number): Promise<void> {
    // Supporto opzionale per runtime standalone che espongono un sintetizzatore nativo globale.
    const win = window as unknown as {
      ATLAS_SPEAK_STANDALONE?: (t: string, onStart: () => void, onEnd: () => void) => void;
    };
    if (typeof win.ATLAS_SPEAK_STANDALONE === "function") {
      await new Promise<void>((resolve) => {
        win.ATLAS_SPEAK_STANDALONE?.(text, () => {}, () => resolve());
        // Timeout di sicurezza (12s) nel caso il bridge standalone non invochi `onEnd`.
        window.setTimeout(resolve, 12000);
      });
      return;
    }

    try {
      const blob = await getTransport().synthesizeTts(text, voiceId);
      // Controllo barge-in dopo la chiamata asincrona di rete/IPC.
      if (myGen !== this.generation) return;
      // 44 byte = dimensione minima dell'header RIFF/WAV valido.
      if (!blob || blob.size < 44) {
        throw new Error("Audio WAV vuoto restituito dal servizio di sintesi vocale.");
      }

      const url = URL.createObjectURL(blob);
      const audio = new Audio(url);
      this.activeAudio = audio;
      this.activeAudioUrl = url;
      audio.preload = "auto";

      let playbackError: string | null = null;
      await new Promise<void>((resolve) => {
        let done = false;
        const finish = (err?: unknown) => {
          if (done) return;
          done = true;
          if (err) {
            playbackError = err instanceof Error ? err.message : "Errore riproduzione audio WAV.";
          }
          // Pulisce riferimenti e rilascia l'object URL solo se appartengono ancora a questa frase.
          if (this.activeAudio === audio) this.activeAudio = null;
          if (this.activeAudioUrl === url) {
            URL.revokeObjectURL(url);
            this.activeAudioUrl = null;
          }
          resolve();
        };
        audio.onended = () => finish();
        audio.onerror = () => finish(new Error("Impossibile decodificare l'audio WAV generato."));
        void audio.play().catch((err) => finish(err));
      });
      if (!playbackError) {
        this.callbacks.onGeminiPlayed?.(voiceId);
        return;
      }
      throw new Error(playbackError);
    } catch (err) {
      if (myGen !== this.generation) return;
      const reason =
        err instanceof Error ? err.message : typeof err === "string" ? err : "Errore sintesi Gemini TTS.";
      this.callbacks.onFallback?.(reason, voiceId);
    }

    // Fallback Web Speech API differenziato per profilo vocale quando offline o senza chiave Gemini.
    if (typeof window !== "undefined" && "speechSynthesis" in window) {
      const synth = window.speechSynthesis;
      const profile = resolveFallbackProfile(voiceId);
      const voices = await loadSpeechVoices(synth);
      if (myGen !== this.generation) return;
      const selectedVoice = pickBestItalianVoice(voices, profile);

      await new Promise<void>((resolve) => {
        try {
          const u = new SpeechSynthesisUtterance(text);
          u.lang = selectedVoice?.lang || "it-IT";
          if (selectedVoice) u.voice = selectedVoice;
          u.pitch = profile.pitch;
          u.rate = profile.rate;
          u.onend = () => resolve();
          u.onerror = () => resolve();
          synth.speak(u);
          // Timeout proporzionale alla lunghezza del testo (min 4s) per evitare stalli WebView su `onend`.
          window.setTimeout(resolve, Math.max(4000, text.length * 110));
        } catch {
          resolve();
        }
      });
    }
  }
}
