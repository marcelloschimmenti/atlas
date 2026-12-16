/**
 * ATLAS HUD Frontend - Registrazione Centralizzata Plugin Predefiniti (Lazy Code-Splitting)
 *
 * Registra i metadati dei 10 plugin built-in nel PluginRegistry all'avvio
 * caricando i componenti modali on-demand (`React.lazy`) solo all'apertura.
 */

import { createElement, lazy } from "react";
import { pluginRegistry } from "../../core/pluginRegistry";
import {
  IconCalendar,
  IconCamera,
  IconHome,
  IconInfo,
  IconMessageSquare,
  IconNotes,
  IconShield,
  IconSparkles,
  IconTimer,
  IconWeatherSun,
} from "../icons";

// ============================================================================
// 1. Registrazione Lazy dei Plugin HUD Integrati
// ============================================================================

let registered = false;

/** Registra una sola volta tutti i plugin integrati di ATLAS con import dinamico. */
export function registerBuiltinPlugins(): void {
  if (registered) return;
  registered = true;

  pluginRegistry.register({
    id: "annotations",
    title: "Appunti",
    description: "Appunti legati alla chat corrente",
    slot: "modal",
    order: 10,
    showInWidgetsMenu: false,
    icon: createElement(IconNotes),
    render: lazy(() => import("./annotationsPlugin").then((m) => ({ default: m.annotationsPlugin.render }))),
  });

  pluginRegistry.register({
    id: "proactive",
    title: "Attività",
    description: "Attività, Briefing del giorno, alert meteo/calendario e notifiche OS native.",
    slot: "modal",
    order: 25,
    showInWidgetsMenu: true,
    icon: createElement(IconSparkles),
    render: lazy(() => import("./proactivePlugin").then((m) => ({ default: m.proactivePlugin.render }))),
  });

  pluginRegistry.register({
    id: "routines",
    title: "Routine & Focus",
    description: "Routine contestuali automatiche, timer Focus con report 7gg e filtro notifiche.",
    slot: "modal",
    order: 26,
    showInWidgetsMenu: true,
    icon: createElement(IconTimer),
    render: lazy(() => import("./routinesPlugin").then((m) => ({ default: m.routinesPlugin.render }))),
  });

  pluginRegistry.register({
    id: "studio",
    title: "Studio",
    description: "Visione webcam/schermo OCR & debug, clipboard intelligente e generatore di snippet.",
    slot: "modal",
    order: 27,
    showInWidgetsMenu: true,
    icon: createElement(IconCamera),
    render: lazy(() => import("./productivityPlugin").then((m) => ({ default: m.productivityPlugin.render }))),
  });

  pluginRegistry.register({
    id: "knowledge",
    title: "Hub Conoscenza",
    description: "Memoria semantica trasversale, verbali riunioni e messaggistica Telegram/WhatsApp.",
    slot: "modal",
    order: 27,
    showInWidgetsMenu: true,
    icon: createElement(IconMessageSquare),
    render: lazy(() => import("./knowledgePlugin").then((m) => ({ default: m.knowledgePlugin.render }))),
  });

  pluginRegistry.register({
    id: "smarthome",
    title: "Domotica",
    description: "Luci, prese, termostati, tapparelle, scene e Home Assistant",
    slot: "modal",
    order: 28,
    showInWidgetsMenu: true,
    icon: createElement(IconHome),
    render: lazy(() => import("./smarthomePlugin").then((m) => ({ default: m.smarthomePlugin.render }))),
  });

  pluginRegistry.register({
    id: "ops",
    title: "Centro Ops",
    description: "Manutenzione PC, stato rete/VPN, monitoraggio Git/script e automazione browser.",
    slot: "modal",
    order: 29,
    showInWidgetsMenu: true,
    icon: createElement(IconShield),
    render: lazy(() => import("./opsPlugin").then((m) => ({ default: m.opsPlugin.render }))),
  });

  pluginRegistry.register({
    id: "system",
    title: "Info",
    description: "Profilo dispositivo, tachimetri CPU, RAM, Disco, Batteria e lancio app",
    slot: "modal",
    order: 20,
    showInWidgetsMenu: false,
    icon: createElement(IconInfo),
    render: lazy(() => import("./systemPlugin").then((m) => ({ default: m.systemPlugin.render }))),
  });

  pluginRegistry.register({
    id: "weather",
    title: "Meteo",
    description: "Condizioni meteo correnti, GPS e previsioni estese",
    slot: "modal",
    order: 30,
    showInWidgetsMenu: true,
    icon: createElement(IconWeatherSun),
    render: lazy(() => import("./weatherPlugin").then((m) => ({ default: m.weatherPlugin.render }))),
  });

  pluginRegistry.register({
    id: "workspace",
    title: "Workspace",
    description: "Calendario, Attività, Email e Documenti Cloud (Google & Microsoft)",
    slot: "modal",
    order: 25,
    showInWidgetsMenu: true,
    icon: createElement(IconCalendar),
    render: lazy(() => import("./workspacePlugin").then((m) => ({ default: m.workspacePlugin.render }))),
  });
}
