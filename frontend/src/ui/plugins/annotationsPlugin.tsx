/**
 * ATLAS HUD Modal - Appunti della Chat Corrente
 *
 * Registra nello slot `modal` il pannello degli appunti legati alla singola chat:
 * quando si avvia una nuova chat gli appunti vengono salvati con quella chiusa e
 * la lista si svuota; riaprendo una chat salvata vengono ripristinati automaticamente.
 */

import { useState, type FormEvent } from "react";
import { useAtlasPluginData } from "../../core/atlasContext";
import type { AtlasPluginDefinition, PluginRenderProps } from "../../core/pluginRegistry";
import { DraggableModal } from "../components/DraggableModal";
import { IconNotes } from "../icons";

// ============================================================================
// 1. Componente Modale Appunti
// ============================================================================

function AppuntiModal({ isOpen, onClose }: PluginRenderProps) {
  const { facts, addFact, deleteFact } = useAtlasPluginData();
  const [draft, setDraft] = useState("");
  const [saving, setSaving] = useState(false);

  const handleAdd = async (e: FormEvent) => {
    e.preventDefault();
    const testo = draft.trim();
    if (!testo || saving) return;
    setSaving(true);
    try {
      await addFact(testo);
      setDraft("");
    } finally {
      setSaving(false);
    }
  };

  return (
    <DraggableModal
      id="notes-modal"
      isOpen={isOpen}
      onClose={onClose}
      cardClassName="notes-modal-card"
      title={
        <span className="card-title-ico">
          <IconNotes />
          APPUNTI
        </span>
      }
    >
      <div className="notes-modal-body">
        <p className="notes-hint">
          Gli appunti qui sotto appartengono a questa chat e vengono salvati e ricaricati insieme ad essa.
        </p>

        <form className="notes-add-form" onSubmit={handleAdd}>
          <input
            type="text"
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            placeholder="Scrivi un nuovo appunto per questa chat..."
            aria-label="Nuovo appunto per questa chat"
          />
          <button type="submit" className="small-btn" id="btn-add-memory" disabled={saving || !draft.trim()}>
            <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round">
              <line x1="12" y1="5" x2="12" y2="19" />
              <line x1="5" y1="12" x2="19" y2="12" />
            </svg>
            <span>{saving ? "Salvo..." : "Aggiungi"}</span>
          </button>
        </form>

        <ul className="memory-list notes-modal-list" id="memory-list">
          {facts.length === 0 ? (
            <li className="memory-empty">
              Nessun appunto in questa chat. Aggiungine uno qui oppure usa &quot;Salva in Appunti&quot; su una risposta.
            </li>
          ) : (
            facts.map((f) => (
              <li key={f.id} className="memory-item">
                <div className="memory-item-content">
                  <span>{f.testo}</span>
                  {f.data && <small className="memory-item-date">{f.data}</small>}
                </div>
                <button type="button" className="memory-del" title="Elimina" onClick={() => deleteFact(f.id)}>
                  ×
                </button>
              </li>
            ))
          )}
        </ul>
      </div>
    </DraggableModal>
  );
}

// ============================================================================
// 2. Definizione Plugin Modale
// ============================================================================

export const annotationsPlugin: AtlasPluginDefinition = {
  id: "annotations",
  title: "Appunti",
  description: "Appunti legati alla chat corrente",
  slot: "modal",
  order: 10,
  showInWidgetsMenu: false,
  icon: <IconNotes />,
  render: AppuntiModal,
};
