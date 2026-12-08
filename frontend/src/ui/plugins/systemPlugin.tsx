/**
 * ATLAS HUD Plugin - Modale Diagnostica Sistema & Profilo Dispositivo (`SISTEMA`)
 *
 * Visualizza tipo dispositivo (PC, Smartphone, Tablet, Smart/Fire TV, Auto),
 * CPU, RAM, disco, batteria e l'elenco ricercabile delle applicazioni di sistema
 * e installate con avvio rapido.
 */

import { useCallback, useEffect, useMemo, useState } from "react";
import { useAtlasPluginData } from "../../core/atlasContext";
import type { AtlasPluginDefinition, PluginRenderProps } from "../../core/pluginRegistry";
import { getTransport } from "../../core/transport";
import type {
  DeviceControlState,
  LocalFileEntry,
  LocalFileReadResult,
  ScreenshotResult,
} from "../../core/types";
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
    askAtlasPrompt,
  } = useAtlasPluginData();
  const [appQuery, setAppQuery] = useState("");
  const [launchFeedback, setLaunchFeedback] = useState("");
  const [integrationFeedback, setIntegrationFeedback] = useState("");
  const [controlState, setControlState] = useState<DeviceControlState | null>(null);
  const [controlFeedback, setControlFeedback] = useState("");
  const [brightnessDraft, setBrightnessDraft] = useState<number>(70);
  const [powerConfirm, setPowerConfirm] = useState<"lock" | "sleep" | null>(null);
  const [shotBusy, setShotBusy] = useState(false);
  const [lastShot, setLastShot] = useState<ScreenshotResult | null>(null);
  const [newDirInput, setNewDirInput] = useState("");
  const [fileQuery, setFileQuery] = useState("");
  const [fileEntries, setFileEntries] = useState<LocalFileEntry[]>([]);
  const [fileBusy, setFileBusy] = useState(false);
  const [filePreview, setFilePreview] = useState<LocalFileReadResult | null>(null);
  const [fileFeedback, setFileFeedback] = useState("");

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

  const loadControlsAndFiles = useCallback(async (q = "") => {
    try {
      const st = await getTransport().getDeviceControlState();
      setControlState(st);
      if (typeof st.brightness_percent === "number") {
        setBrightnessDraft(st.brightness_percent);
      }
      const filesRes = await getTransport().searchLocalFiles(q, 30);
      setFileEntries(filesRes.files);
    } catch { }
  }, []);

  useEffect(() => {
    if (isOpen) {
      refreshStats();
      refreshDeviceProfile(false);
      setLaunchFeedback("");
      setIntegrationFeedback("");
      setControlFeedback("");
      setPowerConfirm(null);
      setFileFeedback("");
      void loadControlsAndFiles(fileQuery);
    }
  }, [isOpen, refreshStats, refreshDeviceProfile, loadControlsAndFiles, fileQuery]);

  const handleMedia = async (action: string, value?: number) => {
    setControlFeedback("");
    try {
      const res = await getTransport().runMediaControl(action, value);
      setControlFeedback(res.message);
    } catch (err) {
      setControlFeedback(err instanceof Error ? err.message : "Errore controllo multimediale.");
    }
  };

  const handleBrightnessApply = async (val: number) => {
    setBrightnessDraft(val);
    setControlFeedback("");
    try {
      const res = await getTransport().setScreenBrightness(val);
      setControlFeedback(res.message);
    } catch (err) {
      setControlFeedback(err instanceof Error ? err.message : "Errore regolazione luminosità.");
    }
  };

  const handlePowerConfirm = async () => {
    if (!powerConfirm) return;
    const action = powerConfirm;
    setPowerConfirm(null);
    setControlFeedback("");
    try {
      const res = await getTransport().runPowerAction(action);
      setControlFeedback(res.message);
    } catch (err) {
      setControlFeedback(err instanceof Error ? err.message : "Errore comando alimentazione.");
    }
  };

  const handleScreenshot = async (analyze: boolean) => {
    if (shotBusy) return;
    setShotBusy(true);
    setControlFeedback(analyze ? "Acquisizione e analisi visiva..." : "Cattura screenshot...");
    try {
      const res = await getTransport().captureScreenshot(analyze);
      setLastShot(res);
      setControlFeedback(res.message);
    } catch (err) {
      setControlFeedback(err instanceof Error ? err.message : "Errore acquisizione screenshot.");
    } finally {
      setShotBusy(false);
    }
  };

  const handleSearchFiles = async (q: string) => {
    setFileQuery(q);
    setFileBusy(true);
    setFileFeedback("");
    try {
      const res = await getTransport().searchLocalFiles(q, 35);
      setFileEntries(res.files);
    } catch (err) {
      setFileFeedback(err instanceof Error ? err.message : "Errore ricerca file locali.");
    } finally {
      setFileBusy(false);
    }
  };

  const handleAddAllowedDir = async () => {
    const clean = newDirInput.trim();
    if (!clean) return;
    const curr = controlState?.allowed_dirs || [];
    try {
      const updated = await getTransport().saveAllowedFileDirs([...curr, clean]);
      setControlState((prev) => (prev ? { ...prev, allowed_dirs: updated } : prev));
      setNewDirInput("");
      setFileFeedback("Cartella autorizzata salvata.");
      await handleSearchFiles(fileQuery);
    } catch (err) {
      setFileFeedback(err instanceof Error ? err.message : "Cartella non valida o inesistente.");
    }
  };

  const handleRemoveAllowedDir = async (dirToRemove: string) => {
    const next = (controlState?.allowed_dirs || []).filter((d) => d !== dirToRemove);
    try {
      const updated = await getTransport().saveAllowedFileDirs(next);
      setControlState((prev) => (prev ? { ...prev, allowed_dirs: updated } : prev));
      await handleSearchFiles(fileQuery);
    } catch (err) {
      setFileFeedback(err instanceof Error ? err.message : "Errore aggiornamento cartelle.");
    }
  };

  const handlePreviewFile = async (entry: LocalFileEntry) => {
    setFileFeedback("");
    try {
      const res = await getTransport().readLocalFile(entry.path, 8000);
      setFilePreview(res);
    } catch (err) {
      setFileFeedback(err instanceof Error ? err.message : "File non leggibile.");
    }
  };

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

        {(controlState?.capabilities.media ||
          controlState?.capabilities.screenshot ||
          controlState?.capabilities.power) && (
          <div className="device-profile-card sys-controls-card">
            <div className="device-profile-head">
              <span className="storage-section-title">CONTROLLO MULTIMEDIALE, SCHERMO &amp; SCREENSHOT</span>
              <span className="proactive-chip">{controlState?.platform || "OS"}</span>
            </div>
            {controlState?.capabilities.media && (
              <div className="sys-controls-row">
                <button type="button" className="small-btn" onClick={() => void handleMedia("prev_track")}>
                  Prec
                </button>
                <button type="button" className="small-btn primary-mini" onClick={() => void handleMedia("play_pause")}>
                  Play / Pausa
                </button>
                <button type="button" className="small-btn" onClick={() => void handleMedia("next_track")}>
                  Succ
                </button>
                <button type="button" className="small-btn" onClick={() => void handleMedia("volume_mute")}>
                  Muto
                </button>
                <button type="button" className="small-btn" onClick={() => void handleMedia("volume_down")}>
                  Vol -
                </button>
                <button type="button" className="small-btn" onClick={() => void handleMedia("volume_up")}>
                  Vol +
                </button>
              </div>
            )}
            {controlState?.capabilities.brightness && (
              <div className="sys-brightness-row">
                <label className="proactive-select-field" style={{ flex: 1 }}>
                  <span>Luminosità schermo ({brightnessDraft}%)</span>
                  <input
                    type="range"
                    min={10}
                    max={100}
                    step={5}
                    value={brightnessDraft}
                    onChange={(e) => setBrightnessDraft(Number(e.target.value))}
                    onMouseUp={(e) => void handleBrightnessApply(Number((e.target as HTMLInputElement).value))}
                    onTouchEnd={(e) => void handleBrightnessApply(Number((e.target as HTMLInputElement).value))}
                  />
                </label>
                <button
                  type="button"
                  className="small-btn"
                  onClick={() => void handleBrightnessApply(brightnessDraft)}
                >
                  Applica
                </button>
              </div>
            )}
            <div className="sys-controls-row">
              {controlState?.capabilities.screenshot && (
                <>
                  <button
                    type="button"
                    className="small-btn"
                    disabled={shotBusy}
                    onClick={() => void handleScreenshot(false)}
                  >
                    {shotBusy ? "..." : "Cattura Screenshot"}
                  </button>
                  <button
                    type="button"
                    className="small-btn primary-mini"
                    disabled={shotBusy}
                    onClick={() => void handleScreenshot(true)}
                  >
                    {shotBusy ? "Analisi..." : "Screenshot & Analizza"}
                  </button>
                </>
              )}
              {controlState?.capabilities.power && (
                <>
                  <button
                    type="button"
                    className="small-btn"
                    onClick={() => setPowerConfirm("lock")}
                  >
                    Blocca PC
                  </button>
                  <button
                    type="button"
                    className="small-btn btn-danger"
                    onClick={() => setPowerConfirm("sleep")}
                  >
                    Sospendi PC
                  </button>
                </>
              )}
            </div>
            {powerConfirm && (
              <div className="sys-power-confirm">
                <span>
                  {powerConfirm === "lock"
                    ? "Confermi il blocco immediato dello schermo?"
                    : "Confermi la sospensione del computer?"}
                </span>
                <div className="proactive-actions-inline">
                  <button type="button" className="small-btn btn-danger" onClick={() => void handlePowerConfirm()}>
                    Conferma
                  </button>
                  <button type="button" className="small-btn" onClick={() => setPowerConfirm(null)}>
                    Annulla
                  </button>
                </div>
              </div>
            )}
            {controlFeedback && <div className="storage-muted">{controlFeedback}</div>}
            {lastShot && (
              <div className="sys-shot-preview-box">
                <div className="storage-muted">
                  Salvato: <code>{lastShot.filename}</code> ({lastShot.size_kb} KB)
                </div>
                {lastShot.data_url_preview && (
                  <img
                    src={lastShot.data_url_preview}
                    alt={lastShot.filename}
                    className="sys-shot-thumb"
                  />
                )}
                {lastShot.analysis && <div className="proactive-advice-box">{lastShot.analysis}</div>}
              </div>
            )}
          </div>
        )}

        <div className="device-profile-card sys-files-card">
          <div className="device-profile-head">
            <span className="storage-section-title">
              FILE LOCALI AUTORIZZATI ({fileEntries.length})
            </span>
            <button
              type="button"
              className="small-btn"
              disabled={fileBusy}
              onClick={() => void handleSearchFiles(fileQuery)}
            >
              {fileBusy ? "..." : "Aggiorna"}
            </button>
          </div>
          <div className="sys-dirs-chips">
            {(controlState?.allowed_dirs || []).map((dir) => (
              <span key={dir} className="proactive-chip sys-dir-chip" title={dir}>
                {dir}
                <button
                  type="button"
                  className="sys-dir-remove"
                  aria-label={`Rimuovi ${dir}`}
                  onClick={() => void handleRemoveAllowedDir(dir)}
                >
                  &times;
                </button>
              </span>
            ))}
          </div>
          <div className="sys-dir-add-row">
            <input
              type="text"
              className="storage-input"
              placeholder="Aggiungi percorso cartella autorizzata..."
              value={newDirInput}
              onChange={(e) => setNewDirInput(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  void handleAddAllowedDir();
                }
              }}
            />
            <button type="button" className="small-btn" onClick={() => void handleAddAllowedDir()}>
              Autorizza
            </button>
          </div>
          <input
            type="text"
            className="device-apps-search"
            placeholder="Cerca nei file delle cartelle autorizzate..."
            value={fileQuery}
            onChange={(e) => void handleSearchFiles(e.target.value)}
          />
          {fileFeedback && <div className="storage-muted">{fileFeedback}</div>}
          <div className="device-apps-list sys-files-list">
            {fileEntries.length === 0 ? (
              <div className="storage-muted">Nessun file trovato nelle cartelle autorizzate.</div>
            ) : (
              fileEntries.map((file) => (
                <div key={file.path} className="device-app-row">
                  <div className="device-app-info">
                    <span className="device-app-name">{file.name}</span>
                    <span className="storage-muted sys-file-meta">
                      {(file.size_bytes / 1024).toFixed(1)} KB · {file.modified_at}
                    </span>
                  </div>
                  <div className="proactive-actions-inline">
                    {file.readable_text && (
                      <>
                        <button
                          type="button"
                          className="small-btn"
                          onClick={() => void handlePreviewFile(file)}
                        >
                          Anteprima
                        </button>
                        <button
                          type="button"
                          className="small-btn primary-mini"
                          onClick={() => {
                            askAtlasPrompt(
                              `Leggi e riassumi il file locale "${file.path}".`,
                            );
                            onClose();
                          }}
                        >
                          Riassumi
                        </button>
                      </>
                    )}
                  </div>
                </div>
              ))
            )}
          </div>
          {filePreview && (
            <div className="sys-file-preview-box">
              <div className="storage-row-between">
                <strong>{filePreview.name}</strong>
                <button type="button" className="small-btn" onClick={() => setFilePreview(null)}>
                  Chiudi
                </button>
              </div>
              <pre className="sys-file-preview-pre">{filePreview.content}</pre>
            </div>
          )}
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
