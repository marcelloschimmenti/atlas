/**
 * ATLAS HUD Frontend - Registro Dichiarativo Plugin, Widget e Viste
 *
 * Consente di registrare in modo modulare widget sidebar, modali on-demand
 * e future viste interattive senza accoppiare la topbar o il layout alle
 * singole implementazioni.
 */

import type { ComponentType, ReactNode } from "react";

// ============================================================================
// 1. Contratti Plugin HUD
// ============================================================================

export type PluginSlot = "sidebar" | "modal" | "view";

export interface PluginRenderProps {
  isOpen: boolean;
  onClose: () => void;
  onOpenPlugin: (pluginId: string) => void;
}

export interface AtlasPluginDefinition {
  id: string;
  title: string;
  description: string;
  slot: PluginSlot;
  order?: number;
  showInWidgetsMenu?: boolean;
  icon: ReactNode;
  render: ComponentType<PluginRenderProps>;
}

// ============================================================================
// 2. Implementazione PluginRegistry
// ============================================================================

class PluginRegistryStore {
  private readonly plugins = new Map<string, AtlasPluginDefinition>();
  private externalIds = new Set<string>();

  /** Registra o aggiorna un plugin/widget nel catalogo dell'HUD. */
  register(def: AtlasPluginDefinition): void {
    this.plugins.set(def.id, def);
  }

  /** Sostituisce dinamicamente l'elenco dei plugin esterni dichiarativi caricati dall'utente. */
  syncExternalPlugins(defs: AtlasPluginDefinition[]): void {
    for (const oldId of this.externalIds) {
      this.plugins.delete(oldId);
    }
    this.externalIds = new Set(defs.map((d) => d.id));
    for (const def of defs) {
      this.plugins.set(def.id, def);
    }
  }

  /** Restituisce tutti i plugin registrati ordinati per priorita'. */
  getAll(): AtlasPluginDefinition[] {
    return Array.from(this.plugins.values()).sort((a, b) => (a.order ?? 100) - (b.order ?? 100));
  }

  /** Filtra i plugin destinati a uno specifico slot dell'interfaccia. */
  getBySlot(slot: PluginSlot): AtlasPluginDefinition[] {
    return this.getAll().filter((p) => p.slot === slot);
  }

  /** Restituisce i plugin attivabili dal pulsante centrale della topbar. */
  getMenuPlugins(): AtlasPluginDefinition[] {
    return this.getAll().filter((p) => p.showInWidgetsMenu !== false && p.slot !== "sidebar");
  }

  /** Cerca un plugin per identificativo univoco. */
  getById(id: string): AtlasPluginDefinition | undefined {
    return this.plugins.get(id);
  }
}

export const pluginRegistry = new PluginRegistryStore();
