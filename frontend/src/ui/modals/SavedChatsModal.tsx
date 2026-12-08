/**
 * ATLAS HUD Modal - Archivio Chat Salvate
 *
 * Mostra le conversazioni archiviate sul backend consentendone l'apertura
 * nella chat attiva o l'eliminazione definitiva.
 */

import { useCallback, useEffect, useState } from "react";
import { getTransport } from "../../core/transport";
import type { ChatSalvataMeta } from "../../core/types";
import { DraggableModal } from "../components/DraggableModal";

// ============================================================================
// 1. Tipi Props SavedChatsModal
// ============================================================================

export interface SavedChatsModalProps {
  isOpen: boolean;
  onClose: () => void;
  onOpenChat: (chatId: string) => Promise<void>;
  onChatDeleted?: () => void;
}

// ============================================================================
// 2. Componente SavedChatsModal
// ============================================================================

/** Renderizza la modale con l'elenco delle conversazioni salvate. */
export function SavedChatsModal({ isOpen, onClose, onOpenChat, onChatDeleted }: SavedChatsModalProps) {
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [chats, setChats] = useState<ChatSalvataMeta[]>([]);
  const [activeId, setActiveId] = useState<string | null>(null);

  const loadList = useCallback(async () => {
    setLoading(true);
    setError("");
    try {
      const data = await getTransport().getSavedChats();
      setChats(data.chats || []);
      setActiveId(data.active_id || null);
    } catch {
      setError("Errore durante il caricamento delle chat salvate.");
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    if (isOpen) loadList();
  }, [isOpen, loadList]);

  const handleDelete = async (chatId: string) => {
    await getTransport().deleteSavedChat(chatId);
    await loadList();
    onChatDeleted?.();
  };

  return (
    <DraggableModal
      id="chats-modal"
      isOpen={isOpen}
      onClose={onClose}
      title={
        <span className="card-title-ico">
          <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
            <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" />
          </svg>
          CHAT SALVATE
        </span>
      }
    >
      <ul className="voice-list" id="saved-chats-list">
        {loading && <li className="memory-empty">Caricamento chat salvate...</li>}
        {!loading && error && <li className="memory-empty">{error}</li>}
        {!loading && !error && chats.length === 0 && (
          <li className="memory-empty">Nessuna chat salvata.</li>
        )}
        {!loading &&
          !error &&
          chats.map((c) => {
            const isCurrent = c.id === activeId;
            return (
              <li key={c.id} className={`voice-item saved-chat-item${isCurrent ? " active" : ""}`}>
                <div className="saved-chat-info">
                  <span className="saved-chat-title">{c.titolo || "Conversazione"}</span>
                  <small className="saved-chat-meta">
                    {`${c.aggiornata_il || c.creata_il || ""} · ${c.count || 0} msg${
                      c.appunti_count ? ` · ${c.appunti_count} appunti` : ""
                    }${isCurrent ? " · Aperta" : ""}`}
                  </small>
                </div>
                <div className="voice-actions">
                  <button
                    type="button"
                    className="small-btn"
                    onClick={async () => {
                      await onOpenChat(c.id);
                      onClose();
                    }}
                  >
                    Apri
                  </button>
                  <button type="button" className="memory-del" title="Elimina" onClick={() => handleDelete(c.id)}>
                    ×
                  </button>
                </div>
              </li>
            );
          })}
      </ul>
    </DraggableModal>
  );
}
