/**
 * ATLAS HUD Frontend - Barra Superiore (Topbar)
 *
 * Gestisce il centro notifiche dei log di sistema, il menu dinamico degli
 * elementi/plugin attivabili e il menu principale azioni (Aspetto, Voci,
 * Chiavi, Modalita' TV D-pad, Riavvia, Spegni).
 */

import { useEffect, useRef, useState } from "react";
import type { AtlasPluginDefinition } from "../../core/pluginRegistry";
import type { NotificaSistema } from "../../core/types";
import {
  IconBell,
  IconDatabase,
  IconKey,
  IconKeyboard,
  IconMenuLines,
  IconMic,
  IconPalette,
  IconPower,
  IconRefresh,
  IconSparkles,
  IconTrash,
  IconTv,
  IconWidgetsGrid,
} from "../icons";

// ============================================================================
// 1. Tipi Props Topbar
// ============================================================================

export interface TopbarProps {
  notifications: NotificaSistema[];
  menuPlugins: AtlasPluginDefinition[];
  tvMode: boolean;
  isDesktopNative?: boolean;
  autostartEnabled?: boolean;
  hotkeyEnabled?: boolean;
  restarting: boolean;
  onRefreshNotifications: () => void;
  onClearNotifications: () => void;
  onOpenPlugin: (pluginId: string) => void;
  onOpenQuickOverlay?: () => void;
  onOpenThemes: () => void;
  onOpenVoices: () => void;
  onOpenSettings: () => void;
  onOpenStorage: () => void;
  onToggleTvMode: () => void;
  onToggleAutostart?: () => void;
  onToggleHotkey?: () => void;
  onRestartServer: () => void;
  onOpenShutdown: () => void;
}

type OpenDropdown = "none" | "notif" | "widgets" | "menu";

// ============================================================================
// 2. Componente Topbar
// ============================================================================

