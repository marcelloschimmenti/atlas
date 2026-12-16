/**
 * ATLAS HUD Modal - Configurazione Chiavi API Provider
 *
 * Gestisce inserimento, mostra/nascondi e validazione in tempo reale
 * delle chiavi API (Google Gemini con AIza/AQ, Groq, OpenAI, Anthropic) con
 * feedback visivo a casella (vuota / spunta / croce) e sync modelli al salvataggio.
 */

import { useEffect, useState, type FormEvent } from "react";
import { API_KEY_VALIDATORS, validateApiKeyValue } from "../../core/constants";
import { getTransport } from "../../core/transport";
import type {
  ApiKeyFieldId,
  ImpostazioniComplete,
  KeyValidationState,
  LocalAiProbeResult,
} from "../../core/types";
import { DraggableModal } from "../components/DraggableModal";
import { IconKey } from "../icons";

// ============================================================================
// 1. Tipi Props & Icone Validazione
// ============================================================================

export interface ApiKeysModalProps {
  isOpen: boolean;
  initialMessage?: string;
  onClose: () => void;
  onSaved: (imp: ImpostazioniComplete) => Promise<void> | void;
}

function KeyStatusBox({ state }: { state: KeyValidationState }) {
  if (state === "valid") {
    return (
      <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
        <rect x="3" y="3" width="18" height="18" rx="3.5" />
        <path d="m8.5 12.5 2.5 2.5 4.8-5.5" />
      </svg>
    );
  }
  if (state === "invalid") {
    return (
      <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
        <rect x="3" y="3" width="18" height="18" rx="3.5" />
        <path d="m9 9 6 6" />
        <path d="m15 9-6 6" />
      </svg>
    );
  }
  return (
    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
      <rect x="3" y="3" width="18" height="18" rx="3.5" />
    </svg>
  );
}

// ============================================================================
// 2. Componente ApiKeysModal
// ============================================================================

