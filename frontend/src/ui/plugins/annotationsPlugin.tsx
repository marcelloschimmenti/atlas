/**
 * ATLAS HUD Plugin - Annotazioni & Memoria a Lungo Termine
 *
 * Registra nello slot `sidebar` il pannello delle annotazioni persistenti
 * dell'utente con aggiunta rapida ed eliminazione immediata.
 */

import { useAtlasPluginData } from "../../core/atlasContext";
import type { AtlasPluginDefinition } from "../../core/pluginRegistry";
import { IconNotes } from "../icons";

// ============================================================================
// 1. Componente Plugin Annotazioni
// ============================================================================

function AnnotationsWidget() {
  const { facts, addFact, deleteFact } = useAtlasPluginData();

  const handleAdd = async () => {
    const testo = window.prompt("Cosa vuoi che ATLAS ricordi?");
    if (!testo || !testo.trim()) return;
    await addFact(testo.trim());
  };

  return (
    <div className="hud-card memory-card card-memory">
      <div className="card-header">
        <span className="card-title-ico">
          <IconNotes />
          ANNOTAZIONI
        </span>
        <button type="button" className="small-btn" id="btn-add-memory" onClick={handleAdd}>
          <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round">
            <line x1="12" y1="5" x2="12" y2="19" />
            <line x1="5" y1="12" x2="19" y2="12" />
          </svg>
          Aggiungi
        </button>
      </div>
      <ul className="memory-list" id="memory-list">
        {facts.length === 0 ? (
          <li className="memory-empty">Nessun dato memorizzato. Chiedi ad ATLAS &quot;Ricorda che...&quot;</li>
        ) : (
          facts.map((f) => (
            <li key={f.id} className="memory-item">
              <span>{f.testo}</span>
              <button type="button" className="memory-del" title="Elimina" onClick={() => deleteFact(f.id)}>
                ×
              </button>
            </li>
          ))
        )}
      </ul>
    </div>
  );
}

// ============================================================================
// 2. Definizione Plugin
// ============================================================================

export const annotationsPlugin: AtlasPluginDefinition = {
  id: "annotations",
  title: "Annotazioni",
  description: "Memoria a lungo termine e note rapide",
  slot: "sidebar",
  order: 10,
  showInWidgetsMenu: false,
  icon: <IconNotes />,
  render: AnnotationsWidget,
};