/** Renderizza la barra superiore HUD con menu a mutua esclusione. */
export function Topbar({
  notifications,
  menuPlugins,
  tvMode,
  isDesktopNative = false,
  autostartEnabled = false,
  hotkeyEnabled = false,
  restarting,
  onRefreshNotifications,
  onClearNotifications,
  onOpenPlugin,
  onOpenQuickOverlay,
  onOpenThemes,
  onOpenVoices,
  onOpenSettings,
  onOpenStorage,
  onToggleTvMode,
  onToggleAutostart,
  onToggleHotkey,
  onRestartServer,
  onOpenShutdown,
}: TopbarProps) {
  const [openMenu, setOpenMenu] = useState<OpenDropdown>("none");
  const actionsRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    const onDocClick = (e: MouseEvent) => {
      if (actionsRef.current && !actionsRef.current.contains(e.target as Node)) {
        setOpenMenu("none");
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpenMenu("none");
    };
    document.addEventListener("click", onDocClick);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("click", onDocClick);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, []);

  const errCount = notifications.filter((n) => n.livello === "error").length;
  const warnCount = notifications.filter((n) => n.livello !== "error").length;
  const totalCount = notifications.length;

  const toggleMenu = (target: OpenDropdown) => {
    setOpenMenu((prev) => {
      const next = prev === target ? "none" : target;
      if (next === "notif") onRefreshNotifications();
      return next;
    });
  };

  return (
    <header className="topbar">
      <div className="brand" />
      <span className="brand-title">ATLAS</span>

      <div className="top-actions" ref={actionsRef}>
        {/* Centro Notifiche Log */}
        <div className="notif-menu-wrap" id="notif-menu-wrap">
          <button
            type="button"
            className={`icon-btn notif-trigger${errCount > 0 ? " has-error" : warnCount > 0 ? " has-warning" : ""}`}
            id="btn-notifications"
            title="Notifiche e log di sistema"
            aria-expanded={openMenu === "notif"}
            aria-haspopup="true"
            onClick={(e) => {
              e.stopPropagation();
              toggleMenu("notif");
            }}
          >
            <IconBell />
            <span
              className={`notif-badge${totalCount === 0 ? " hidden" : errCount > 0 ? " err" : " warn"}`}
              id="notif-badge"
            >
              {totalCount > 99 ? "99+" : totalCount}
            </span>
          </button>

          {openMenu === "notif" && (
            <div className="notif-dropdown" id="notif-dropdown" role="region" aria-label="Notifiche ed errori di sistema">
              <div className="notif-header">
                <span className="notif-title">NOTIFICHE</span>
                <button
                  type="button"
                  className="small-btn notif-clear-btn"
                  id="btn-clear-notifications"
                  title="Svuota notifiche"
                  onClick={onClearNotifications}
                >
                  <IconTrash />
                  <span>Svuota</span>
                </button>
              </div>
              <ul className="notif-list" id="notif-list">
                {notifications.length === 0 ? (
                  <li className="notif-empty">Nessun errore o avviso nei log.</li>
                ) : (
                  notifications.map((item, idx) => (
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
            </div>
          )}
        </div>

        {/* Menu Dinamico Elementi / Plugin */}
        <div className="top-menu-wrap widgets-menu-wrap" id="widgets-menu-wrap">
          <button
            type="button"
            className="icon-btn top-menu-trigger"
            id="btn-widgets-menu"
            title="Elementi da visualizzare"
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
            <div className="top-menu-dropdown" id="widgets-menu-dropdown" role="menu" aria-label="Elementi da visualizzare">
              {menuPlugins.map((plugin) => (
                <button
                  key={plugin.id}
                  type="button"
                  className="top-menu-item"
                  role="menuitem"
                  onClick={() => {
                    setOpenMenu("none");
                    onOpenPlugin(plugin.id);
                  }}
                >
                  <span className="menu-icon">{plugin.icon}</span>
                  <span className="menu-label">{plugin.title}</span>
                </button>
              ))}
            </div>
          )}
        </div>

        {/* Menu Azioni Principali */}
        <div className="top-menu-wrap" id="top-menu-wrap">
          <button
            type="button"
            className="icon-btn top-menu-trigger"
            id="btn-top-menu"
            title="Menu azioni"
            aria-expanded={openMenu === "menu"}
            aria-haspopup="true"
            onClick={(e) => {
              e.stopPropagation();
              toggleMenu("menu");
            }}
          >
            <IconMenuLines />
          </button>

          {openMenu === "menu" && (
            <div className="top-menu-dropdown" id="top-menu-dropdown" role="menu">
              <button
                type="button"
                className="top-menu-item"
                id="btn-open-themes"
                role="menuitem"
                onClick={() => {
                  setOpenMenu("none");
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
                  onOpenStorage();
                }}
              >
                <span className="menu-icon"><IconDatabase /></span>
                <span className="menu-label">Memoria & Backup</span>
              </button>
              <button
                type="button"
                className="top-menu-item"
                id="btn-toggle-tv-mode"
                role="menuitem"
                onClick={() => {
                  setOpenMenu("none");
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
                    onToggleHotkey();
                  }}
                >
                  <span className="menu-icon"><IconKeyboard /></span>
                  <span className="menu-label">
                    Scorciatoia globale ({hotkeyEnabled ? "ON" : "OFF"})
                  </span>
                </button>
              )}
              <div className="top-menu-divider" />
              <button
                type="button"
                className={`top-menu-item btn-restart${restarting ? " restarting" : ""}`}
                id="btn-restart"
                role="menuitem"
                disabled={restarting}
                onClick={() => {
                  setOpenMenu("none");
                  onRestartServer();
                }}
              >
                <span className="menu-icon"><IconRefresh /></span>
                <span className="menu-label">Riavvia server</span>
              </button>
              <button
                type="button"
                className="top-menu-item btn-shutdown"
                id="btn-shutdown"
                role="menuitem"
                onClick={() => {
                  setOpenMenu("none");
                  onOpenShutdown();
                }}
              >
                <span className="menu-icon"><IconPower /></span>
                <span className="menu-label">Spegni ATLAS</span>
              </button>
            </div>
          )}
        </div>
      </div>
    </header>
  );
}
