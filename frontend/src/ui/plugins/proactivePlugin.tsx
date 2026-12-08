/**
 * ATLAS HUD Plugin - Modale Briefing Mattutino, Alert Proattivi & Abitudini (`PROACTIVE`)
 *
 * Mostra il Briefing giornaliero (meteo, agenda, attività, email e appunti),
 * gli alert proattivi attivi con azione 1-click in chat, lo stato delle notifiche
 * OS native (Windows / macOS / Linux / Android / PWA), le preferenze con fascia
 * silenziosa e le abitudini apprese localmente sul dispositivo.
 */

import { useEffect, useState } from "react";
import { useAtlasPluginData } from "../../core/atlasContext";
import {
  dispatchNativeNotification,
  getNativeNotificationStatus,
  requestNativeNotificationPermission,
  type NativeNotifPermissionStatus,
} from "../../core/nativeNotifications";
import type { AtlasPluginDefinition, PluginRenderProps } from "../../core/pluginRegistry";
import type { ProactivePreferences } from "../../core/types";
import { DraggableModal } from "../components/DraggableModal";
import { IconSparkles } from "../icons";

// ============================================================================
// 1. Helper Formattazione Orari & Etichette Permessi OS
// ============================================================================

const HOUR_OPTIONS = Array.from({ length: 24 }, (_, h) => h);
const BRIEFING_HOURS = [5, 6, 7, 8, 9, 10, 11, 12];
const LEAD_MINUTE_OPTIONS = [15, 30, 45, 60, 90, 120];

function formatHour(h: number): string {
  return `${String(((h % 24) + 24) % 24).padStart(2, "0")}:00`;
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
  } = useAtlasPluginData();

  const [permStatus, setPermStatus] = useState<NativeNotifPermissionStatus>(() =>
    getNativeNotificationStatus(),
  );
  const [notifFeedback, setNotifFeedback] = useState("");

  useEffect(() => {
    if (!isOpen) return;
    setNotifFeedback("");
    setPermStatus(getNativeNotificationStatus());
    void refreshProactive(false);
  }, [isOpen, refreshProactive]);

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
  };
  const habits = proactiveState?.habits;
  const alerts = proactiveState?.alerts ?? [];
  const briefing = proactiveState?.briefing ?? null;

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
          <span>BRIEFING & PROATTIVITÀ</span>
        </span>
      }
      headerActions={
        <button
          type="button"
          className="small-btn"
          disabled={proactiveBusy}
          onClick={() => void refreshProactive(true)}
          title="Rigenera ora il briefing e rivaluta gli alert"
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
          <div className="storage-row-between">
            <span className="storage-section-title">BRIEFING DEL GIORNO</span>
            <div className="proactive-actions-inline">
              <button
                type="button"
                className="small-btn primary-mini"
                disabled={proactiveBusy}
                onClick={() => void refreshProactive(true)}
              >
                Genera Briefing Ora
              </button>
              {briefing && (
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
              )}
            </div>
          </div>

          {briefing ? (
            <>
              <div className="proactive-briefing-greeting">{briefing.greeting}</div>
              <div className="proactive-briefing-stats">
                <span className="proactive-chip">Agenda: {briefing.events_count}</span>
                <span className="proactive-chip">Attività: {briefing.tasks_count}</span>
                <span className="proactive-chip">Email non lette: {briefing.unread_emails_count}</span>
                <span className="proactive-chip">Appunti: {briefing.notes_count}</span>
              </div>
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
          </div>

          <div className="proactive-selects-grid">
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
  title: "Briefing & Proattività",
  description: "Briefing mattutino, alert meteo/calendario, abitudini locali e notifiche OS native.",
  slot: "modal",
  order: 25,
  showInWidgetsMenu: true,
  icon: <IconSparkles />,
  render: ProactiveModalPlugin,
};
