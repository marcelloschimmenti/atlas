/**
 * ATLAS HUD Plugin - Modale Briefing Mattutino, Alert Proattivi & Abitudini (`PROACTIVE`)
 *
 * Mostra il Briefing giornaliero (meteo, agenda, attività, email e appunti),
 * gli alert proattivi attivi con azione 1-click in chat, lo stato delle notifiche
 * OS native (Windows / macOS / Linux / Android / PWA), le preferenze con fascia
 * silenziosa e le abitudini apprese localmente sul dispositivo.
 */

import { useEffect, useMemo, useState } from "react";
import { useAtlasPluginData } from "../../core/atlasContext";
import {
  exportBriefingPdfReport,
  exportTimelinePdfReport,
  type TimelinePdfEntry,
} from "../../core/reportExport";
import { getTransport } from "../../core/transport";
import {
  dispatchNativeNotification,
  getNativeNotificationStatus,
  requestNativeNotificationPermission,
  type NativeNotifPermissionStatus,
} from "../../core/nativeNotifications";
import type { AtlasPluginDefinition, PluginRenderProps } from "../../core/pluginRegistry";
import type { ProactivePreferences, RoutinesFocusOverview } from "../../core/types";
import { DraggableModal } from "../components/DraggableModal";
import { IconSparkles, IconSpeaker } from "../icons";

// ============================================================================
// 1. Helper Formattazione Orari & Etichette Permessi OS
// ============================================================================

const HOUR_OPTIONS = Array.from({ length: 24 }, (_, h) => h);
const BRIEFING_HOURS = [5, 6, 7, 8, 9, 10, 11, 12];
const LEAD_MINUTE_OPTIONS = [15, 30, 45, 60, 90, 120];
const BRIEFING_REFRESH_OPTIONS = [
  { value: 0, label: "Solo manuale" },
  { value: 15, label: "Ogni 15 minuti" },
  { value: 30, label: "Ogni 30 minuti" },
  { value: 60, label: "Ogni ora" },
  { value: 120, label: "Ogni 2 ore" },
];

function formatHour(h: number): string {
  return `${String(((h % 24) + 24) % 24).padStart(2, "0")}:00`;
}

function formatLocalTime(iso?: string): string {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  return d.toLocaleTimeString("it-IT", { hour: "2-digit", minute: "2-digit" });
}

function describeNotifStatus(status: NativeNotifPermissionStatus): string {
  if (status === "native") return "Canale nativo Desktop attivo";
  if (status === "granted") return "Permesso concesso su questo dispositivo";
  if (status === "denied") return "Permesso negato dal sistema/browser";
  if (status === "prompt") return "In attesa di attivazione utente";
  return "Non supportato in questo runtime";
}

// ============================================================================
// 2. Componente Modale Briefing & Proattività
// ============================================================================

