/**
 * ATLAS HUD Plugin - Modale Diagnostica Sistema & Profilo Dispositivo (`SISTEMA`)
 *
 * Visualizza tipo dispositivo (PC, Smartphone, Tablet, Smart/Fire TV, Auto),
 * CPU, RAM, disco, batteria e l'elenco ricercabile delle applicazioni di sistema
 * e installate con avvio rapido.
 */

import { useEffect, useMemo, useState } from "react";
import { useAtlasPluginData } from "../../core/atlasContext";
import type { AtlasPluginDefinition, PluginRenderProps } from "../../core/pluginRegistry";
import { DraggableModal } from "../components/DraggableModal";
import { IconPulse } from "../icons";

// ============================================================================
// 1. Helper Barre Telemetria & Formattazione Dispositivo
// ============================================================================

function barStyle(pct: number): React.CSSProperties {
  const val = Math.max(0, Math.min(100, Number(pct) || 0));
  return {
    width: `${val}%`,
    backgroundSize: val > 0 ? `${(10000 / val).toFixed(1)}% 100%` : "100% 100%",
  };
}

// ============================================================================
// 2. Componente Plugin Sistema
// ============================================================================

function SystemModalPlugin({ isOpen, onClose }: PluginRenderProps) {
  const {
    stats,
    refreshStats,
    deviceProfile,
    refreshDeviceProfile,
    launchApp,
    isDesktopNative,
    autostartEnabled,
    toggleAutostart,
    hotkeyEnabled,
    hotkeyCombo,
    toggleHotkey,
    openQuickOverlay,
  } = useAtlasPluginData();
  const [appQuery, setAppQuery] = useState("");
  const [launchFeedback, setLaunchFeedback] = useState("");
  const [integrationFeedback, setIntegrationFeedback] = useState("");

  const androidBridge =
    typeof window !== "undefined"
      ? (window as unknown as {
          AtlasAndroid?: {
            openAssistantSettings?: () => boolean;
            getSystemIntegrationInfo?: () => string;
          };
        }).AtlasAndroid
      : undefined;
  const isAndroidNative = Boolean(androidBridge?.openAssistantSettings);

  useEffect(() => {
    if (isOpen) {
      refreshStats();
      refreshDeviceProfile(false);
      setLaunchFeedback("");
      setIntegrationFeedback("");
    }
  }, [isOpen, refreshStats, refreshDeviceProfile]);

  const cpuLabel =
    stats?.cpu_mode === "freq" ? "CPU (Freq)" : stats?.cpu_mode === "app" ? "CPU (App)" : "CPU";
  const cpuVal = stats ? `${stats.cpu}%` : "--%";
  const ramTotal = stats?.ram_total_gb ?? deviceProfile?.ram_total_gb ?? 0;
  const ramUsed = stats?.ram_used_gb ?? 0;
  const ramVal = stats ? `${stats.ram_percent}% (${ramUsed}/${ramTotal} GB)` : "--%";
  const diskVal = stats ? `${stats.disk_used_gb}/${stats.disk_total_gb} GB` : "--";
  const battVal = stats
    ? (stats.battery_percent !== null ? `${stats.battery_percent}%${stats.battery_plugged ? " ⚡" : ""}` : "AC")
    : "--";

  const filteredApps = useMemo(() => {
    const all = deviceProfile?.installed_apps || [];
    const q = appQuery.trim().toLowerCase();
    if (!q) return all.slice(0, 60);
    return all
      .filter((a) => a.name.toLowerCase().includes(q) || a.id.toLowerCase().includes(q))
      .slice(0, 60);
  }, [deviceProfile, appQuery]);

  const handleOpenApp = async (targetName: string) => {
    setLaunchFeedback(`Avvio di ${targetName}...`);
    try {
      const res = await launchApp(targetName);
      setLaunchFeedback(res.message);
    } catch (err) {
      setLaunchFeedback(err instanceof Error ? err.message : "Errore avvio applicazione.");
    }
  };

  return (
    <DraggableModal
      id="system-modal"
      isOpen={isOpen}
      onClose={onClose}
      cardClassName="card-diag system-modal-wide"
      title={
        <span className="card-title-ico">
          <IconPulse />
          SISTEMA & DISPOSITIVO
        </span>
      }
    >
      <div className="system-modal-scroll">
        {deviceProfile && (
          <div className="device-profile-card">
            <div className="device-profile-head">
              <span className="device-kind-badge">{deviceProfile.device_label}</span>
              <span className="device-os-tag">
                {deviceProfile.os_name} {deviceProfile.os_version ? `· ${deviceProfile.os_version}` : ""}
              </span>
            </div>
            <div className="device-specs-grid">
              <div className="device-spec-item">
                <small>PROCESSORE</small>
                <strong>
                  {deviceProfile.cpu_brand} ({deviceProfile.cpu_cores} core)
                </strong>
              </div>
              <div className="device-spec-item">
                <small>ARCHITETTURA / HOST</small>
                <strong>
                  {deviceProfile.arch}
                  {deviceProfile.host_name ? ` · ${deviceProfile.host_name}` : ""}
                </strong>
              </div>
            </div>
          </div>
        )}

        <div className="stat-row">
          <div className="stat-label">
            <span className="stat-title-ico">
              <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                <rect x="4" y="4" width="16" height="16" rx="2" />
                <rect x="9" y="9" width="6" height="6" />
                <path d="M9 1v3M15 1v3M9 20v3M15 20v3M20 9h3M20 14h3M1 9h3M1 14h3" />
              </svg>
              <span id="cpu-label">{cpuLabel}</span>
            </span>
            <span id="cpu-val">{cpuVal}</span>
          </div>
          <div className="progress-track">
            <div className="progress-fill" id="cpu-bar" style={barStyle(stats?.cpu ?? 0)} />
          </div>
        </div>

        <div className="stat-row">
          <div className="stat-label">
            <span className="stat-title-ico">
              <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                <path d="M6 19v-3M10 19v-3M14 19v-3M18 19v-3M8 11V9M16 11V9M12 11V9M2 15h20M2 7a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2Z" />
              </svg>
              RAM
            </span>
            <span id="ram-val">{ramVal}</span>
          </div>
          <div className="progress-track">
            <div className="progress-fill" id="ram-bar" style={barStyle(stats?.ram_percent ?? 0)} />
          </div>
        </div>

        <div className="mini-metrics">
          <div className="mini-box">
            <small className="mini-lbl-ico">
              <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                <ellipse cx="12" cy="5" rx="9" ry="3" />
                <path d="M3 5v14a9 3 0 0 0 18 0V5" />
                <path d="M3 12a9 3 0 0 0 18 0" />
              </svg>
              DISCO
            </small>
            <strong id="disk-val">{diskVal}</strong>
          </div>
          <div className="mini-box">
            <small className="mini-lbl-ico">
              <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                <rect x="2" y="7" width="16" height="10" rx="2" />
                <line x1="22" y1="11" x2="22" y2="13" />
              </svg>
              BATTERIA
            </small>
            <strong id="batt-val">{battVal}</strong>
          </div>
        </div>

        <div className="device-profile-card sys-integration-card">
          <div className="device-profile-head">
            <span className="storage-section-title">INTEGRAZIONE SISTEMA OS</span>
            <span className="proactive-chip">
              {isAndroidNative ? "Android Native" : isDesktopNative ? "Desktop Native" : "Web / PWA"}
            </span>
          </div>
          <div className="proactive-actions-inline">
            <button
              type="button"
              className="small-btn primary-mini"
              onClick={() => {
                onClose();
                openQuickOverlay();
              }}
            >
              Apri Richiamo Rapido (Ctrl+K)
            </button>
            {isDesktopNative && (
              <>
                <button
                  type="button"
                  className="small-btn"
                  onClick={() => void toggleAutostart()}
                >
                  Avvio automatico PC: {autostartEnabled ? "ON" : "OFF"}
                </button>
                <button
                  type="button"
                  className="small-btn"
                  onClick={() => void toggleHotkey()}
                  title={hotkeyCombo}
                >
                  Scorciatoia globale: {hotkeyEnabled ? "ON" : "OFF"}
                </button>
              </>
            )}
            {isAndroidNative && (
              <button
                type="button"
                className="small-btn"
                onClick={() => {
                  const ok = androidBridge?.openAssistantSettings?.();
                  setIntegrationFeedback(
                    ok
                      ? "Impostazioni assistente Android aperte: seleziona ATLAS come app assistente digitale."
                      : "Apri Impostazioni Android → App predefinite → App assistente digitale per selezionare ATLAS.",
                  );
                }}
              >
                Imposta come Assistente Android
              </button>
            )}
          </div>
          {isAndroidNative && (
            <div className="storage-muted">
              Quick Settings Tile disponibile: abbassa la tendina Android → Modifica riquadri → aggiungi &quot;ATLAS&quot;. Anche Android Auto include gli alert proattivi e il Briefing.
            </div>
          )}
          {integrationFeedback && <div className="storage-muted">{integrationFeedback}</div>}
        </div>

        <div className="device-apps-section">
          <div className="device-apps-header">
            <span className="storage-section-title">
              APP RILEVATE ({deviceProfile?.installed_apps_count ?? 0})
            </span>
            <button
              type="button"
              className="small-btn"
              onClick={() => refreshDeviceProfile(true)}
            >
              Aggiorna
            </button>
          </div>

          <div className="device-apps-search-wrap">
            <input
              type="text"
              className="device-apps-search"
              placeholder="Cerca app da aprire..."
              value={appQuery}
              onChange={(e) => setAppQuery(e.target.value)}
            />
            {appQuery.length > 0 && (
              <button
                type="button"
                className="device-apps-clear-btn"
                title="Azzera ricerca"
                aria-label="Azzera ricerca"
                onClick={() => {
                  setAppQuery("");
                  setLaunchFeedback("");
                }}
              >
                <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round">
                  <line x1="18" y1="6" x2="6" y2="18" />
                  <line x1="6" y1="6" x2="18" y2="18" />
                </svg>
              </button>
            )}
          </div>

          {launchFeedback && <div className="device-launch-msg">{launchFeedback}</div>}

          <div className="device-apps-list">
            {filteredApps.length === 0 ? (
              <div className="storage-muted">Nessuna applicazione corrispondente trovata.</div>
            ) : (
              filteredApps.map((app) => (
                <div key={`${app.id}-${app.target}`} className="device-app-row">
                  <div className="device-app-info">
                    <span className="device-app-name">{app.name}</span>
                    <span className={`device-app-cat ${app.category === "system" ? "sys" : ""}`}>
                      {app.category === "system" ? "Sistema" : "Installata"}
                    </span>
                  </div>
                  <button
                    type="button"
                    className="small-btn primary-mini"
                    onClick={() => handleOpenApp(app.name)}
                  >
                    Apri
                  </button>
                </div>
              ))
            )}
          </div>
        </div>
      </div>
    </DraggableModal>
  );
}

// ============================================================================
// 3. Definizione Plugin
// ============================================================================

export const systemPlugin: AtlasPluginDefinition = {
  id: "system",
  title: "Sistema",
  description: "Profilo dispositivo, CPU, RAM, Disco, Batteria e lancio app",
  slot: "modal",
  order: 20,
  showInWidgetsMenu: true,
  icon: <IconPulse />,
  render: SystemModalPlugin,
};
