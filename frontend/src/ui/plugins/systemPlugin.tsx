/**
 * ATLAS HUD Plugin - Modale Diagnostica Sistema (`SISTEMA`)
 *
 * Visualizza in tempo reale utilizzo CPU, RAM, spazio disco e stato batteria
 * all'interno di una modale attivabile su richiesta dalla topbar.
 */

import { useEffect } from "react";
import { useAtlasPluginData } from "../../core/atlasContext";
import type { AtlasPluginDefinition, PluginRenderProps } from "../../core/pluginRegistry";
import { DraggableModal } from "../components/DraggableModal";
import { IconPulse } from "../icons";

// ============================================================================
// 1. Helper Barre Telemetria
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
  const { stats, refreshStats } = useAtlasPluginData();

  useEffect(() => {
    if (isOpen) {
      refreshStats();
    }
  }, [isOpen, refreshStats]);

  const cpuLabel =
    stats?.cpu_mode === "freq" ? "CPU (Freq)" : stats?.cpu_mode === "app" ? "CPU (App)" : "CPU";
  const cpuVal = stats ? `${stats.cpu}%` : "--%";
  const ramVal = stats ? `${stats.ram_percent}% (${stats.ram_used_gb}/${stats.ram_total_gb} GB)` : "--%";
  const diskVal = stats ? `${stats.disk_used_gb}/${stats.disk_total_gb} GB` : "--";
  const battVal = stats
    ? (stats.battery_percent !== null ? `${stats.battery_percent}%${stats.battery_plugged ? " ⚡" : ""}` : "AC")
    : "--";

  return (
    <DraggableModal
      id="system-modal"
      isOpen={isOpen}
      onClose={onClose}
      cardClassName="card-diag"
      title={
        <span className="card-title-ico">
          <IconPulse />
          SISTEMA
        </span>
      }
    >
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
    </DraggableModal>
  );
}

// ============================================================================
// 3. Definizione Plugin
// ============================================================================

export const systemPlugin: AtlasPluginDefinition = {
  id: "system",
  title: "Sistema",
  description: "Diagnostica hardware CPU, RAM, Disco e Batteria",
  slot: "modal",
  order: 20,
  showInWidgetsMenu: true,
  icon: <IconPulse />,
  render: SystemModalPlugin,
};
