/**
 * ATLAS HUD Plugin - Modale Google Workspace (`WORKSPACE`)
 *
 * Mostra eventi Google Calendar (prossimi 7 giorni), attività Google Tasks e
 * ultime email Gmail dell'account collegato via OAuth 2.0 (flusso Browser PKCE),
 * consentendo creazione rapida di eventi, attività e bozze email (mai invio diretto).
 */

import { useCallback, useEffect, useState, type FormEvent } from "react";
import type { AtlasPluginDefinition, PluginRenderProps } from "../../core/pluginRegistry";
import { getTransport } from "../../core/transport";
import type { CloudProviderId, GoogleTaskItem, PendingAction, WorkspaceOverview } from "../../core/types";
import { DraggableModal } from "../components/DraggableModal";
import { IconCalendar, IconCheck } from "../icons";

// ============================================================================
// 1. Helper Formattazione Date & Orari Workspace
// ============================================================================

function formatEventTime(start: string, allDay: boolean): string {
  if (!start) return "--";
  if (allDay) return start;
  const d = new Date(start);
  if (Number.isNaN(d.getTime())) return start;
  return d.toLocaleString("it-IT", {
    day: "2-digit",
    month: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  });
}

function defaultEventDateTimeLocal(): string {
  const d = new Date(Date.now() + 3_600_000);
  d.setMinutes(0, 0, 0);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:00`;
}

// ============================================================================
// 2. Componente Plugin Workspace
// ============================================================================

function WorkspaceModalPlugin({ isOpen, onClose }: PluginRenderProps) {
  const [tab, setTab] = useState<"calendar" | "tasks" | "gmail">("calendar");
  const [overview, setOverview] = useState<WorkspaceOverview | null>(null);
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState(false);
  const [feedback, setFeedback] = useState("");
  const [feedbackKind, setFeedbackKind] = useState<"ok" | "err" | "info">("info");

  // Form nuovo evento Calendar
  const [evSummary, setEvSummary] = useState("");
  const [evStart, setEvStart] = useState(() => defaultEventDateTimeLocal());
  const [evLocation, setEvLocation] = useState("");
  const [targetProvider, setTargetProvider] = useState<CloudProviderId>("google");

  // Form nuova attività Tasks
  const [taskTitle, setTaskTitle] = useState("");
  const [taskDue, setTaskDue] = useState("");

  // Form nuova bozza Email
  const [draftTo, setDraftTo] = useState("");
  const [draftSubject, setDraftSubject] = useState("");
  const [draftBody, setDraftBody] = useState("");

  const loadOverview = useCallback(async () => {
    setLoading(true);
    try {
      const data = await getTransport().getWorkspaceOverview();
      setOverview(data);
      if (!data.connected && data.microsoft_connected) {
        setTargetProvider("microsoft");
      } else if (data.connected && !data.microsoft_connected) {
        setTargetProvider("google");
      }
    } catch (err) {
      setFeedbackKind("err");
      const msg =
        typeof err === "string" && err.trim()
          ? err.trim()
          : err instanceof Error && err.message.trim()
            ? err.message
            : "Errore caricamento Workspace.";
      setFeedback(msg);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    if (isOpen) {
      setFeedback("");
      void loadOverview();
    }
  }, [isOpen, loadOverview]);

  const runConfirmedAction = async (action: PendingAction, resetCb?: () => void) => {
    if (busy) return;
    setBusy(true);
    setFeedbackKind("info");
    setFeedback("Esecuzione operazione Workspace...");
    try {
      const res = await getTransport().executeWorkspaceAction(action);
      setFeedbackKind(res.ok ? "ok" : "err");
      setFeedback(res.message);
      if (res.ok && resetCb) resetCb();
      await loadOverview();
    } catch (err) {
      setFeedbackKind("err");
      const msg =
        typeof err === "string" && err.trim()
          ? err.trim()
          : err instanceof Error && err.message.trim()
            ? err.message
            : "Operazione non riuscita.";
      setFeedback(msg);
    } finally {
      setBusy(false);
    }
  };

  const handleCreateEvent = async (e: FormEvent) => {
    e.preventDefault();
    const summary = evSummary.trim();
    const start = evStart.trim();
    if (!summary || !start) return;
    await runConfirmedAction(
      {
        id: `ui-cal-${Date.now()}`,
        kind: "calendar_create",
        title: "Crea evento su Calendario",
        summary,
        payload: {
          provider: targetProvider,
          summary,
          start,
          location: evLocation.trim(),
        },
      },
      () => {
        setEvSummary("");
        setEvLocation("");
      },
    );
  };

  const handleCreateTask = async (e: FormEvent) => {
    e.preventDefault();
    const title = taskTitle.trim();
    if (!title) return;
    await runConfirmedAction(
      {
        id: `ui-task-${Date.now()}`,
        kind: "task_create",
        title: "Aggiungi attività",
        summary: title,
        payload: {
          provider: targetProvider,
          title,
          due: taskDue.trim(),
        },
      },
      () => {
        setTaskTitle("");
        setTaskDue("");
      },
    );
  };

  const handleToggleTask = async (item: GoogleTaskItem) => {
    await runConfirmedAction({
      id: `ui-toggle-${Date.now()}`,
      kind: "task_complete",
      title: "Aggiorna stato attività",
      summary: item.title,
      payload: {
        provider: item.provider === "microsoft" ? "microsoft" : "google",
        task_id: item.id,
        list_id: item.list_id || "@default",
        title: item.title,
        completed: !item.completed,
      },
    });
  };

  const handleCreateDraft = async (e: FormEvent) => {
    e.preventDefault();
    const to = draftTo.trim();
    const subject = draftSubject.trim();
    if (!to || !subject) return;
    const mailProvider: CloudProviderId =
      targetProvider === "microsoft" || !overview?.connected
        ? "microsoft"
        : overview?.microsoft_connected && overview?.recent_emails.every((m) => m.provider === "microsoft")
          ? "microsoft"
          : targetProvider;
    await runConfirmedAction(
      {
        id: `ui-draft-${Date.now()}`,
        kind: "gmail_draft",
        title: "Salva bozza email",
        summary: `${to} — ${subject}`,
        payload: {
          provider: mailProvider,
          to,
          subject,
          body: draftBody.trim(),
        },
      },
      () => {
        setDraftTo("");
        setDraftSubject("");
        setDraftBody("");
      },
    );
  };

  const isAnyConnected = Boolean(overview?.connected || overview?.microsoft_connected);
  const bothConnected = Boolean(overview?.connected && overview?.microsoft_connected);

  return (
    <DraggableModal
      id="workspace-modal"
      isOpen={isOpen}
      onClose={onClose}
      cardClassName="workspace-modal-card"
      title={
        <span className="card-title-ico">
          <IconCalendar />
          WORKSPACE &amp; ACCOUNT
        </span>
      }
      headerActions={
        <button type="button" className="small-btn" disabled={loading} onClick={loadOverview}>
          {loading ? "..." : "Aggiorna"}
        </button>
      }
    >
      <div className="workspace-modal-body">
        {overview && !isAnyConnected ? (
          <div className="workspace-disconnected-box">
            <strong>Nessun account cloud collegato</strong>
            <p className="notes-hint">
              Per abilitare Calendario, Attività/To Do ed Email su ATLAS apri{" "}
              <strong>☰ → Memoria &amp; Backup</strong> e accedi con{" "}
              <strong>Google</strong> o <strong>Microsoft</strong> con un clic.
            </p>
            {overview.calendar_error && (
              <div className="workspace-inline-err">{overview.calendar_error}</div>
            )}
          </div>
        ) : (
          <>
            <div className="workspace-account-bar">
              <div className="workspace-account-pills">
                {overview?.connected && (
                  <span className="cloud-status-pill connected">
                    Google: {overview.google_email || "Connesso"}
                  </span>
                )}
                {overview?.microsoft_connected && (
                  <span className="cloud-status-pill connected">
                    Microsoft: {overview.microsoft_email || "Connesso"}
                  </span>
                )}
                {bothConnected && (
                  <select
                    className="workspace-provider-select"
                    value={targetProvider}
                    onChange={(e) =>
                      setTargetProvider(e.target.value === "microsoft" ? "microsoft" : "google")
                    }
                    aria-label="Account destinazione per nuove voci"
                    title="Account destinazione per nuovi eventi e attività"
                  >
                    <option value="google">Destinazione: Google</option>
                    <option value="microsoft">Destinazione: Microsoft</option>
                  </select>
                )}
              </div>
              <div className="workspace-tabs" role="tablist">
                <button
                  type="button"
                  role="tab"
                  aria-selected={tab === "calendar"}
                  className={`small-btn workspace-tab-btn${tab === "calendar" ? " active" : ""}`}
                  onClick={() => setTab("calendar")}
                >
                  Calendario ({overview?.calendar_events.length ?? 0})
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={tab === "tasks"}
                  className={`small-btn workspace-tab-btn${tab === "tasks" ? " active" : ""}`}
                  onClick={() => setTab("tasks")}
                >
                  Attività ({overview?.tasks.length ?? 0})
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={tab === "gmail"}
                  className={`small-btn workspace-tab-btn${tab === "gmail" ? " active" : ""}`}
                  onClick={() => setTab("gmail")}
                >
                  Email ({overview?.recent_emails.length ?? 0})
                </button>
              </div>
            </div>

            {feedback && (
              <div className={`settings-status ${feedbackKind === "err" ? "err" : feedbackKind === "ok" ? "ok" : ""}`}>
                {feedback}
              </div>
            )}

            {tab === "calendar" && (
              <div className="workspace-tab-pane">
                {overview?.calendar_error && (
                  <div className="workspace-inline-err">{overview.calendar_error}</div>
                )}
                <form className="workspace-form-grid" onSubmit={handleCreateEvent}>
                  <input
                    type="text"
                    placeholder="Nuovo evento (es. Riunione team)"
                    value={evSummary}
                    onChange={(e) => setEvSummary(e.target.value)}
                    disabled={busy}
                  />
                  <div className="workspace-form-row">
                    <input
                      type="datetime-local"
                      value={evStart}
                      onChange={(e) => setEvStart(e.target.value)}
                      disabled={busy}
                    />
                    <input
                      type="text"
                      placeholder="Luogo (opzionale)"
                      value={evLocation}
                      onChange={(e) => setEvLocation(e.target.value)}
                      disabled={busy}
                    />
                    <button type="submit" className="small-btn primary-mini" disabled={busy || !evSummary.trim()}>
                      + Evento
                    </button>
                  </div>
                </form>

                <div className="workspace-items-list">
                  {loading && !overview ? (
                    <div className="storage-muted">Caricamento eventi in corso...</div>
                  ) : !overview || overview.calendar_events.length === 0 ? (
                    <div className="storage-muted">Nessun evento nei prossimi 7 giorni.</div>
                  ) : (
                    overview.calendar_events.map((ev) => (
                      <div key={`${ev.provider || "g"}-${ev.id}`} className="workspace-item-card">
                        <div className="workspace-item-head">
                          <div className="workspace-item-title-wrap">
                            {bothConnected && (
                              <span className={`workspace-provider-badge ${ev.provider === "microsoft" ? "ms" : "google"}`}>
                                {ev.provider === "microsoft" ? "Microsoft" : "Google"}
                              </span>
                            )}
                            <strong>{ev.summary}</strong>
                          </div>
                          <span className="workspace-item-time">{formatEventTime(ev.start, ev.all_day)}</span>
                        </div>
                        {(ev.location || ev.html_link) && (
                          <div className="workspace-item-meta">
                            {ev.location && <span>{ev.location}</span>}
                            {ev.html_link && (
                              <button
                                type="button"
                                className="cloud-link-btn"
                                onClick={() => getTransport().openExternalUrl?.(ev.html_link)}
                              >
                                Apri evento
                              </button>
                            )}
                          </div>
                        )}
                      </div>
                    ))
                  )}
                </div>
              </div>
            )}

            {tab === "tasks" && (
              <div className="workspace-tab-pane">
                {overview?.tasks_error && (
                  <div className="workspace-inline-err">{overview.tasks_error}</div>
                )}
                <form className="workspace-form-row" onSubmit={handleCreateTask}>
                  <input
                    type="text"
                    placeholder="Nuova attività (Tasks / Microsoft To Do)..."
                    value={taskTitle}
                    onChange={(e) => setTaskTitle(e.target.value)}
                    disabled={busy}
                  />
                  <input
                    type="date"
                    value={taskDue}
                    onChange={(e) => setTaskDue(e.target.value)}
                    disabled={busy}
                    title="Scadenza opzionale"
                  />
                  <button type="submit" className="small-btn primary-mini" disabled={busy || !taskTitle.trim()}>
                    + Attività
                  </button>
                </form>

                <div className="workspace-items-list">
                  {!overview || overview.tasks.length === 0 ? (
                    <div className="storage-muted">Nessuna attività aperta al momento.</div>
                  ) : (
                    overview.tasks.map((t) => (
                      <div
                        key={`${t.provider || "g"}-${t.id}`}
                        className={`workspace-item-card workspace-task-row${t.completed ? " done" : ""}`}
                      >
                        <button
                          type="button"
                          className={`small-btn workspace-task-check${t.completed ? " checked" : ""}`}
                          disabled={busy}
                          title={t.completed ? "Riapri attività" : "Completa attività"}
                          onClick={() => handleToggleTask(t)}
                        >
                          <IconCheck />
                        </button>
                        <div className="workspace-task-info">
                          <div className="workspace-item-title-wrap">
                            {bothConnected && (
                              <span className={`workspace-provider-badge ${t.provider === "microsoft" ? "ms" : "google"}`}>
                                {t.provider === "microsoft" ? "To Do" : "Google"}
                              </span>
                            )}
                            <strong>{t.title}</strong>
                          </div>
                          {t.due && <small>Scadenza: {t.due.slice(0, 10)}</small>}
                        </div>
                      </div>
                    ))
                  )}
                </div>
              </div>
            )}

            {tab === "gmail" && (
              <div className="workspace-tab-pane">
                {overview?.gmail_error && (
                  <div className="workspace-inline-err">{overview.gmail_error}</div>
                )}
                {overview?.gmail_available !== false && (
                  <form className="workspace-form-grid" onSubmit={handleCreateDraft}>
                    <div className="workspace-form-row">
                      <input
                        type="email"
                        placeholder="Destinatario (es. nome@dominio.it)"
                        value={draftTo}
                        onChange={(e) => setDraftTo(e.target.value)}
                        disabled={busy}
                      />
                      <input
                        type="text"
                        placeholder="Oggetto bozza..."
                        value={draftSubject}
                        onChange={(e) => setDraftSubject(e.target.value)}
                        disabled={busy}
                      />
                    </div>
                    <div className="workspace-form-row">
                      <input
                        type="text"
                        placeholder="Testo della bozza (salvata nelle Bozze senza invio automatico)..."
                        value={draftBody}
                        onChange={(e) => setDraftBody(e.target.value)}
                        disabled={busy}
                      />
                      <button
                        type="submit"
                        className="small-btn primary-mini"
                        disabled={busy || !draftTo.trim() || !draftSubject.trim()}
                      >
                        Salva bozza
                      </button>
                    </div>
                  </form>
                )}

                <div className="workspace-items-list">
                  {!overview || overview.recent_emails.length === 0 ? (
                    <div className="storage-muted">Nessuna email recente disponibile.</div>
                  ) : (
                    overview.recent_emails.map((mail) => (
                      <div key={`${mail.provider || "g"}-${mail.id}`} className={`workspace-item-card${mail.unread ? " unread" : ""}`}>
                        <div className="workspace-item-head">
                          <div className="workspace-item-title-wrap">
                            {mail.provider && (
                              <span className={`workspace-provider-badge ${mail.provider === "microsoft" ? "ms" : "google"}`}>
                                {mail.provider === "microsoft" ? "Outlook" : "Gmail"}
                              </span>
                            )}
                            <strong>{mail.subject}</strong>
                          </div>
                          {mail.unread && <span className="workspace-unread-pill">Non letta</span>}
                        </div>
                        <div className="workspace-item-meta">
                          <span>{mail.from}</span>
                        </div>
                        {mail.snippet && <p className="workspace-mail-snippet">{mail.snippet}</p>}
                      </div>
                    ))
                  )}
                </div>
              </div>
            )}
          </>
        )}
      </div>
    </DraggableModal>
  );
}

// ============================================================================
// 3. Definizione Plugin
// ============================================================================

export const workspacePlugin: AtlasPluginDefinition = {
  id: "workspace",
  title: "Workspace",
  description: "Calendario, Attività ed Email (Google & Microsoft)",
  slot: "modal",
  order: 25,
  showInWidgetsMenu: true,
  icon: <IconCalendar />,
  render: WorkspaceModalPlugin,
};
