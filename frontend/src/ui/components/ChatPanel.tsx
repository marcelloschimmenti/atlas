/**
 * ATLAS HUD Frontend - Pannello Chat Streaming & Azioni Messaggio
 *
 * Gestisce l'invio di messaggi in streaming SSE, l'input vocale (Web Speech API),
 * le azioni su ogni messaggio (copia, modifica, rigenerazione, fork, TTS,
 * salvataggio in appunti, export Markdown/PDF) e la cronologia chat.
 */

import { useEffect, useRef, useState, type FormEvent } from "react";
import type { FonteWeb, MessaggioChat, ProactiveAlert, SessionHandoffCandidate } from "../../core/types";
import {
  IconBranch,
  IconCheck,
  IconCopy,
  IconDownload,
  IconEdit,
  IconLaptop,
  IconLink,
  IconMail,
  IconMoreHorizontal,
  IconNotes,
  IconPrinter,
  IconRefresh,
  IconSmartphone,
  IconSparkles,
  IconSpeaker,
  IconThumbDown,
  IconThumbUp,
  IconTv,
} from "../icons";

// ============================================================================
// 1. Tipi Props ChatPanel
// ============================================================================

export interface ChatPanelProps {
  messages: MessaggioChat[];
  aiControlsEnabled: boolean;
  isStreaming: boolean;
  streamStatus?: string;
  onSendMessage: (text: string) => Promise<void> | void;
  onNewChat: () => void;
  onOpenSavedChats: () => void;
  onOpenNotes: () => void;
  notesCount: number;
  onClearChat: () => void;
  onEditMessage: (msgIndex: number, newText: string) => void;
  onRegenerateMessage: (msgIndex: number) => void;
  onForkFromMessage: (msgIndex: number) => void;
  onSaveToNotes: (text: string) => void;
  onSpeakText: (text: string) => void;
  onConfirmPendingAction?: (msgIndex: number) => Promise<void> | void;
  onCancelPendingAction?: (msgIndex: number) => void;
  handoffCandidate?: SessionHandoffCandidate | null;
  handoffBusy?: boolean;
  autoSyncActive?: boolean;
  onAcceptHandoff?: () => Promise<void> | void;
  onDismissHandoff?: () => Promise<void> | void;
  proactiveAlert?: ProactiveAlert | null;
  onAskProactivePrompt?: (prompt: string) => void;
  onDismissProactiveAlert?: (alertId: string) => void;
  onOpenProactive?: () => void;
  onVoiceStatus: (state: "idle" | "active", label: string) => void;
}

function formatHandoffAge(rawIso: string): string {
  const ts = Date.parse(rawIso || "");
  if (!Number.isFinite(ts)) return "";
  const diffSec = Math.max(0, Math.floor((Date.now() - ts) / 1000));
  if (diffSec < 60) return "pochi secondi fa";
  const diffMin = Math.floor(diffSec / 60);
  if (diffMin < 60) return `${diffMin} min fa`;
  const diffHrs = Math.floor(diffMin / 60);
  if (diffHrs < 24) return `${diffHrs} h fa`;
  return new Date(ts).toLocaleString("it-IT", {
    day: "2-digit",
    month: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  });
}

function renderHandoffDeviceIcon(deviceKind: string) {
  const kind = (deviceKind || "").toLowerCase();
  if (kind === "smartphone" || kind === "tablet") return <IconSmartphone />;
  if (kind === "fire_tv" || kind === "smart_tv") return <IconTv />;
  return <IconLaptop />;
}

// ============================================================================
// 2. Utilità Esportazione & Appunti
// ============================================================================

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

