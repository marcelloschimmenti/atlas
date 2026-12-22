/**
 * ATLAS HUD Modal - Onboarding Guidato al Primo Avvio (Fase 26)
 *
 * Accompagna l'utente nella prima configurazione 100% gratuita in 4 passaggi:
 * 1) Tema visivo (Scuro / Chiaro / Auto alba-tramonto);
 * 2) Motore AI (Cloud API oppure AI Locale Ollama / LM Studio);
 * 3) Microfono & Voce 100% Offline (Whisper STT / Kokoro / Piper);
 * 4) Meteo locale, Backup E2EE e ATLAS Mesh P2P.
 */

import { useEffect, useState } from "react";
import { getTransport } from "../../core/transport";
import type { LocalVoiceStatus } from "../../core/types";
import { DraggableModal } from "../components/DraggableModal";
import { IconSparkles } from "../icons";

// ============================================================================
// 1. Tipi Props & Costanti Wizard
// ============================================================================

export const ONBOARDING_STORAGE_KEY = "atlas_onboarding_done";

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

const STEPS = [
  { id: 0, label: "Tema" },
  { id: 1, label: "Motore AI" },
  { id: 2, label: "Voce" },
  { id: 3, label: "Meteo & Backup" },
] as const;

// ============================================================================
// 2. Componente OnboardingModal
// ============================================================================

/** Renderizza la procedura guidata di primo avvio (riapribile da Sistema -> Guida iniziale). */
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
  const [step, setStep] = useState(0);
  const [aiChoice, setAiChoice] = useState<"local" | "cloud">(hasAiConfigured ? "cloud" : "local");
  const [localBusy, setLocalBusy] = useState(false);
  const [localFeedback, setLocalFeedback] = useState("");
  const [voiceStatus, setVoiceStatus] = useState<LocalVoiceStatus | null>(null);
  const [cityInput, setCityInput] = useState(weatherCity || "");
  const [cityFeedback, setCityFeedback] = useState("");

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

      <div className="onboarding-body">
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
