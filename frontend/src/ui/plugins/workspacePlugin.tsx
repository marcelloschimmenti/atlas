/**
 * ATLAS HUD Plugin - Modale Google Workspace (`WORKSPACE`)
 *
 * Mostra eventi Google Calendar (prossimi 7 giorni), attività Google Tasks e
 * ultime email Gmail dell'account collegato via OAuth 2.0 (flusso Browser PKCE),
 * consentendo creazione rapida di eventi, attività e bozze email (mai invio diretto).
 */

import { useCallback, useEffect, useState, type FormEvent } from "react";
import { useAtlasPluginData } from "../../core/atlasContext";
import type { AtlasPluginDefinition, PluginRenderProps } from "../../core/pluginRegistry";
import { getTransport } from "../../core/transport";
import type {
  CloudDocumentItem,
  CloudDocumentReadResult,
  CloudProviderId,
  GoogleTaskItem,
  OpenStandardsOverview,
  PendingAction,
  WorkspaceOverview,
} from "../../core/types";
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
  const { addFact, askAtlasPrompt } = useAtlasPluginData();
  const [tab, setTab] = useState<"calendar" | "tasks" | "gmail" | "docs" | "open">("calendar");
  const [overview, setOverview] = useState<WorkspaceOverview | null>(null);
  const [openOverview, setOpenOverview] = useState<OpenStandardsOverview | null>(null);
  const [openName, setOpenName] = useState("");
  const [openKind, setOpenKind] = useState<"caldav_ics" | "carddav" | "rss_atom" | "imap_smtp">("caldav_ics");
  const [openEndpoint, setOpenEndpoint] = useState("");
  const [openSmtpEndpoint, setOpenSmtpEndpoint] = useState("");
  const [openUser, setOpenUser] = useState("");
  const [openPwd, setOpenPwd] = useState("");
  const [openBusy, setOpenBusy] = useState(false);
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState(false);
  const [feedback, setFeedback] = useState("");
  const [feedbackKind, setFeedbackKind] = useState<"ok" | "err" | "info">("info");

  // Ricerca e lettura documenti cloud (Fase 8)
  const [docQuery, setDocQuery] = useState("");
  const [docProviderFilter, setDocProviderFilter] = useState<"all" | "google" | "microsoft">("all");
  const [docs, setDocs] = useState<CloudDocumentItem[]>([]);
  const [docsLoading, setDocsLoading] = useState(false);
  const [docsError, setDocsError] = useState("");
  const [openedDoc, setOpenedDoc] = useState<CloudDocumentReadResult | null>(null);
  const [readingDocId, setReadingDocId] = useState("");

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

  const loadOpenStandards = useCallback(async () => {
    setOpenBusy(true);
    try {
      setOpenOverview(await getTransport().syncOpenStandards());
    } catch {
      // Ignora se non ancora disponibile
    } finally {
      setOpenBusy(false);
    }
  }, []);

  useEffect(() => {
    if (isOpen) {
      setFeedback("");
      void loadOverview();
      void loadOpenStandards();
    }
  }, [isOpen, loadOverview, loadOpenStandards]);

  const loadDocuments = useCallback(
    async (q = docQuery, prov = docProviderFilter) => {
      setDocsLoading(true);
      setDocsError("");
      try {
        const res = await getTransport().searchCloudDocuments(q, prov, 25);
        setDocs(res.documents);
        const errs = [
          res.google_error ? `Google: ${res.google_error}` : "",
          res.microsoft_error ? `Microsoft: ${res.microsoft_error}` : "",
        ].filter(Boolean);
        if (errs.length > 0) setDocsError(errs.join(" · "));
      } catch (err) {
        setDocsError(err instanceof Error ? err.message : "Errore ricerca documenti cloud.");
      } finally {
        setDocsLoading(false);
      }
    },
    [docQuery, docProviderFilter],
  );

  useEffect(() => {
    if (isOpen && tab === "docs" && docs.length === 0 && !docsLoading) {
      void loadDocuments("", docProviderFilter);
    }
  }, [isOpen, tab, docs.length, docsLoading, loadDocuments, docProviderFilter]);

  const handleOpenCloudDoc = async (item: CloudDocumentItem, summarize: boolean) => {
    if (readingDocId) return;
    setReadingDocId(item.id);
    setDocsError("");
    setFeedbackKind("info");
    setFeedback(
      summarize
        ? `Scaricamento e riassunto AI di "${item.name}"...`
        : `Lettura di "${item.name}"...`,
    );
    try {
      const res = await getTransport().readCloudDocument(
        item.provider,
        item.id,
        item.name,
        item.mime_type,
        summarize,
      );
      setOpenedDoc(res);
      setFeedbackKind("ok");
      setFeedback(res.message);
    } catch (err) {
      setFeedbackKind("err");
      setFeedback(
        typeof err === "string" && err.trim()
          ? err.trim()
          : err instanceof Error
            ? err.message
            : "Impossibile leggere il documento cloud.",
      );
    } finally {
      setReadingDocId("");
    }
  };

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

  const handleAddOpenAccount = async (e: FormEvent) => {
    e.preventDefault();
    if (!openName.trim() || !openEndpoint.trim()) return;
    setOpenBusy(true);
    try {
      await getTransport().upsertOpenAccount({
        id: null,
        name: openName.trim(),
        kind: openKind,
        endpoint: openEndpoint.trim(),
        smtp_endpoint: openSmtpEndpoint.trim(),
        username: openUser.trim(),
        password: openPwd.trim() || null,
        enabled: true,
      });
      setOpenName("");
      setOpenEndpoint("");
      setOpenSmtpEndpoint("");
      setOpenUser("");
      setOpenPwd("");
      await loadOpenStandards();
      setFeedbackKind("ok");
      setFeedback("Sorgente standard aperto salvata (credenziali cifrate nel Vault).");
    } catch (err) {
      setFeedbackKind("err");
      setFeedback(err instanceof Error ? err.message : "Errore configurazione sorgente aperta.");
    } finally {
      setOpenBusy(false);
    }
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
          WORKSPACE
        </span>
      }
      headerActions={
        <button
          type="button"
          className="small-btn"
          disabled={loading || openBusy}
          onClick={() => {
            void loadOverview();
            void loadOpenStandards();
          }}
        >
          {loading || openBusy ? "..." : "Aggiorna"}
        </button>
      }
    >
      <div className="workspace-modal-body">
        {overview && !isAnyConnected && tab !== "open" ? (
          <div className="workspace-disconnected-box">
            <strong>Nessun account cloud collegato</strong>
            <p className="notes-hint">
              Per abilitare Calendario, Attività/To Do ed Email cloud apri{" "}
              <strong>Widget → Sistema → Backup</strong> e accedi con{" "}
              <strong>Google</strong> o <strong>Microsoft</strong>, oppure usa direttamente{" "}
              <strong>Standard Aperti</strong> (CalDAV/iCal, CardDAV, RSS, IMAP/SMTP).
            </p>
            <div>
              <button type="button" className="small-btn primary-mini" onClick={() => setTab("open")}>
                Apri Standard Aperti
              </button>
            </div>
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
                {isAnyConnected && (
                  <>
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
                    <button
                      type="button"
                      role="tab"
                      aria-selected={tab === "docs"}
                      className={`small-btn workspace-tab-btn${tab === "docs" ? " active" : ""}`}
                      onClick={() => setTab("docs")}
                    >
                      Documenti ({docs.length})
                    </button>
                  </>
                )}
                <button
                  type="button"
                  role="tab"
                  aria-selected={tab === "open"}
                  className={`small-btn workspace-tab-btn${tab === "open" ? " active" : ""}`}
                  onClick={() => setTab("open")}
                >
                  Standard Aperti ({openOverview?.accounts.length ?? 0})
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

            {tab === "docs" && (
              <div className="workspace-tab-pane">
                <form
                  className="workspace-docs-bar"
                  onSubmit={(e) => {
                    e.preventDefault();
                    void loadDocuments(docQuery, docProviderFilter);
                  }}
                >
                  <input
                    type="text"
                    placeholder="Cerca file su Google Drive o OneDrive..."
                    value={docQuery}
                    onChange={(e) => setDocQuery(e.target.value)}
                  />
                  {bothConnected && (
                    <select
                      className="workspace-provider-select"
                      aria-label="Filtra provider documenti"
                      value={docProviderFilter}
                      onChange={(e) => {
                        const v = e.target.value as "all" | "google" | "microsoft";
                        setDocProviderFilter(v);
                        void loadDocuments(docQuery, v);
                      }}
                    >
                      <option value="all">Tutti i cloud</option>
                      <option value="google">Google Drive</option>
                      <option value="microsoft">OneDrive</option>
                    </select>
                  )}
                  <button type="submit" className="small-btn primary-mini" disabled={docsLoading}>
                    {docsLoading ? "..." : "Cerca"}
                  </button>
                </form>

                {docsError && <div className="workspace-inline-err">{docsError}</div>}

                <div className="workspace-items-list">
                  {docsLoading && docs.length === 0 ? (
                    <div className="storage-muted">Ricerca documenti su cloud in corso...</div>
                  ) : docs.length === 0 ? (
                    <div className="storage-muted">
                      Nessun documento trovato (nota: su Google Drive senza Client ID personalizzato sono visibili i file gestiti dall&apos;app, mentre su OneDrive sono visibili i file recenti e cercabili con il filtro).
                    </div>
                  ) : (
                    docs.map((d) => (
                      <div key={`${d.provider}-${d.id}`} className="workspace-item-card">
                        <div className="workspace-item-head">
                          <div className="workspace-item-title-wrap">
                            <span className={`workspace-provider-badge ${d.provider === "microsoft" ? "ms" : "google"}`}>
                              {d.provider === "microsoft" ? "OneDrive" : "Drive"}
                            </span>
                            <strong>{d.name}</strong>
                          </div>
                          <div className="proactive-actions-inline">
                            <button
                              type="button"
                              className="small-btn"
                              disabled={readingDocId !== ""}
                              onClick={() => void handleOpenCloudDoc(d, false)}
                            >
                              {readingDocId === d.id ? "..." : "Leggi"}
                            </button>
                            <button
                              type="button"
                              className="small-btn primary-mini"
                              disabled={readingDocId !== ""}
                              onClick={() => void handleOpenCloudDoc(d, true)}
                            >
                              {readingDocId === d.id ? "..." : "Riassumi AI"}
                            </button>
                            {d.web_url && (
                              <button
                                type="button"
                                className="small-btn"
                                onClick={() => void getTransport().openExternalUrl?.(d.web_url)}
                              >
                                Apri
                              </button>
                            )}
                          </div>
                        </div>
                        <div className="workspace-item-meta">
                          <span>{d.size_bytes > 0 ? `${(d.size_bytes / 1024).toFixed(1)} KB` : "Google Workspace"}</span>
                          {d.modified_at && <span>· {formatEventTime(d.modified_at, false)}</span>}
                        </div>
                      </div>
                    ))
                  )}
                </div>

                {openedDoc && (
                  <div className="workspace-doc-viewer">
                    <div className="storage-row-between">
                      <strong>{openedDoc.name}</strong>
                      <div className="proactive-actions-inline">
                        <button
                          type="button"
                          className="small-btn"
                          onClick={() => {
                            const noteBody = openedDoc.summary
                              ? `[Doc ${openedDoc.name}] ${openedDoc.summary.slice(0, 260)}`
                              : `[Doc ${openedDoc.name}] ${openedDoc.content.slice(0, 260)}`;
                            void addFact(noteBody);
                            setFeedbackKind("ok");
                            setFeedback("Estratto salvato negli Appunti della chat attiva.");
                          }}
                        >
                          Salva negli Appunti
                        </button>
                        <button
                          type="button"
                          className="small-btn primary-mini"
                          onClick={() => {
                            askAtlasPrompt(
                              `Analizza e riassumi questo documento (${openedDoc.name}, ID ${openedDoc.provider}|${openedDoc.id}): usa [AZIONE:CLOUD_LEGGI:${openedDoc.provider}|${openedDoc.id}].`,
                            );
                            onClose();
                          }}
                        >
                          Approfondisci in Chat
                        </button>
                        <button type="button" className="small-btn" onClick={() => setOpenedDoc(null)}>
                          Chiudi
                        </button>
                      </div>
                    </div>
                    {openedDoc.summary && (
                      <div className="proactive-advice-box">
                        <strong>Riassunto AI:</strong>
                        <div>{openedDoc.summary}</div>
                      </div>
                    )}
                    <pre className="workspace-doc-pre">{openedDoc.content}</pre>
                  </div>
                )}
              </div>
            )}

            {tab === "open" && (
              <div className="workspace-tab-pane">
                <form className="workspace-form-grid" onSubmit={(e) => void handleAddOpenAccount(e)}>
                  <div className="workspace-form-row">
                    <input
                      type="text"
                      placeholder="Nome sorgente (es. Nextcloud, Feed Tech, Proton Bridge)"
                      value={openName}
                      onChange={(e) => setOpenName(e.target.value)}
                    />
                    <select
                      value={openKind}
                      onChange={(e) =>
                        setOpenKind(
                          e.target.value as "caldav_ics" | "carddav" | "rss_atom" | "imap_smtp",
                        )
                      }
                    >
                      <option value="caldav_ics">CalDAV / Feed iCal (.ics)</option>
                      <option value="carddav">CardDAV / Rubrica (.vcf)</option>
                      <option value="rss_atom">Feed RSS / Atom</option>
                      <option value="imap_smtp">IMAP / SMTP (Bridge / LAN)</option>
                    </select>
                  </div>
                  <div className="workspace-form-row">
                    <input
                      type="text"
                      placeholder={
                        openKind === "imap_smtp"
                          ? "Host:porta IMAP (es. 127.0.0.1:1143)"
                          : "URL feed .ics / CalDAV / CardDAV / RSS"
                      }
                      value={openEndpoint}
                      onChange={(e) => setOpenEndpoint(e.target.value)}
                    />
                    {openKind === "imap_smtp" && (
                      <input
                        type="text"
                        placeholder="Host:porta SMTP (opz. es. 127.0.0.1:1025)"
                        value={openSmtpEndpoint}
                        onChange={(e) => setOpenSmtpEndpoint(e.target.value)}
                      />
                    )}
                  </div>
                  {openKind !== "rss_atom" && (
                    <div className="workspace-form-row">
                      <input
                        type="text"
                        placeholder="Utente / Email (opz.)"
                        value={openUser}
                        onChange={(e) => setOpenUser(e.target.value)}
                      />
                      <input
                        type="password"
                        placeholder="App Password / Token (cifrato nel Vault)"
                        value={openPwd}
                        onChange={(e) => setOpenPwd(e.target.value)}
                      />
                    </div>
                  )}
                  <div>
                    <button
                      type="submit"
                      className="small-btn primary-mini"
                      disabled={openBusy || !openName.trim() || !openEndpoint.trim()}
                    >
                      Salva &amp; Sincronizza Sorgente
                    </button>
                  </div>
                </form>

                {openOverview?.status_message && (
                  <div className="notes-hint">{openOverview.status_message}</div>
                )}

                {(openOverview?.accounts || []).map((acc) => (
                  <div key={acc.id} className="device-app-row">
                    <div className="device-app-info">
                      <span className="device-app-name">
                        {acc.name} ({acc.kind})
                      </span>
                      <span className="device-app-cat">
                        {acc.endpoint}
                        {acc.last_error ? ` · Errore: ${acc.last_error}` : ""}
                      </span>
                    </div>
                    <button
                      type="button"
                      className="small-btn"
                      onClick={() =>
                        void getTransport()
                          .deleteOpenAccount(acc.id)
                          .then(() => loadOpenStandards())
                      }
                    >
                      Rimuovi
                    </button>
                  </div>
                ))}

                {(openOverview?.events || []).length > 0 && (
                  <div className="workspace-list">
                    <strong>Eventi iCal / CalDAV ({openOverview?.events.length})</strong>
                    {openOverview?.events.slice(0, 8).map((ev, i) => (
                      <div key={`${ev.uid}-${i}`} className="device-app-row">
                        <div className="device-app-info">
                          <span className="device-app-name">{ev.summary}</span>
                          <span className="device-app-cat">
                            {ev.account_name} · {ev.start}
                            {ev.location ? ` · ${ev.location}` : ""}
                          </span>
                        </div>
                      </div>
                    ))}
                  </div>
                )}

                {(openOverview?.feed_items || []).length > 0 && (
                  <div className="workspace-list">
                    <strong>Feed RSS / Atom ({openOverview?.feed_items.length})</strong>
                    {openOverview?.feed_items.slice(0, 8).map((item, i) => (
                      <div key={`${item.title}-${i}`} className="device-app-row">
                        <div className="device-app-info">
                          <span className="device-app-name">{item.title}</span>
                          <span className="device-app-cat">
                            {item.account_name}
                            {item.published ? ` · ${item.published}` : ""}
                          </span>
                        </div>
                        <button
                          type="button"
                          className="small-btn"
                          onClick={() => {
                            askAtlasPrompt(
                              `Riassumi questa notizia RSS (${item.title}):\n${item.summary}\n${item.link}`,
                            );
                            onClose();
                          }}
                        >
                          Chiedi ad ATLAS
                        </button>
                      </div>
                    ))}
                  </div>
                )}

                {(openOverview?.emails || []).length > 0 && (
                  <div className="workspace-list">
                    <strong>Email IMAP ({openOverview?.emails.length})</strong>
                    {openOverview?.emails.slice(0, 8).map((em, i) => (
                      <div key={`${em.uid}-${i}`} className="device-app-row">
                        <div className="device-app-info">
                          <span className="device-app-name">
                            {em.unseen ? "● " : ""}
                            {em.subject}
                          </span>
                          <span className="device-app-cat">
                            {em.from} · {em.date}
                          </span>
                        </div>
                      </div>
                    ))}
                  </div>
                )}

                {(openOverview?.contacts || []).length > 0 && (
                  <div className="workspace-list">
                    <strong>Contatti CardDAV ({openOverview?.contacts.length})</strong>
                    {openOverview?.contacts.slice(0, 10).map((c, i) => (
                      <div key={`${c.full_name}-${i}`} className="device-app-row">
                        <div className="device-app-info">
                          <span className="device-app-name">{c.full_name}</span>
                          <span className="device-app-cat">
                            {[c.email, c.phone, c.org].filter(Boolean).join(" · ")}
                          </span>
                        </div>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            )}
          </>
        )}
      </div>
    </DraggableModal>
  );
}

export const workspacePlugin: AtlasPluginDefinition = {
  id: "workspace",
  title: "Workspace",
  description: "Calendario, Attività, Email e Documenti Cloud (Google & Microsoft)",
  slot: "modal",
  order: 25,
  showInWidgetsMenu: true,
  icon: <IconCalendar />,
  render: WorkspaceModalPlugin,
};
