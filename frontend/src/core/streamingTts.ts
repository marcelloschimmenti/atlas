/**
 * ATLAS HUD Frontend - Motore Voce Streaming a Bassa Latenza & Barge-in (Fase 17)
 *
 * Gestisce:
 * - Chunking progressivo per frasi durante lo streaming SSE per iniziare a parlare
 *   già dalla prima frase completa anziché attendere fine risposta;
 * - Coda asincrona ordinata con pre-caricamento sintesi TTS / fallback Web Speech;
 * - Interruzione istantanea ("Barge-in") quando l'utente parla o invia un nuovo comando;
 * - Cronologia comandi recenti in `localStorage` per l'Overlay Rapido contestuale.
 */

import { getTransport } from "./transport";

// ============================================================================
// 1. Costanti & Cronologia Comandi Rapidi
// ============================================================================

const RECENT_COMMANDS_KEY = "atlas_recent_prompts_v1";
const MAX_RECENT_COMMANDS = 5;
const MIN_SENTENCE_CHARS = 24;

/** Restituisce gli ultimi comandi inviati dall'utente (massimo 5). */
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

/** Registra un comando inviato nella cronologia recente deduplicata. */
export function recordRecentCommand(prompt: string): void {
  const clean = prompt.trim();
  if (!clean || clean.length < 3) return;
  try {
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
 * Estrae frasi complete dal buffer testuale accumulato oltre `emittedLen`.
 * Attende punteggiatura forte (`.`, `!`, `?`, `:\n`, `\n\n`) e almeno `MIN_SENTENCE_CHARS`
 * caratteri per mantenere naturalezza prosodica e bassa latenza.
 */
export function extractReadySentences(
  fullText: string,
  emittedLen: number,
): { sentences: string[]; nextLen: number } {
  const sentences: string[] = [];
  let cursor = Math.max(0, Math.min(emittedLen, fullText.length));

  while (cursor < fullText.length) {
    const slice = fullText.slice(cursor);
    if (slice.length < MIN_SENTENCE_CHARS) break;

    let cutRel = -1;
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

interface FallbackVoiceProfile {
  gender: "female" | "male";
  variantIndex: number;
  pitch: number;
  rate: number;
  preferredKeywords: string[];
}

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

function resolveFallbackProfile(voiceId: string | null): FallbackVoiceProfile {
  const clean = (voiceId || "").trim();
  return FALLBACK_VOICE_PROFILES[clean] || FALLBACK_VOICE_PROFILES.Kore;
}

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
    window.setTimeout(finish, 260);
  });
}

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

  // Ordina dando priorità alle voci naturali/Google/Microsoft rispetto a voci robotiche di base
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

  const genderPool = scored.filter((v) =>
    profile.gender === "female" ? !isMaleName(v.name) : !isFemaleName(v.name),
  );
  const pool = genderPool.length > 0 ? genderPool : scored;
  return pool[profile.variantIndex % pool.length] || scored[0];
}

// ============================================================================
// 4. Coda Audio Streaming `StreamingTtsQueue` con Barge-in Istantaneo
// ============================================================================

export interface StreamingTtsCallbacks {
  onStart?: () => void;
  onIdle?: () => void;
  onGeminiPlayed?: (voiceId: string | null) => void;
  onFallback?: (reason: string, voiceId: string | null) => void;
}

/**
 * Orchestra la riproduzione sequenziale di frasi mentre il testo continua ad arrivare,
 * garantendo interruzione immediata su Barge-in tramite token generazionale.
 */
export class StreamingTtsQueue {
  private queue: Array<{ text: string; voiceId: string | null }> = [];
  private playing = false;
  private generation = 0;
  private activeAudio: HTMLAudioElement | null = null;
  private activeAudioUrl: string | null = null;
  private readonly callbacks: StreamingTtsCallbacks;

  constructor(callbacks: StreamingTtsCallbacks = {}) {
    this.callbacks = callbacks;
  }

  /** Accoda una nuova frase pronta per la sintesi vocale progressiva. */
  enqueue(text: string, voiceId: string | null = null): void {
    const clean = text.trim();
    if (!clean) return;
    this.queue.push({ text: clean, voiceId });
    if (!this.playing) {
      void this.drain();
    }
  }

  /** Accoda il residuo finale del testo a conclusione dello stream SSE. */
  flushRemainder(fullText: string, alreadyEmittedLen: number, voiceId: string | null = null): void {
    const rem = fullText.slice(Math.max(0, alreadyEmittedLen)).trim();
    if (rem) {
      this.enqueue(rem, voiceId);
    }
  }

  /** Interrompe all'istante la frase corrente e svuota la coda ("Barge-in"). */
  interrupt(silent = false): void {
    this.generation += 1;
    this.queue = [];
    this.playing = false;

    if (this.activeAudio) {
      try {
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

  isSpeaking(): boolean {
    return this.playing || this.queue.length > 0;
  }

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

    if (myGen === this.generation) {
      this.playing = false;
      this.callbacks.onIdle?.();
    }
  }

  private async playOneSentence(text: string, voiceId: string | null, myGen: number): Promise<void> {
    const win = window as unknown as {
      ATLAS_SPEAK_STANDALONE?: (t: string, onStart: () => void, onEnd: () => void) => void;
    };
    if (typeof win.ATLAS_SPEAK_STANDALONE === "function") {
      await new Promise<void>((resolve) => {
        win.ATLAS_SPEAK_STANDALONE?.(text, () => {}, () => resolve());
        window.setTimeout(resolve, 12000);
      });
      return;
    }

    try {
      const blob = await getTransport().synthesizeTts(text, voiceId);
      if (myGen !== this.generation) return;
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

    // Fallback Web Speech API differenziato per profilo vocale quando offline o senza chiave Gemini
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
          window.setTimeout(resolve, Math.max(4000, text.length * 110));
        } catch {
          resolve();
        }
      });
    }
  }
}
