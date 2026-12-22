/**
 * ATLAS HUD Modal — Archivio Chat Salvate
 *
 * Ruolo del file:
 *   Visualizza l'elenco delle conversazioni archiviate localmente in SQLite
 *   (attraverso il layer di trasporto astratto `getTransport()`), permettendo
 *   di riaprirle nella vista chat attiva o di eliminarle definitivamente.
 *
 * Architettura e flusso dati:
 *   - Ad ogni apertura (`isOpen === true`) invoca `getTransport().getSavedChats()`
 *     e memorizza la lista dei metadati (`chats`) più l'ID della conversazione
 *     attualmente caricata (`activeId`) per evidenziarla visivamente.
 *   - L'apertura di una chat delega al parent tramite `onOpenChat(chatId)` e
 *     richiude la modale al completamento.
 *   - L'eliminazione richiama `deleteSavedChat(chatId)`, ricarica l'elenco
 *     aggiornato e notifica opzionalmente il parent con `onChatDeleted`.
 *
 * Componenti principali e dipendenze:
 *   - `SavedChatsModal`: componente modale principale.
 *   - `DraggableModal`: cornice modale trascinabile condivisa.
 *   - `getTransport()`: astrazione IPC Tauri / bridge multipiattaforma.
 *
 * Vincoli e sicurezza:
 *   Non espone segreti né contenuti completi dei messaggi in elenco: mostra
 *   unicamente i metadati essenziali (titolo, data, conteggio messaggi e appunti).
 */

import { useCallback, useEffect, useState } from "react";
import { getTransport } from "../../core/transport";
import type { ChatSalvataMeta } from "../../core/types";
import { DraggableModal } from "../components/DraggableModal";

// ============================================================================
// 1. Tipi Props SavedChatsModal
// ============================================================================

/**
 * Proprietà accettate dal componente `SavedChatsModal`.
 *
 * @property isOpen - Determina se la modale deve essere mostrata e sincronizzata.
 * @property onClose - Callback invocata per chiudere la modale.
 * @property onOpenChat - Callback asincrona richiamata quando l'utente apre una
 *   conversazione dall'archivio; riceve l'identificativo univoco `chatId`.
 * @property onChatDeleted - Callback opzionale notificata dopo l'eliminazione
 *   riuscita di una conversazione (utile per aggiornare badge o chat corrente).
 */
export interface SavedChatsModalProps {
  isOpen: boolean;
  onClose: () => void;
  onOpenChat: (chatId: string) => Promise<void>;
  onChatDeleted?: () => void;
}

// ============================================================================
// 2. Componente SavedChatsModal
// ============================================================================

/**
 * Renderizza la modale con l'elenco delle conversazioni salvate in SQLite.
 *
 * Effetti collaterali:
 *   - Esegue letture IPC (`getSavedChats`) ad ogni apertura della modale e dopo
 *     ogni cancellazione.
 *   - Esegue mutazioni IPC (`deleteSavedChat`) alla pressione del pulsante di
 *     eliminazione su una riga.
 *
 * Gestione errori:
 *   In caso di fallimento della lettura mostra un messaggio inline senza
 *   interrompere la UI; in assenza di record mostra uno stato vuoto esplicito.
 */
export function SavedChatsModal({ isOpen, onClose, onOpenChat, onChatDeleted }: SavedChatsModalProps) {
  // Stati UI locali per ciclo di caricamento, eventuale errore e metadati ricevuti
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [chats, setChats] = useState<ChatSalvataMeta[]>([]);
  // ID della chat attualmente aperta nell'HUD, usato per applicare la classe `.active`
  const [activeId, setActiveId] = useState<string | null>(null);

  /**
   * Recupera dal backend/SQLite l'elenco aggiornato delle conversazioni salvate.
   * Memorizzata con `useCallback` per essere referenziabile in sicurezza
   * dall'effetto di apertura e dall'handler di eliminazione.
   */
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

  // Ricarica l'archivio ad ogni transizione di apertura della modale per
  // riflettere eventuali salvataggi/rinomine effettuati durante la sessione.
  useEffect(() => {
    if (isOpen) loadList();
  }, [isOpen, loadList]);

  /**
   * Elimina definitivamente una conversazione dal database locale, ricarica
   * subito la lista e informa il componente padre dell'avvenuta rimozione.
   *
   * @param chatId - Identificativo univoco della chat da eliminare.
   */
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
        {/* Stati mutuamente esclusivi: caricamento, errore, archivio vuoto, elenco */}
        {loading && <li className="memory-empty">Caricamento chat salvate...</li>}
        {!loading && error && <li className="memory-empty">{error}</li>}
        {!loading && !error && chats.length === 0 && (
          <li className="memory-empty">Nessuna chat salvata.</li>
        )}
        {!loading &&
          !error &&
          chats.map((c) => {
            // Evidenzia la riga corrispondente alla conversazione attualmente attiva
            const isCurrent = c.id === activeId;
            return (
              <li key={c.id} className={`voice-item saved-chat-item${isCurrent ? " active" : ""}`}>
                <div className="saved-chat-info">
                  <span className="saved-chat-title">{c.titolo || "Conversazione"}</span>
                  {/* Riepilogo sintetico: ultimo aggiornamento, numero messaggi,
                      conteggio appunti associati (se > 0) e badge "Aperta". */}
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
