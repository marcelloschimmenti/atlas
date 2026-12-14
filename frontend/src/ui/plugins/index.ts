/**
 * ATLAS HUD Frontend - Registrazione Centralizzata Plugin Predefiniti
 *
 * Registra i widget e le modali built-in nel PluginRegistry all'avvio
 * dell'applicazione, rendendo immediata l'aggiunta di futuri plugin.
 */

import { pluginRegistry } from "../../core/pluginRegistry";
import { annotationsPlugin } from "./annotationsPlugin";
import { knowledgePlugin } from "./knowledgePlugin";
import { opsPlugin } from "./opsPlugin";
import { proactivePlugin } from "./proactivePlugin";
import { productivityPlugin } from "./productivityPlugin";
import { routinesPlugin } from "./routinesPlugin";
import { smarthomePlugin } from "./smarthomePlugin";
import { systemPlugin } from "./systemPlugin";
import { weatherPlugin } from "./weatherPlugin";
import { workspacePlugin } from "./workspacePlugin";

let registered = false;

/** Registra una sola volta tutti i plugin integrati di ATLAS. */
export function registerBuiltinPlugins(): void {
  if (registered) return;
  registered = true;
  pluginRegistry.register(annotationsPlugin);
  pluginRegistry.register(proactivePlugin);
  pluginRegistry.register(routinesPlugin);
  pluginRegistry.register(productivityPlugin);
  pluginRegistry.register(knowledgePlugin);
  pluginRegistry.register(smarthomePlugin);
  pluginRegistry.register(opsPlugin);
  pluginRegistry.register(systemPlugin);
  pluginRegistry.register(weatherPlugin);
  pluginRegistry.register(workspacePlugin);
}
