/**
 * ATLAS HUD Frontend - Plugin Routine Contestuali, Modalità Focus & Notifiche Intelligenti (Fase 12)
 *
 * Fornisce 3 pannelli integrati:
 * 1) Routine Contestuali multi-step (orario, geofence, evento) con editor ed esecuzione immediata;
 * 2) Modalità Focus con timer live, preset Pomodoro/Deep Work e Report Settimanale abitudini;
 * 3) Filtro Notifiche Intelligenti (Scudo Focus, parole chiave urgenti e Digest raggruppato).
 */

import { useCallback, useEffect, useState } from "react";
import { useAtlasPluginData } from "../../core/atlasContext";
import type { AtlasPluginDefinition, PluginRenderProps } from "../../core/pluginRegistry";
import { getTransport } from "../../core/transport";
import type {
  NotificationFilterConfig,
  RoutineAction,
  RoutineActionKind,
  RoutineRule,
  RoutineTriggerKind,
  RoutinesFocusOverview,
} from "../../core/types";
import { DraggableModal } from "../components/DraggableModal";
import { IconBell, IconRefresh, IconSparkles, IconTimer } from "../icons";

// ============================================================================
// 1. Costanti & Helper Formattazione
// ============================================================================

type RoutinesTab = "routines" | "focus" | "notifications";

const DAY_LABELS: Array<{ idx: number; short: string }> = [
  { idx: 0, short: "Lun" },
  { idx: 1, short: "Mar" },
  { idx: 2, short: "Mer" },
  { idx: 3, short: "Gio" },
  { idx: 4, short: "Ven" },
  { idx: 5, short: "Sab" },
  { idx: 6, short: "Dom" },
];

const ACTION_KIND_LABELS: Record<RoutineActionKind, string> = {
  set_focus: "Imposta Focus (min / stop)",
  set_notif_mode: "Filtro Notifiche (all/urgent_only/focus_shield)",
  launch_app: "Avvia App / Software",
  smarthome_scene: "Esegui Scena Domotica (ID)",
  set_brightness: "Luminosità Schermo (%)",
  chat_prompt: "Invia Prompt in Chat",
};

function formatCountdownMMSS(totalSec: number): string {
  const sec = Math.max(0, Math.floor(totalSec));
  const mm = Math.floor(sec / 60);
  const ss = sec % 60;
  return `${String(mm).padStart(2, "0")}:${String(ss).padStart(2, "0")}`;
}

function triggerSummary(rule: RoutineRule): string {
  const kind = rule.trigger.kind;
  if (kind === "schedule") {
    const time = rule.trigger.time_hhmm || "09:00";
    const days =
      rule.trigger.days_of_week.length === 0
        ? "Ogni giorno"
        : rule.trigger.days_of_week
            .map((d) => DAY_LABELS.find((x) => x.idx === d)?.short || "")
            .filter(Boolean)
            .join(", ");
    return `Orario ${time} · ${days}`;
  }
  if (kind === "geofence") {
    const label = rule.trigger.geo_label || "Posizione salvata";
    const rad = rule.trigger.geo_radius_m ?? 250;
    return `Geofence "${label}" (${rad}m)`;
  }
  if (kind === "event") {
    const base = `Evento: ${rule.trigger.event_kind || "startup"}`;
    return appendExtraTriggerSummary(base, rule);
  }
  return appendExtraTriggerSummary("Avvio manuale", rule);
}

function appendExtraTriggerSummary(base: string, rule: RoutineRule): string {
  const parts: string[] = [base];
  const wx = (rule.trigger.weather_condition || "").trim();
  if (wx && wx !== "any") {
    parts.push(`Meteo: ${wx}`);
  }
  const voice = (rule.trigger.voice_phrase || "").trim();
  if (voice) {
    parts.push(`Voce: "${voice}"`);
  }
  if (parts.length > 1) {
    parts.push(rule.trigger.require_all_conditions ? "(AND)" : "(OR)");
  }
  return parts.join(" · ");
}

function notifyRoutinesUpdated(): void {
  window.dispatchEvent(new CustomEvent("atlas:routines-updated"));
}

function getBrowserCoords(): Promise<{ lat?: number; lon?: number }> {
  return new Promise((resolve) => {
    if (typeof navigator === "undefined" || !navigator.geolocation) {
      resolve({});
      return;
    }
    navigator.geolocation.getCurrentPosition(
      (pos) => resolve({ lat: pos.coords.latitude, lon: pos.coords.longitude }),
      () => resolve({}),
      { enableHighAccuracy: false, timeout: 2500, maximumAge: 60_000 },
    );
  });
}

