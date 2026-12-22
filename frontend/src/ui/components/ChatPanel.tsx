/**
 * ATLAS HUD Frontend — Pannello Chat Streaming, Fullscreen & Azioni Messaggio
 *
 * @module ui/components/ChatPanel
 *
 * @description
 * Gestisce l'intera esperienza conversazionale dell'HUD con transizione fluida tra:
 * - **Stato idle / dock** (`chat-dock-only`): solo barra di input inferiore sovrapposta
 *   alla vista centrale del nucleo olografico.
 * - **Stato conversazione attiva / fullscreen** (`chat-fullscreen`): si espande sul pannello
 *   dedicato adattandosi alle safe-area (`WindowInsets` gestiti dal CSS su mobile/TV e layout
 *   desktop) con controlli di riduzione a icona (`chat-minimized-dock`) e chiusura/salvataggio.
 *
 * Funzionalità principali:
 * - Rendering dei messaggi utente e modello con **indicatore "Sto elaborando" live**
 *   (`aria-live="polite"`, `role="status"`) finché il primo chunk SSE non arriva.
 * - Visualizzazione del **Piano Agentico** (`agent_steps`) e delle **azioni in attesa di
 *   conferma esplicita** (`pending_action`: confirm/cancel per sicurezza Workspace).
 * - Badge semantico dello **stadio AI** (`Cloud`, `Localhost`, `Ollama Mesh`, `SLM On-Device`,
 *   `Offline deterministico`) e badge continuità `E2EE` quando l'auto-sync cifrato è pronto.
 * - **Input vocale** integrato: usa prima il bridge nativo Android (`AtlasAndroid.startVoiceRecognition`)
 *   e poi la Web Speech API del browser (`SpeechRecognition` / `webkitSpeechRecognition`).
 * - **Azioni per messaggio**: copia (con fallback `execCommand` fuori da HTTPS), modifica inline
 *   e reinvio, valutazione pollice su/giù, rigenerazione, diramazione (`fork`), lettura TTS,
 *   salvataggio in appunti, condivisione (`navigator.share` / `mailto:`), toggle visibilità fonti,
 *   esportazione Markdown (`.md`) e stampa/PDF (con escaping HTML XSS-safe).
 *
 * Prestazioni & Accessibilità (WCAG):
 * - Memoizzato con `React.memo` per evitare re-render durante aggiornamenti di telemetria/meteo.
 * - Auto-scroll verso il basso sincronizzato solo sull'array `messages`.
 * - Pulsanti di controllo e icone hanno `title` e `aria-label` espliciti; la stampa PDF usa
 *   escaping rigoroso di `& < > "` prima di iniettare testo utente/AI in `document.write`.
 */

import { memo, useEffect, useRef, useState, type FormEvent } from "react";
import type { FonteWeb, MessaggioChat } from "../../core/types";
import {
  IconBranch,
  IconCamera,
  IconCheck,
  IconClose,
  IconCopy,
  IconDownload,
  IconEdit,
  IconLink,
  IconMail,
  IconMoreHorizontal,
  IconNotes,
  IconPrinter,
  IconRefresh,
  IconSpeaker,
  IconThumbDown,
  IconThumbUp,
} from "../icons";

// ============================================================================
// 1. Tipi Props ChatPanel
// ============================================================================

/**
 * Proprietà pubbliche del componente {@link ChatPanel}.
 */
