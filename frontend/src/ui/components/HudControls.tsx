/**
 * ATLAS HUD Frontend - Controlli HUD Negli Angoli & Notifica Pop-up Attività
 *
 * Sostituisce la Topbar e il toast menu con:
 * - Menu Widget (Meteo, Attività, Workspace, Domotica + sottomenu "Sistema") in alto a sinistra
 * - Menu Notifiche + sezione "Attività & Briefing" ancorato in alto a destra
 * - Notifica pop-up temporanea Briefing/Attività al centro in alto dell'HUD
 */

import { memo, useEffect, useRef, useState } from "react";
import type { AtlasPluginDefinition } from "../../core/pluginRegistry";
import type {
  FocusSessionState,
  MorningBriefingSnapshot,
  NotificaSistema,
  NotificationDigestSummary,
  ProactiveAlert,
} from "../../core/types";
import {
  IconBell,
  IconChevronRight,
  IconClose,
  IconDatabase,
  IconInfo,
  IconKey,
  IconKeyboard,
  IconMic,
  IconPalette,
  IconRefresh,
  IconSettings,
  IconSparkles,
  IconTimer,
  IconTrash,
  IconTv,
  IconWidgetsGrid,
} from "../icons";

// ============================================================================
// 1. Tipi Props HudControls & Pop-up Briefing
// ============================================================================

export interface BriefingToastData {
  id: string;
  title: string;
  body: string;
  severity?: "info" | "warning" | "critical" | string;
}

export interface HudControlsProps {
  notifications: NotificaSistema[];
  proactiveAlerts: ProactiveAlert[];
  briefingSummary: MorningBriefingSnapshot | null;
  briefingToast: BriefingToastData | null;
  menuPlugins: AtlasPluginDefinition[];
  tvMode: boolean;
  isDesktopNative?: boolean;
  autostartEnabled?: boolean;
  hotkeyEnabled?: boolean;
  focusState?: FocusSessionState | null;
  notifDigest?: NotificationDigestSummary | null;
  onRefreshNotifications: () => void;
  onClearNotifications: () => void;
  onDismissProactiveAlert: (alertId: string) => void;
  onDismissBriefingToast: () => void;
  onOpenPlugin: (pluginId: string) => void;
  onOpenQuickOverlay?: () => void;
  onOpenThemes: () => void;
  onOpenVoices: () => void;
  onOpenSettings: () => void;
  onOpenStorage: () => void;
  onToggleTvMode: () => void;
  onToggleAutostart?: () => void;
  onToggleHotkey?: () => void;
}

type OpenDropdown = "none" | "notif" | "widgets";

// ============================================================================
// 2. Componente HudControls
// ============================================================================

