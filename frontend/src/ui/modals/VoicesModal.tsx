/**
 * ATLAS HUD Modal - Selezione e Prova Voci TTS
 *
 * Elenca le voci disponibili (Gemini TTS / sistema), permette di ascoltarne
 * un'anteprima vocale e salva la voce attiva selezionata dall'utente.
 */

import { useEffect, useState } from "react";
import { getTransport } from "../../core/transport";
import type { VoiceItem } from "../../core/types";
import { DraggableModal } from "../components/DraggableModal";
import { IconMic } from "../icons";

// ============================================================================
// 1. Tipi Props VoicesModal
// ============================================================================

export interface VoicesModalProps {
  isOpen: boolean;
  onClose: () => void;
  onPreviewVoice: (voiceId: string) => void;
}

// ============================================================================
// 2. Componente VoicesModal
// ============================================================================

/** Renderizza la modale di scelta e prova della voce di sintesi. */
export function VoicesModal({ isOpen, onClose, onPreviewVoice }: VoicesModalProps) {
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [voices, setVoices] = useState<VoiceItem[]>([]);
  const [current, setCurrent] = useState("");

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

  const handleSelect = async (voiceId: string) => {
    await getTransport().selectVoice(voiceId);
    setCurrent(voiceId);
    onPreviewVoice(voiceId);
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
            return (
              <li key={v.id} className={`voice-item${isSel ? " active" : ""}`}>
                <span>{v.label}</span>
                <div className="voice-actions">
                  <button type="button" className="small-btn" onClick={() => onPreviewVoice(v.id)}>
                    🔊 Prova
                  </button>
                  <button type="button" className="small-btn" onClick={() => handleSelect(v.id)}>
                    {isSel ? "✓ Attiva" : "Scegli"}
                  </button>
                </div>
              </li>
            );
          })}
      </ul>
    </DraggableModal>
  );
}