export interface ChatPanelProps {
  /** Elenco ordinato dei messaggi della conversazione corrente (utente, AI e sistema). */
  messages: MessaggioChat[];
  /** Abilita invio, modifica e microfono quando almeno un provider AI è configurato. */
  aiControlsEnabled: boolean;
  /** `true` mentre è attiva una risposta SSE in streaming dal backend. */
  isStreaming: boolean;
  /** Testo di stato live durante la fase iniziale dello streaming (es. "Ricerca web..."). */
  streamStatus?: string;
  /** `true` se la conversazione attiva è ridotta alla pillola compatta inferiore. */
  isMinimized?: boolean;
  /** Callback invocata per ridurre la chat alla pillola inferiore e rivedere il nucleo. */
  onMinimizeChat?: () => void;
  /** Callback invocata dalla pillola inferiore per ripristinare la chat fullscreen. */
  onRestoreChat?: () => void;
  /** Callback invocata per salvare e chiudere la sessione chat corrente iniziandone una nuova. */
  onCloseChat?: () => void;
  /** Invio del testo digitato o trascritto dal microfono al flusso SSE principale. */
  onSendMessage: (text: string) => Promise<void> | void;
  /** Modifica inline di un prompt utente a indice `msgIndex` troncando i turni successivi. */
  onEditMessage: (msgIndex: number, newText: string) => void;
  /** Rigenerazione della risposta AI partendo dall'ultimo prompt utente precedente. */
  onRegenerateMessage: (msgIndex: number) => void;
  /** Crea una nuova chat diramata (`fork`) fino al messaggio `msgIndex` incluso. */
  onForkFromMessage: (msgIndex: number) => void;
  /** Salva uno snippet della risposta AI negli Appunti persistenti. */
  onSaveToNotes: (text: string) => void;
  /** Avvia la sintesi vocale (TTS) del testo del messaggio selezionato. */
  onSpeakText: (text: string) => void;
  /** Conferma ed esegue un'azione Workspace sensibile proposta dall'agente. */
  onConfirmPendingAction?: (msgIndex: number) => Promise<void> | void;
  /** Annulla un'azione Workspace in attesa di conferma senza eseguirla. */
  onCancelPendingAction?: (msgIndex: number) => void;
  /** Mostra il badge `E2EE` nell'header quando la continuità cifrata cross-device è attiva. */
  autoSyncActive?: boolean;
  /** Apre la modale Studio (fotocamera, OCR schermo, clipboard e snippet). */
  onOpenStudioVision?: () => void;
  /** Aggiorna stato ed etichetta del nucleo centrale durante ascolto o errori microfono. */
  onVoiceStatus: (state: "idle" | "active", label: string) => void;
}

// ============================================================================
// 2. Utilità Esportazione & Appunti
// ============================================================================

/**
 * Copia una stringa negli appunti di sistema con strategia a doppio livello:
 * 1. API moderna `navigator.clipboard.writeText` in contesti sicuri (HTTPS/localhost).
 * 2. Fallback classico via `<textarea>` nascosta e `document.execCommand("copy")`
 *    per WebView legacy o contesti HTTP locali.
 *
 * @param text Contenuto testuale da copiare.
 * @returns `true` se almeno uno dei due metodi ha avuto successo.
 */