/** Renderizza il widget chat principale nella colonna destra dell'HUD. */
export function ChatPanel({
  messages,
  aiControlsEnabled,
  isStreaming,
  streamStatus,
  onSendMessage,
  onNewChat,
  onOpenSavedChats,
  onOpenNotes,
  notesCount,
  onClearChat,
  onEditMessage,
  onRegenerateMessage,
  onForkFromMessage,
  onSaveToNotes,
  onSpeakText,
  onConfirmPendingAction,
  onCancelPendingAction,
  handoffCandidate,
  handoffBusy = false,
  autoSyncActive = false,
  onAcceptHandoff,
  onDismissHandoff,
  proactiveAlert,
  onAskProactivePrompt,
  onDismissProactiveAlert,
  onOpenProactive,
  onVoiceStatus,
}: ChatPanelProps) {
  const [inputVal, setInputVal] = useState("");
  const [listening, setListening] = useState(false);
  const [editingIdx, setEditingIdx] = useState<number | null>(null);
  const [editDraft, setEditDraft] = useState("");
  const [openMoreIdx, setOpenMoreIdx] = useState<number | null>(null);
  const [copiedIdx, setCopiedIdx] = useState<number | null>(null);
  const [ratings, setRatings] = useState<Record<number, "up" | "down" | undefined>>({});
  const [hiddenSources, setHiddenSources] = useState<Record<number, boolean>>({});

  const listRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (listRef.current) {
      listRef.current.scrollTop = listRef.current.scrollHeight;
    }
  }, [messages]);

  useEffect(() => {
    const onDocClick = (e: MouseEvent) => {
      if (!(e.target as HTMLElement | null)?.closest(".msg-more-wrap")) {
        setOpenMoreIdx(null);
      }
    };
    document.addEventListener("click", onDocClick);
    return () => document.removeEventListener("click", onDocClick);
  }, []);

  const handleSubmit = async (e: FormEvent) => {
    e.preventDefault();
    const txt = inputVal.trim();
    if (!aiControlsEnabled || !txt || isStreaming) return;
    setInputVal("");
    await onSendMessage(txt);
  };

  const handleVoiceInput = () => {
    if (!aiControlsEnabled) return;
    const win = window as unknown as {
      AtlasAndroid?: { startVoiceRecognition?: () => boolean };
      __atlasAndroidVoiceResult?: (text: string) => void;
      __atlasAndroidVoiceError?: (msg?: string) => void;
      SpeechRecognition?: new () => any;
      webkitSpeechRecognition?: new () => any;
    };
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

  return (
    <section className="panel-col right-col">
      <div className={`hud-card chat-card${!aiControlsEnabled ? " chat-disabled" : ""}`} id="chat-card">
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
          </span>
          <div className="chat-header-actions">
            <button
              type="button"
              className="small-btn"
              id="btn-new-chat"
              title="Salva la chat corrente e avvia una nuova chat"
              disabled={!aiControlsEnabled}
              onClick={onNewChat}
            >
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
                <line x1="12" y1="5" x2="12" y2="19" />
                <line x1="5" y1="12" x2="19" y2="12" />
              </svg>
              <span className="btn-label">Nuova</span>
            </button>
            <button
              type="button"
              className="small-btn"
              id="btn-saved-chats"
              title="Apri elenco chat salvate"
              disabled={!aiControlsEnabled}
              onClick={onOpenSavedChats}
            >
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" />
              </svg>
              <span className="btn-label">Salvate</span>
            </button>
            <button
              type="button"
              className="small-btn"
              id="btn-chat-notes"
              title="Appunti di questa chat"
              onClick={onOpenNotes}
            >
              <IconNotes />
              <span className="btn-label">Appunti</span>
              {notesCount > 0 && <span className="chat-notes-badge">{notesCount}</span>}
            </button>
            <button
              type="button"
              className="small-btn"
              id="btn-clear-chat-widget"
              title="Azzera chat corrente"
              disabled={!aiControlsEnabled}
              onClick={onClearChat}
            >
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                <polyline points="3 6 5 6 21 6" />
                <path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6m3 0V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2" />
              </svg>
              <span className="btn-label">Azzera</span>
            </button>
          </div>
        </div>

        {handoffCandidate && (
          <div className="handoff-banner" role="region" aria-label="Continua sessione da altro dispositivo">
            <div className="handoff-banner-main">
              <span className="handoff-banner-ico" aria-hidden="true">
                {renderHandoffDeviceIcon(handoffCandidate.device_kind)}
              </span>
              <div className="handoff-banner-copy">
                <div className="handoff-banner-title">
                  <span>Continua da {handoffCandidate.device_label || "altro dispositivo"}</span>
                  <span className="handoff-provider-tag">
                    {handoffCandidate.provider === "microsoft" ? "OneDrive E2EE" : "Google Drive E2EE"}
                  </span>
                </div>
                <div className="handoff-banner-meta">
                  <span>{handoffCandidate.title || "Sessione attiva"}</span>
                  <span>·</span>
                  <span>
                    {handoffCandidate.messages_count} msg · {handoffCandidate.notes_count} appunti
                  </span>
                  {handoffCandidate.updated_at && (
                    <>
                      <span>·</span>
                      <span>{formatHandoffAge(handoffCandidate.updated_at)}</span>
                    </>
                  )}
                </div>
                {handoffCandidate.preview && (
                  <div className="handoff-banner-preview">{handoffCandidate.preview}</div>
                )}
              </div>
            </div>
            <div className="handoff-banner-actions">
              <button
                type="button"
                className="small-btn primary-mini"
                disabled={handoffBusy || isStreaming}
                onClick={() => onAcceptHandoff?.()}
              >
                {handoffBusy ? "Ripristino..." : "Continua qui"}
              </button>
              <button
                type="button"
                className="small-btn"
                disabled={handoffBusy}
                onClick={() => onDismissHandoff?.()}
              >
                Ignora
              </button>
            </div>
          </div>
        )}

        {proactiveAlert && (
          <div
            className={`proactive-banner${proactiveAlert.severity === "warning" ? " is-warning" : ""}`}
            role="region"
            aria-label="Suggerimento proattivo ATLAS"
          >
            <div className="proactive-banner-main">
              <span className="proactive-banner-ico" aria-hidden="true">
                <IconSparkles />
              </span>
              <div className="proactive-banner-copy">
                <div className="proactive-banner-title">{proactiveAlert.title}</div>
                <div className="proactive-banner-body">{proactiveAlert.body}</div>
              </div>
            </div>
            <div className="proactive-banner-actions">
              {proactiveAlert.action_prompt && (
                <button
                  type="button"
                  className="small-btn primary-mini"
                  disabled={!aiControlsEnabled || isStreaming}
                  onClick={() => onAskProactivePrompt?.(proactiveAlert.action_prompt)}
                >
                  Chiedi ad ATLAS
                </button>
              )}
              {onOpenProactive && (
                <button
                  type="button"
                  className="small-btn"
                  onClick={onOpenProactive}
                >
                  Briefing
                </button>
              )}
              <button
                type="button"
                className="small-btn"
                title="Chiudi avviso"
                onClick={() => onDismissProactiveAlert?.(proactiveAlert.id)}
              >
                &times;
              </button>
            </div>
          </div>
        )}

        <div className="chat-messages" id="chat-messages" ref={listRef}>
          {messages.map((m, idx) => {
            const isUser = m.role === "user";
            const fonti = m.fonti || [];
            const isEditing = editingIdx === idx;
            const isStreamingMsg = !isUser && Boolean(m.id?.startsWith("stream-"));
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
                      <div className="msg-action-confirm-result">Esecuzione su Google Workspace in corso...</div>
                    )}
                  </div>
                )}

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

                {!isStreamingMsg && (
                  <div className="msg-footer">
                    <span className="msg-time">{m.time}</span>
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
}
