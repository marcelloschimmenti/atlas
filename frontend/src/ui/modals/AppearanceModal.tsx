/**
 * ATLAS HUD Modal - Personalizzazione Aspetto (Tema, Colori, Font)
 *
 * Applica in tempo reale l'anteprima delle combinazioni estetiche selezionate
 * e ripristina i valori precedenti in caso di annullamento.
 */

import { useEffect, useState } from "react";
import {
  isLightModeActive,
  normalizeThemeModeId,
  resolveSunWindow,
  type AppearanceConfig,
  type SunSchedule,
} from "../../core/appearanceUtils";
import { COLORI_HUD, FONT_HUD, MODI_TEMA_HUD } from "../../core/constants";
import { DraggableModal } from "../components/DraggableModal";
import { IconPalette } from "../icons";

// ============================================================================
// 1. Tipi Props AppearanceModal
// ============================================================================

export { isLightModeActive, normalizeThemeModeId, resolveSunWindow, type AppearanceConfig, type SunSchedule };

export interface AppearanceModalProps {
  isOpen: boolean;
  saved: AppearanceConfig;
  sunSchedule?: SunSchedule | null;
  onPreview: (cfg: AppearanceConfig) => void;
  onCancel: () => void;
  onSave: (cfg: AppearanceConfig) => Promise<void> | void;
}

// ============================================================================
// 2. Componente AppearanceModal
// ============================================================================

/** Renderizza la modale di personalizzazione estetica dell'HUD. */
export function AppearanceModal({ isOpen, saved, sunSchedule, onPreview, onCancel, onSave }: AppearanceModalProps) {
  const [draft, setDraft] = useState<AppearanceConfig>(saved);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (isOpen) {
      setDraft({ ...saved, modeId: normalizeThemeModeId(saved.modeId) });
    }
  }, [isOpen, saved]);

  const updateDraft = (patch: Partial<AppearanceConfig>) => {
    const next = { ...draft, ...patch };
    setDraft(next);
    onPreview(next);
  };

  const sunWindow = resolveSunWindow(sunSchedule);
  const isLight = isLightModeActive(draft.modeId, sunSchedule);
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
          {MODI_TEMA_HUD.map((m) => {
            const desc = m.id === "auto"
              ? `Chiaro all'alba (${sunWindow.sunriseLabel}), scuro al tramonto (${sunWindow.sunsetLabel})`
              : m.desc;
            return (
              <div
                key={m.id}
                className={`mode-card${m.id === draft.modeId ? " active" : ""}`}
                onClick={() => updateDraft({ modeId: m.id })}
              >
                <span className="mode-card-icon">{m.icon}</span>
                <div className="theme-info">
                  <strong>{m.nome}</strong>
                  <small>{desc}</small>
                </div>
              </div>
            );
          })}
        </div>

        <div className="customizer-section-title">2. COMBINAZIONE COLORI</div>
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

        <div className="customizer-section-title">3. FONT DI VISUALIZZAZIONE</div>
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
