/**
 * ATLAS HUD Modal — Onboarding Guidato al Primo Avvio (Fase 26)
 *
 * Ruolo del file:
 *   Accompagna l'utente nella prima configurazione 100% gratuita di ATLAS
 *   attraverso un wizard interattivo a 4 passaggi (riapribile in ogni momento
 *   dal menu `Sistema -> Guida iniziale`):
 *     1. Tema visivo (Scuro HUD / Chiaro / Auto alba-tramonto);
 *     2. Motore AI (AI Locale Ollama / LM Studio oppure Chiavi API Cloud);
 *     3. Microfono & Voce 100% Offline (Whisper STT / Kokoro / Piper);
 *     4. Meteo locale, Backup E2EE e sincronizzazione ATLAS Mesh P2P.
 *
 * Architettura e flusso dati:
 *   - Lo stato del wizard (`step`, scelta AI locale/cloud, città in bozza,
 *     feedback inline e stato voce offline) è confinato nella modale.
 *   - Ad ogni apertura interroga in modo opzionale `getTransport().getLocalVoiceStatus`
 *     per mostrare pillole aggiornate sullo stato di Whisper/Kokoro/Piper.
 *   - Le azioni definitive (abilitazione AI locale, salvataggio città meteo,
 *     apertura delle modali specialistiche Chiavi/Voci/Backup) sono delegate al
 *     componente padre tramite callback dedicate.
 *
 * Vincoli e sicurezza:
 *   Non raccoglie né visualizza segreti direttamente: per le chiavi API o la
 *   passphrase E2EE reindirizza sempre alle modali cifrate dedicate.
 */

import { useEffect, useState } from "react";
import { getTransport } from "../../core/transport";
import type { LocalVoiceStatus } from "../../core/types";
import { DraggableModal } from "../components/DraggableModal";
import { IconSparkles } from "../icons";

// ============================================================================
// 1. Tipi Props & Costanti Wizard
// ============================================================================

/**
 * Chiave `localStorage` utilizzata dall'app per ricordare se il wizard di
 * primo avvio è già stato completato o saltato su questo dispositivo.
 */
export const ONBOARDING_STORAGE_KEY = "atlas_onboarding_done";

/**
 * Proprietà accettate dal componente `OnboardingModal`.
 *
 * @property isOpen - Controlla la visibilità del wizard.
 * @property currentMode - Modalità tema attiva (`"scuro"`, `"chiaro"`, `"auto"`).
 * @property hasAiConfigured - Indica se almeno un provider AI risulta già pronto;
 *   guida l'opzione pre-selezionata nello step 2 (`"cloud"` vs `"local"`).
 * @property weatherCity - Città meteo corrente usata per inizializzare l'input dello step 4.
 * @property onChangeMode - Applica subito il tema scelto nello step 1.
 * @property onEnableLocalAi - Attiva il runtime AI locale (Ollama / LM Studio).
 * @property onSelectWeatherCity - Salva e geocodifica la nuova località meteo.
 * @property onOpenApiKeys - Chiude il flusso onboarding e apre la modale Chiavi API.
 * @property onOpenVoices - Chiude il flusso onboarding e apre la modale Voci & Offline.
 * @property onOpenStorage - Chiude il flusso onboarding e apre la modale Backup & Cloud Sync.
 * @property onComplete - Segna l'onboarding come completato e chiude la modale.
 * @property onSkip - Chiude/rimanda la procedura senza forzare ulteriori scelte.
 */
export interface OnboardingModalProps {
  isOpen: boolean;
  currentMode: string;
  hasAiConfigured: boolean;
  weatherCity: string;
  onChangeMode: (mode: "scuro" | "chiaro" | "auto") => void;
  onEnableLocalAi: () => Promise<void>;
  onSelectWeatherCity: (query: string) => Promise<void>;
  onOpenApiKeys: () => void;
  onOpenVoices: () => void;
  onOpenStorage: () => void;
  onComplete: () => void;
  onSkip: () => void;
}

