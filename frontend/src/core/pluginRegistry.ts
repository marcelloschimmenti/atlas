/**
 * ATLAS HUD Frontend - Registro Dichiarativo Plugin, Widget e Viste
 *
 * Ruolo del modulo:
 * Fornisce un registro singleton in memoria (`pluginRegistry`) per dichiarare,
 * ordinare e recuperare dinamicamente i moduli estensibili dell'HUD (widget sidebar,
 * modali on-demand e viste future) senza accoppiare `App.tsx` alle singole implementazioni.
 *
 * Flusso dati:
 * - I plugin built-in vengono registrati all'avvio tramite `registerBuiltinPlugins()`.
 * - I plugin esterni dichiarativi JSON caricati dall'utente vengono sincronizzati via
 *   `syncExternalPlugins()` senza intaccare i plugin integrati.
 * - I menu e il renderer dell'HUD interrogano `getAll()`, `getBySlot()`, `getMenuPlugins()`
 *   e `getById()`.
 *
 * Dipendenze: solo tipi React (`ComponentType`, `ReactNode`).
 * Vincoli & comportamento:
 * - Nessun side effect persistente (solo stato in memoria nella sessione corrente).
 * - L'ordinamento predefinito usa `order ?? 100` così i plugin senza priorità esplicita
 *   si posizionano dopo quelli di sistema principali.
 */

import type { ComponentType, ReactNode } from "react";

// ============================================================================
// 1. Contratti Plugin HUD
// ============================================================================

/**
 * Area dell'HUD in cui un plugin può essere montato.
 * - `"sidebar"`: widget persistente nella barra laterale.
 * - `"modal"`: pannello modale aperto on-demand.
 * - `"view"`: vista dedicata o futura schermata interattiva.
 */
export type PluginSlot = "sidebar" | "modal" | "view";

/**
 * Props standard passate automaticamente dal contenitore HUD al componente `render` del plugin.
 * @property isOpen - Indica se il plugin/modale è attualmente visibile.
 * @property onClose - Callback per chiudere il plugin corrente.
 * @property onOpenPlugin - Callback per aprire un altro plugin tramite il suo `id`.
 */
export interface PluginRenderProps {
  isOpen: boolean;
  onClose: () => void;
  onOpenPlugin: (pluginId: string) => void;
}

/**
 * Definizione dichiarativa completa di un plugin registrabile in ATLAS.
 * @property id - Identificativo univoco del plugin (es. `"weather"`, `"studio"`).
 * @property title - Nome visualizzato nel menu e nell'intestazione del widget.
 * @property description - Descrizione sintetica delle funzionalità offerte.
 * @property slot - Slot di montaggio (`"sidebar"`, `"modal"` o `"view"`).
 * @property order - Priorità numerica crescente di ordinamento (default `100`).
 * @property showInWidgetsMenu - Se `false`, nasconde il plugin dal menu principale Widget.
 * @property icon - Nodo React usato come icona rappresentativa.
 * @property render - Componente React (anche `React.lazy`) che renderizza l'UI del plugin.
 */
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

/**
 * Archivio in memoria dei plugin HUD (sia integrati sia esterni caricati dall'utente).
 * Mantiene separato il set degli ID esterni (`externalIds`) per consentirne la
 * sostituzione atomica durante il ricaricamento senza rimuovere i plugin built-in.
 */
class PluginRegistryStore {
  /** Mappa primaria `id -> definizione plugin`. */
  private readonly plugins = new Map<string, AtlasPluginDefinition>();
  /** Insieme degli ID appartenenti ai plugin esterni sincronizzati dinamicamente. */
  private externalIds = new Set<string>();

  /**
   * Registra un nuovo plugin oppure sovrascrive la definizione esistente con lo stesso `id`.
   * @param def - Definizione dichiarativa del plugin.
   */
  register(def: AtlasPluginDefinition): void {
    this.plugins.set(def.id, def);
  }

  /**
   * Sostituisce dinamicamente l'intero insieme dei plugin esterni dichiarativi dell'utente.
   *
   * Prima elimina tutti i vecchi ID tracciati in `externalIds`, poi aggiorna il set
   * e registra le nuove definizioni. I plugin built-in non presenti in `externalIds`
   * rimangono intatti.
   *
   * @param defs - Nuova lista completa dei plugin esterni validati.
   */
  syncExternalPlugins(defs: AtlasPluginDefinition[]): void {
    for (const oldId of this.externalIds) {
      this.plugins.delete(oldId);
    }
    this.externalIds = new Set(defs.map((d) => d.id));
    for (const def of defs) {
      this.plugins.set(def.id, def);
    }
  }

  /**
   * Restituisce tutti i plugin registrati ordinati per proprietà `order` crescente.
   * Ai plugin privi di `order` viene assegnata priorità neutra `100`.
   * @returns Nuovo array ordinato di definizioni plugin.
   */
  getAll(): AtlasPluginDefinition[] {
    return Array.from(this.plugins.values()).sort((a, b) => (a.order ?? 100) - (b.order ?? 100));
  }

  /**
   * Restituisce solo i plugin destinati allo slot UI specificato, già ordinati per priorità.
   * @param slot - Slot desiderato (`"sidebar"`, `"modal"` o `"view"`).
   */
  getBySlot(slot: PluginSlot): AtlasPluginDefinition[] {
    return this.getAll().filter((p) => p.slot === slot);
  }

  /**
   * Restituisce i plugin da esporre nel menu Widget dell'HUD.
   * Esclude i plugin marcati esplicitamente con `showInWidgetsMenu: false` e quelli
   * assegnati allo slot `"sidebar"` (già visibili in modo permanente).
   */
  getMenuPlugins(): AtlasPluginDefinition[] {
    return this.getAll().filter((p) => p.showInWidgetsMenu !== false && p.slot !== "sidebar");
  }

  /**
   * Recupera una singola definizione plugin per identificativo univoco.
   * @param id - ID del plugin cercato.
   * @returns La definizione trovata oppure `undefined` se non registrata.
   */
  getById(id: string): AtlasPluginDefinition | undefined {
    return this.plugins.get(id);
  }
}

/**
 * Istanza singleton del registro plugin condivisa dall'intero frontend ATLAS.
 */
export const pluginRegistry = new PluginRegistryStore();
