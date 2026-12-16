/**
 * ATLAS HUD Modal - Selezione e Prova Voci TTS
 *
 * Elenca le voci disponibili (Gemini TTS / sistema), permette di ascoltarne
 * un'anteprima vocale e salva la voce attiva selezionata dall'utente.
 */

import { useEffect, useState } from "react";
import { getTransport } from "../../core/transport";
import type { VoiceItem } from "../../core/types";
import {
  isWakeWordSupported,
  loadWakeWordConfig,
  saveWakeWordConfig,
  type WakeWordConfig,
} from "../../core/voiceWakeWord";
import { DraggableModal } from "../components/DraggableModal";
import { IconMic } from "../icons";

// ============================================================================
// 1. Tipi Props VoicesModal
// ============================================================================

export interface VoicesModalProps {
  isOpen: boolean;
  onClose: () => void;
  onPreviewVoice: (voiceId: string) => void;
  onStopVoice?: () => void;
  ttsNotice?: { kind: "ok" | "warn"; text: string } | null;
  isSpeaking?: boolean;
}

// ============================================================================
// 2. Componente VoicesModal
// ============================================================================

/** Renderizza la modale di scelta e prova della voce di sintesi. */
export function VoicesModal({
  isOpen,
  onClose,
  onPreviewVoice,
  onStopVoice,
  ttsNotice = null,
  isSpeaking = false,
}: VoicesModalProps) {
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [voices, setVoices] = useState<VoiceItem[]>([]);
  const [current, setCurrent] = useState("");
  const [testingId, setTestingId] = useState<string | null>(null);
  const [wakeCfg, setWakeCfg] = useState<WakeWordConfig>(() => loadWakeWordConfig());
  const wakeSupported = isWakeWordSupported();

  const updateWakeCfg = (patch: Partial<WakeWordConfig>) => {
    setWakeCfg((prev) => saveWakeWordConfig({ ...prev, ...patch }));
  };

  useEffect(() => {
    if (!isSpeaking) {
      setTestingId(null);
    }
  }, [isSpeaking]);

  useEffect(() => {
    if (!isOpen) return;
    let active = true;
    setLoading(true);
    setError("");
    getTransport()
      .getVoices()
      .then((res) => {
        if (!active) return;
        setVoices(res.voices || []);
        setCurrent(res.current || "");
      })
      .catch(() => {
        if (active) setError("Impossibile caricare le voci.");
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [isOpen]);

  const handlePreview = (voiceId: string) => {
    setTestingId(voiceId);
    onPreviewVoice(voiceId);
  };

  const handleSelect = async (voiceId: string) => {
    await getTransport().selectVoice(voiceId);
    setCurrent(voiceId);
    handlePreview(voiceId);
  };

  return (
    <DraggableModal
      id="voice-modal"
      isOpen={isOpen}
      onClose={onClose}
      title={
        <span className="card-title-ico">
          <IconMic />
          SINTESI VOCALE — PROVA E SCEGLI VOCE
        </span>
      }
    >
      <ul className="voice-list" id="voice-list">
        {loading && <li className="memory-empty">Caricamento voci in corso...</li>}
        {!loading && error && <li className="memory-empty">{error}</li>}
        {!loading && !error && voices.length === 0 && (
          <li className="memory-empty">Nessuna voce disponibile.</li>
        )}
        {!loading &&
          !error &&
          voices.map((v) => {
            const isSel = v.id === current;
            const isTrying = testingId === v.id && isSpeaking;
            return (
              <li key={v.id} className={`voice-item${isSel ? " active" : ""}`}>
                <span>{v.label}</span>
                <div className="voice-actions">
                  <button
                    type="button"
                    className={`small-btn${isTrying ? " active" : ""}`}
                    onClick={() => (isTrying ? onStopVoice?.() : handlePreview(v.id))}
                  >
                    {isTrying ? "⏹ Ferma" : "🔊 Prova"}
                  </button>
                  <button type="button" className="small-btn" onClick={() => handleSelect(v.id)}>
                    {isSel ? "✓ Attiva" : "Scegli"}
                  </button>
                </div>
              </li>
            );
          })}
      </ul>

      {ttsNotice && (
        <div
          className={`settings-status voices-tts-notice ${ttsNotice.kind === "warn" ? "err" : "ok"}`}
        >
          {ttsNotice.text}
        </div>
      )}

      <div className="wakeword-settings-box">
        <div className="wakeword-settings-title">ATTIVAZIONE VOCALE CONTINUA (WAKE WORD)</div>
        {!wakeSupported && (
          <div className="wakeword-hint warn">
            Web Speech API non rilevata su questa WebView: l&apos;ascolto automatico potrebbe non avviarsi.
          </div>
        )}
        <label className="wakeword-toggle-row">
          <input
            type="checkbox"
            checked={wakeCfg.enabled}
            onChange={(e) => updateWakeCfg({ enabled: e.target.checked })}
          />
          <span>Attiva ascolto continuo (&quot;Hey ATLAS&quot;, pausa automatica mentre parla)</span>
        </label>
        <div className="wakeword-fields-row">
          <label className="wakeword-field">
            <span>Parola chiave</span>
            <input
              type="text"
              className="studio-input"
              value={wakeCfg.keyword}
              placeholder="atlas"
              onChange={(e) => updateWakeCfg({ keyword: e.target.value })}
            />
          </label>
          <label className="wakeword-toggle-row">
            <input
              type="checkbox"
              checked={wakeCfg.autoSpeakReply}
              onChange={(e) => updateWakeCfg({ autoSpeakReply: e.target.checked })}
            />
            <span>Leggi automaticamente la risposta dopo comando vocale</span>
          </label>
        </div>
      </div>
    </DraggableModal>
  );
}
