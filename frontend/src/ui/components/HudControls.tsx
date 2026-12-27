/**
 * ATLAS HUD Frontend — Controlli HUD Superiori, Sottomenu Flyout & Toast Briefing
 *
 * @module ui/components/HudControls
 *
 * @description
 * Raggruppa la plancia di comando perimetrale nella parte superiore dell'HUD:
 * - **Striscia di trascinamento finestra Desktop** (`data-tauri-drag-region`) per la finestra
 *   borderless nativa su Tauri 2 (Windows/macOS/Linux).
 * - **Angolo superiore sinistro (`hud-corner-left`)**:
 *   - Menu principale Widget con **sottomenu flyout laterali** (`Chat` e `Sistema`) la cui
 *     altezza massima viene calcolata dinamicamente in `useLayoutEffect` per non uscire mai
 *     dal bordo inferiore dello schermo.
 *   - Centro Notifiche & `Attività & Briefing` con badge numerico prioritario (errori > avvisi
 *     > alert proattivi), supporto **Scudo Focus** e riepilogo raggruppato (`notifDigest`).
 * - **Pila secondaria sinistra (`hud-left-sub`)**: pulsante vocale continuo **Live ("Hey ATLAS")**
 *   e pillola timer **Focus** quando una sessione è attiva.
 * - **Angolo superiore destro (`hud-corner-right`)**: selettore modelli raggruppato per provider
 *   (posizionato dinamicamente verso il basso o verso l'alto in base allo spazio disponibile),
 *   toggle ragionamento `Rapido`/`Profondo` e controlli finestra Desktop nativi (Riduci,
 *   Ingrandisci/Ripristina sincronizzato via `onResized`, Nascondi in Tray).
 * - **Pillola Meteo (`#weather-mini`)**: posizionata sotto i controlli finestra con stato live,
 *   cache offline o disconnesso.
 * - **Pop-up temporaneo (`briefing-toast`)**: notifica non invasiva centrata in alto per
 *   nuovi Briefing o alert proattivi.
 *
 * Accessibilità (WCAG) & Prestazioni:
 * - Menu e flyout espongono `role="menu"`, `role="menuitem"`, `role="listbox"`, `aria-haspopup`,
 *   `aria-expanded` e `aria-controls`; chiusura unificata via clic esterno e tasto `Escape`.
 * - Il toast briefing usa `role="status"` e `aria-live="polite"`.
 * - Memoizzato con `React.memo` per limitare i re-render durante lo streaming della chat.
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
  IconLive,
  IconMic,
  IconNotes,
  IconPalette,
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

/**
 * Payload del banner pop-up temporaneo visualizzato in alto al centro dell'HUD.
 */
export interface BriefingToastData {
  /** Identificativo univoco usato per deduplicare i toast già mostrati. */
  id: string;
  /** Titolo sintetico del briefing o dell'alert proattivo. */
  title: string;
  /** Testo riassuntivo di una riga visualizzato nel banner. */
  body: string;
  /** Gravità semantica che attiva lo stile di avviso (`warning`/`critical`). */
  severity?: "info" | "warning" | "critical" | string;
}

/**
 * Proprietà pubbliche del componente {@link HudControls}.
 */
