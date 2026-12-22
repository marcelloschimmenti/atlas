/**
 * ATLAS HUD Frontend - Registrazione Centralizzata Plugin Predefiniti (Lazy Code-Splitting)
 *
 * Ruolo del modulo:
 * Popola il `pluginRegistry` con i metadati essenziali (id, titolo, descrizione, icona,
 * ordine, visibilità nel menu Widget) dei 10 plugin integrati di ATLAS.
 *
 * Strategia di performance (code-splitting):
 * - I metadati e le icone SVG leggere vengono registrati subito all'avvio affinché i menu
 *   dell'HUD si aprano istantaneamente.
 * - I componenti modali effettivi vengono caricati solo on-demand tramite `React.lazy()`
 *   e `import(...)` dinamico quando l'utente apre per la prima volta ciascun plugin,
 *   riducendo drasticamente il bundle JS iniziale e il tempo di avvio su mobile/TV.
 *
 * Dipendenze: `react` (`createElement`, `lazy`), `../../core/pluginRegistry`, `../icons`.
 * Vincoli:
 * - La funzione è idempotente grazie al flag modulo `registered` (compatibile con
 *   `React.StrictMode` che monta gli effetti due volte in sviluppo).
 * - I plugin `annotations` e `system` hanno `showInWidgetsMenu: false` perché sono
 *   esposti da voci dedicate del menu Sistema/barra rapida.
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

/** Guardia booleana modulo-locale per assicurare che la registrazione avvenga una sola volta. */
let registered = false;

/**
 * Registra in modo idempotente tutti i 10 plugin integrati nel singleton `pluginRegistry`.
 *
 * Effetti collaterali: inserisce definizioni `slot: "modal"` con renderer `React.lazy`
 * in `pluginRegistry`. Non avvia alcun fetch di rete o import di moduli fino al primo
 * rendering effettivo della modale richiesta.
 */
export function registerBuiltinPlugins(): void {
  if (registered) return;
  registered = true;

  // --- Appunti contestuali alla chat (non mostrato nel menu Widget principale) ---
  pluginRegistry.register({
    id: "annotations",
    title: "Appunti",
    description: "Appunti legati alla chat corrente",
    slot: "modal",
    order: 10,
    showInWidgetsMenu: false,
    icon: createElement(IconNotes),
    // Adatta l'export nominato del modulo plugin al formato `{ default: Component }` richiesto da `React.lazy`.
    render: lazy(() => import("./annotationsPlugin").then((m) => ({ default: m.annotationsPlugin.render }))),
  });

  // --- Attività, Briefing del giorno e notifiche proattive ---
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

  // --- Routine contestuali e timer Focus ---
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

  // --- Studio multimodale: visione webcam/schermo OCR, clipboard e snippet ---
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

  // --- Hub Conoscenza: RAG documenti, memoria semantica, verbali e messaggistica ---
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

  // --- Domotica e integrazione Home Assistant ---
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

  // --- Centro Ops: manutenzione, rete/VPN, Git/script, browser e server MCP ---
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

  // --- Info sistema, telemetria e Mesh LAN (esposto dal sottomenu Sistema) ---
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

  // --- Meteo locale, ricerca città e previsioni estese ---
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

  // --- Workspace: calendario, email, cloud e standard aperti CalDAV/CardDAV ---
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