/**
 * Definizione ordinata dei 4 passaggi visualizzati nella barra stepper.
 * Ogni voce è accessibile anche direttamente cliccando sulla pillola relativa.
 */
const STEPS = [
  { id: 0, label: "Tema" },
  { id: 1, label: "Motore AI" },
  { id: 2, label: "Voce" },
  { id: 3, label: "Meteo & Backup" },
] as const;

// ============================================================================
// 2. Componente OnboardingModal
// ============================================================================

/**
 * Renderizza la procedura guidata di primo avvio a 4 step (riapribile da
 * `Sistema -> Guida iniziale`).
 *
 * Effetti collaterali:
 *   - All'apertura azzera lo step a `0`, sincronizza la città meteo e interroga
 *     opzionalmente lo stato dei motori vocali locali via IPC.
 *   - I pulsanti che aprono modali specialistiche (Chiavi, Voci, Backup)
 *     invocano prima `onComplete()` così da non sovrapporre due flussi e non
 *     riaprire l'onboarding al prossimo avvio.
 */
export function OnboardingModal({
  isOpen,
  currentMode,
  hasAiConfigured,
  weatherCity,
  onChangeMode,
  onEnableLocalAi,
  onSelectWeatherCity,
  onOpenApiKeys,
  onOpenVoices,
  onOpenStorage,
  onComplete,
  onSkip,
}: OnboardingModalProps) {
  // Indice del passaggio corrente (0..3)
  const [step, setStep] = useState(0);
  // Pre-seleziona "cloud" se risulta già configurato un provider AI, altrimenti "local"
  const [aiChoice, setAiChoice] = useState<"local" | "cloud">(hasAiConfigured ? "cloud" : "local");
  // Stato di caricamento e messaggio di esito per l'attivazione 1-click di AI Locale
  const [localBusy, setLocalBusy] = useState(false);
  const [localFeedback, setLocalFeedback] = useState("");
  // Stato rilevato dei motori vocali offline (Whisper STT / Kokoro / Piper TTS)
  const [voiceStatus, setVoiceStatus] = useState<LocalVoiceStatus | null>(null);
  // Campo di testo controllato e feedback per la scelta rapida della località meteo
  const [cityInput, setCityInput] = useState(weatherCity || "");
  const [cityFeedback, setCityFeedback] = useState("");

  // Reset dello stato transitorio ad ogni riapertura del wizard e probe voce
  // locale (degradazione silenziosa se il trasporto corrente non espone l'API).
  useEffect(() => {
    if (!isOpen) return;
    setStep(0);
    setCityInput(weatherCity || "");
    setLocalFeedback("");
    setCityFeedback("");
    const fn = getTransport().getLocalVoiceStatus;
    if (fn) {
      void fn()
        .then(setVoiceStatus)
        .catch(() => setVoiceStatus(null));
    } else {
      setVoiceStatus(null);
    }
  }, [isOpen, weatherCity]);

  /**
   * Attiva il provider AI locale (Ollama / LM Studio) invocando la callback del
   * componente padre e mostrando un feedback testuale esplicito in caso di esito
   * positivo o errore di connessione/salvataggio.
   */
  const handleActivateLocalAi = async () => {
    setLocalBusy(true);
    setLocalFeedback("");
    try {
      await onEnableLocalAi();
      setLocalFeedback("AI Locale (Ollama / LM Studio) abilitata.");
    } catch (err) {
      setLocalFeedback(err instanceof Error ? err.message : "Errore attivazione AI Locale.");
    } finally {
      setLocalBusy(false);
    }
  };

  /**
   * Valida e salva la località meteo inserita dall'utente nello step 4.
   * La città è condivisa anche dal tema automatico alba/tramonto e dal Briefing.
   */
  const handleSaveCity = async () => {
    const clean = cityInput.trim();
    if (!clean) return;
    try {
      await onSelectWeatherCity(clean);
      setCityFeedback(`Località meteo aggiornata: ${clean}`);
    } catch {
      setCityFeedback("Impossibile aggiornare la città in questo momento.");
    }
  };

  return (
    <DraggableModal
      id="onboarding-modal"
      isOpen={isOpen}
      title={
        <span className="modal-title-inline">
          <IconSparkles />
          <span>BENVENUTO IN ATLAS</span>
        </span>
      }
      onClose={onSkip}
      cardClassName="onboarding-panel"
    >
      {/* Stepper navigabile liberamente (ARIA tablist per accessibilità) */}
      <div className="onboarding-stepper" role="tablist" aria-label="Passaggi configurazione iniziale">
        {STEPS.map((s) => (
          <button
            key={s.id}
            type="button"
            role="tab"
            aria-selected={step === s.id}
            className={`onboarding-step-pill${step === s.id ? " is-active" : ""}${s.id < step ? " is-done" : ""}`}
            onClick={() => setStep(s.id)}
          >
            <span className="onboarding-step-num">{s.id + 1}</span>
            <span>{s.label}</span>
          </button>
        ))}
      </div>

      {/* Contenuto dinamico dello step attivo */}
      <div className="onboarding-body">
        {/* Step 1: scelta immediata della modalità tema (Scuro / Chiaro / Auto) */}
        {step === 0 && (
          <div className="onboarding-section">
            <h3>Scegli l'aspetto dell'interfaccia</h3>
            <p className="onboarding-desc">
              Puoi cambiare tema, colori e font in ogni momento da <strong>Sistema → Aspetto</strong>.
            </p>
            <div className="onboarding-choice-grid">
              {(
                [
                  { id: "scuro", title: "Scuro HUD", sub: "Contrasto elevato per uso serale e desktop" },
                  { id: "chiaro", title: "Chiaro", sub: "Ottima leggibilità alla luce del giorno" },
                  { id: "auto", title: "Auto (Alba/Tramonto)", sub: "Si adatta agli orari solari del meteo" },
                ] as const
              ).map((item) => (
                <button
                  key={item.id}
                  type="button"
                  className={`onboarding-card${currentMode === item.id ? " is-selected" : ""}`}
                  onClick={() => onChangeMode(item.id)}
                >
                  <strong>{item.title}</strong>
                  <span>{item.sub}</span>
                </button>
              ))}
            </div>
          </div>
        )}

        {/* Step 2: scelta tra AI locale offline e provider cloud con chiavi API */}
        {step === 1 && (
          <div className="onboarding-section">
            <h3>Configura il cervello AI (100% gratuito)</h3>
            <p className="onboarding-desc">
              Usa un'API gratuita (es. Google Gemini / Groq) oppure un modello locale tramite{" "}
              <strong>Ollama / LM Studio</strong> senza inviare dati nel cloud.
            </p>
            <div className="onboarding-choice-grid">
              <button
                type="button"
                className={`onboarding-card${aiChoice === "local" ? " is-selected" : ""}`}
                onClick={() => setAiChoice("local")}
              >
                <strong>AI Locale Offline</strong>
                <span>Privacy totale sul tuo PC (Ollama / LM Studio)</span>
              </button>
              <button
                type="button"
                className={`onboarding-card${aiChoice === "cloud" ? " is-selected" : ""}`}
                onClick={() => setAiChoice("cloud")}
              >
                <strong>Chiavi API Cloud</strong>
                <span>Gemini, Groq, OpenAI o Anthropic</span>
              </button>
            </div>
            <div className="onboarding-inline-actions">
              {aiChoice === "local" ? (
                <button
                  type="button"
                  className="small-btn onboarding-primary-btn"
                  id="btn-onboarding-enable-local"
                  disabled={localBusy}
                  onClick={() => void handleActivateLocalAi()}
                >
                  {localBusy ? "Attivazione..." : "Abilita AI Locale Ora"}
                </button>
              ) : null}
              <button
                type="button"
                className="small-btn"
                id="btn-onboarding-open-keys"
                onClick={() => {
                  onComplete();
                  onOpenApiKeys();
                }}
              >
                Apri Chiavi API
              </button>
            </div>
            {localFeedback && <div className="onboarding-feedback">{localFeedback}</div>}
          </div>
        )}

        {/* Step 3: riepilogo disponibilità motori vocali locali e rimando a Voci */}
        {step === 2 && (
          <div className="onboarding-section">
            <h3>Microfono & Voce Offline</h3>
            <p className="onboarding-desc">
              ATLAS supporta dettatura e lettura vocale tramite browser/OS, Gemini TTS e i motori locali{" "}
              <strong>Whisper STT</strong>, <strong>Kokoro</strong> e <strong>Piper</strong>.
            </p>
            <div className="onboarding-status-row">
              <span className={`onboarding-pill${voiceStatus?.stt_ready ? " is-ok" : ""}`}>
                Whisper STT: {voiceStatus?.stt_ready ? "Pronto" : "Opzionale"}
              </span>
              <span className={`onboarding-pill${voiceStatus?.tts_ready ? " is-ok" : ""}`}>
                Kokoro/Piper TTS: {voiceStatus?.tts_ready ? "Pronto" : "Opzionale"}
              </span>
            </div>
            <div className="onboarding-inline-actions">
              <button
                type="button"
                className="small-btn"
                onClick={() => {
                  onComplete();
                  onOpenVoices();
                }}
              >
                Configura Voci & Offline
              </button>
            </div>
          </div>
        )}

        {/* Step 4: località meteo (tema Auto / Briefing) e accesso Backup E2EE */}
        {step === 3 && (
          <div className="onboarding-section">
            <h3>Meteo locale, Backup E2EE & ATLAS Mesh</h3>
            <p className="onboarding-desc">
              Imposta la tua città di riferimento (usata anche per il tema Auto e il Briefing) e proteggi
              i tuoi dati con backup cifrati o sincronizzazione LAN P2P.
            </p>
            <div className="onboarding-city-row">
              <input
                type="text"
                className="cfg-input"
                id="onboarding-city-input"
                placeholder="Es. Palermo, Milano, Roma..."
                value={cityInput}
                onChange={(e) => setCityInput(e.target.value)}
              />
              <button type="button" className="small-btn" onClick={() => void handleSaveCity()}>
                Salva città
              </button>
            </div>
            {cityFeedback && <div className="onboarding-feedback">{cityFeedback}</div>}
            <div className="onboarding-inline-actions">
              <button
                type="button"
                className="small-btn"
                onClick={() => {
                  onComplete();
                  onOpenStorage();
                }}
              >
                Apri Backup & Cloud Sync
              </button>
            </div>
          </div>
        )}
      </div>

      {/* Barra di navigazione inferiore: Salta, Indietro, Avanti o Completa */}
      <div className="onboarding-footer">
        <button type="button" className="small-btn" id="btn-onboarding-skip" onClick={onSkip}>
          Salta
        </button>
        <div className="onboarding-nav-group">
          {step > 0 && (
            <button type="button" className="small-btn" onClick={() => setStep((s) => Math.max(0, s - 1))}>
              Indietro
            </button>
          )}
          {step < STEPS.length - 1 ? (
            <button
              type="button"
              className="small-btn onboarding-primary-btn"
              id="btn-onboarding-next"
              onClick={() => setStep((s) => Math.min(STEPS.length - 1, s + 1))}
            >
              Avanti
            </button>
          ) : (
            <button
              type="button"
              className="small-btn onboarding-primary-btn"
              id="btn-onboarding-finish"
              onClick={onComplete}
            >
              Inizia con ATLAS
            </button>
          )}
        </div>
      </div>
    </DraggableModal>
  );
}