export interface HudControlsProps {
  /** Elenco unificato delle notifiche server + client. */
  notifications: NotificaSistema[];
  /** Alert proattivi attivi generati dal motore Attività & Briefing. */
  proactiveAlerts: ProactiveAlert[];
  /** Snapshot del briefing mattutino/giornaliero corrente (se disponibile). */
  briefingSummary: MorningBriefingSnapshot | null;
  /** Eventuale banner toast temporaneo attualmente visibile. */
  briefingToast: BriefingToastData | null;
  /** Plugin registrati con visibilità nel menu Widget. */
  menuPlugins: AtlasPluginDefinition[];
  /** Stato della modalità navigazione TV D-pad. */
  tvMode: boolean;
  /** `true` quando ATLAS gira in shell desktop nativa Tauri (abilita controlli finestra e drag strip). */
  isDesktopNative?: boolean;
  /** Stato live della sessione Focus (timer `MM:SS` mostrato sotto la riga Live/TV). */
  focusState?: FocusSessionState | null;
  /** Riepilogo notifiche filtrate quando lo Scudo Focus è attivo. */
  notifDigest?: NotificationDigestSummary | null;
  /** Elenco deduplicato dei modelli AI sincronizzati dai provider attivi. */
  models: ModelloAi[];
  /** Tooltip informativo sul trigger del selettore modelli (es. conteggio modelli o errore). */
  modelsTitle: string;
  /** UID univoco (`provider::model`) del modello attualmente selezionato. */
  selectedUid: string;
  /** `true` se esiste almeno una chiave API / provider AI configurato. */
  aiControlsEnabled: boolean;
  /** `true` per risposta rapida, `false` per ragionamento profondo. */
  fastThinking: boolean;
  /** Ultimo snapshot meteo ricevuto (live o in cache offline). */
  weather: WeatherData | null;
  /** Numero di appunti/fatti salvati nella chat corrente (mostrato come badge nel sottomenu Chat). */
  notesCount: number;
  /** Abilita il comando "Salva" nel sottomenu Chat solo se ci sono contenuti utente/appunti. */
  canSaveChat: boolean;
  /** Avvia una nuova conversazione salvando automaticamente quella corrente. */
  onNewChat: () => void;
  /** Apre la modale con l'archivio delle chat salvate. */
  onOpenSavedChats: () => void;
  /** Salva manualmente la conversazione corrente. */
  onSaveChat: () => void;
  /** Apre la modale Appunti della chat. */
  onOpenNotes: () => void;
  /** Seleziona un nuovo modello AI tramite UID `provider::model`. */
  onSelectModel: (uid: string) => void;
  /** Alterna tra modalità ragionamento rapido e profondo. */
  onToggleThinking: () => void;
  /** Apre la modale dettagli Meteo e previsioni. */
  onOpenWeather: () => void;
  /** Richiede aggiornamento immediato delle notifiche server all'apertura del pannello. */
  onRefreshNotifications: () => void;
  /** Svuota i log e le notifiche client/server. */
  onClearNotifications: () => void;
  /** Rimuove un singolo alert proattivo dal Centro Notifiche. */
  onDismissProactiveAlert: (alertId: string) => void;
  /** Chiude manualmente il banner pop-up Briefing/Attività. */
  onDismissBriefingToast: () => void;
  /** Apre la modale di un plugin tramite identificativo (`"weather"`, `"proactive"`, `"routines"`, `"system"`, ...). */
  onOpenPlugin: (pluginId: string) => void;
  /** Apre la modale Aspetto (tema, colore, font). */
  onOpenThemes: () => void;
  /** Apre la modale Voci TTS & Wake Word. */
  onOpenVoices: () => void;
  /** Apre la modale Chiavi API. */
  onOpenSettings: () => void;
  /** Apre la modale Memoria, Backup & Continuità E2EE. */
  onOpenStorage: () => void;
  /** Riapre la procedura guidata iniziale (Onboarding). */
  onOpenOnboarding?: () => void;
  /** Attiva/disattiva la modalità TV D-pad tramite il pulsante dedicato in alto a sinistra. */
  onToggleTvMode: () => void;
  /** `true` quando il rilevamento vocale continuo Wake Word ("Hey ATLAS") è abilitato. */
  wakeWordEnabled?: boolean;
  /** Stato runtime del motore Wake Word mostrato nel tooltip. */
  wakeWordStatus?: WakeWordStatus;
  /** Attiva/disattiva la modalità vocale continua Live ("Hey ATLAS"). */
  onToggleWakeWord?: () => void;
}

/** Quale menu a tendina principale è attualmente aperto nell'HUD superiore. */
type OpenDropdown = "none" | "notif" | "widgets" | "models";

// ============================================================================
// 2. Componente HudControls
// ============================================================================

