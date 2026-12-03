/**
 * ATLAS HUD Modal - Personalizzazione Aspetto (Tema, Layout, Colori, Font)
 *
 * Applica in tempo reale l'anteprima delle combinazioni estetiche selezionate
 * e ripristina i valori precedenti in caso di annullamento.
 */

import { useEffect, useState } from "react";
import { COLORI_HUD, FONT_HUD, LAYOUTS_HUD, MODI_TEMA_HUD } from "../../core/constants";
import { DraggableModal } from "../components/DraggableModal";
import { IconPalette } from "../icons";

// ============================================================================
// 1. Tipi & Helper Modalita' Tema
// ============================================================================

export interface AppearanceConfig {
  modeId: string;
  layoutId: string;
  colorId: string;
  fontId: string;
}

export interface AppearanceModalProps {
  isOpen: boolean;
  saved: AppearanceConfig;
  onPreview: (cfg: AppearanceConfig) => void;
  onCancel: () => void;
  onSave: (cfg: AppearanceConfig) => Promise<void> | void;
}

/** Determina se la modalita' chiara e' attiva in base alla scelta utente e al tema OS. */
export function isLightModeActive(modeId: string): boolean {
  if (modeId === "chiaro") return true;
  if (modeId === "sistema" && typeof window !== "undefined" && window.matchMedia) {
    return window.matchMedia("(prefers-color-scheme: light)").matches;
  }
  return false;
}

// ============================================================================
// 2. Componente AppearanceModal
// ============================================================================

/** Renderizza la modale di personalizzazione estetica dell'HUD. */
export function AppearanceModal({ isOpen, saved, onPreview, onCancel, onSave }: AppearanceModalProps) {
  const [draft, setDraft] = useState<AppearanceConfig>(saved);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (isOpen) {
      setDraft(saved);
    }
  }, [isOpen, saved]);

  const updateDraft = (patch: Partial<AppearanceConfig>) => {
    const next = { ...draft, ...patch };
    setDraft(next);
    onPreview(next);
  };

  const activeColor = COLORI_HUD.find((c) => c.id === draft.colorId) || COLORI_HUD[0];
  const isLight = isLightModeActive(draft.modeId);
  const previewBg = isLight ? activeColor.lightBg : activeColor.bg;
  const previewAccent = isLight ? activeColor.lightAccent : activeColor.accent;
  const previewSecondary = isLight ? activeColor.lightSecondary : activeColor.secondary;
  const previewBorder = isLight ? "rgba(15, 23, 42, 0.16)" : "rgba(255, 255, 255, 0.14)";

  return (
    <DraggableModal
      id="theme-modal"
      isOpen={isOpen}
      onClose={onCancel}
      cardClassName="modal-wide"
      title={
        <span className="card-title-ico">
          <IconPalette />
          PERSONALIZZA INTERFACCIA HUD
        </span>
      }
    >
      <div className="customizer-body">
        <div className="customizer-section-title">1. MODALITÀ TEMA</div>
        <div className="mode-grid" id="mode-grid">
          {MODI_TEMA_HUD.map((m) => (
            <div
              key={m.id}
              className={`mode-card${m.id === draft.modeId ? " active" : ""}`}
              onClick={() => updateDraft({ modeId: m.id })}
            >
              <span className="mode-card-icon">{m.icon}</span>
              <div className="theme-info">
                <strong>{m.nome}</strong>
                <small>{m.desc}</small>
              </div>
            </div>
          ))}
        </div>

        <div className="customizer-section-title">2. DISPOSIZIONE WIDGET (LAYOUT)</div>
        <div className="theme-grid" id="layout-grid">
          {LAYOUTS_HUD.map((l) => (
            <div
              key={l.id}
              className={`theme-card${l.id === draft.layoutId ? " active" : ""}`}
              onClick={() => updateDraft({ layoutId: l.id })}
            >
              <div
                className={`theme-preview-box ${l.wfClass}`}
                style={{ background: previewBg, borderColor: previewBorder }}
              >
                {l.blocks.map((b, idx) =>
                  b.isCore ? (
                    <div key={idx} style={{ gridArea: "core", display: "flex", alignItems: "center" }}>
                      <div className="wf-core" style={{ color: previewAccent }} />
                    </div>
                  ) : (
                    <div
                      key={idx}
                      className="wf-block"
                      style={{
                        gridArea: b.area,
                        color: b.area === "chat" ? previewSecondary : previewAccent,
                      }}
                    >
                      {b.label}
                    </div>
                  ),
                )}
              </div>
              <div className="theme-info">
                <strong>{l.nome}</strong>
                <small>{l.desc}</small>
              </div>
            </div>
          ))}
        </div>

        <div className="customizer-section-title">3. COMBINAZIONE COLORI</div>
        <div className="color-grid" id="color-grid">
          {COLORI_HUD.map((c) => {
            const swBg = isLight ? c.lightBg : c.bg;
            const swAccent = isLight ? c.lightAccent : c.accent;
            const swSecondary = isLight ? c.lightSecondary : c.secondary;
            return (
              <div
                key={c.id}
                className={`color-card${c.id === draft.colorId ? " active" : ""}`}
                onClick={() => updateDraft({ colorId: c.id })}
              >
                <div className="color-swatches">
                  <span style={{ background: swBg, borderColor: previewBorder }} />
                  <span style={{ background: swAccent, boxShadow: `0 0 8px ${swAccent}` }} />
                  <span style={{ background: swSecondary }} />
                </div>
                <div className="theme-info">
                  <strong>{c.nome}</strong>
                  <small>{c.desc}</small>
                </div>
              </div>
            );
          })}
        </div>

        <div className="customizer-section-title">4. FONT DI VISUALIZZAZIONE</div>
        <div className="font-grid" id="font-grid">
          {FONT_HUD.map((f) => (
            <div
              key={f.id}
              className={`font-card${f.id === draft.fontId ? " active" : ""}`}
              onClick={() => updateDraft({ fontId: f.id })}
            >
              <div className="font-sample">
                <strong style={{ fontFamily: f.displayFont }}>ATLAS 24°C</strong>
                <span style={{ fontFamily: f.bodyFont }}>Sistema operativo pronto</span>
              </div>
              <div className="theme-info">
                <strong>{f.nome}</strong>
                <small>{f.desc}</small>
              </div>
            </div>
          ))}
        </div>
      </div>

      <div className="customizer-footer">
        <button type="button" className="ctrl-btn" id="btn-cancel-themes" onClick={onCancel}>
          Annulla
        </button>
        <button
          type="button"
          className="ctrl-btn primary"
          id="btn-save-themes"
          disabled={saving}
          onClick={async () => {
            setSaving(true);
            try {
              await onSave(draft);
            } finally {
              setSaving(false);
            }
          }}
        >
          ✓ Salva e Applica
        </button>
      </div>
    </DraggableModal>
  );
}
