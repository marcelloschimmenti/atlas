/**
 * ATLAS HUD Plugin — Modale Appunti della Chat Corrente (`APPUNTI`)
 *
 * Ruolo del file:
 *   Registra nello slot `modal` del `PluginRegistry` il pannello dedicato alla
 *   visualizzazione, creazione ed eliminazione degli appunti testuali associati
 *   alla conversazione attiva.
 *
 * Architettura e flusso dati:
 *   - Consuma `facts`, `addFact` e `deleteFact` tramite il context condiviso
 *     `useAtlasPluginData()` (nessuna chiamata diretta al trasporto o a SQLite).
 *   - Ogni appunto è scoped alla singola chat corrente: avviando una nuova chat
 *     gli appunti della precedente vengono salvati con essa e la lista si svuota;
 *     riaprendo una chat archiviata il backend li ripristina automaticamente.
 *   - Gli appunti possono essere aggiunti anche dall'azione "Salva in Appunti"
 *     presente sui messaggi delle risposte in chat.
 *
 * Componenti principali e dipendenze:
 *   - `AppuntiModal`: componente React renderizzato dentro `DraggableModal`.
 *   - `annotationsPlugin`: descrittore esportato e registrato in `PluginRegistry`.
 *   - Dipendenze UI: `DraggableModal`, `IconNotes`.
 *
 * Vincoli e fallback:
 *   - Il pannello non compare nel menu rapido dei widget (`showInWidgetsMenu: false`)
 *     poiché viene aperto contestualmente dalla barra/menu chat.
 *   - La guardia `saving` impedisce invii duplicati ravvicinati su click multipli
 *     o pressione ripetuta di Invio.
 */

import { useState, type FormEvent } from "react";
import { useAtlasPluginData } from "../../core/atlasContext";
import type { AtlasPluginDefinition, PluginRenderProps } from "../../core/pluginRegistry";
import { DraggableModal } from "../components/DraggableModal";
import { IconNotes } from "../icons";

// ============================================================================
// 1. Componente Modale Appunti
// ============================================================================

/**
 * Modale per gestire gli appunti associati esclusivamente alla chat attiva.
 *
 * @param props Proprietà standard fornite dal `PluginRegistry` (`PluginRenderProps`).
 * @param props.isOpen Controlla la visibilità e il montaggio del pannello modale.
 * @param props.onClose Callback invocata per chiudere la modale.
 * @returns Elemento React contenente la `DraggableModal` degli appunti.
 *
 * Effetti collaterali:
 *   - `addFact(testo)` persiste il nuovo appunto nello stato condiviso/backend
 *     legato alla conversazione corrente.
 *   - `deleteFact(id)` rimuove l'appunto selezionato dalla chat corrente.
 */
function AppuntiModal({ isOpen, onClose }: PluginRenderProps) {
  // Dati e mutazioni reattive sugli appunti della chat corrente via context centrale.
  const { facts, addFact, deleteFact } = useAtlasPluginData();
  // Bozza testuale del nuovo appunto digitato nel campo di inserimento.
  const [draft, setDraft] = useState("");
  // Flag di caricamento che disabilita form e invii concorrenti durante il salvataggio.
  const [saving, setSaving] = useState(false);

  /**
   * Gestisce l'invio del form di creazione di un nuovo appunto.
   * Esegue il trim del testo, evita submit vuoti o duplicati e ripulisce la
   * bozza al completamento; il blocco `finally` garantisce lo sblocco del pulsante
   * anche in caso di errore nel layer di persistenza.
   *
   * @param e Evento submit del `<form>`.
   */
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
        {/* Nota informativa sul ciclo di vita per-chat degli appunti */}
        <p className="notes-hint">
          Gli appunti qui sotto appartengono a questa chat e vengono salvati e ricaricati insieme ad essa.
        </p>

        {/* Form di inserimento rapido: il pulsante resta disabilitato se vuoto o in salvataggio */}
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

        {/* Elenco degli appunti della chat: stato vuoto guidato oppure voci con eliminazione singola */}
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
                  {/* Mostra la data di creazione solo se valorizzata dal backend */}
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

/**
 * Definizione del plugin "Appunti" registrata nel `PluginRegistry`.
 * - `slot: "modal"`: montato come finestra draggabile sovrapposta all'HUD.
 * - `order: 10`: priorità di ordinamento alta tra le modali di sistema.
 * - `showInWidgetsMenu: false`: accesso dedicato dal contesto della chat.
 */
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