/** Renderizza i controlli HUD negli angoli superiori e il pop-up temporaneo Attività. */
export const HudControls = memo(function HudControls({
  notifications,
  proactiveAlerts,
  briefingSummary,
  briefingToast,
  menuPlugins,
  tvMode,
  isDesktopNative = false,
  autostartEnabled = false,
  hotkeyEnabled = false,
  focusState = null,
  notifDigest = null,
  onRefreshNotifications,
  onClearNotifications,
  onDismissProactiveAlert,
  onDismissBriefingToast,
  onOpenPlugin,
  onOpenQuickOverlay,
  onOpenThemes,
  onOpenVoices,
  onOpenSettings,
  onOpenStorage,
  onToggleTvMode,
  onToggleAutostart,
  onToggleHotkey,
}: HudControlsProps) {
  const [openMenu, setOpenMenu] = useState<OpenDropdown>("none");
  const [systemSubmenuOpen, setSystemSubmenuOpen] = useState(false);
  const leftCornerRef = useRef<HTMLDivElement | null>(null);
  const rightCornerRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    const onDocClick = (e: MouseEvent) => {
      const target = e.target as Node | null;
      const inLeft = leftCornerRef.current && target ? leftCornerRef.current.contains(target) : false;
      const inRight = rightCornerRef.current && target ? rightCornerRef.current.contains(target) : false;
      if (!inLeft && !inRight) {
        setOpenMenu("none");
        setSystemSubmenuOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setOpenMenu("none");
        setSystemSubmenuOpen(false);
      }
    };
    document.addEventListener("click", onDocClick);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("click", onDocClick);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, []);

  const displayNotifications =
    notifDigest?.shield_active && notifDigest.urgent_items
      ? notifDigest.urgent_items
      : notifications;
  const errCount = displayNotifications.filter((n) => n.livello === "error").length;
  const warnCount = displayNotifications.filter((n) => n.livello !== "error").length;
  const proactiveCount = proactiveAlerts.length + (briefingSummary ? 1 : 0);
  const totalCount = displayNotifications.length + proactiveCount;
  const focusMM = focusState?.active ? Math.floor((focusState.remaining_seconds || 0) / 60) : 0;
  const focusSS = focusState?.active ? Math.floor((focusState.remaining_seconds || 0) % 60) : 0;
  const focusClock = `${String(focusMM).padStart(2, "0")}:${String(focusSS).padStart(2, "0")}`;

  const toggleMenu = (target: OpenDropdown) => {
    setOpenMenu((prev) => {
      const next = prev === target ? "none" : target;
      if (next === "notif") onRefreshNotifications();
      if (next !== "widgets") setSystemSubmenuOpen(false);
      return next;
    });
  };

  const openActivityModal = () => {
    setOpenMenu("none");
    setSystemSubmenuOpen(false);
    onDismissBriefingToast();
    onOpenPlugin("proactive");
  };

  return (
    <>
      {/* Angolo In Alto a Sinistra: Menu Widget + Sottomenu Sistema */}
      <div className="hud-corner-left" ref={leftCornerRef}>
        <div className="top-menu-wrap widgets-menu-wrap" id="widgets-menu-wrap">
          <button
            type="button"
            className="icon-btn top-menu-trigger"
            id="btn-widgets-menu"
            title="Menu Widget & Sistema"
            aria-expanded={openMenu === "widgets"}
            aria-haspopup="true"
            onClick={(e) => {
              e.stopPropagation();
              toggleMenu("widgets");
            }}
          >
            <IconWidgetsGrid />
          </button>

          {openMenu === "widgets" && (
            <div className="top-menu-panels">
              <div className="top-menu-dropdown" id="widgets-menu-dropdown" role="menu" aria-label="Widget e impostazioni di sistema">
                {menuPlugins.map((plugin) => (
                  <button
                    key={plugin.id}
                    type="button"
                    className="top-menu-item"
                    role="menuitem"
                    onClick={() => {
                      setOpenMenu("none");
                      setSystemSubmenuOpen(false);
                      onOpenPlugin(plugin.id);
                    }}
                  >
                    <span className="menu-icon">{plugin.icon}</span>
                    <span className="menu-label">{plugin.title}</span>
                  </button>
                ))}

                <div className="top-menu-divider" />

                <button
                  type="button"
                  className={`top-menu-item widget-submenu-trigger${systemSubmenuOpen ? " is-open" : ""}`}
                  id="btn-system-submenu"
                  role="menuitem"
                  aria-haspopup="menu"
                  aria-controls="system-submenu-dropdown"
                  aria-expanded={systemSubmenuOpen}
                  onClick={(e) => {
                    e.stopPropagation();
                    setSystemSubmenuOpen((prev) => !prev);
                  }}
                >
                  <span className="menu-icon"><IconSettings /></span>
                  <span className="menu-label">Sistema</span>
                  <span className="submenu-chevron" aria-hidden="true">
                    <IconChevronRight />
                  </span>
                </button>
              </div>

              {systemSubmenuOpen && (
                <div
                  className="top-menu-dropdown widget-submenu-flyout"
                  id="system-submenu-dropdown"
                  role="menu"
                  aria-label="Sottomenu Sistema"
                >
                  <button
                    type="button"
                    className="top-menu-item"
                    id="btn-open-info"
                    role="menuitem"
                    onClick={() => {
                      setOpenMenu("none");
                      setSystemSubmenuOpen(false);
                      onOpenPlugin("system");
                    }}
                  >
                    <span className="menu-icon"><IconInfo /></span>
                    <span className="menu-label">Info</span>
                  </button>
                  <button
                    type="button"
                    className="top-menu-item"
                    id="btn-open-themes"
                    role="menuitem"
                    onClick={() => {
                      setOpenMenu("none");
                      setSystemSubmenuOpen(false);
                      onOpenThemes();
                    }}
                  >
                    <span className="menu-icon"><IconPalette /></span>
                    <span className="menu-label">Aspetto</span>
                  </button>
                  <button
                    type="button"
                    className="top-menu-item"
                    id="btn-open-voices"
                    role="menuitem"
                    onClick={() => {
                      setOpenMenu("none");
                      setSystemSubmenuOpen(false);
                      onOpenVoices();
                    }}
                  >
                    <span className="menu-icon"><IconMic /></span>
                    <span className="menu-label">Voci</span>
                  </button>
                  <button
                    type="button"
                    className="top-menu-item"
                    id="btn-open-settings"
                    role="menuitem"
                    onClick={() => {
                      setOpenMenu("none");
                      setSystemSubmenuOpen(false);
                      onOpenSettings();
                    }}
                  >
                    <span className="menu-icon"><IconKey /></span>
                    <span className="menu-label">Chiavi</span>
                  </button>
                  <button
                    type="button"
                    className="top-menu-item"
                    id="btn-open-storage"
                    role="menuitem"
                    onClick={() => {
                      setOpenMenu("none");
                      setSystemSubmenuOpen(false);
                      onOpenStorage();
                    }}
                  >
                    <span className="menu-icon"><IconDatabase /></span>
                    <span className="menu-label">Backup</span>
                  </button>
                  <button
                    type="button"
                    className="top-menu-item"
                    id="btn-toggle-tv-mode"
                    role="menuitem"
                    onClick={() => {
                      setOpenMenu("none");
                      setSystemSubmenuOpen(false);
                      onToggleTvMode();
                    }}
                  >
                    <span className="menu-icon"><IconTv /></span>
                    <span className="menu-label">Modalità TV ({tvMode ? "ON" : "OFF"})</span>
                  </button>
                  {onOpenQuickOverlay && (
                    <button
                      type="button"
                      className="top-menu-item"
                      id="btn-open-quick-overlay"
                      role="menuitem"
                      title="Apri il pannello rapido ATLAS (Ctrl+K)"
                      onClick={() => {
                        setOpenMenu("none");
                        setSystemSubmenuOpen(false);
                        onOpenQuickOverlay();
                      }}
                    >
                      <span className="menu-icon"><IconSparkles /></span>
                      <span className="menu-label">Richiamo rapido (Ctrl+K)</span>
                    </button>
                  )}
                  {isDesktopNative && onToggleAutostart && (
                    <button
                      type="button"
                      className="top-menu-item"
                      id="btn-toggle-autostart"
                      role="menuitem"
                      title="Avvia ATLAS automaticamente in background all'accensione del PC"
                      onClick={() => {
                        setOpenMenu("none");
                        setSystemSubmenuOpen(false);
                        onToggleAutostart();
                      }}
                    >
                      <span className="menu-icon"><IconRefresh /></span>
                      <span className="menu-label">
                        Avvio automatico PC ({autostartEnabled ? "ON" : "OFF"})
                      </span>
                    </button>
                  )}
                  {isDesktopNative && onToggleHotkey && (
                    <button
                      type="button"
                      className="top-menu-item"
                      id="btn-toggle-hotkey"
                      role="menuitem"
                      title="Attiva o disattiva la scorciatoia globale da tastiera (Ctrl+Shift+Spazio)"
                      onClick={() => {
                        setOpenMenu("none");
                        setSystemSubmenuOpen(false);
                        onToggleHotkey();
                      }}
                    >
                      <span className="menu-icon"><IconKeyboard /></span>
                      <span className="menu-label">
                        Scorciatoia globale ({hotkeyEnabled ? "ON" : "OFF"})
                      </span>
                    </button>
                  )}
                </div>
              )}
            </div>
          )}
        </div>
      </div>

      {/* Notifica Pop-up Temporanea Briefing / Attività */}
      {briefingToast && (
        <div
          className={`briefing-toast${briefingToast.severity === "warning" || briefingToast.severity === "critical" ? " is-warning" : ""}`}
          role="status"
          aria-live="polite"
        >
          <button
            type="button"
            className="briefing-toast-main"
            title="Apri Attività e Briefing"
            onClick={openActivityModal}
          >
            <span className="briefing-toast-ico" aria-hidden="true">
              <IconSparkles />
            </span>
            <span className="briefing-toast-copy">
              <span className="briefing-toast-title">{briefingToast.title}</span>
              <span className="briefing-toast-body">{briefingToast.body}</span>
            </span>
          </button>
          <button
            type="button"
            className="small-btn briefing-toast-close"
            title="Chiudi notifica"
            aria-label="Chiudi notifica"
            onClick={(e) => {
              e.stopPropagation();
              onDismissBriefingToast();
            }}
          >
            <IconClose />
          </button>
        </div>
      )}

      {/* Angolo In Alto a Destra: Pill Focus + Centro Notifiche & Attività/Briefing */}
      <div className="hud-corner-right" ref={rightCornerRef}>
        {focusState?.active && (
          <button
            type="button"
            className="hud-focus-pill"
            id="btn-hud-focus-pill"
            title={`Focus attivo: ${focusState.label} — clicca per gestire`}
            onClick={() => onOpenPlugin("routines")}
          >
            <IconTimer />
            <span>FOCUS {focusClock}</span>
          </button>
        )}
        <div className="notif-menu-wrap" id="notif-menu-wrap">
          <button
            type="button"
            className={`icon-btn notif-trigger${errCount > 0 ? " has-error" : warnCount > 0 ? " has-warning" : proactiveCount > 0 ? " has-proactive" : ""}`}
            id="btn-notifications"
            title="Notifiche, Attività e log di sistema"
            aria-expanded={openMenu === "notif"}
            aria-haspopup="true"
            onClick={(e) => {
              e.stopPropagation();
              toggleMenu("notif");
            }}
          >
            <IconBell />
            <span
              className={`notif-badge${totalCount === 0 ? " hidden" : errCount > 0 ? " err" : warnCount > 0 ? " warn" : " info"}`}
              id="notif-badge"
            >
              {totalCount > 99 ? "99+" : totalCount}
            </span>
          </button>

          {openMenu === "notif" && (
            <div className="notif-dropdown" id="notif-dropdown" role="region" aria-label="Notifiche, attività e log di sistema">
              <div className="notif-header">
                <span className="notif-title">
                  NOTIFICHE
                  {notifDigest?.shield_active && (
                    <span className="notif-shield-badge">SCUDO ATTIVO</span>
                  )}
                </span>
                <div className="notif-header-btns">
                  <button
                    type="button"
                    className="small-btn"
                    title="Configura filtro notifiche e Focus"
                    onClick={() => {
                      setOpenMenu("none");
                      onOpenPlugin("routines");
                    }}
                  >
                    Filtro
                  </button>
                  <button
                    type="button"
                    className="small-btn notif-clear-btn"
                    id="btn-clear-notifications"
                    title="Svuota log di sistema"
                    onClick={onClearNotifications}
                  >
                    <IconTrash />
                    <span>Svuota</span>
                  </button>
                </div>
              </div>

              {(briefingSummary || proactiveAlerts.length > 0) && (
                <div className="notif-proactive-section">
                  <div className="notif-section-title">ATTIVITÀ &amp; BRIEFING</div>
                  {briefingSummary && (
                    <button
                      type="button"
                      className="notif-proactive-item is-briefing"
                      onClick={openActivityModal}
                    >
                      <div className="notif-meta">
                        <span className="notif-meta-left">
                          <span className="notif-level-tag">BRIEFING</span>
                          <span className="notif-source">Attività del giorno</span>
                        </span>
                        <span>Apri &rarr;</span>
                      </div>
                      <div className="notif-msg">
                        {briefingSummary.weather_summary ||
                          briefingSummary.highlights[0] ||
                          briefingSummary.greeting}
                      </div>
                    </button>
                  )}
                  {proactiveAlerts.map((alert) => (
                    <div
                      key={alert.id}
                      className={`notif-proactive-item${alert.severity === "warning" || alert.severity === "critical" ? " is-warning" : ""}`}
                    >
                      <button
                        type="button"
                        className="notif-proactive-body-btn"
                        onClick={openActivityModal}
                      >
                        <div className="notif-meta">
                          <span className="notif-meta-left">
                            <span className="notif-level-tag">
                              {alert.severity === "warning" || alert.severity === "critical" ? "AVVISO" : "ATTIVITÀ"}
                            </span>
                            <span className="notif-source">{alert.title}</span>
                          </span>
                        </div>
                        <div className="notif-msg">{alert.body}</div>
                      </button>
                      <button
                        type="button"
                        className="small-btn notif-dismiss-btn"
                        title="Rimuovi notifica"
                        aria-label={`Rimuovi ${alert.title}`}
                        onClick={(e) => {
                          e.stopPropagation();
                          onDismissProactiveAlert(alert.id);
                        }}
                      >
                        &times;
                      </button>
                    </div>
                  ))}
                </div>
              )}

              <div className="notif-section-title">LOG DI SISTEMA</div>
              <ul className="notif-list" id="notif-list">
                {displayNotifications.length === 0 ? (
                  <li className="notif-empty">
                    {notifDigest?.shield_active
                      ? "Nessun avviso urgente (Scudo Focus attivo)."
                      : "Nessun errore o avviso nei log."}
                  </li>
                ) : (
                  displayNotifications.map((item, idx) => (
                    <li
                      key={`${item.id}-${item.timestamp}-${idx}`}
                      className={`notif-item ${item.livello === "error" ? "error" : "warning"}`}
                    >
                      <div className="notif-meta">
                        <span className="notif-meta-left">
                          <span className="notif-level-tag">{item.livello === "error" ? "ERRORE" : "AVVISO"}</span>
                          <span className="notif-source">{item.sorgente || "Sistema"}</span>
                        </span>
                        <span>{item.ora || ""}</span>
                      </div>
                      <div className="notif-msg">{item.messaggio}</div>
                    </li>
                  ))
                )}
              </ul>

              {notifDigest && notifDigest.filtered_count > 0 && (
                <div className="notif-digest-dropdown">
                  <div className="notif-section-title">
                    RIEPILOGO RAGGRUPPATO ({notifDigest.filtered_count})
                  </div>
                  <div className="notif-digest-list">
                    {notifDigest.digest_groups.map((g) => (
                      <div key={g.source} className="notif-digest-row">
                        <span>
                          <strong>{g.source}</strong> ({g.count})
                        </span>
                        <span className="notif-digest-msg">{g.latest_message}</span>
                      </div>
                    ))}
                  </div>
                  <button
                    type="button"
                    className="small-btn"
                    onClick={() => {
                      setOpenMenu("none");
                      onOpenPlugin("routines");
                    }}
                  >
                    Impostazioni Filtro
                  </button>
                </div>
              )}
            </div>
          )}
        </div>
      </div>
    </>
  );
});
