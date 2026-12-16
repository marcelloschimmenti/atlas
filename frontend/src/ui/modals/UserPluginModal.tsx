/**
 * ATLAS HUD Modal - Renderer Sicuro per Plugin Utente Dichiarativi (Fase 19)
 *
 * Renderizza interfacce generate da manifest JSON (`<data_dir>/plugins/*.json`)
 * senza esecuzione di codice arbitrario: campi form e pulsanti di invio prompt ad ATLAS
 * o apertura link `http(s)://` validati lato Rust.
 */

import { useState } from "react";
import { useAtlasPluginData } from "../../core/atlasContext";
import type { PluginRenderProps } from "../../core/pluginRegistry";
import type { UserPluginManifest } from "../../core/types";
import { DraggableModal } from "../components/DraggableModal";

// ============================================================================
// 1. Helper Sostituzione Segnaposto `{{chiave}}`
// ============================================================================

function interpolateTemplate(tpl: string, values: Record<string, string>): string {
  return tpl.replace(/\{\{\s*([a-zA-Z0-9_-]+)\s*\}\}/g, (_, key: string) => values[key] ?? "");
}

// ============================================================================
// 2. Factory Modale Dichiarativa `createUserPluginComponent`
// ============================================================================

/** Costruisce il componente React modale sicuro per un manifest JSON esterno. */
export function createUserPluginComponent(manifest: UserPluginManifest) {
  return function UserExternalPluginModal({ isOpen, onClose }: PluginRenderProps) {
    const { askAtlasPrompt } = useAtlasPluginData();
    const [values, setValues] = useState<Record<string, string>>(() => {
      const init: Record<string, string> = {};
      for (const f of manifest.fields) {
        init[f.key] = f.default_value || "";
      }
      return init;
    });

    const handleRunAction = (kind: string, template: string) => {
      const resolved = interpolateTemplate(template, values).trim();
      if (!resolved) return;
      if (kind === "url" && /^https?:\/\//i.test(resolved)) {
        window.open(resolved, "_blank", "noopener,noreferrer");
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
          {manifest.description && <p className="routine-card-desc">{manifest.description}</p>}
          <div className="routine-card-meta">
            Plugin utente v{manifest.version || "1.0.0"} · {manifest.source_file || "manifest JSON"}
          </div>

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
