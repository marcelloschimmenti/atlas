/**
 * ATLAS HUD Frontend - Controlli HUD Superiori & Notifica Pop-up Attività
 *
 * Gestisce i controlli superiori agli angoli e il banner temporaneo:
 * - Menu Widget (sottomenu "Chat", widget Meteo/Attività/Workspace/Domotica +
 *   sottomenu "Sistema"), Centro Notifiche & "Attività & Briefing", e sotto di
 *   essi in pila il pulsante vocale Live ("Hey ATLAS") e l'eventuale pill Focus
 *   in alto a sinistra
 * - Selettore modelli linguistici, toggle ragionamento, controlli finestra
 *   Desktop e indicatore Meteo cliccabile sotto di essi in alto a destra
 * - Notifica pop-up temporanea Briefing/Attività al centro in alto dell'HUD
 */

import { memo, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { AtlasPluginDefinition } from "../../core/pluginRegistry";
import type { WakeWordStatus } from "../../core/voiceWakeWord";
import type {
  FocusSessionState,
  ModelloAi,
  MorningBriefingSnapshot,
  NotificaSistema,
  NotificationDigestSummary,
  ProactiveAlert,
  WeatherData,
} from "../../core/types";
import {
  classifyWeatherCondition,
  getWeatherMiniEmoji,
  getWeatherPhase,
  IconBell,
  IconChevronRight,
  IconClose,
  IconDatabase,
  IconInfo,
  IconKey,
  IconKeyboard,
  IconLive,
  IconMic,
  IconNotes,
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
  models: ModelloAi[];
  modelsTitle: string;
  selectedUid: string;
  aiControlsEnabled: boolean;
  fastThinking: boolean;
  weather: WeatherData | null;
  notesCount: number;
  canSaveChat: boolean;
  onNewChat: () => void;
  onOpenSavedChats: () => void;
  onSaveChat: () => void;
  onOpenNotes: () => void;
  onSelectModel: (uid: string) => void;
  onToggleThinking: () => void;
  onOpenWeather: () => void;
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
  onOpenOnboarding?: () => void;
  onToggleTvMode: () => void;
  onToggleAutostart?: () => void;
  onToggleHotkey?: () => void;
  wakeWordEnabled?: boolean;
  wakeWordStatus?: WakeWordStatus;
  onToggleWakeWord?: () => void;
}

type OpenDropdown = "none" | "notif" | "widgets" | "models";

// ============================================================================
// 2. Componente HudControls
// ============================================================================

/** Renderizza i controlli superiori dell'HUD e il pop-up temporaneo Attività. */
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
  models,
  modelsTitle,
  selectedUid,
  aiControlsEnabled,
  fastThinking,
  weather,
  notesCount,
  canSaveChat,
  onNewChat,
  onOpenSavedChats,
  onSaveChat,
  onOpenNotes,
  onSelectModel,
  onToggleThinking,
  onOpenWeather,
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
  onOpenOnboarding,
  onToggleTvMode,
  onToggleAutostart,
  onToggleHotkey,
  wakeWordEnabled = false,
  wakeWordStatus = "idle",
  onToggleWakeWord,
}: HudControlsProps) {
  const [openMenu, setOpenMenu] = useState<OpenDropdown>("none");
  const [openSubmenu, setOpenSubmenu] = useState<"none" | "chat" | "system">("none");
  const [menuStyle, setMenuStyle] = useState<React.CSSProperties>({});
  const [winMaximized, setWinMaximized] = useState(false);
  const leftCornerRef = useRef<HTMLDivElement | null>(null);
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const rightCornerRef = useRef<HTMLDivElement | null>(null);
  const widgetsMenuRef = useRef<HTMLDivElement | null>(null);
  const submenuRef = useRef<HTMLDivElement | null>(null);

  const canEnablePicker = aiControlsEnabled && models.length > 0;

  // Raggruppa i modelli sincronizzati per provider preservando l'ordine
  const groupedModels = useMemo(() => {
    const map = new Map<string, { label: string; items: ModelloAi[] }>();
    for (const m of models) {
      const prov = m.provider || "gemini";
      const provLabel = m.provider_label || prov;
      if (!map.has(prov)) map.set(prov, { label: provLabel, items: [] });
      map.get(prov)!.items.push(m);
    }
    return Array.from(map.entries());
  }, [models]);

  const activeModel = useMemo(
    () => models.find((m) => m.uid === selectedUid) || models[0] || null,
    [models, selectedUid],
  );

  const selectedLabel = canEnablePicker && activeModel
    ? (activeModel.label && activeModel.label !== activeModel.id ? activeModel.label : activeModel.id)
    : "";

  const updateMenuPosition = () => {
    const trigger = triggerRef.current;
    if (!trigger) return;
    const rect = trigger.getBoundingClientRect();
    const margin = 10;
    const width = Math.min(Math.max(rect.width, 270), window.innerWidth - margin * 2);
    const spaceBelow = Math.max(0, window.innerHeight - rect.bottom - margin);
    const spaceAbove = Math.max(0, rect.top - margin);
    const openUpward = spaceBelow < 180 && spaceAbove > spaceBelow;
    const maxHeight = Math.max(120, Math.min(340, openUpward ? spaceAbove : spaceBelow));
    const idealLeft = rect.left;
    const left = Math.min(Math.max(margin, idealLeft), Math.max(margin, window.innerWidth - width - margin));

    setMenuStyle({
      width: `${width}px`,
      left: `${left}px`,
      maxHeight: `${maxHeight}px`,
      top: openUpward ? "auto" : `${rect.bottom + 6}px`,
      bottom: openUpward ? `${window.innerHeight - rect.top + 6}px` : "auto",
    });
  };

  useEffect(() => {
    if (!canEnablePicker) {
      setOpenMenu((prev) => (prev === "models" ? "none" : prev));
    }
  }, [canEnablePicker]);

  useEffect(() => {
    const onDocClick = (e: MouseEvent) => {
      const target = e.target as Node | null;
      const inLeft = leftCornerRef.current && target ? leftCornerRef.current.contains(target) : false;
      const inRight = rightCornerRef.current && target ? rightCornerRef.current.contains(target) : false;
      if (!inLeft && !inRight) {
        setOpenMenu("none");
        setOpenSubmenu("none");
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setOpenMenu("none");
        setOpenSubmenu("none");
      }
    };
    const onViewportChange = () => {
      if (openMenu === "models") updateMenuPosition();
    };
    document.addEventListener("click", onDocClick);
    document.addEventListener("keydown", onKeyDown);
    window.addEventListener("resize", onViewportChange);
    window.addEventListener("scroll", onViewportChange, true);
    return () => {
      document.removeEventListener("click", onDocClick);
      document.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("resize", onViewportChange);
      window.removeEventListener("scroll", onViewportChange, true);
    };
  }, [openMenu]);

  // Limita l'altezza dei menu/sottomenu solo se eccedono il bordo inferiore della finestra
  useLayoutEffect(() => {
    if (openMenu !== "widgets") return;
    const fitToViewport = (el: HTMLDivElement | null) => {
      if (!el) return;
      const rect = el.getBoundingClientRect();
      const avail = Math.max(120, Math.floor(window.innerHeight - rect.top - 12));
      el.style.maxHeight = `${avail}px`;
    };
    const updateHeights = () => {
      fitToViewport(widgetsMenuRef.current);
      fitToViewport(submenuRef.current);
    };
    updateHeights();
    window.addEventListener("resize", updateHeights);
    return () => {
      window.removeEventListener("resize", updateHeights);
    };
  }, [openMenu, openSubmenu]);

  // Sincronizza lo stato massimizzato della finestra borderless su Desktop nativo
  useEffect(() => {
    if (!isDesktopNative) return;
    let active = true;
    let unlisten: (() => void) | null = null;
    try {
      const appWindow = getCurrentWindow();
      const syncMaximized = () => {
        void appWindow
          .isMaximized()
          .then((max) => {
            if (active) setWinMaximized(max);
          })
          .catch(() => {});
      };
      syncMaximized();
      void appWindow
        .onResized(() => {
          syncMaximized();
        })
        .then((fn) => {
          if (active) unlisten = fn;
          else fn();
        })
        .catch(() => {});
    } catch { }
    return () => {
      active = false;
      if (unlisten) unlisten();
    };
  }, [isDesktopNative]);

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

  const weatherPhase = getWeatherPhase();
  const weatherCond = classifyWeatherCondition(weather?.weather_code, weather?.desc || "");
  const miniEmoji = getWeatherMiniEmoji(weatherCond, weatherPhase.isNight);

  const toggleMenu = (target: OpenDropdown) => {
    setOpenMenu((prev) => {
      const next = prev === target ? "none" : target;
      if (next === "notif") onRefreshNotifications();
      if (next !== "widgets") setOpenSubmenu("none");
      return next;
    });
  };

  const openActivityModal = () => {
    setOpenMenu("none");
    setOpenSubmenu("none");
    onDismissBriefingToast();
    onOpenPlugin("proactive");
  };

  return (
    <>
      {/* Area superiore trasparente trascinabile della finestra borderless Desktop */}
      {isDesktopNative && (
        <div
          className="hud-window-drag-strip"
          data-tauri-drag-region
          aria-hidden="true"
        />
      )}

      {/* Angolo In Alto a Sinistra: Menu Widget + Sottomenu Sistema + Notifiche */}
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
              <div
                className="top-menu-dropdown"
                id="widgets-menu-dropdown"
                ref={widgetsMenuRef}
                role="menu"
                aria-label="Widget e impostazioni di sistema"
              >
                <button
                  type="button"
                  className={`top-menu-item widget-submenu-trigger${openSubmenu === "chat" ? " is-open" : ""}`}
                  id="btn-chat-submenu"
                  role="menuitem"
                  aria-haspopup="menu"
                  aria-controls="chat-submenu-dropdown"
                  aria-expanded={openSubmenu === "chat"}
                  onClick={(e) => {
                    e.stopPropagation();
                    setOpenSubmenu((prev) => (prev === "chat" ? "none" : "chat"));
                  }}
                >
                  <span className="menu-icon">
                    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                      <path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z" />
                    </svg>
                  </span>
                  <span className="menu-label">Chat</span>
                  <span className="submenu-chevron" aria-hidden="true">
                    <IconChevronRight />
                  </span>
                </button>

                <div className="top-menu-divider" />

                {menuPlugins.map((plugin) => (
                  <button
                    key={plugin.id}
                    type="button"
                    className="top-menu-item"
                    role="menuitem"
                    onClick={() => {
                      setOpenMenu("none");
                      setOpenSubmenu("none");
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
                  className={`top-menu-item widget-submenu-trigger${openSubmenu === "system" ? " is-open" : ""}`}
                  id="btn-system-submenu"
                  role="menuitem"
                  aria-haspopup="menu"
                  aria-controls="system-submenu-dropdown"
                  aria-expanded={openSubmenu === "system"}
                  onClick={(e) => {
                    e.stopPropagation();
                    setOpenSubmenu((prev) => (prev === "system" ? "none" : "system"));
                  }}
                >
                  <span className="menu-icon"><IconSettings /></span>
                  <span className="menu-label">Sistema</span>
                  <span className="submenu-chevron" aria-hidden="true">
                    <IconChevronRight />
                  </span>
                </button>
              </div>

              {openSubmenu === "chat" && (
                <div
                  className="top-menu-dropdown widget-submenu-flyout widget-submenu-flyout--top"
                  id="chat-submenu-dropdown"
                  ref={submenuRef}
                  role="menu"
                  aria-label="Sottomenu Chat"
                >
                  <button
                    type="button"
                    className="top-menu-item"
                    id="btn-new-chat"
                    title="Salva la chat corrente e avvia una nuova chat"
                    disabled={!aiControlsEnabled}
                    role="menuitem"
                    onClick={() => {
                      setOpenMenu("none");
                      setOpenSubmenu("none");
                      onNewChat();
                    }}
                  >
                    <span className="menu-icon">
                      <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
                        <line x1="12" y1="5" x2="12" y2="19" />
                        <line x1="5" y1="12" x2="19" y2="12" />
                      </svg>
                    </span>
                    <span className="menu-label">Nuova</span>
                  </button>
                  <button
                    type="button"
                    className="top-menu-item"
                    id="btn-saved-chats"
                    title="Apri elenco chat salvate"
                    disabled={!aiControlsEnabled}
                    role="menuitem"
                    onClick={() => {
                      setOpenMenu("none");
                      setOpenSubmenu("none");
                      onOpenSavedChats();
                    }}
                  >
                    <span className="menu-icon">
                      <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                        <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" />
                      </svg>
                    </span>
                    <span className="menu-label">Apri...</span>
                  </button>
                  <button
                    type="button"
                    className="top-menu-item"
                    id="btn-save-chat"
                    title={canSaveChat ? "Salva manualmente la chat corrente" : "Nessun messaggio o appunto da salvare"}
                    disabled={!aiControlsEnabled || !canSaveChat}
                    role="menuitem"
                    onClick={() => {
                      setOpenMenu("none");
                      setOpenSubmenu("none");
                      onSaveChat();
                    }}
                  >
                    <span className="menu-icon">
                      <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                        <path d="M19 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h11l5 5v11a2 2 0 0 1-2 2z" />
                        <polyline points="17 21 17 13 7 13 7 21" />
                        <polyline points="7 3 7 8 15 8" />
                      </svg>
                    </span>
                    <span className="menu-label">Salva</span>
                  </button>
                  <button
                    type="button"
                    className="top-menu-item"
                    id="btn-chat-notes"
                    title="Appunti di questa chat"
                    role="menuitem"
                    onClick={() => {
                      setOpenMenu("none");
                      setOpenSubmenu("none");
                      onOpenNotes();
                    }}
                  >
                    <span className="menu-icon"><IconNotes /></span>
                    <span className="menu-label">Appunti</span>
                    {notesCount > 0 && <span className="chat-notes-badge">{notesCount}</span>}
                  </button>
                </div>
              )}

              {openSubmenu === "system" && (
                <div
                  className="top-menu-dropdown widget-submenu-flyout"
                  id="system-submenu-dropdown"
                  ref={submenuRef}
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
                      setOpenSubmenu("none");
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
                      setOpenSubmenu("none");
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
                      setOpenSubmenu("none");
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
                      setOpenSubmenu("none");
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
                      setOpenSubmenu("none");
                      onOpenStorage();
                    }}
                  >
                    <span className="menu-icon"><IconDatabase /></span>
                    <span className="menu-label">Backup</span>
                  </button>
                  {onOpenOnboarding && (
                    <button
                      type="button"
                      className="top-menu-item"
                      id="btn-open-onboarding"
                      role="menuitem"
                      onClick={() => {
                        setOpenMenu("none");
                        setOpenSubmenu("none");
                        onOpenOnboarding();
                      }}
                    >
                      <span className="menu-icon"><IconSparkles /></span>
                      <span className="menu-label">Guida iniziale</span>
                    </button>
                  )}
                  <button
                    type="button"
                    className="top-menu-item"
                    id="btn-toggle-tv-mode"
                    role="menuitem"
                    onClick={() => {
                      setOpenMenu("none");
                      setOpenSubmenu("none");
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
                        setOpenSubmenu("none");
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
                        setOpenSubmenu("none");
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
                        setOpenSubmenu("none");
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

      {/* Angolo In Alto a Destra: Selettore Modelli, Ragionamento & Controlli Finestra */}
      <div className="hud-corner-right" ref={rightCornerRef}>
        <div className="hud-model-controls">
          <div className={`model-picker${!canEnablePicker ? " is-disabled" : ""}${openMenu === "models" ? " open" : ""}`} id="model-picker">
            <button
              ref={triggerRef}
              type="button"
              className="model-picker-trigger"
              id="model-picker-trigger"
              aria-haspopup="listbox"
              aria-expanded={openMenu === "models"}
              aria-controls="model-picker-menu"
              title={modelsTitle}
              disabled={!canEnablePicker}
              onClick={(e) => {
                e.stopPropagation();
                if (!canEnablePicker) return;
                if (openMenu !== "models") updateMenuPosition();
                toggleMenu("models");
              }}
            >
              <span className="model-picker-label" id="model-picker-label">{selectedLabel}</span>
              <svg className="ui-ico model-picker-chevron" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.1" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                <polyline points="6 9 12 15 18 9" />
              </svg>
            </button>

            {openMenu === "models" && canEnablePicker && (
              <div
                className="model-picker-menu"
                id="model-picker-menu"
                role="listbox"
                aria-label="Modelli linguistici disponibili"
                style={menuStyle}
              >
                {groupedModels.map(([prov, group]) => (
                  <div key={prov} className="model-group" role="group" aria-label={group.label}>
                    <div className="model-group-header">{group.label}</div>
                    {group.items.map((m) => {
                      const displayName = m.label && m.label !== m.id ? m.label : m.id;
                      const isSel = m.uid === (activeModel?.uid || "");
                      return (
                        <button
                          key={m.uid}
                          type="button"
                          className={`model-option${isSel ? " selected" : ""}`}
                          role="option"
                          aria-selected={isSel}
                          onClick={(e) => {
                            e.stopPropagation();
                            setOpenMenu("none");
                            onSelectModel(m.uid);
                          }}
                        >
                          <span className="model-option-info">
                            <span className="model-option-name">{displayName}</span>
                            {m.label && m.label !== m.id && (
                              <span className="model-option-id">{m.id}</span>
                            )}
                          </span>
                          <svg className="model-option-check" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                            <polyline points="20 6 9 17 4 12" />
                          </svg>
                        </button>
                      );
                    })}
                  </div>
                ))}
              </div>
            )}
          </div>

          <button
            type="button"
            className={`small-btn thinking-toggle-btn${fastThinking ? "" : " deep-mode"}`}
            id="btn-thinking-mode"
            disabled={!aiControlsEnabled}
            title={
              !aiControlsEnabled
                ? "Inserisci almeno una chiave API per selezionare la modalità di ragionamento"
                : fastThinking
                  ? "Risposta rapida (clicca per passare a ragionamento profondo)"
                  : "Ragionamento profondo (clicca per passare a risposta rapida)"
            }
            aria-label="Alterna modalità risposta rapida o ragionamento profondo"
            onClick={onToggleThinking}
          >
            {fastThinking ? (
              <>
                <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
                  <polygon points="13 2 3 14 12 14 11 22 21 10 12 10 13 2" />
                </svg>
                <span className="btn-label">Rapido</span>
              </>
            ) : (
              <>
                <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                  <path d="M12 4.5a2.5 2.5 0 0 0-4.96-.46 2.5 2.5 0 0 0-1.98 3 2.5 2.5 0 0 0-1.32 4.24 3 3 0 0 0 .34 5.58 2.5 2.5 0 0 0 2.96 3.08A2.5 2.5 0 0 0 12 19.5V4.5Z" />
                  <path d="M12 4.5a2.5 2.5 0 0 1 4.96-.46 2.5 2.5 0 0 1 1.98 3 2.5 2.5 0 0 1 1.32 4.24 3 3 0 0 1-.34 5.58 2.5 2.5 0 0 1-2.96 3.08A2.5 2.5 0 0 1 12 19.5V4.5Z" />
                </svg>
                <span className="btn-label">Profondo</span>
              </>
            )}
          </button>
        </div>

        {isDesktopNative && (
          <>
            <span className="hud-win-divider" aria-hidden="true" />
            <div className="hud-win-controls" role="group" aria-label="Controlli finestra">
              <button
                type="button"
                className="hud-win-btn"
                id="btn-win-minimize"
                title="Riduci a icona"
                aria-label="Riduci a icona"
                onClick={() => {
                  try {
                    void getCurrentWindow().minimize().catch(() => {});
                  } catch { }
                }}
              >
                <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.1" strokeLinecap="round" aria-hidden="true">
                  <line x1="5" y1="12" x2="19" y2="12" />
                </svg>
              </button>
              <button
                type="button"
                className="hud-win-btn"
                id="btn-win-maximize"
                title={winMaximized ? "Ripristina finestra" : "Ingrandisci finestra"}
                aria-label={winMaximized ? "Ripristina finestra" : "Ingrandisci finestra"}
                onClick={() => {
                  try {
                    const win = getCurrentWindow();
                    void win
                      .toggleMaximize()
                      .then(() => win.isMaximized())
                      .then((max) => setWinMaximized(max))
                      .catch(() => {});
                  } catch { }
                }}
              >
                {winMaximized ? (
                  <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                    <rect x="4" y="8" width="11" height="11" rx="1.5" />
                    <path d="M9 8V5.5A1.5 1.5 0 0 1 10.5 4H18.5A1.5 1.5 0 0 1 20 5.5V13.5A1.5 1.5 0 0 1 18.5 15H15" />
                  </svg>
                ) : (
                  <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                    <rect x="5" y="5" width="14" height="14" rx="2" />
                  </svg>
                )}
              </button>
              <button
                type="button"
                className="hud-win-btn is-close"
                id="btn-win-close"
                title="Nascondi nella barra di sistema"
                aria-label="Nascondi nella barra di sistema"
                onClick={() => {
                  try {
                    void getCurrentWindow().close().catch(() => {});
                  } catch { }
                }}
              >
                <IconClose />
              </button>
            </div>
          </>
        )}
      </div>

      {/* Pila in alto a sinistra sotto Widget e Notifiche: Live + eventuale pillola Focus */}
      {(onToggleWakeWord || focusState?.active) && (
        <div className="hud-left-sub">
          {onToggleWakeWord && (
            <button
              type="button"
              className={`hud-live-btn${wakeWordEnabled ? " active" : ""}`}
              id="btn-wakeword-toggle"
              aria-pressed={wakeWordEnabled}
              title={
                wakeWordEnabled
                  ? `Modalità Live ("Hey ATLAS") attiva (${wakeWordStatus}) — clicca per disattivare`
                  : 'Attiva modalità vocale Live ("Hey ATLAS")'
              }
              onClick={onToggleWakeWord}
            >
              <IconLive />
              <span>Live</span>
            </button>
          )}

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
        </div>
      )}

      {/* Indicatore Meteo in alto a destra, sotto i controlli finestra */}
      {(() => {
        const hasWeatherCity = Boolean(weather && weather.citta);
        const isWeatherCached = Boolean(weather && !weather.ok && weather.cached);
        const isWeatherOffline = Boolean(!weather || (!weather.ok && !weather.cached));
        const weatherStateClass = isWeatherCached
          ? " is-cached"
          : isWeatherOffline
            ? " is-offline"
            : "";
        const weatherTitle = isWeatherCached && weather
          ? `${weather.citta}: ${weather.temp_c}°C (dati in cache${weather.cached_at ? ` · ${weather.cached_at}` : ""} — offline)`
          : weather && weather.ok && weather.citta
            ? `${weather.citta}: ${weather.temp_c}°C — apri dettagli meteo e previsioni`
            : "Meteo offline o non disponibile — clicca per dettagli o aggiorna";
        return (
          <button
            type="button"
            className={`weather-mini hud-weather-pill${weatherStateClass}`}
            id="weather-mini"
            title={weatherTitle}
            onClick={onOpenWeather}
          >
            <span className="weather-mini-ico" aria-hidden="true">
              {hasWeatherCity ? miniEmoji : "🌡️"}
            </span>
            <span className="weather-mini-temp">
              {hasWeatherCity && weather ? `${weather.temp_c}°C` : "--°C"}
            </span>
            {hasWeatherCity && weather && (
              <span className="weather-mini-city">{weather.citta}</span>
            )}
            {isWeatherCached && <span className="weather-mini-tag">Cache</span>}
            {isWeatherOffline && !hasWeatherCity && (
              <span className="weather-mini-tag is-off">Offline</span>
            )}
          </button>
        );
      })()}
    </>
  );
});