// ============================================================================
// 2. Componente Modale Routine, Focus & Notifiche
// ============================================================================

function RoutinesModalPlugin({ isOpen, onClose }: PluginRenderProps) {
  const { askAtlasPrompt } = useAtlasPluginData();
  const [activeTab, setActiveTab] = useState<RoutinesTab>("routines");
  const [overview, setOverview] = useState<RoutinesFocusOverview | null>(null);
  const [busy, setBusy] = useState(false);
  const [statusMsg, setStatusMsg] = useState("");
  const [liveRemainingSec, setLiveRemainingSec] = useState(0);

  // --- Stato Editor Routine ---
  const [editorOpen, setEditorOpen] = useState(false);
  const [editId, setEditId] = useState("");
  const [editName, setEditName] = useState("");
  const [editDesc, setEditDesc] = useState("");
  const [editEnabled, setEditEnabled] = useState(true);
  const [editTriggerKind, setEditTriggerKind] = useState<RoutineTriggerKind>("manual");
  const [editTimeHHMM, setEditTimeHHMM] = useState("09:00");
  const [editDays, setEditDays] = useState<number[]>([0, 1, 2, 3, 4]);
  const [editGeoLabel, setEditGeoLabel] = useState("");
  const [editGeoLat, setEditGeoLat] = useState("");
  const [editGeoLon, setEditGeoLon] = useState("");
  const [editGeoRadius, setEditGeoRadius] = useState("250");
  const [editEventKind, setEditEventKind] = useState("startup");
  const [editWeatherCond, setEditWeatherCond] = useState("any");
  const [editVoicePhrase, setEditVoicePhrase] = useState("");
  const [editRequireAll, setEditRequireAll] = useState(true);
  const [editActions, setEditActions] = useState<RoutineAction[]>([]);

  // --- Stato Controlli Focus ---
  const [focusLabel, setFocusLabel] = useState("Deep Work");
  const [focusMinutes, setFocusMinutes] = useState(25);
  const [focusMode, setFocusMode] = useState("pomodoro");
  const [focusSilence, setFocusSilence] = useState(true);

  // --- Stato Filtro Notifiche ---
  const [filterMode, setFilterMode] = useState("all");
  const [autoShield, setAutoShield] = useState(true);
  const [digestEnabled, setDigestEnabled] = useState(true);
  const [keywordsText, setKeywordsText] = useState("");
  const [mutedText, setMutedText] = useState("");

  const syncFromOverview = useCallback((data: RoutinesFocusOverview) => {
    setOverview(data);
    setLiveRemainingSec(data.focus.remaining_seconds || 0);
    setFilterMode(data.notif_filter.mode || "all");
    setAutoShield(data.notif_filter.auto_shield_in_focus);
    setDigestEnabled(data.notif_filter.digest_enabled);
    setKeywordsText((data.notif_filter.urgent_keywords || []).join(", "));
    setMutedText((data.notif_filter.muted_sources || []).join(", "));
  }, []);

  const loadOverview = useCallback(async () => {
    try {
      const data = await getTransport().getRoutinesFocusOverview();
      syncFromOverview(data);
    } catch {
      // Ignora errori temporanei su trasporto
    }
  }, [syncFromOverview]);

  useEffect(() => {
    if (isOpen) void loadOverview();
  }, [isOpen, loadOverview]);

  useEffect(() => {
    const onUpdated = () => {
      if (isOpen) void loadOverview();
    };
    window.addEventListener("atlas:routines-updated", onUpdated);
    return () => window.removeEventListener("atlas:routines-updated", onUpdated);
  }, [isOpen, loadOverview]);

  useEffect(() => {
    if (!isOpen || !overview?.focus.active) return;
    const timer = window.setInterval(() => {
      setLiveRemainingSec((prev) => {
        if (prev <= 1) {
          void loadOverview();
          notifyRoutinesUpdated();
          return 0;
        }
        return prev - 1;
      });
    }, 1000);
    return () => window.clearInterval(timer);
  }, [isOpen, overview?.focus.active, loadOverview]);

  // --- Azioni Routine ---
  const dispatchRunEffects = (prompts: string[], apps: string[]) => {
    for (const p of prompts) {
      if (p.trim()) askAtlasPrompt(p);
    }
    const androidBridge = (
      window as unknown as { AtlasAndroid?: { launchApp?: (q: string) => string } }
    ).AtlasAndroid;
    if (androidBridge?.launchApp) {
      for (const app of apps) {
        try {
          androidBridge.launchApp(app);
        } catch {
          // Ignora singolo fallback fallito
        }
      }
    }
  };

  const handleRunRoutine = async (id: string) => {
    setBusy(true);
    setStatusMsg("Esecuzione routine in corso...");
    try {
      const res = await getTransport().runRoutine(id);
      setStatusMsg(
        res.executed_steps.length > 0
          ? `${res.message} (${res.executed_steps.join(" · ")})`
          : res.message,
      );
      dispatchRunEffects(res.pending_prompts, res.delegated_apps);
      await loadOverview();
      notifyRoutinesUpdated();
    } catch (err) {
      setStatusMsg(err instanceof Error ? err.message : "Errore esecuzione routine.");
    } finally {
      setBusy(false);
    }
  };

  const handleToggleRoutineEnabled = async (rule: RoutineRule) => {
    setBusy(true);
    try {
      await getTransport().upsertRoutine({ ...rule, enabled: !rule.enabled });
      await loadOverview();
      notifyRoutinesUpdated();
    } finally {
      setBusy(false);
    }
  };

  const handleDeleteRoutine = async (id: string) => {
    setBusy(true);
    try {
      await getTransport().deleteRoutine(id);
      setStatusMsg("Routine rimossa.");
      await loadOverview();
      notifyRoutinesUpdated();
    } catch (err) {
      setStatusMsg(err instanceof Error ? err.message : "Errore eliminazione routine.");
    } finally {
      setBusy(false);
    }
  };

  const handleEvaluateContext = async () => {
    setBusy(true);
    setStatusMsg("Verifica orario, geofence GPS ed eventi...");
    try {
      const coords = await getBrowserCoords();
      const runs = await getTransport().evaluateContextRoutines(coords.lat, coords.lon);
      if (runs.length === 0) {
        setStatusMsg("Nessuna routine automatica attiva in questa finestra o posizione.");
      } else {
        setStatusMsg(`Attivate ${runs.length} routine: ${runs.map((r) => r.routine_name).join(", ")}`);
        for (const r of runs) {
          dispatchRunEffects(r.pending_prompts, r.delegated_apps);
        }
      }
      await loadOverview();
      notifyRoutinesUpdated();
    } catch (err) {
      setStatusMsg(err instanceof Error ? err.message : "Errore verifica contestuale.");
    } finally {
      setBusy(false);
    }
  };

  const openEditor = (rule: RoutineRule | null) => {
    if (rule) {
      setEditId(rule.id);
      setEditName(rule.name);
      setEditDesc(rule.description);
      setEditEnabled(rule.enabled);
      setEditTriggerKind((rule.trigger.kind as RoutineTriggerKind) || "manual");
      setEditTimeHHMM(rule.trigger.time_hhmm || "09:00");
      setEditDays(rule.trigger.days_of_week || []);
      setEditGeoLabel(rule.trigger.geo_label || "");
      setEditGeoLat(rule.trigger.geo_lat != null ? String(rule.trigger.geo_lat) : "");
      setEditGeoLon(rule.trigger.geo_lon != null ? String(rule.trigger.geo_lon) : "");
      setEditGeoRadius(String(rule.trigger.geo_radius_m ?? 250));
      setEditEventKind(rule.trigger.event_kind || "startup");
      setEditWeatherCond(rule.trigger.weather_condition || "any");
      setEditVoicePhrase(rule.trigger.voice_phrase || "");
      setEditRequireAll(Boolean(rule.trigger.require_all_conditions));
      setEditActions(rule.actions.length > 0 ? [...rule.actions] : []);
    } else {
      setEditId("");
      setEditName("");
      setEditDesc("");
      setEditEnabled(true);
      setEditTriggerKind("schedule");
      setEditTimeHHMM("09:00");
      setEditDays([0, 1, 2, 3, 4]);
      setEditGeoLabel("");
      setEditGeoLat("");
      setEditGeoLon("");
      setEditGeoRadius("250");
      setEditEventKind("startup");
      setEditWeatherCond("any");
      setEditVoicePhrase("");
      setEditRequireAll(true);
      setEditActions([{ kind: "set_focus", target: "deep_work", value: "25" }]);
    }
    setEditorOpen(true);
  };

  const handleCaptureGpsForEditor = async () => {
    const coords = await getBrowserCoords();
    if (coords.lat != null && coords.lon != null) {
      setEditGeoLat(coords.lat.toFixed(5));
      setEditGeoLon(coords.lon.toFixed(5));
      if (!editGeoLabel.trim()) setEditGeoLabel("Posizione attuale");
    } else {
      setStatusMsg("Geolocalizzazione browser non disponibile: inserisci latitudine e longitudine manualmente.");
    }
  };

  const handleSaveRoutine = async () => {
    const parsedLat = editGeoLat.trim() ? Number(editGeoLat) : null;
    const parsedLon = editGeoLon.trim() ? Number(editGeoLon) : null;
    const parsedRad = editGeoRadius.trim() ? Number(editGeoRadius) : 250;
    const rule: RoutineRule = {
      id: editId,
      name: editName,
      description: editDesc,
      enabled: editEnabled,
      trigger: {
        kind: editTriggerKind,
        time_hhmm: editTriggerKind === "schedule" ? editTimeHHMM : null,
        days_of_week: editTriggerKind === "schedule" ? editDays : [],
        geo_label: editTriggerKind === "geofence" ? editGeoLabel || null : null,
        geo_lat: editTriggerKind === "geofence" && Number.isFinite(parsedLat) ? parsedLat : null,
        geo_lon: editTriggerKind === "geofence" && Number.isFinite(parsedLon) ? parsedLon : null,
        geo_radius_m: editTriggerKind === "geofence" && Number.isFinite(parsedRad) ? parsedRad : 250,
        event_kind: editTriggerKind === "event" ? editEventKind : null,
        weather_condition: editWeatherCond !== "any" ? editWeatherCond : null,
        voice_phrase: editVoicePhrase.trim() || null,
        require_all_conditions: editRequireAll,
      },
      actions: editActions.filter((a) => a.target.trim().length > 0),
      last_triggered_at: null,
      run_count: 0,
      is_builtin: false,
    };

    setBusy(true);
    try {
      await getTransport().upsertRoutine(rule);
      setEditorOpen(false);
      setStatusMsg("Routine salvata in SQLite.");
      await loadOverview();
      notifyRoutinesUpdated();
    } catch (err) {
      setStatusMsg(err instanceof Error ? err.message : "Errore salvataggio routine.");
    } finally {
      setBusy(false);
    }
  };

  // --- Azioni Focus ---
  const handleStartFocus = async (mode = focusMode, label = focusLabel, mins = focusMinutes) => {
    setBusy(true);
    try {
      await getTransport().startFocusSession(mode, label, mins, focusSilence);
      setStatusMsg(`Sessione '${label}' avviata per ${mins} minuti.`);
      await loadOverview();
      notifyRoutinesUpdated();
    } catch (err) {
      setStatusMsg(err instanceof Error ? err.message : "Errore avvio Focus.");
    } finally {
      setBusy(false);
    }
  };

  const handleStopFocus = async (completed: boolean) => {
    setBusy(true);
    try {
      await getTransport().stopFocusSession(completed);
      setStatusMsg(completed ? "Sessione Focus completata e registrata!" : "Sessione Focus interrotta.");
      await loadOverview();
      notifyRoutinesUpdated();
    } catch (err) {
      setStatusMsg(err instanceof Error ? err.message : "Errore chiusura Focus.");
    } finally {
      setBusy(false);
    }
  };

  // --- Azioni Notifiche ---
  const handleSaveNotifFilter = async () => {
    const cfg: NotificationFilterConfig = {
      mode: filterMode,
      auto_shield_in_focus: autoShield,
      urgent_keywords: keywordsText
        .split(",")
        .map((x) => x.trim())
        .filter(Boolean),
      muted_sources: mutedText
        .split(",")
        .map((x) => x.trim())
        .filter(Boolean),
      digest_enabled: digestEnabled,
    };
    setBusy(true);
    try {
      await getTransport().saveNotificationFilter(cfg);
      setStatusMsg("Regole filtro notifiche salvate.");
      await loadOverview();
      notifyRoutinesUpdated();
    } catch (err) {
      setStatusMsg(err instanceof Error ? err.message : "Errore salvataggio filtro notifiche.");
    } finally {
      setBusy(false);
    }
  };

  const report = overview?.weekly_report;
  const maxDayMins = Math.max(
    25,
    ...(report?.daily_minutes.map((d) => d.minutes) || [25]),
  );

  return (
    <DraggableModal
      id="routines-modal"
      isOpen={isOpen}
      onClose={onClose}
      cardClassName="studio-modal-card"
      title={
        <span className="card-title-ico">
          <IconTimer />
          ROUTINE CONTESTUALI, FOCUS &amp; NOTIFICHE INTELLIGENTI
        </span>
      }
    >
      <div className="studio-tabs" role="tablist" aria-label="Pannelli Routine e Focus">
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === "routines"}
          className={`studio-tab-btn${activeTab === "routines" ? " active" : ""}`}
          onClick={() => setActiveTab("routines")}
        >
          <IconSparkles />
          <span>Routine Contestuali</span>
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === "focus"}
          className={`studio-tab-btn${activeTab === "focus" ? " active" : ""}`}
          onClick={() => setActiveTab("focus")}
        >
          <IconTimer />
          <span>Focus &amp; Report</span>
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === "notifications"}
          className={`studio-tab-btn${activeTab === "notifications" ? " active" : ""}`}
          onClick={() => setActiveTab("notifications")}
        >
          <IconBell />
          <span>Notifiche Intelligenti</span>
        </button>
      </div>

      <div className="studio-modal-body">

      {statusMsg && <div className="studio-status-line">{statusMsg}</div>}

      {activeTab === "routines" && (
        <div className="studio-pane">
          <div className="studio-vision-actions">
            <button type="button" className="small-btn primary" onClick={() => openEditor(null)}>
              + Nuova Routine
            </button>
            <button
              type="button"
              className="small-btn"
              disabled={busy}
              onClick={() => void handleEvaluateContext()}
            >
              <IconRefresh />
              <span>Verifica Contesto Ora</span>
            </button>
          </div>

          {editorOpen && (
            <div className="studio-editor-card">
              <div className="studio-editor-grid">
                <input
                  type="text"
                  className="studio-input"
                  placeholder="Nome routine (es. Arrivo Ufficio)"
                  value={editName}
                  onChange={(e) => setEditName(e.target.value)}
                />
                <input
                  type="text"
                  className="studio-input"
                  placeholder="Descrizione breve"
                  value={editDesc}
                  onChange={(e) => setEditDesc(e.target.value)}
                />
                <select
                  className="studio-input"
                  value={editTriggerKind}
                  onChange={(e) => setEditTriggerKind(e.target.value as RoutineTriggerKind)}
                >
                  <option value="manual">Avvio Manuale</option>
                  <option value="schedule">Orario &amp; Giorni</option>
                  <option value="geofence">Posizione (Geofence)</option>
                  <option value="event">Evento di Sistema</option>
                </select>
              </div>

              {editTriggerKind === "schedule" && (
                <div className="studio-inline-row">
                  <input
                    type="time"
                    className="studio-input"
                    value={editTimeHHMM}
                    onChange={(e) => setEditTimeHHMM(e.target.value)}
                  />
                  <div className="routine-days-row">
                    {DAY_LABELS.map((d) => {
                      const active = editDays.includes(d.idx);
                      return (
                        <button
                          key={d.idx}
                          type="button"
                          className={`studio-mode-pill${active ? " active" : ""}`}
                          onClick={() =>
                            setEditDays((prev) =>
                              prev.includes(d.idx)
                                ? prev.filter((x) => x !== d.idx)
                                : [...prev, d.idx].sort((a, b) => a - b),
                            )
                          }
                        >
                          {d.short}
                        </button>
                      );
                    })}
                  </div>
                </div>
              )}

              {editTriggerKind === "geofence" && (
                <div className="studio-editor-grid">
                  <input
                    type="text"
                    className="studio-input"
                    placeholder="Etichetta luogo (es. Ufficio)"
                    value={editGeoLabel}
                    onChange={(e) => setEditGeoLabel(e.target.value)}
                  />
                  <input
                    type="text"
                    className="studio-input"
                    placeholder="Latitudine"
                    value={editGeoLat}
                    onChange={(e) => setEditGeoLat(e.target.value)}
                  />
                  <input
                    type="text"
                    className="studio-input"
                    placeholder="Longitudine"
                    value={editGeoLon}
                    onChange={(e) => setEditGeoLon(e.target.value)}
                  />
                  <input
                    type="number"
                    className="studio-input"
                    placeholder="Raggio (m)"
                    value={editGeoRadius}
                    onChange={(e) => setEditGeoRadius(e.target.value)}
                  />
                  <button
                    type="button"
                    className="small-btn"
                    onClick={() => void handleCaptureGpsForEditor()}
                  >
                    Usa GPS Attuale
                  </button>
                </div>
              )}

              {editTriggerKind === "event" && (
                <input
                  type="text"
                  className="studio-input"
                  placeholder="Nome evento (es. startup, morning_briefing, focus_end)"
                  value={editEventKind}
                  onChange={(e) => setEditEventKind(e.target.value)}
                />
              )}

              <div className="routine-multi-cond-row">
                <select
                  className="studio-input"
                  aria-label="Condizione meteo aggiuntiva"
                  value={editWeatherCond}
                  onChange={(e) => setEditWeatherCond(e.target.value)}
                >
                  <option value="any">Meteo: Qualsiasi</option>
                  <option value="rain">Meteo: Pioggia</option>
                  <option value="clear">Meteo: Sereno</option>
                  <option value="cold">Meteo: Freddo (&le; 12°C)</option>
                  <option value="hot">Meteo: Caldo (&ge; 28°C)</option>
                </select>
                <input
                  type="text"
                  className="studio-input"
                  placeholder="Frase vocale trigger (opzionale, es. esco di casa)"
                  value={editVoicePhrase}
                  onChange={(e) => setEditVoicePhrase(e.target.value)}
                />
                <label className="wakeword-toggle-row">
                  <input
                    type="checkbox"
                    checked={editRequireAll}
                    onChange={(e) => setEditRequireAll(e.target.checked)}
                  />
                  <span>Richiedi tutte le condizioni (AND)</span>
                </label>
              </div>

              <div className="routine-actions-editor">
                <div className="studio-media-cap">AZIONI IN SEQUENZA</div>
                {editActions.map((act, idx) => (
                  <div key={idx} className="studio-inline-row">
                    <select
                      className="studio-input"
                      value={act.kind}
                      onChange={(e) =>
                        setEditActions((prev) =>
                          prev.map((x, i) => (i === idx ? { ...x, kind: e.target.value } : x)),
                        )
                      }
                    >
                      {Object.entries(ACTION_KIND_LABELS).map(([k, lbl]) => (
                        <option key={k} value={k}>
                          {lbl}
                        </option>
                      ))}
                    </select>
                    <input
                      type="text"
                      className="studio-input"
                      placeholder="Target (es. deep_work / urgent_only / chrome / prompt)"
                      value={act.target}
                      onChange={(e) =>
                        setEditActions((prev) =>
                          prev.map((x, i) => (i === idx ? { ...x, target: e.target.value } : x)),
                        )
                      }
                    />
                    <input
                      type="text"
                      className="studio-input"
                      placeholder="Valore opz. (es. 50)"
                      value={act.value || ""}
                      onChange={(e) =>
                        setEditActions((prev) =>
                          prev.map((x, i) =>
                            i === idx ? { ...x, value: e.target.value || null } : x,
                          ),
                        )
                      }
                    />
                    <button
                      type="button"
                      className="small-btn btn-danger"
                      onClick={() =>
                        setEditActions((prev) => prev.filter((_, i) => i !== idx))
                      }
                    >
                      ✕
                    </button>
                  </div>
                ))}
                <button
                  type="button"
                  className="small-btn"
                  onClick={() =>
                    setEditActions((prev) => [
                      ...prev,
                      { kind: "launch_app", target: "", value: null },
                    ])
                  }
                >
                  + Aggiungi Azione
                </button>
              </div>

              <div className="studio-vision-actions">
                <button
                  type="button"
                  className="small-btn primary"
                  disabled={busy}
                  onClick={() => void handleSaveRoutine()}
                >
                  Salva Routine
                </button>
                <button type="button" className="small-btn" onClick={() => setEditorOpen(false)}>
                  Annulla
                </button>
              </div>
            </div>
          )}

          <div className="routines-list">
            {(overview?.routines || []).map((rule) => (
              <div key={rule.id} className={`routine-card${rule.enabled ? "" : " disabled"}`}>
                <div className="routine-card-main">
                  <div className="routine-card-head">
                    <strong>{rule.name}</strong>
                    <span className="routine-trigger-badge">{triggerSummary(rule)}</span>
                  </div>
                  {rule.description && <div className="routine-card-desc">{rule.description}</div>}
                  <div className="routine-card-meta">
                    {rule.actions.length} azioni · Eseguita {rule.run_count} volte
                  </div>
                </div>
                <div className="routine-card-actions">
                  <label className="studio-check-label">
                    <input
                      type="checkbox"
                      checked={rule.enabled}
                      onChange={() => void handleToggleRoutineEnabled(rule)}
                    />
                    <span>Attiva</span>
                  </label>
                  <button
                    type="button"
                    className="small-btn primary"
                    disabled={busy}
                    onClick={() => void handleRunRoutine(rule.id)}
                  >
                    Esegui
                  </button>
                  <button type="button" className="small-btn" onClick={() => openEditor(rule)}>
                    Modifica
                  </button>
                  <button
                    type="button"
                    className="small-btn btn-danger"
                    onClick={() => void handleDeleteRoutine(rule.id)}
                  >
                    ✕
                  </button>
                </div>
              </div>
            ))}
          </div>
        </div>
      )}

      {activeTab === "focus" && (
        <div className="studio-pane">
          <div className="focus-timer-card">
            <div className="focus-timer-top">
              <div>
                <div className="studio-media-cap">
                  {overview?.focus.active ? `SESSIONE ATTIVA · ${overview.focus.label}` : "PRONTO PER IL FOCUS"}
                </div>
                <div className="focus-countdown">
                  {overview?.focus.active
                    ? formatCountdownMMSS(liveRemainingSec)
                    : formatCountdownMMSS(focusMinutes * 60)}
                </div>
              </div>

              <div className="focus-timer-controls">
                {!overview?.focus.active ? (
                  <button
                    type="button"
                    className="small-btn primary"
                    disabled={busy}
                    onClick={() => void handleStartFocus()}
                  >
                    Avvia Focus
                  </button>
                ) : (
                  <>
                    <button
                      type="button"
                      className="small-btn primary"
                      disabled={busy}
                      onClick={() => void handleStopFocus(true)}
                    >
                      Completa
                    </button>
                    <button
                      type="button"
                      className="small-btn"
                      disabled={busy}
                      onClick={() => void handleStopFocus(false)}
                    >
                      Interrompi
                    </button>
                  </>
                )}
              </div>
            </div>

            {!overview?.focus.active && (
              <>
                <div className="studio-modes-row">
                  <button
                    type="button"
                    className={`studio-mode-pill${focusMinutes === 25 ? " active" : ""}`}
                    onClick={() => {
                      setFocusMode("pomodoro");
                      setFocusLabel("Pomodoro 25m");
                      setFocusMinutes(25);
                    }}
                  >
                    Pomodoro 25m
                  </button>
                  <button
                    type="button"
                    className={`studio-mode-pill${focusMinutes === 50 ? " active" : ""}`}
                    onClick={() => {
                      setFocusMode("deep_work");
                      setFocusLabel("Deep Work 50m");
                      setFocusMinutes(50);
                    }}
                  >
                    Deep Work 50m
                  </button>
                  <button
                    type="button"
                    className={`studio-mode-pill${focusMinutes === 15 ? " active" : ""}`}
                    onClick={() => {
                      setFocusMode("sprint");
                      setFocusLabel("Sprint 15m");
                      setFocusMinutes(15);
                    }}
                  >
                    Sprint 15m
                  </button>
                </div>

                <div className="studio-inline-row">
                  <input
                    type="text"
                    className="studio-input"
                    placeholder="Etichetta attività Focus"
                    value={focusLabel}
                    onChange={(e) => setFocusLabel(e.target.value)}
                  />
                  <input
                    type="number"
                    min={1}
                    max={240}
                    className="studio-input"
                    value={focusMinutes}
                    onChange={(e) => setFocusMinutes(Math.max(1, Number(e.target.value) || 25))}
                  />
                  <label className="studio-check-label">
                    <input
                      type="checkbox"
                      checked={focusSilence}
                      onChange={(e) => setFocusSilence(e.target.checked)}
                    />
                    <span>Attiva Scudo Notifiche</span>
                  </label>
                </div>
              </>
            )}
          </div>

          {report && (
            <div className="focus-report-card">
              <div className="studio-media-cap">
                REPORT SETTIMANALE ABITUDINI ({report.week_start} → {report.week_end})
              </div>
              <div className="focus-kpi-grid">
                <div className="focus-kpi-box">
                  <span className="focus-kpi-val">{report.total_focus_minutes}m</span>
                  <span className="focus-kpi-lbl">Minuti 7gg</span>
                </div>
                <div className="focus-kpi-box">
                  <span className="focus-kpi-val">
                    {report.sessions_completed}/{report.sessions_total}
                  </span>
                  <span className="focus-kpi-lbl">Sessioni</span>
                </div>
                <div className="focus-kpi-box">
                  <span className="focus-kpi-val">{report.current_streak_days}g</span>
                  <span className="focus-kpi-lbl">Streak</span>
                </div>
                <div className="focus-kpi-box">
                  <span className="focus-kpi-val">
                    {report.best_hour != null ? `${String(report.best_hour).padStart(2, "0")}:00` : "—"}
                  </span>
                  <span className="focus-kpi-lbl">Ora Top</span>
                </div>
              </div>

              <div className="focus-week-bars" role="img" aria-label="Minuti Focus degli ultimi 7 giorni">
                {report.daily_minutes.map((day) => {
                  const pct = Math.max(4, Math.round((day.minutes / maxDayMins) * 100));
                  return (
                    <div key={day.date} className="focus-day-col" title={`${day.date}: ${day.minutes} min`}>
                      <div className="focus-bar-track">
                        <div className="focus-bar-fill" style={{ height: `${day.minutes > 0 ? pct : 4}%` }} />
                      </div>
                      <span className="focus-day-mins">{day.minutes}m</span>
                      <span className="focus-day-lbl">{day.day_label}</span>
                    </div>
                  );
                })}
              </div>

              <p className="focus-report-summary">{report.summary_text}</p>
            </div>
          )}
        </div>
      )}

      {activeTab === "notifications" && (
        <div className="studio-pane">
          <div className="studio-modes-row">
            {[
              { id: "all", label: "Tutte le Notifiche" },
              { id: "urgent_only", label: "Solo Urgenti + Digest" },
              { id: "focus_shield", label: "Scudo Focus Massima Calma" },
            ].map((m) => (
              <button
                key={m.id}
                type="button"
                className={`studio-mode-pill${filterMode === m.id ? " active" : ""}`}
                onClick={() => setFilterMode(m.id)}
              >
                {m.label}
              </button>
            ))}
          </div>

          <div className="studio-inline-row">
            <label className="studio-check-label">
              <input
                type="checkbox"
                checked={autoShield}
                onChange={(e) => setAutoShield(e.target.checked)}
              />
              <span>Attiva filtro automaticamente durante le sessioni Focus</span>
            </label>
            <label className="studio-check-label">
              <input
                type="checkbox"
                checked={digestEnabled}
                onChange={(e) => setDigestEnabled(e.target.checked)}
              />
              <span>Raggruppa avvisi secondari in Digest</span>
            </label>
          </div>

          <label className="routine-field-stack">
            <span className="studio-media-cap">PAROLE CHIAVE URGENTI (SEPARATE DA VIRGOLA)</span>
            <input
              type="text"
              className="studio-input"
              value={keywordsText}
              onChange={(e) => setKeywordsText(e.target.value)}
            />
          </label>

          <label className="routine-field-stack">
            <span className="studio-media-cap">SORGENTI SILENZIATE (OPZIONALE, ES. METEO)</span>
            <input
              type="text"
              className="studio-input"
              placeholder="Meteo, Telemetria..."
              value={mutedText}
              onChange={(e) => setMutedText(e.target.value)}
            />
          </label>

          <div className="studio-vision-actions">
            <button
              type="button"
              className="small-btn primary"
              disabled={busy}
              onClick={() => void handleSaveNotifFilter()}
            >
              Salva Filtro Notifiche
            </button>
          </div>

          {overview && (
            <div className="notif-digest-box">
              <div className="studio-media-cap">
                ANTEPRIMA STATO CORRENTE ({overview.notif_digest.shield_active ? "SCUDO ATTIVO" : "PASSAGGIO DIRETTO"} ·{" "}
                {overview.notif_digest.urgent_count} urgenti · {overview.notif_digest.filtered_count} nel digest)
              </div>
              {overview.notif_digest.digest_groups.length === 0 ? (
                <div className="routine-card-meta">Nessun avviso raggruppato nel digest al momento.</div>
              ) : (
                <div className="notif-digest-list">
                  {overview.notif_digest.digest_groups.map((g) => (
                    <div key={g.source} className="notif-digest-row">
                      <span>
                        <strong>{g.source}</strong> ({g.count})
                      </span>
                      <span className="routine-card-meta">{g.latest_message}</span>
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}
        </div>
      )}
      </div>
    </DraggableModal>
  );
}

// ============================================================================
// 3. Definizione Plugin Esportata
// ============================================================================

export const routinesPlugin: AtlasPluginDefinition = {
  id: "routines",
  title: "Routine & Focus",
  description: "Routine contestuali automatiche, timer Focus con report 7gg e filtro notifiche.",
  slot: "modal",
  order: 26,
  showInWidgetsMenu: true,
  icon: <IconTimer />,
  render: RoutinesModalPlugin,
};
