/**
 * ATLAS HUD Modal - Conferma Spegnimento Server
 *
 * Richiede conferma prima di arrestare il processo backend o la shell nativa.
 */

import { DraggableModal } from "../components/DraggableModal";
import { IconPower } from "../icons";

// ============================================================================
// 1. Tipi Props ShutdownModal
// ============================================================================

export interface ShutdownModalProps {
  isOpen: boolean;
  onClose: () => void;
  onConfirm: () => Promise<void> | void;
}

// ============================================================================
// 2. Componente ShutdownModal
// ============================================================================

/** Renderizza la modale compatta di conferma spegnimento ATLAS. */
export function ShutdownModal({ isOpen, onClose, onConfirm }: ShutdownModalProps) {
  return (
    <DraggableModal
      id="shutdown-modal"
      isOpen={isOpen}
      onClose={onClose}
      cardClassName="modal-compact"
      title={
        <span className="card-title-ico">
          <IconPower />
          CONFERMA SPEGNIMENTO
        </span>
      }
    >
      <p className="confirm-modal-text">Vuoi spegnere ATLAS?</p>
      <div className="customizer-footer">
        <button type="button" className="ctrl-btn" id="btn-cancel-shutdown" onClick={onClose}>
          Annulla
        </button>
        <button type="button" className="ctrl-btn btn-danger" id="btn-confirm-shutdown" onClick={onConfirm}>
          <IconPower />
          Spegni
        </button>
      </div>
    </DraggableModal>
  );
}