async function copyText(text: string): Promise<boolean> {
  try {
    if (navigator.clipboard && window.isSecureContext) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch { }
  try {
    const ta = document.createElement("textarea");
    ta.value = text;
    ta.style.position = "fixed";
    ta.style.opacity = "0";
    document.body.appendChild(ta);
    ta.select();
    const ok = document.execCommand("copy");
    document.body.removeChild(ta);
    return ok;
  } catch {
    return false;
  }
}

/**
 * Mappa lo stadio AI emesso dal backend in etichetta estesa, etichetta compatta
 * (per l'header chat) e modificatore CSS semantico di colore.
 *
 * @param stage Codice stadio restituito dall'evento SSE (`localhost`, `ollama_mesh`,
 *              `slm_on_device`, `offline_deterministic`, o cloud di default).
 */
function formatAiStageBadge(stage: string): {
  label: string;
  shortLabel: string;
  cssMod: string;
} {
  switch (stage) {
    case "localhost":
      return { label: "Localhost", shortLabel: "Localhost", cssMod: "localhost" };
    case "ollama_mesh":
      return { label: "Ollama Mesh", shortLabel: "Ollama Mesh", cssMod: "ollama-mesh" };
    case "slm_on_device":
      return { label: "SLM On-Device", shortLabel: "SLM On-Device", cssMod: "slm" };
    case "offline_deterministic":
      return { label: "Offline deterministico", shortLabel: "Offline", cssMod: "offline" };
    default:
      return { label: "Cloud", shortLabel: "Cloud", cssMod: "cloud" };
  }
}

/**
 * Genera e scarica un file Markdown (`.md`) contenente la risposta AI e le eventuali fonti web.
 * Revoca l'Object URL dopo 1 secondo per evitare leak di memoria nella WebView.
 *
 * @param text Corpo testuale della risposta AI.
 * @param fonti Elenco opzionale di link di riferimento citati.
 */
function downloadMarkdown(text: string, fonti: FonteWeb[] = []): void {
  let md = `# Risposta ATLAS\n\n${text}\n`;
  if (fonti.length > 0) {
    md += `\n## Fonti\n${fonti.map((f) => `- [${f.title || f.url}](${f.url})`).join("\n")}\n`;
  }
  const blob = new Blob([md], { type: "text/markdown;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = `atlas-risposta-${new Date().toISOString().slice(0, 10)}.md`;
  document.body.appendChild(a);
  a.click();
  document.body.removeChild(a);
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

/**
 * Apre una finestra di stampa formattata per esportare la risposta in PDF.
 * Se il popup viene bloccato dal browser/WebView, ripiega su `window.print()`.
 *
 * Sicurezza: esegue l'escaping HTML di `&`, `<`, `>` e `"` sul testo e sugli URL/titoli
 * prima della scrittura nel documento per prevenire XSS nella finestra figlia.
 *
 * @param text Corpo testuale della risposta AI.
 * @param fonti Elenco opzionale di link citati.
 */
function exportPdf(text: string, fonti: FonteWeb[] = []): void {
  const esc = (s: string) =>
    String(s || "").replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c] || c));
  const srcHtml = fonti.length
    ? `<h3>Fonti</h3><ul>${fonti.map((f) => `<li><a href="${esc(f.url)}">${esc(f.title || f.url)}</a></li>`).join("")}</ul>`
    : "";
  const w = window.open("", "_blank", "width=780,height=640");
  if (!w) {
    window.print();
    return;
  }
  w.document.write(`<!doctype html><html><head><meta charset="utf-8"><title>ATLAS - Risposta</title>
    <style>body{font-family:Segoe UI,Arial,sans-serif;padding:32px;color:#0f172a;line-height:1.55;}
    h1{font-size:1.2rem;color:#0284c7;border-bottom:1px solid #cbd5e1;padding-bottom:8px;}
    pre{white-space:pre-wrap;font-family:inherit;font-size:1rem;margin-top:16px;}
    ul{font-size:0.9rem;color:#334155;}</style></head><body>
    <h1>ATLAS — Risposta esportata</h1><pre>${esc(text)}</pre>${srcHtml}</body></html>`);
  w.document.close();
  w.focus();
  setTimeout(() => {
    w.print();
  }, 250);
}

// ============================================================================
// 3. Componente ChatPanel
// ============================================================================

/**
 * Renderizza il pannello chat principale dell'HUD (modalità dock idle, pillola minimizzata
 * o pannello conversazione fullscreen con gestione WindowInsets via CSS).
 *
 * @param props Messaggi, flag di streaming/stato e callback di interazione con `App`.
 * @returns Sezione `<section className="panel-col right-col chat-stage">` memoizzata.
 */
export const ChatPanel = memo(function ChatPanel({
  messages,
  aiControlsEnabled,
  isStreaming,
  streamStatus,
  isMinimized = false,
  onMinimizeChat,
  onRestoreChat,
  onCloseChat,
  onSendMessage,
  onEditMessage,
  onRegenerateMessage,
  onForkFromMessage,
  onSaveToNotes,
  onSpeakText,
  onConfirmPendingAction,
  onCancelPendingAction,
  autoSyncActive = false,
  onOpenStudioVision,
  onVoiceStatus,
}: ChatPanelProps) {
  // Testo corrente nella barra di input.
  const [inputVal, setInputVal] = useState("");
  // `true` durante acquisizione vocale (bridge Android o Web Speech API).
  const [listening, setListening] = useState(false);
  // Indice del messaggio utente attualmente aperto in modifica inline (o `null`).
  const [editingIdx, setEditingIdx] = useState<number | null>(null);
  // Bozza temporanea della modifica inline del prompt.
  const [editDraft, setEditDraft] = useState("");
  // Indice del messaggio il cui menu contestuale `...` è aperto (solo uno per volta).
  const [openMoreIdx, setOpenMoreIdx] = useState<number | null>(null);
  // Indice del messaggio appena copiato per mostrare il feedback visivo temporaneo "Copiato".
  const [copiedIdx, setCopiedIdx] = useState<number | null>(null);
  // Valutazioni locali pollice su/giù indicizzate per posizione messaggio nella sessione.
  const [ratings, setRatings] = useState<Record<number, "up" | "down" | undefined>>({});
  // Mappa dei messaggi per i quali l'utente ha nascosto temporaneamente l'elenco fonti web.
  const [hiddenSources, setHiddenSources] = useState<Record<number, boolean>>({});

  // Riferimento DOM al contenitore scrollabile dei messaggi per l'auto-scroll in fondo.
  const listRef = useRef<HTMLDivElement | null>(null);

  // Mantiene sempre visibile l'ultimo messaggio o chunk SSE in streaming.
  useEffect(() => {
    if (listRef.current) {
      listRef.current.scrollTop = listRef.current.scrollHeight;
    }
  }, [messages]);

  // Chiude automaticamente il menu contestuale `...` al clic fuori da `.msg-more-wrap`.
  useEffect(() => {
    const onDocClick = (e: MouseEvent) => {
      if (!(e.target as HTMLElement | null)?.closest(".msg-more-wrap")) {
        setOpenMoreIdx(null);
      }
    };
    document.addEventListener("click", onDocClick);
    return () => document.removeEventListener("click", onDocClick);
  }, []);

  /** Gestisce l'invio del form chat prevenendo doppi invii durante uno streaming attivo. */
  const handleSubmit = async (e: FormEvent) => {
    e.preventDefault();
    const txt = inputVal.trim();
    if (!aiControlsEnabled || !txt || isStreaming) return;
    setInputVal("");
    await onSendMessage(txt);
  };

  /**
   * Avvia la dettatura vocale scegliendo il canale più affidabile per la piattaforma:
   * 1. Bridge nativo Android (`AtlasAndroid.startVoiceRecognition`) con callback globali su `window`.
   * 2. Web Speech API (`SpeechRecognition` / `webkitSpeechRecognition`) in italiano (`it-IT`).
   */
  const handleVoiceInput = () => {
    if (!aiControlsEnabled) return;
    const win = window as unknown as {
      AtlasAndroid?: { startVoiceRecognition?: () => boolean };
      __atlasAndroidVoiceResult?: (text: string) => void;
      __atlasAndroidVoiceError?: (msg?: string) => void;
      SpeechRecognition?: new () => any;
      webkitSpeechRecognition?: new () => any;
    };
    // Percorso preferenziale su app nativa Android: evita restrizioni microfono della WebView.
    if (typeof win.AtlasAndroid?.startVoiceRecognition === "function") {
      win.__atlasAndroidVoiceResult = (text: string) => {
        setListening(false);
        onVoiceStatus("idle", "Pronto!");
        const clean = String(text || "").trim();
        if (clean) onSendMessage(clean);
      };
      win.__atlasAndroidVoiceError = (msg?: string) => {
        setListening(false);
        onVoiceStatus("idle", msg || "Microfono non disponibile (usa la tastiera)");
      };
      setListening(true);
      onVoiceStatus("active", "In ascolto...");
      win.AtlasAndroid.startVoiceRecognition();
      return;
    }
    // Fallback Web/Desktop: SpeechRecognition standard o prefissato WebKit.
    const SpeechRec = win.SpeechRecognition || win.webkitSpeechRecognition;
    if (!SpeechRec) {
      onVoiceStatus("idle", "Microfono non supportato su questo browser (usa la tastiera)");
      return;
    }
    const recognition = new SpeechRec();
    recognition.lang = "it-IT";
    recognition.interimResults = false;
    setListening(true);
    onVoiceStatus("active", "In ascolto...");

    recognition.onresult = (event: any) => {
      const transcript = event?.results?.[0]?.[0]?.transcript || "";
      setListening(false);
      if (transcript.trim()) onSendMessage(transcript.trim());
    };
    recognition.onerror = () => {
      setListening(false);
      onVoiceStatus("idle", "Microfono non disponibile (usa la tastiera)");
    };
    recognition.onend = () => {
      setListening(false);
    };
    recognition.start();
  };

  // Deriva stato visuale del pannello: fullscreen (`isConversationOpen`) solo con messaggi e non minimizzato.
  const hasMessages = messages.length > 0;
  const isConversationOpen = hasMessages && !isMinimized;
  // Ricava l'ultimo messaggio AI non di sistema dotato di `ai_stage` per mostrarne il badge in intestazione.
  const lastStageMsg = [...messages]
    .reverse()
    .find((m) => m.role === "model" && !m.isSystem && m.ai_stage);
  const headerStageMeta = lastStageMsg?.ai_stage ? formatAiStageBadge(lastStageMsg.ai_stage) : null;

  return (
    <section className={`panel-col right-col chat-stage${isConversationOpen ? " is-active" : " is-idle"}`}>
      {/* La classe `chat-fullscreen` attiva il layout espanso con padding WindowInsets su Android/iOS */}
      <div
        className={`hud-card chat-card${isConversationOpen ? " chat-fullscreen" : " chat-dock-only"}${
          !aiControlsEnabled ? " chat-disabled" : ""
        }`}
        id="chat-card"
      >
        {isConversationOpen && (
          <>
            {/* Intestazione chat attiva: titolo, badge E2EE, badge stadio AI e controlli finestra */}
            <div className="card-header">
              <span className="chat-title card-title-ico">
                <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                  <path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z" />
                </svg>
                CHAT
                {autoSyncActive && (
                  <span
                    className="chat-autosync-pill"
                    title="Continuità cross-device E2EE attiva"
                  >
                    E2EE
                  </span>
                )}
                {headerStageMeta && (
                  <span
                    id="chat-ai-stage-pill"
                    className={`chat-ai-stage-pill stage-${headerStageMeta.cssMod}`}
                    title={lastStageMsg?.ai_provider_label || headerStageMeta.label}
                  >
                    {headerStageMeta.shortLabel}
                  </span>
                )}
              </span>

              <div className="chat-window-controls">
                {onMinimizeChat && (
                  <button
                    type="button"
                    className="chat-win-btn"
                    id="btn-minimize-chat"
                    title="Riduci a icona la chat"
                    aria-label="Riduci a icona la chat"
                    onClick={onMinimizeChat}
                  >
                    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.1" strokeLinecap="round">
                      <line x1="5" y1="12" x2="19" y2="12" />
                    </svg>
                  </button>
                )}
                {onCloseChat && (
                  <button
                    type="button"
                    className="chat-win-btn is-close"
                    id="btn-close-chat"
                    title="Salva e chiudi la chat corrente"
                    aria-label="Chiudi chat"
                    disabled={isStreaming}
                    onClick={onCloseChat}
                  >
                    <IconClose />
                  </button>
                )}
              </div>
            </div>

            {/* Area scrollabile dei messaggi con auto-scroll al nuovo chunk */}
            <div className="chat-messages" id="chat-messages" ref={listRef}>
          {messages.map((m, idx) => {
            const isUser = m.role === "user";
            const fonti = m.fonti || [];
            const isEditing = editingIdx === idx;
            // I messaggi in arrivo hanno id temporaneo `stream-<ts>` finché l'evento SSE `done` non lo rimuove.
            const isStreamingMsg = !isUser && Boolean(m.id?.startsWith("stream-"));
            // Finché il testo è vuoto mostra l'indicatore animato "Sto elaborando" accessibile.
            const isPendingReply = isStreamingMsg && !m.text.trim();
            return (
              <div
                key={m.id || `${idx}-${m.time}`}
                className={`msg ${isUser ? "user" : "atlas"}${m.isSystem ? " msg-system" : ""}${isPendingReply ? " msg-thinking" : ""}`}
              >
                {!isEditing ? (
                  isPendingReply ? (
                    <div className="msg-thinking-indicator" role="status" aria-live="polite">
                      <span className="msg-thinking-orb" aria-hidden="true">
                        <span className="msg-thinking-bars">
                          <span />
                          <span />
                          <span />
                          <span />
                          <span />
                        </span>
                      </span>
                      <span className="msg-thinking-label">
                        <span>{(streamStatus || "Sto elaborando").replace(/\.+$/, "")}</span>
                        <span className="msg-thinking-dots" aria-hidden="true">
                          <span />
                          <span />
                          <span />
                        </span>
                      </span>
                    </div>
                  ) : (
                    <div className="msg-body">{m.text}</div>
                  )
                ) : (
                  /* Box di modifica inline per riscrivere e reinviare un prompt utente */
                  <div className="msg-edit-box">
                    <textarea
                      rows={Math.min(6, Math.max(2, Math.ceil(editDraft.length / 42)))}
                      value={editDraft}
                      onChange={(e) => setEditDraft(e.target.value)}
                    />
                    <div className="msg-edit-actions">
                      <button type="button" className="small-btn" onClick={() => setEditingIdx(null)}>
                        Annulla
                      </button>
                      <button
                        type="button"
                        className="small-btn primary-mini"
                        onClick={() => {
                          const txt = editDraft.trim();
                          if (!txt) return;
                          setEditingIdx(null);
                          onEditMessage(idx, txt);
                        }}
                      >
                        <IconCheck />
                        <span>Invia</span>
                      </button>
                    </div>
                  </div>
                )}

                {/* Traccia esplicativa dei passaggi pianificati dal motore agentico */}
                {m.agent_steps && m.agent_steps.length > 0 && (
                  <div className="agent-plan-strip" aria-label="Passaggi motore agentico">
                    <div className="agent-plan-title">Piano Agentico ({m.agent_steps.length} step)</div>
                    <div className="agent-plan-steps">
                      {m.agent_steps.map((st) => (
                        <div key={`${st.step_index}-${st.action_tag}`} className={`agent-step-chip status-${st.status}`}>
                          <span className="agent-step-phase">{st.phase}</span>
                          <span className="agent-step-desc">{st.description}</span>
                        </div>
                      ))}
                    </div>
                  </div>
                )}

                {/* Scheda di conferma esplicita (Human-in-the-Loop) per azioni esterne Workspace */}
                {!isStreamingMsg && m.pending_action && (
                  <div className={`msg-action-confirm status-${m.pending_action_status || "pending"}`}>
                    <div className="msg-action-confirm-head">
                      <strong>{m.pending_action.title}</strong>
                      {m.pending_action_status === "confirmed" && (
                        <span className="msg-action-badge ok">Confermata</span>
                      )}
                      {m.pending_action_status === "cancelled" && (
                        <span className="msg-action-badge cancelled">Annullata</span>
                      )}
                      {m.pending_action_status === "error" && (
                        <span className="msg-action-badge err">Errore</span>
                      )}
                    </div>
                    <p className="msg-action-confirm-summary">{m.pending_action.summary}</p>
                    {m.pending_action_result && (
                      <p className="msg-action-confirm-result">{m.pending_action_result}</p>
                    )}
                    {(m.pending_action_status === undefined ||
                      m.pending_action_status === "pending" ||
                      m.pending_action_status === "error") && (
                      <div className="msg-action-confirm-btns">
                        <button
                          type="button"
                          className="small-btn primary-mini"
                          onClick={() => onConfirmPendingAction?.(idx)}
                        >
                          <IconCheck />
                          <span>Conferma ed esegui</span>
                        </button>
                        <button
                          type="button"
                          className="small-btn"
                          onClick={() => onCancelPendingAction?.(idx)}
                        >
                          Annulla
                        </button>
                      </div>
                    )}
                    {m.pending_action_status === "executing" && (
                      <div className="msg-action-confirm-result">Esecuzione azione confermata in corso...</div>
                    )}
                  </div>
                )}

                {/* Elenco fonti web citate (comprimibile dal menu contestuale `...`) */}
                {fonti.length > 0 && !hiddenSources[idx] && (
                  <div className="msg-sources">
                    <strong>Fonti web:</strong>
                    {fonti.map((f, fIdx) => (
                      <a key={`${f.url}-${fIdx}`} href={f.url} target="_blank" rel="noopener noreferrer">
                        <IconLink />
                        <span>{f.title}</span>
                      </a>
                    ))}
                  </div>
                )}

                {/* Piè di messaggio con orario, badge stadio AI e toolbar azioni (nascosto durante streaming) */}
                {!isStreamingMsg && (
                  <div className="msg-footer">
                    <span className="msg-time">{m.time}</span>
                    {!isUser && !m.isSystem && m.ai_stage && (() => {
                      const stageMeta = formatAiStageBadge(m.ai_stage);
                      return (
                        <span
                          className={`msg-ai-stage-badge stage-${stageMeta.cssMod}`}
                          title={m.ai_provider_label || stageMeta.label}
                        >
                          {stageMeta.label}
                        </span>
                      );
                    })()}
                    {!m.isSystem && (
                      <div className="msg-actions">
                        {isUser ? (
                          <>
                            <button
                              type="button"
                              className={`msg-act-btn${copiedIdx === idx ? " copied" : ""}`}
                              title="Copia prompt"
                              onClick={async () => {
                                if (await copyText(m.text)) {
                                  setCopiedIdx(idx);
                                  setTimeout(() => setCopiedIdx((c) => (c === idx ? null : c)), 1400);
                                }
                              }}
                            >
                              {copiedIdx === idx ? <IconCheck /> : <IconCopy />}
                              <span className="msg-act-label">{copiedIdx === idx ? "Copiato" : "Copia"}</span>
                            </button>
                            <button
                              type="button"
                              className="msg-act-btn"
                              title="Modifica e reinvia prompt"
                              onClick={() => {
                                setEditingIdx(idx);
                                setEditDraft(m.text);
                              }}
                            >
                              <IconEdit />
                              <span className="msg-act-label">Modifica</span>
                            </button>
                          </>
                        ) : (
                          <>
                            <button
                              type="button"
                              className={`msg-act-btn${ratings[idx] === "up" ? " active" : ""}`}
                              title="Risposta utile"
                              onClick={() =>
                                setRatings((r) => ({ ...r, [idx]: r[idx] === "up" ? undefined : "up" }))
                              }
                            >
                              <IconThumbUp />
                            </button>
                            <button
                              type="button"
                              className={`msg-act-btn${ratings[idx] === "down" ? " active" : ""}`}
                              title="Risposta migliorabile"
                              onClick={() =>
                                setRatings((r) => ({ ...r, [idx]: r[idx] === "down" ? undefined : "down" }))
                              }
                            >
                              <IconThumbDown />
                            </button>
                            <button
                              type="button"
                              className="msg-act-btn"
                              title="Rigenera risposta"
                              onClick={() => onRegenerateMessage(idx)}
                            >
                              <IconRefresh />
                              <span className="msg-act-label">Rigenera</span>
                            </button>
                            <button
                              type="button"
                              className={`msg-act-btn${copiedIdx === idx ? " copied" : ""}`}
                              title="Copia negli appunti"
                              onClick={async () => {
                                if (await copyText(m.text)) {
                                  setCopiedIdx(idx);
                                  setTimeout(() => setCopiedIdx((c) => (c === idx ? null : c)), 1400);
                                }
                              }}
                            >
                              {copiedIdx === idx ? <IconCheck /> : <IconCopy />}
                              <span className="msg-act-label">{copiedIdx === idx ? "Copiato" : "Copia"}</span>
                            </button>
                            {/* Menu contestuale azioni secondarie (fork, TTS, appunti, share, export) */}
                            <div className="msg-more-wrap">
                              <button
                                type="button"
                                className="msg-act-btn"
                                title="Altre azioni"
                                onClick={(e) => {
                                  e.stopPropagation();
                                  setOpenMoreIdx((cur) => (cur === idx ? null : idx));
                                }}
                              >
                                <IconMoreHorizontal />
                              </button>
                              {openMoreIdx === idx && (
                                <div className="msg-more-menu">
                                  <button
                                    type="button"
                                    className="msg-more-item"
                                    onClick={() => {
                                      setOpenMoreIdx(null);
                                      onForkFromMessage(idx);
                                    }}
                                  >
                                    <span className="msg-more-ico"><IconBranch /></span>
                                    <span>Crea una nuova chat da qui</span>
                                  </button>
                                  <button
                                    type="button"
                                    className="msg-more-item"
                                    onClick={() => {
                                      setOpenMoreIdx(null);
                                      onSpeakText(m.text);
                                    }}
                                  >
                                    <span className="msg-more-ico"><IconSpeaker /></span>
                                    <span>Ascolta</span>
                                  </button>
                                  <button
                                    type="button"
                                    className="msg-more-item"
                                    onClick={() => {
                                      setOpenMoreIdx(null);
                                      onSaveToNotes(m.text.slice(0, 280));
                                    }}
                                  >
                                    <span className="msg-more-ico"><IconNotes /></span>
                                    <span>Salva in Appunti</span>
                                  </button>
                                  <button
                                    type="button"
                                    className="msg-more-item"
                                    onClick={async () => {
                                      setOpenMoreIdx(null);
                                      if (navigator.share) {
                                        try {
                                          await navigator.share({ title: "Risposta ATLAS", text: m.text });
                                          return;
                                        } catch { }
                                      }
                                      window.location.href = `mailto:?subject=${encodeURIComponent("Risposta da ATLAS")}&body=${encodeURIComponent(m.text)}`;
                                    }}
                                  >
                                    <span className="msg-more-ico"><IconMail /></span>
                                    <span>Condividi / Bozza Email</span>
                                  </button>
                                  {fonti.length > 0 && (
                                    <button
                                      type="button"
                                      className="msg-more-item"
                                      onClick={() => {
                                        setOpenMoreIdx(null);
                                        setHiddenSources((prev) => ({ ...prev, [idx]: !prev[idx] }));
                                      }}
                                    >
                                      <span className="msg-more-ico"><IconLink /></span>
                                      <span>Visualizza/Nascondi fonti</span>
                                    </button>
                                  )}
                                  <button
                                    type="button"
                                    className="msg-more-item"
                                    onClick={() => {
                                      setOpenMoreIdx(null);
                                      downloadMarkdown(m.text, fonti);
                                    }}
                                  >
                                    <span className="msg-more-ico"><IconDownload /></span>
                                    <span>Scarica (.md)</span>
                                  </button>
                                  <button
                                    type="button"
                                    className="msg-more-item"
                                    onClick={() => {
                                      setOpenMoreIdx(null);
                                      exportPdf(m.text, fonti);
                                    }}
                                  >
                                    <span className="msg-more-ico"><IconPrinter /></span>
                                    <span>Converti in PDF</span>
                                  </button>
                                </div>
                              )}
                            </div>
                          </>
                        )}
                      </div>
                    )}
                  </div>
                )}
              </div>
            );
          })}
            </div>
          </>
        )}

        {/* Pillola dock visualizzata quando la chat è stata ridotta a icona per rivedere l'orb */}
        {hasMessages && isMinimized && onRestoreChat && (
          <div className="chat-minimized-dock">
            <button
              type="button"
              className="chat-restore-pill"
              id="btn-restore-chat"
              title="Ripristina la conversazione a tutto schermo"
              onClick={onRestoreChat}
            >
              <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
                <path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z" />
              </svg>
              <span>Riprendi chat</span>
              <span className="chat-restore-count">{messages.length}</span>
              {isStreaming && <span className="chat-restore-live" aria-label="Risposta in corso" />}
            </button>
          </div>
        )}

        {/* Barra persistente di composizione messaggio: input testuale, Studio Vision, microfono e invio */}
        <form className="chat-input-bar" id="chat-form" onSubmit={handleSubmit}>
          <input
            type="text"
            id="chat-input"
            value={inputVal}
            onChange={(e) => setInputVal(e.target.value)}
            placeholder={
              aiControlsEnabled
                ? "Scrivi o chiedi qualcosa ad ATLAS..."
                : "Configura almeno una chiave API per attivare la chat"
            }
            autoComplete="off"
            disabled={!aiControlsEnabled}
          />
          {onOpenStudioVision && (
            <button
              type="button"
              className="send-btn"
              id="btn-studio-vision-inline"
              title="Apri Studio (Fotocamera, Schermo OCR, Clipboard & Snippet)"
              onClick={onOpenStudioVision}
            >
              <IconCamera />
            </button>
          )}
          <button
            type="button"
            className={`send-btn mic-inline${listening ? " listening" : ""}`}
            id="btn-mic-inline"
            title="Microfono"
            disabled={!aiControlsEnabled}
            onClick={handleVoiceInput}
          >
            <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
              <path d="M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3Z" />
              <path d="M19 10v2a7 7 0 0 1-14 0v-2" />
              <line x1="12" y1="19" x2="12" y2="22" />
            </svg>
          </button>
          <button type="submit" className="send-btn" id="btn-send-chat" title="Invia" disabled={!aiControlsEnabled}>
            <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
              <line x1="22" y1="2" x2="11" y2="13" />
              <polygon points="22 2 15 22 11 13 2 9 22 2" />
            </svg>
          </button>
        </form>
      </div>
    </section>
  );
});