function ProactiveModalPlugin({ isOpen, onClose }: PluginRenderProps) {
  const {
    proactiveState,
    proactiveBusy,
    refreshProactive,
    saveProactivePrefs,
    dismissProactiveAlert,
    resetProactiveHabits,
    askAtlasPrompt,
    speakText,
    weather,
  } = useAtlasPluginData();

  const [permStatus, setPermStatus] = useState<NativeNotifPermissionStatus>(() =>
    getNativeNotificationStatus(),
  );
  const [notifFeedback, setNotifFeedback] = useState("");
  const [priorityDraft, setPriorityDraft] = useState("");
  const [routinesOverview, setRoutinesOverview] = useState<RoutinesFocusOverview | null>(null);

  useEffect(() => {
    if (!isOpen) return;
    setNotifFeedback("");
    setPermStatus(getNativeNotificationStatus());
    void refreshProactive(false);
    void getTransport()
      .getRoutinesFocusOverview()
      .then(setRoutinesOverview)
      .catch(() => {});
  }, [isOpen, refreshProactive]);

  useEffect(() => {
    setPriorityDraft(proactiveState?.prefs?.priority_senders ?? "");
  }, [proactiveState?.prefs?.priority_senders]);

  if (!isOpen) return null;

  const prefs: ProactivePreferences = proactiveState?.prefs ?? {
    enabled: true,
    native_notifications: true,
    morning_briefing_enabled: true,
    morning_briefing_hour: 8,
    calendar_weather_alerts: true,
    calendar_lead_minutes: 45,
    quiet_hours_start: 22,
    quiet_hours_end: 7,
    battery_alerts: true,
    urgent_email_alerts: true,
    priority_senders: "",
    briefing_refresh_minutes: 30,
  };
  const refreshMinutes = prefs.briefing_refresh_minutes ?? 30;
  const habits = proactiveState?.habits;
  const alerts = proactiveState?.alerts ?? [];
  const briefing = proactiveState?.briefing ?? null;

  const timelineItems = useMemo<TimelinePdfEntry[]>(() => {
    const items: TimelinePdfEntry[] = [];
    const nowTime = new Date().toLocaleTimeString("it-IT", { hour: "2-digit", minute: "2-digit" });

    if (briefing) {
      items.push({
        time: formatLocalTime(briefing.generated_at) || `${String(prefs.morning_briefing_hour).padStart(2, "0")}:00`,
        category: "Briefing",
        title: briefing.greeting,
        detail: `${briefing.events_count} eventi · ${briefing.tasks_count} attività · ${briefing.unread_emails_count} email non lette`,
      });
    }
    if (weather?.ok) {
      items.push({
        time: nowTime,
        category: "Meteo",
        title: `${weather.citta}: ${weather.temp_c}°C`,
        detail: `${weather.desc} · Umidità ${weather.humidity}% · Vento ${weather.wind_kmph} km/h`,
      });
    }
    if (routinesOverview?.focus?.active) {
      items.push({
        time: nowTime,
        category: "Focus",
        title: `Sessione "${routinesOverview.focus.label}" attiva`,
        detail: `${Math.ceil(routinesOverview.focus.remaining_seconds / 60)} min rimanenti`,
      });
    }
    const todayIdx = (new Date().getDay() + 6) % 7;
    for (const r of routinesOverview?.routines ?? []) {
      if (!r.enabled || !r.trigger.time_hhmm) continue;
      if (r.trigger.days_of_week.length > 0 && !r.trigger.days_of_week.includes(todayIdx)) continue;
      items.push({
        time: r.trigger.time_hhmm,
        category: "Routine",
        title: r.name,
        detail: r.description || `${r.actions.length} azioni configurate`,
      });
    }
    for (const a of alerts) {
      items.push({
        time: nowTime,
        category: a.severity === "warning" ? "Alert" : "Promemoria",
        title: a.title,
        detail: a.body,
      });
    }
    return items.sort((a, b) => a.time.localeCompare(b.time));
  }, [briefing, weather, routinesOverview, alerts, prefs.morning_briefing_hour]);

  const updatePref = (patch: Partial<ProactivePreferences>) => {
    void saveProactivePrefs({ ...prefs, ...patch });
  };

  const handleRequestPerm = async () => {
    const next = await requestNativeNotificationPermission();
    setPermStatus(next);
    if (next === "granted" || next === "native") {
      setNotifFeedback("Notifiche OS abilitate correttamente.");
    } else if (next === "denied") {
      setNotifFeedback("Permesso notifiche negato: verifica le impostazioni del sistema o browser.");
    }
  };

  const handleTestNotification = async () => {
    setNotifFeedback("");
    if (permStatus === "prompt") {
      const granted = await requestNativeNotificationPermission();
      setPermStatus(granted);
      if (granted === "denied") {
        setNotifFeedback("Permesso notifiche negato: impossibile inviare la notifica di test.");
        return;
      }
    }
    const sent = await dispatchNativeNotification(
      "ATLAS · Notifica di Test",
      briefing?.weather_summary
        ? `Sistema proattivo operativo (${briefing.weather_summary}).`
        : "Il motore proattivo e le notifiche native di ATLAS sono operativi.",
      "atlas-test-notif",
    );
    setNotifFeedback(
      sent
        ? "Notifica nativa inviata al sistema operativo."
        : "Notifica non inviabile su questo ambiente (controlla i permessi).",
    );
  };

  return (
    <DraggableModal
      id="proactive-modal"
      isOpen={isOpen}
      onClose={onClose}
      cardClassName="modal-card system-modal-wide proactive-modal-card"
      title={
        <span className="card-title-ico">
          <IconSparkles />
          <span>ATTIVITÀ</span>
        </span>
      }
      headerActions={
        <button
          type="button"
          className="small-btn"
          disabled={proactiveBusy}
          onClick={() => void refreshProactive(true)}
          title="Aggiorna ora il briefing e rivaluta gli alert"
        >
          {proactiveBusy ? "Analisi..." : "Aggiorna"}
        </button>
      }
    >
      <div className="modal-body system-modal-scroll proactive-modal-body">
        {proactiveState?.quiet_hours_active && (
          <div className="proactive-quiet-pill">
            Ore silenziose attive ({formatHour(prefs.quiet_hours_start)} – {formatHour(prefs.quiet_hours_end)}): le notifiche automatiche sono sospese.
          </div>
        )}

        {/* 1. Briefing Mattutino */}
        <section className="storage-section proactive-briefing-card">
          <div className="storage-row-between proactive-briefing-head">
            <span className="storage-section-title">BRIEFING DEL GIORNO</span>
            {briefing ? (
              <div className="proactive-actions-inline">
                <button
                  type="button"
                  className="small-btn"
                  title="Leggi ad alta voce il Briefing"
                  onClick={() => {
                    const script =
                      briefing.spoken_script ||
                      `${briefing.greeting}. ${briefing.weather_summary}. ${briefing.highlights.join(". ")}`;
                    speakText(script);
                  }}
                >
                  <IconSpeaker /> Ascolta Briefing
                </button>
                <button
                  type="button"
                  className="small-btn"
                  title="Esporta Briefing in PDF"
                  onClick={() => exportBriefingPdfReport(briefing, alerts, weather)}
                >
                  PDF
                </button>
                <button
                  type="button"
                  className="small-btn"
                  onClick={() => {
                    askAtlasPrompt(briefing.chat_prompt);
                    onClose();
                  }}
                >
                  Approfondisci in Chat
                </button>
              </div>
            ) : (
              <div className="proactive-actions-inline">
                <button
                  type="button"
                  className="small-btn primary-mini"
                  disabled={proactiveBusy}
                  onClick={() => void refreshProactive(true)}
                >
                  Genera Briefing Ora
                </button>
              </div>
            )}
          </div>

          {briefing ? (
            <>
              <div className="proactive-briefing-greeting">{briefing.greeting}</div>
              <div className="proactive-briefing-meta storage-muted">
                {formatLocalTime(briefing.generated_at)
                  ? `Aggiornato alle ${formatLocalTime(briefing.generated_at)}`
                  : "Briefing odierno"}
                {refreshMinutes > 0
                  ? ` · Aggiornamento automatico ogni ${refreshMinutes} min`
                  : " · Solo manuale (tasto Aggiorna)"}
              </div>
              <div className="proactive-briefing-stats">
                <span className="proactive-chip">Agenda: {briefing.events_count}</span>
                <span className="proactive-chip">Attività: {briefing.tasks_count}</span>
                <span className="proactive-chip">Email non lette: {briefing.unread_emails_count}</span>
                {(briefing.urgent_emails_count ?? 0) > 0 && (
                  <span className="proactive-chip is-warning">
                    Email urgenti: {briefing.urgent_emails_count}
                  </span>
                )}
                <span className="proactive-chip">Appunti: {briefing.notes_count}</span>
              </div>
              {(briefing.weather_agenda_advice?.length ?? 0) > 0 && (
                <div className="proactive-advice-box">
                  {briefing.weather_agenda_advice?.map((adv, idx) => (
                    <div key={`${idx}-${adv.slice(0, 12)}`}>{adv}</div>
                  ))}
                </div>
              )}
              {(briefing.urgent_emails?.length ?? 0) > 0 && (
                <div className="proactive-urgent-box">
                  <div className="proactive-urgent-title">Email prioritarie rilevate localmente</div>
                  {briefing.urgent_emails?.map((em, idx) => (
                    <div key={`${em.from}-${idx}`} className="proactive-urgent-item">
                      <strong>{em.from}</strong> — {em.subject}{" "}
                      <span className="storage-muted">({em.reason})</span>
                    </div>
                  ))}
                </div>
              )}
              <ul className="proactive-highlights-list">
                {briefing.highlights.map((h, i) => (
                  <li key={`${i}-${h.slice(0, 12)}`}>{h}</li>
                ))}
              </ul>
            </>
          ) : (
            <p className="storage-muted">
              Nessun briefing generato oggi. Premi &quot;Genera Briefing Ora&quot; per sintetizzare meteo, calendario, attività ed email.
            </p>
          )}
        </section>

        {/* 2. Alert Proattivi Attivi */}
        <section className="storage-section">
          <div className="storage-row-between">
            <span className="storage-section-title">ALERT PROATTIVI ATTIVI ({alerts.length})</span>
            {alerts.length > 0 && (
              <span className="storage-muted">Deduplicati per giornata ed evento</span>
            )}
          </div>
          {alerts.length === 0 ? (
            <p className="storage-muted">
              Nessun avviso urgente in sospeso. ATLAS controlla automaticamente meteo prima degli eventi, scadenze e batteria.
            </p>
          ) : (
            <div className="proactive-alerts-list">
              {alerts.map((alert) => (
                <div
                  key={alert.id}
                  className={`proactive-alert-item${alert.severity === "warning" ? " is-warning" : ""}`}
                >
                  <div className="proactive-alert-head">
                    <strong>{alert.title}</strong>
                    <span className="proactive-chip">{alert.kind.replace("_", " ")}</span>
                  </div>
                  <p className="proactive-alert-body">{alert.body}</p>
                  <div className="proactive-actions-inline">
                    {alert.action_prompt && (
                      <button
                        type="button"
                        className="small-btn primary-mini"
                        onClick={() => {
                          askAtlasPrompt(alert.action_prompt);
                          onClose();
                        }}
                      >
                        Chiedi ad ATLAS
                      </button>
                    )}
                    <button
                      type="button"
                      className="small-btn"
                      onClick={() => void dismissProactiveAlert(alert.id)}
                    >
                      Chiudi
                    </button>
                  </div>
                </div>
              ))}
            </div>
          )}
        </section>

        {/* 2b. Timeline Giornaliera Unificata (Fase 25) */}
        <section className="storage-section" id="daily-timeline-section">
          <div className="storage-row-between">
            <span className="storage-section-title">
              TIMELINE DI OGGI ({timelineItems.length})
            </span>
            <button
              type="button"
              className="small-btn"
              onClick={() =>
                exportTimelinePdfReport(
                  timelineItems,
                  new Date().toLocaleDateString("it-IT"),
                )
              }
            >
              Esporta Timeline PDF
            </button>
          </div>
          {timelineItems.length === 0 ? (
            <p className="storage-muted">Nessun elemento registrato nella timeline di oggi.</p>
          ) : (
            <div className="timeline-list">
              {timelineItems.map((it, idx) => (
                <div key={`${it.time}-${it.category}-${idx}`} className="timeline-item">
                  <span className="timeline-time">{it.time}</span>
                  <span className={`timeline-dot cat-${it.category.toLowerCase()}`} aria-hidden="true" />
                  <div className="timeline-body">
                    <div className="timeline-head">
                      <strong>{it.title}</strong>
                      <span className="proactive-chip">{it.category}</span>
                    </div>
                    <div className="storage-muted">{it.detail}</div>
                  </div>
                </div>
              ))}
            </div>
          )}
        </section>

        {/* 3. Notifiche OS Native */}
        <section className="storage-section">
          <div className="storage-row-between">
            <span className="storage-section-title">NOTIFICHE OS NATIVE</span>
            <span className="proactive-chip">{describeNotifStatus(permStatus)}</span>
          </div>
          <div className="proactive-actions-inline">
            {(permStatus === "prompt" || permStatus === "denied") && (
              <button type="button" className="small-btn primary-mini" onClick={() => void handleRequestPerm()}>
                Attiva Notifiche OS
              </button>
            )}
            <button type="button" className="small-btn" onClick={() => void handleTestNotification()}>
              Invia Notifica di Test
            </button>
          </div>
          {notifFeedback && <div className="storage-muted">{notifFeedback}</div>}
        </section>

        {/* 4. Preferenze & Ore Silenziose */}
        <section className="storage-section">
          <span className="storage-section-title">PREFERENZE &amp; ORE SILENZIOSE</span>
          <div className="proactive-prefs-grid">
            <label className="storage-check-label">
              <input
                type="checkbox"
                checked={prefs.enabled}
                onChange={(e) => updatePref({ enabled: e.target.checked })}
              />
              Motore proattivo attivo
            </label>
            <label className="storage-check-label">
              <input
                type="checkbox"
                checked={prefs.native_notifications}
                onChange={(e) => updatePref({ native_notifications: e.target.checked })}
              />
              Invia notifiche OS native
            </label>
            <label className="storage-check-label">
              <input
                type="checkbox"
                checked={prefs.morning_briefing_enabled}
                onChange={(e) => updatePref({ morning_briefing_enabled: e.target.checked })}
              />
              Briefing mattutino automatico
            </label>
            <label className="storage-check-label">
              <input
                type="checkbox"
                checked={prefs.calendar_weather_alerts}
                onChange={(e) => updatePref({ calendar_weather_alerts: e.target.checked })}
              />
              Alert meteo prima degli eventi
            </label>
            <label className="storage-check-label">
              <input
                type="checkbox"
                checked={prefs.battery_alerts}
                onChange={(e) => updatePref({ battery_alerts: e.target.checked })}
              />
              Avviso batteria scarica (&le; 18%)
            </label>
            <label className="storage-check-label">
              <input
                type="checkbox"
                checked={prefs.urgent_email_alerts !== false}
                onChange={(e) => updatePref({ urgent_email_alerts: e.target.checked })}
              />
              Avvisi email urgenti (classificazione locale)
            </label>
          </div>
          <div className="proactive-priority-row">
            <label className="proactive-select-field" style={{ flex: 1 }}>
              <span>Mittenti prioritari (separati da virgola)</span>
              <input
                type="text"
                className="storage-input"
                placeholder="es. boss@azienda.it, banca, noreply@pec..."
                value={priorityDraft}
                onChange={(e) => setPriorityDraft(e.target.value)}
                onBlur={() => {
                  updatePref({ priority_senders: priorityDraft.trim() });
                }}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    e.preventDefault();
                    updatePref({ priority_senders: priorityDraft.trim() });
                  }
                }}
              />
            </label>
          </div>

          <div className="proactive-selects-grid">
            <label className="proactive-select-field">
              <span>Aggiornamento automatico</span>
              <select
                value={refreshMinutes}
                onChange={(e) => updatePref({ briefing_refresh_minutes: Number(e.target.value) })}
              >
                {BRIEFING_REFRESH_OPTIONS.map((opt) => (
                  <option key={opt.value} value={opt.value}>
                    {opt.label}
                  </option>
                ))}
              </select>
            </label>
            <label className="proactive-select-field">
              <span>Ora Briefing</span>
              <select
                value={prefs.morning_briefing_hour}
                onChange={(e) => updatePref({ morning_briefing_hour: Number(e.target.value) })}
              >
                {BRIEFING_HOURS.map((h) => (
                  <option key={h} value={h}>
                    {formatHour(h)}
                  </option>
                ))}
              </select>
            </label>
            <label className="proactive-select-field">
              <span>Anticipo Eventi</span>
              <select
                value={prefs.calendar_lead_minutes}
                onChange={(e) => updatePref({ calendar_lead_minutes: Number(e.target.value) })}
              >
                {LEAD_MINUTE_OPTIONS.map((m) => (
                  <option key={m} value={m}>
                    {m} min prima
                  </option>
                ))}
              </select>
            </label>
            <label className="proactive-select-field">
              <span>Silenzioso dalle</span>
              <select
                value={prefs.quiet_hours_start}
                onChange={(e) => updatePref({ quiet_hours_start: Number(e.target.value) })}
              >
                {HOUR_OPTIONS.map((h) => (
                  <option key={h} value={h}>
                    {formatHour(h)}
                  </option>
                ))}
              </select>
            </label>
            <label className="proactive-select-field">
              <span>fino alle</span>
              <select
                value={prefs.quiet_hours_end}
                onChange={(e) => updatePref({ quiet_hours_end: Number(e.target.value) })}
              >
                {HOUR_OPTIONS.map((h) => (
                  <option key={h} value={h}>
                    {formatHour(h)}
                  </option>
                ))}
              </select>
            </label>
          </div>
        </section>

        {/* 5. Abitudini Rilevate Localmente */}
        <section className="storage-section">
          <div className="storage-row-between">
            <span className="storage-section-title">ABITUDINI APPRESE (100% LOCALE)</span>
            <button
              type="button"
              className="small-btn"
              disabled={!habits || habits.total_interactions === 0}
              onClick={() => void resetProactiveHabits()}
            >
              Azzera Abitudini
            </button>
          </div>
          <div className="storage-stats-grid">
            <div className="storage-stat-item">
              <span className="storage-stat-lbl">Interazioni analizzate</span>
              <strong className="storage-stat-val">{habits?.total_interactions ?? 0}</strong>
            </div>
            <div className="storage-stat-item">
              <span className="storage-stat-lbl">Fascia più attiva</span>
              <strong className="storage-stat-val">
                {habits?.typical_active_window || "In fase di apprendimento"}
              </strong>
            </div>
          </div>
          {habits && habits.top_topics.length > 0 && (
            <div className="proactive-tags-row">
              <span className="storage-muted">Temi frequenti:</span>
              {habits.top_topics.map((t) => (
                <span key={t} className="proactive-chip">
                  {t}
                </span>
              ))}
            </div>
          )}
          {habits && habits.favorite_cities.length > 0 && (
            <div className="proactive-tags-row">
              <span className="storage-muted">Città consultate:</span>
              {habits.favorite_cities.map((c) => (
                <span key={c} className="proactive-chip">
                  {c}
                </span>
              ))}
            </div>
          )}
        </section>
      </div>
    </DraggableModal>
  );
}

// ============================================================================
// 3. Definizione Plugin Esportata
// ============================================================================

export const proactivePlugin: AtlasPluginDefinition = {
  id: "proactive",
  title: "Attività",
  description: "Attività, Briefing del giorno, alert meteo/calendario e notifiche OS native.",
  slot: "modal",
  order: 25,
  showInWidgetsMenu: true,
  icon: <IconSparkles />,
  render: ProactiveModalPlugin,
};