/** Renderizza la modale di gestione e validazione delle chiavi API. */
export function ApiKeysModal({ isOpen, initialMessage = "", onClose, onSaved }: ApiKeysModalProps) {
  const [values, setValues] = useState<Record<ApiKeyFieldId, string>>({
    gemini_api_key: "",
    groq_api_key: "",
    openai_api_key: "",
    anthropic_api_key: "",
  });
  const [savedValues, setSavedValues] = useState<Record<ApiKeyFieldId, string>>({
    gemini_api_key: "",
    groq_api_key: "",
    openai_api_key: "",
    anthropic_api_key: "",
  });
  const [visible, setVisible] = useState<Record<ApiKeyFieldId, boolean>>({
    gemini_api_key: false,
    groq_api_key: false,
    openai_api_key: false,
    anthropic_api_key: false,
  });
  const [localEnabled, setLocalEnabled] = useState(false);
  const [localUrl, setLocalUrl] = useState("http://localhost:11434");
  const [probeBusy, setProbeBusy] = useState(false);
  const [probeResult, setProbeResult] = useState<LocalAiProbeResult | null>(null);
  const [statusMsg, setStatusMsg] = useState("");
  const [statusKind, setStatusKind] = useState<"none" | "info" | "ok" | "err">("none");
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (!isOpen) return;
    setVisible({
      gemini_api_key: false,
      groq_api_key: false,
      openai_api_key: false,
      anthropic_api_key: false,
    });
    setProbeResult(null);
    if (initialMessage) {
      setStatusMsg(initialMessage);
      setStatusKind("err");
    } else {
      setStatusMsg("");
      setStatusKind("none");
    }

    let active = true;
    getTransport()
      .getSettings(false)
      .then((imp) => {
        if (!active) return;
        const next: Record<ApiKeyFieldId, string> = {
          gemini_api_key: (imp.gemini_api_key || "").trim(),
          groq_api_key: (imp.groq_api_key || "").trim(),
          openai_api_key: (imp.openai_api_key || "").trim(),
          anthropic_api_key: (imp.anthropic_api_key || "").trim(),
        };
        setValues(next);
        setSavedValues(next);
        setLocalEnabled(Boolean(imp.local_ai_enabled));
        setLocalUrl((imp.local_ai_url || "http://localhost:11434").trim());
      })
      .catch(() => {
        if (active && !initialMessage) {
          setStatusMsg("Impossibile caricare le chiavi salvate dal server.");
          setStatusKind("err");
        }
      });

    return () => {
      active = false;
    };
  }, [isOpen, initialMessage]);

  const states = API_KEY_VALIDATORS.map((meta) => ({
    meta,
    state: validateApiKeyValue(meta, values[meta.key] || ""),
  }));
  const hasAnyFilled = states.some((s) => s.state !== "empty");
  const hasAnyInvalid = states.some((s) => s.state === "invalid");
  const localUrlValid = /^https?:\/\/.+/.test(localUrl.trim());
  const canSave = (hasAnyFilled || (localEnabled && localUrlValid)) && !hasAnyInvalid && !saving;

  const handleProbeLocalAi = async () => {
    setProbeBusy(true);
    try {
      const res = await getTransport().probeLocalAi(localUrl.trim() || null);
      setProbeResult(res);
    } catch (err) {
      setProbeResult({
        ok: false,
        endpoint: localUrl.trim() || "http://localhost:11434",
        backend_kind: "error",
        models: [],
        embedding_models: [],
        message: err instanceof Error ? err.message : "Errore verifica runtime AI locale.",
      });
    } finally {
      setProbeBusy(false);
    }
  };

  const handleSubmit = async (e: FormEvent) => {
    e.preventDefault();
    if (!canSave) return;
    setSaving(true);
    setStatusMsg("Salvataggio chiavi / AI locale e aggiornamento modelli in corso...");
    setStatusKind("info");
    try {
      const keyValues = {
        gemini_api_key: values.gemini_api_key.trim(),
        groq_api_key: values.groq_api_key.trim(),
        openai_api_key: values.openai_api_key.trim(),
        anthropic_api_key: values.anthropic_api_key.trim(),
      };
      const payload = {
        ...keyValues,
        local_ai_enabled: localEnabled,
        local_ai_url: localUrl.trim() || "http://localhost:11434",
      };
      const imp = await getTransport().saveSettings(payload);
      setSavedValues(keyValues);
      await onSaved(imp);
      setStatusMsg("✓ Provider e modelli aggiornati");
      setStatusKind("ok");
      setTimeout(() => onClose(), 550);
    } catch {
      setStatusMsg("Errore durante il salvataggio della configurazione AI.");
      setStatusKind("err");
    } finally {
      setSaving(false);
    }
  };

  return (
    <DraggableModal
      id="settings-modal"
      isOpen={isOpen}
      onClose={onClose}
      title={
        <span className="card-title-ico">
          <IconKey />
          CHIAVI API ATLAS
        </span>
      }
    >
      <form className="settings-form" id="settings-form" autoComplete="off" onSubmit={handleSubmit}>
        {states.map(({ meta, state }) => {
          const val = values[meta.key] || "";
          const trimmed = val.trim();
          const isVis = visible[meta.key];
          let hintText = meta.defaultHint;
          if (state === "invalid") {
            hintText = meta.invalidHint;
          } else if (state === "valid") {
            hintText = trimmed === savedValues[meta.key] ? "✓ Configurata e salvata" : "✓ Formato chiave valido";
          }

          return (
            <div className="settings-field" key={meta.key}>
              <label htmlFor={`input-${meta.key}`}>
                <span className="key-label-main">
                  <span className={`key-status-ico ${state}`} aria-hidden="true">
                    <KeyStatusBox state={state} />
                  </span>
                  <span>{meta.label}</span>
                </span>
                <span className={`key-badge ${meta.required ? "required" : "optional"}`}>{meta.badgeText}</span>
              </label>

              <div className="settings-input-row">
                <input
                  id={`input-${meta.key}`}
                  type={isVis ? "text" : "password"}
                  className={state === "valid" ? "key-valid" : state === "invalid" ? "key-invalid" : ""}
                  placeholder={meta.placeholder}
                  value={val}
                  onChange={(e) => setValues((prev) => ({ ...prev, [meta.key]: e.target.value }))}
                  autoComplete="new-password"
                  spellCheck={false}
                />
                <button
                  type="button"
                  className={`small-btn key-toggle-btn${isVis ? " active" : ""}`}
                  title="Mostra o nascondi chiave"
                  aria-label={`Mostra o nascondi chiave ${meta.label}`}
                  onClick={() => setVisible((prev) => ({ ...prev, [meta.key]: !prev[meta.key] }))}
                >
                  <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                    <path d="M2 12s3-7 10-7 10 7 10 7-3 7-10 7-10-7-10-7Z" />
                    <circle cx="12" cy="12" r="3" />
                  </svg>
                </button>
              </div>
              <small className={`settings-hint${state === "invalid" ? " err" : ""}`}>{hintText}</small>
            </div>
          );
        })}

        <div className="settings-field local-ai-card">
          <label htmlFor="input-local-ai-url">
            <span className="key-label-main">
              <span className={`key-status-ico ${localEnabled && localUrlValid ? "valid" : "empty"}`} aria-hidden="true">
                <KeyStatusBox state={localEnabled && localUrlValid ? "valid" : "empty"} />
              </span>
              <span>AI Locale (Ollama / LM Studio)</span>
            </span>
            <span className="key-badge optional">Offline 100%</span>
          </label>

          <label className="studio-check-label local-ai-toggle">
            <input
              type="checkbox"
              checked={localEnabled}
              onChange={(e) => setLocalEnabled(e.target.checked)}
            />
            <span>Abilita provider AI locale senza chiavi cloud</span>
          </label>

          <div className="settings-input-row">
            <input
              id="input-local-ai-url"
              type="url"
              className={localEnabled ? (localUrlValid ? "key-valid" : "key-invalid") : ""}
              placeholder="http://localhost:11434 oppure http://127.0.0.1:1234"
              value={localUrl}
              onChange={(e) => setLocalUrl(e.target.value)}
              spellCheck={false}
            />
            <button
              type="button"
              className="small-btn key-toggle-btn"
              disabled={probeBusy || !localUrlValid}
              onClick={() => void handleProbeLocalAi()}
            >
              {probeBusy ? "Verifica..." : "Verifica Connessione"}
            </button>
          </div>
          <small className={`settings-hint${localEnabled && !localUrlValid ? " err" : ""}`}>
            Compatibile con Ollama (`11434`) e LM Studio (`1234/v1`). Usato anche come fallback offline automatico.
          </small>

          {probeResult && (
            <div className={`settings-status ${probeResult.ok ? "ok" : "err"}`}>
              <div>{probeResult.message}</div>
              {probeResult.models.length > 0 && (
                <div className="local-ai-probe-meta">
                  Modelli chat: {probeResult.models.map((m) => m.id).slice(0, 5).join(", ")}
                </div>
              )}
              {probeResult.embedding_models.length > 0 && (
                <div className="local-ai-probe-meta">
                  Embedding RAG: {probeResult.embedding_models.join(", ")}
                </div>
              )}
            </div>
          )}
        </div>

        {statusKind !== "none" && statusMsg && (
          <div
            className={`settings-status${statusKind === "ok" ? " ok" : statusKind === "err" ? " err" : ""}`}
            id="settings-status"
            aria-live="polite"
          >
            {statusMsg}
          </div>
        )}

        <div className="customizer-footer settings-footer">
          <button type="button" className="ctrl-btn" id="btn-cancel-settings" onClick={onClose}>
            Annulla
          </button>
          <button type="submit" className="ctrl-btn primary" id="btn-save-settings" disabled={!canSave}>
            ✓ Salva
          </button>
        </div>
      </form>
    </DraggableModal>
  );
}
