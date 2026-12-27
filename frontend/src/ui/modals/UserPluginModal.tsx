/**
 * ATLAS HUD Modal — Renderer Sicuro per Plugin Utente Dichiarativi (Fase 19)
 *
 * Ruolo del file:
 *   Genera dinamicamente componenti modali React a partire da manifest JSON
 *   esterni caricati da `<data_dir>/plugins/*.json`, consentendo all'utente di
 *   estendere l'HUD con form e scorciatoie personalizzate senza scrivere codice.
 *
 * Architettura e flusso dati:
 *   - `createUserPluginComponent(manifest)` agisce da factory che chiude sul
 *     manifest validato e restituisce un componente conforme a `PluginRenderProps`.
 *   - Lo stato del form (`values`) viene inizializzato dai valori di default dei
 *     campi dichiarati nel manifest.
 *   - Alla pressione di un pulsante azione, i segnaposto `{{chiave}}` nel
 *     template vengono risolti tramite `interpolateTemplate` e il risultato
 *     viene instradato o come prompt alla chat di ATLAS (`askAtlasPrompt`) o
 *     come collegamento esterno in una nuova scheda.
 *
 * Vincoli di sicurezza:
 *   - Zero esecuzione di codice arbitrario (`eval`, `Function`, HTML grezzo o
 *     script esterni): il rendering è strettamente dichiarativo via JSX React.
 *   - Le azioni di tipo `"url"` sono vincolate ai soli schemi `http://` e
 *     `https://` e aperte con `noopener,noreferrer` per prevenire reverse
 *     tabnabbing e schemi pericolosi (`javascript:`, `file:`, ecc.).
 *   - I manifest JSON vengono inoltre validati a monte dal backend Rust.
 */

import { useState } from "react";
import { useAtlasPluginData } from "../../core/atlasContext";
import type { PluginRenderProps } from "../../core/pluginRegistry";
import { getTransport } from "../../core/transport";
import type { UserPluginManifest } from "../../core/types";
import { DraggableModal } from "../components/DraggableModal";

// ============================================================================
// 1. Helper Sostituzione Segnaposto `{{chiave}}`
// ============================================================================

/**
 * Sostituisce tutti i segnaposto `{{chiave}}` presenti in una stringa template
 * con il valore corrispondente inserito dall'utente nei campi del plugin.
 *
 * @param tpl - Template dichiarativo proveniente dal manifest (prompt o URL).
 * @param values - Dizionario chiave -> valore corrente dei campi del form.
 * @returns Stringa interpolata; i segnaposto senza valore corrispondente
 *   vengono rimpiazzati con stringa vuota `""` per evitare token residui.
 */
function interpolateTemplate(tpl: string, values: Record<string, string>): string {
  // Ammette solo chiavi alfanumeriche, `_` e `-` con eventuali spazi interni
  return tpl.replace(/\{\{\s*([a-zA-Z0-9_-]+)\s*\}\}/g, (_, key: string) => values[key] ?? "");
}

// ============================================================================
// 2. Factory Modale Dichiarativa `createUserPluginComponent`
// ============================================================================

/**
 * Costruisce un componente React modale sicuro e isolato per un manifest JSON esterno.
 *
 * @param manifest - Definizione dichiarativa del plugin utente (metadati, campi
 *   input e azioni eseguibili), già validata lato backend Rust.
 * @returns Componente React compatibile con il registro plugin dell'HUD
 *   (`PluginRenderProps`: `isOpen`, `onClose`).
 */
export function createUserPluginComponent(manifest: UserPluginManifest) {
  /**
   * Modale generata dinamicamente per il plugin utente corrente.
   *
   * Effetti collaterali:
   *   - Azione `"url"` con schema `http(s)`: apre il link in una nuova finestra
   *     isolata (`noopener,noreferrer`).
   *   - Altre azioni (es. `"prompt"`): invia il testo interpolato alla chat
   *     attiva tramite `askAtlasPrompt` e chiude la modale.
   */
  return function UserExternalPluginModal({ isOpen, onClose }: PluginRenderProps) {
    // Accesso al dispatcher prompt esposto dal contesto principale dell'HUD
    const { askAtlasPrompt } = useAtlasPluginData();
    // Inizializzazione lazy dello stato dei campi una sola volta al mount
    const [values, setValues] = useState<Record<string, string>>(() => {
      const init: Record<string, string> = {};
      for (const f of manifest.fields) {
        init[f.key] = f.default_value || "";
      }
      return init;
    });

    /**
     * Risolve il template dell'azione selezionata ed esegue l'operazione sicura.
     *
     * @param kind - Tipo di azione dichiarata (`"url"` oppure invio prompt).
     * @param template - Stringa contenente eventuali segnaposto `{{chiave}}`.
     */
    const handleRunAction = (kind: string, template: string) => {
      const resolved = interpolateTemplate(template, values).trim();
      if (!resolved) return;
      // Guardia di sicurezza sullo schema URL: impedisce `javascript:`, `data:`, ecc.
      // Se un'azione `"url"` non rispetta http(s), ricade sul percorso prompt testuale.
      // Preferisce il bridge nativo `openExternalUrl` (evita il blocco `window.open` in WebView2).
      if (kind === "url" && /^https?:\/\//i.test(resolved)) {
        const tr = getTransport();
        if (tr.openExternalUrl) {
          void tr.openExternalUrl(resolved).catch((err) => {
            console.debug("[ATLAS UserPluginModal] Apertura URL esterno rifiutata:", err);
          });
        } else {
          window.open(resolved, "_blank", "noopener,noreferrer");
        }
        return;
      }
      askAtlasPrompt(resolved);
      onClose();
    };

    return (
      <DraggableModal
        id={`user-plugin-${manifest.id}`}
        isOpen={isOpen}
        onClose={onClose}
        title={
          <span className="card-title-ico">
            <span>{manifest.icon_emoji || "🧩"}</span>
            <span>{manifest.title}</span>
          </span>
        }
      >
        <div className="studio-pane">
          {/* Descrizione opzionale e riga di provenienza/versione del manifest */}
          {manifest.description && <p className="routine-card-desc">{manifest.description}</p>}
          <div className="routine-card-meta">
            Plugin utente v{manifest.version || "1.0.0"} · {manifest.source_file || "manifest JSON"}
          </div>

          {/* Campi testuali dichiarativi: ogni ID HTML include `manifest.id` per evitare collisioni */}
          {manifest.fields.map((f) => (
            <div key={f.key} className="settings-field">
              <label htmlFor={`up-${manifest.id}-${f.key}`}>{f.label || f.key}</label>
              <input
                id={`up-${manifest.id}-${f.key}`}
                type="text"
                className="studio-input"
                placeholder={f.placeholder}
                value={values[f.key] ?? ""}
                onChange={(e) => setValues((prev) => ({ ...prev, [f.key]: e.target.value }))}
              />
            </div>
          ))}

          {/* Pulsanti azione: la prima azione riceve stile primario per gerarchia visiva */}
          <div className="studio-inline-row">
            {manifest.actions.map((act, idx) => (
              <button
                key={`${act.label}-${idx}`}
                type="button"
                className={`small-btn${idx === 0 ? " primary" : ""}`}
                onClick={() => handleRunAction(act.kind, act.template)}
              >
                {act.label}
              </button>
            ))}
          </div>
        </div>
      </DraggableModal>
    );
  };
}