/**
 * Renderizza i controlli superiori agli angoli dell'HUD, i sottomenu flyout
 * (`Chat`/`Sistema`), il selettore modelli e il pop-up temporaneo Briefing/Attività.
 *
 * @param props Dati di stato e callback fornite dal componente radice `App`.
 */
export const HudControls = memo(function HudControls({
  notifications,
  proactiveAlerts,
  briefingSummary,
  briefingToast,
  menuPlugins,
  tvMode,
  isDesktopNative = false,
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
  onOpenThemes,
  onOpenVoices,
  onOpenSettings,
  onOpenStorage,
  onOpenOnboarding,
  onToggleTvMode,
  wakeWordEnabled = false,
  wakeWordStatus = "idle",
  onToggleWakeWord,
}: HudControlsProps) {
  // Menu principale attualmente aperto (`none` | `notif` | `widgets` | `models`).
  const [openMenu, setOpenMenu] = useState<OpenDropdown>("none");
  // Sottomenu flyout aperto lateralmente rispetto al menu Widget (`none` | `chat` | `tools` | `system`).
  const [openSubmenu, setOpenSubmenu] = useState<"none" | "chat" | "tools" | "system">("none");
  // Stato di espansione del sotto-gruppo annidato "Impostazioni" dentro "Sistema".
  const [settingsSubmenuOpen, setSettingsSubmenuOpen] = useState(false);
  // Stili inline calcolati dinamicamente per ancorare il dropdown modelli dentro la viewport.
  const [menuStyle, setMenuStyle] = useState<React.CSSProperties>({});
  // Riflette lo stato massimizzato della finestra nativa Tauri per alternare icona massimizza/ripristina.
  const [winMaximized, setWinMaximized] = useState(false);
  // Ref DOM per click-outside e misure di posizionamento geometrico dei dropdown/flyout.
  const leftCornerRef = useRef<HTMLDivElement | null>(null);
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const rightCornerRef = useRef<HTMLDivElement | null>(null);
  const widgetsMenuRef = useRef<HTMLDivElement | null>(null);
  const submenuRef = useRef<HTMLDivElement | null>(null);
  const settingsSubmenuRef = useRef<HTMLDivElement | null>(null);

  // Il selettore modelli si abilita solo se l'AI è configurata e almeno un modello è stato sincronizzato.
  const canEnablePicker = aiControlsEnabled && models.length > 0;

  // Raggruppa i modelli sincronizzati per provider preservando l'ordine ricevuto dal catalogo.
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

  // Modello attivo corrente (con fallback sicuro al primo elemento dell'elenco).
  const activeModel = useMemo(
    () => models.find((m) => m.uid === selectedUid) || models[0] || null,
    [models, selectedUid],
  );

  // Etichetta leggibile mostrata sul pulsante del selettore modelli.
  const selectedLabel = canEnablePicker && activeModel
    ? (activeModel.label && activeModel.label !== activeModel.id ? activeModel.label : activeModel.id)
    : "";

  /**
   * Calcola posizione (`top`/`bottom`/`left`), larghezza e `maxHeight` del dropdown modelli
   * affinché resti sempre entro i margini del viewport (aprendo verso l'alto se lo spazio sotto è scarso).
   */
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

  // Richiude il dropdown modelli se il catalogo viene svuotato o disabilitato.
  useEffect(() => {
    if (!canEnablePicker) {
      setOpenMenu((prev) => (prev === "models" ? "none" : prev));
    }
  }, [canEnablePicker]);

  // Chiusura globale su click esterno o tasto Escape + riposizionamento live su resize/scroll.
  useEffect(() => {
    const onDocClick = (e: MouseEvent) => {
      const target = e.target as Node | null;
      const inLeft = leftCornerRef.current && target ? leftCornerRef.current.contains(target) : false;
      const inRight = rightCornerRef.current && target ? rightCornerRef.current.contains(target) : false;
      if (!inLeft && !inRight) {
        setOpenMenu("none");
        setOpenSubmenu("none");
        setSettingsSubmenuOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setOpenMenu("none");
        setOpenSubmenu("none");
        setSettingsSubmenuOpen(false);
      }
    };
    const onViewportChange = () => {
      if (openMenu === "models") updateMenuPosition();
    };
    document.addEventListener("click", onDocClick);
    document.addEventListener("keydown", onKeyDown);
    window.addEventListener("resize", onViewportChange);
    // `capture: true` per intercettare anche scroll di contenitori annidati.
    window.addEventListener("scroll", onViewportChange, true);
    return () => {
      document.removeEventListener("click", onDocClick);
      document.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("resize", onViewportChange);
      window.removeEventListener("scroll", onViewportChange, true);
    };
  }, [openMenu]);

  // Limita l'altezza dei menu/flyout in `useLayoutEffect` prima del paint per evitare flicker/overflow.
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
      // Posiziona il flyout "Impostazioni" a cascata esattamente sotto il bordo di "Sistema".
      if (settingsSubmenuRef.current && submenuRef.current) {
        const topPx = submenuRef.current.offsetTop + submenuRef.current.offsetHeight - 4;
        settingsSubmenuRef.current.style.top = `${topPx}px`;
        const maxLeft = Math.max(12, window.innerWidth - settingsSubmenuRef.current.offsetWidth - 28);
        settingsSubmenuRef.current.style.left = `${Math.min(88, maxLeft)}px`;
        fitToViewport(settingsSubmenuRef.current);
      }
    };
    updateHeights();
    window.addEventListener("resize", updateHeights);
    return () => {
      window.removeEventListener("resize", updateHeights);
    };
  }, [openMenu, openSubmenu, settingsSubmenuOpen]);

  // Sincronizza in tempo reale lo stato massimizzato della finestra borderless su Desktop nativo Tauri.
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

  // Quando lo Scudo Focus è attivo mostra solo gli elementi urgenti lasciando gli altri nel riepilogo.
  const displayNotifications =
    notifDigest?.shield_active && notifDigest.urgent_items
      ? notifDigest.urgent_items
      : notifications;
  const errCount = displayNotifications.filter((n) => n.livello === "error").length;
  const warnCount = displayNotifications.filter((n) => n.livello !== "error").length;
  const proactiveCount = proactiveAlerts.length + (briefingSummary ? 1 : 0);
  const totalCount = displayNotifications.length + proactiveCount;
  // Formattazione `MM:SS` del countdown per la pillola Focus.
  const focusMM = focusState?.active ? Math.floor((focusState.remaining_seconds || 0) / 60) : 0;
  const focusSS = focusState?.active ? Math.floor((focusState.remaining_seconds || 0) % 60) : 0;
  const focusClock = `${String(focusMM).padStart(2, "0")}:${String(focusSS).padStart(2, "0")}`;

  // Calcolo icona meteo compatta in base a condizione WWO e fascia oraria (giorno/notte).
  const weatherPhase = getWeatherPhase();
  const weatherCond = classifyWeatherCondition(weather?.weather_code, weather?.desc || "");
  const miniEmoji = getWeatherMiniEmoji(weatherCond, weatherPhase.isNight);

  /** Alterna apertura/chiusura di un dropdown principale aggiornando le notifiche o chiudendo eventuali flyout. */
  const toggleMenu = (target: OpenDropdown) => {
    setOpenMenu((prev) => {
      const next = prev === target ? "none" : target;
      if (next === "notif") onRefreshNotifications();
      if (next !== "widgets") {
        setOpenSubmenu("none");
        setSettingsSubmenuOpen(false);
      }
      return next;
    });
  };

  /** Chiude menu e banner toast e apre direttamente il pannello Attività & Briefing (`proactive`). */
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

          {/* Pannello principale Widget (3 voci: Chat, Strumenti, Sistema) e relativi flyout */}
          {openMenu === "widgets" && (
            <div className="top-menu-panels">
              <div
                className="top-menu-dropdown"
                id="widgets-menu-dropdown"
                ref={widgetsMenuRef}
                role="menu"
                aria-label="Menu principale Widget, Strumenti e Sistema"
              >
                {/* 1. Trigger del sottomenu flyout "Chat" */}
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
                    setSettingsSubmenuOpen(false);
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

                {/* 2. Trigger del sottomenu flyout "Strumenti" (raggruppa tutti i plugin operativi) */}
                <button
                  type="button"
                  className={`top-menu-item widget-submenu-trigger${openSubmenu === "tools" ? " is-open" : ""}`}
                  id="btn-tools-submenu"
                  role="menuitem"
                  aria-haspopup="menu"
                  aria-controls="tools-submenu-dropdown"
                  aria-expanded={openSubmenu === "tools"}
                  onClick={(e) => {
                    e.stopPropagation();
                    setSettingsSubmenuOpen(false);
                    setOpenSubmenu((prev) => (prev === "tools" ? "none" : "tools"));
                  }}
                >
                  <span className="menu-icon">
                    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                      <path d="M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.77-3.77a6 6 0 0 1-7.94 7.94l-6.91 6.91a2.12 2.12 0 0 1-3-3l6.91-6.91a6 6 0 0 1 7.94-7.94l-3.76 3.76z" />
                    </svg>
                  </span>
                  <span className="menu-label">Strumenti</span>
                  <span className="submenu-chevron" aria-hidden="true">
                    <IconChevronRight />
                  </span>
                </button>

                {/* 3. Trigger del sottomenu flyout "Sistema" */}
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
                    setSettingsSubmenuOpen(false);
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

              {/* Flyout laterale Chat: Nuova, Apri archivio, Salva manuale e Appunti */}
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

              {/* Flyout laterale Strumenti: tutti i plugin operativi registrati (incluso Centro Ops) */}
              {openSubmenu === "tools" && (
                <div
                  className="top-menu-dropdown widget-submenu-flyout widget-submenu-flyout--tools"
                  id="tools-submenu-dropdown"
                  ref={submenuRef}
                  role="menu"
                  aria-label="Sottomenu Strumenti"
                >
                  {menuPlugins.map((plugin) => (
                    <button
                      key={plugin.id}
                      type="button"
                      className="top-menu-item"
                      role="menuitem"
                      onClick={() => {
                        setOpenMenu("none");
                        setOpenSubmenu("none");
                        setSettingsSubmenuOpen(false);
                        onOpenPlugin(plugin.id);
                      }}
                    >
                      <span className="menu-icon">{plugin.icon}</span>
                      <span className="menu-label">{plugin.title}</span>
                    </button>
                  ))}
                </div>
              )}

              {/* Flyout laterale Sistema: Info, Configurazione e sotto-gruppo annidato Impostazioni */}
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
                      setSettingsSubmenuOpen(false);
                      onOpenPlugin("system");
                    }}
                  >
                    <span className="menu-icon"><IconInfo /></span>
                    <span className="menu-label">Info</span>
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
                        setSettingsSubmenuOpen(false);
                        onOpenOnboarding();
                      }}
                    >
                      <span className="menu-icon"><IconSparkles /></span>
                      <span className="menu-label">Configurazione</span>
                    </button>
                  )}
                  <button
                    type="button"
                    className={`top-menu-item widget-submenu-trigger${settingsSubmenuOpen ? " is-open" : ""}`}
                    id="btn-settings-submenu"
                    role="menuitem"
                    aria-haspopup="menu"
                    aria-controls="settings-submenu-dropdown"
                    aria-expanded={settingsSubmenuOpen}
                    onClick={(e) => {
                      e.stopPropagation();
                      setSettingsSubmenuOpen((prev) => !prev);
                    }}
                  >
                    <span className="menu-icon">
                      <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                        <line x1="4" y1="21" x2="4" y2="14" />
                        <line x1="4" y1="10" x2="4" y2="3" />
                        <line x1="12" y1="21" x2="12" y2="12" />
                        <line x1="12" y1="8" x2="12" y2="3" />
                        <line x1="20" y1="21" x2="20" y2="16" />
                        <line x1="20" y1="12" x2="20" y2="3" />
                        <line x1="1" y1="14" x2="7" y2="14" />
                        <line x1="9" y1="8" x2="15" y2="8" />
                        <line x1="17" y1="16" x2="23" y2="16" />
                      </svg>
                    </span>
                    <span className="menu-label">Impostazioni</span>
                    <span className="submenu-chevron" aria-hidden="true">
                      <IconChevronRight />
                    </span>
                  </button>
                </div>
              )}

              {/* Flyout a comparsa di 3° livello "Impostazioni" (sibling per evitare clipping overflow) */}
              {openSubmenu === "system" && settingsSubmenuOpen && (
                <div
                  className="top-menu-dropdown widget-submenu-flyout widget-submenu-flyout--settings"
                  id="settings-submenu-dropdown"
                  ref={settingsSubmenuRef}
                  role="menu"
                  aria-label="Sottomenu Impostazioni"
                >
                  <button
                    type="button"
                    className="top-menu-item"
                    id="btn-open-themes"
                    role="menuitem"
                    onClick={() => {
                      setOpenMenu("none");
                      setOpenSubmenu("none");
                      setSettingsSubmenuOpen(false);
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
                      setSettingsSubmenuOpen(false);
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
                      setSettingsSubmenuOpen(false);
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
                      setSettingsSubmenuOpen(false);
                      onOpenStorage();
                    }}
                  >
                    <span className="menu-icon"><IconDatabase /></span>
                    <span className="menu-label">Backup</span>
                  </button>
                </div>
              )}
            </div>
          )}
        </div>

        {/* Centro Notifiche, Attività & Briefing con badge numerico prioritario */}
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
                    title="Svuota tutte le notifiche, alert e briefing"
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

              {/* Riepilogo raggruppato delle notifiche silenziate quando lo Scudo Focus è attivo */}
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
          {/* Menu listbox personalizzato raggruppato per provider AI */}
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

        {/* Controlli finestra nativi mostrati esclusivamente su Desktop borderless Tauri */}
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

      {/* Pila in alto a sinistra sotto Widget e Notifiche: riga Live + TV (solo icone) ed eventuale pillola Focus */}
      <div className="hud-left-sub">
        <div className="hud-left-sub-row">
          {onToggleWakeWord && (
            <button
              type="button"
              className={`hud-live-btn${wakeWordEnabled ? " active" : ""}`}
              id="btn-wakeword-toggle"
              aria-pressed={wakeWordEnabled}
              aria-label="Live"
              title={
                wakeWordEnabled
                  ? `Live ("Hey ATLAS") attiva (${wakeWordStatus}) — clicca per disattivare`
                  : 'Live — attiva modalità vocale continua ("Hey ATLAS")'
              }
              onClick={onToggleWakeWord}
            >
              <IconLive />
            </button>
          )}

          <button
            type="button"
            className={`hud-live-btn hud-tv-btn${tvMode ? " active" : ""}`}
            id="btn-toggle-tv-mode"
            aria-pressed={tvMode}
            aria-label="TV"
            title={
              tvMode
                ? "TV — modalità D-pad / Fire TV attiva (clicca per disattivare)"
                : "TV — attiva modalità D-pad / telecomando"
            }
            onClick={onToggleTvMode}
          >
            <IconTv />
          </button>
        </div>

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

      {/* Indicatore Meteo in alto a destra, sotto i controlli finestra (live / cache offline / offline) */}
      {(() => {
        const hasWeatherCity = Boolean(weather && weather.citta);
        const isWeatherCached = Boolean(weather && !weather.ok && weather.cached);
        const isWeatherOffline = Boolean(!weather || (!weather.ok && !weather.cached));
        const weatherStateClass = isWeatherCached
          ? " is-cached"
          : isWeatherOffline
            ? " is-offline"
            : "";
        // Costruisce il tooltip adattandolo allo stato effettivo (cache con orario, live o offline).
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
