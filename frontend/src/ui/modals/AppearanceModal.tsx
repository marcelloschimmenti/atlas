/**
 * ATLAS HUD Modal - Personalizzazione Aspetto (Tema, Colori, Font)
 *
 * Applica in tempo reale l'anteprima delle combinazioni estetiche selezionate
 * e ripristina i valori precedenti in caso di annullamento.
 */

import { useEffect, useState } from "react";
import { COLORI_HUD, FONT_HUD, MODI_TEMA_HUD } from "../../core/constants";
import { DraggableModal } from "../components/DraggableModal";
import { IconPalette } from "../icons";

// ============================================================================
// 1. Tipi & Helper Modalita' Tema
// ============================================================================

export interface AppearanceConfig {
  modeId: string;
  colorId: string;
  fontId: string;
}

export interface SunSchedule {
  sunrise?: string | null;
  sunset?: string | null;
}

export interface AppearanceModalProps {
  isOpen: boolean;
  saved: AppearanceConfig;
  sunSchedule?: SunSchedule | null;
  onPreview: (cfg: AppearanceConfig) => void;
  onCancel: () => void;
  onSave: (cfg: AppearanceConfig) => Promise<void> | void;
}

/** Estrae i minuti dalla mezzanotte da una stringa ISO Open-Meteo (`YYYY-MM-DDTHH:MM`) o `HH:MM`. */
function parseMinutesOfDay(raw?: string | null): number | null {
  if (!raw) return null;
  const match = raw.match(/(?:T|\b)(\d{1,2}):(\d{2})/);
  if (!match) return null;
  const hours = Number(match[1]);
  const mins = Number(match[2]);
  if (!Number.isFinite(hours) || !Number.isFinite(mins)) return null;
  if (hours < 0 || hours > 23 || mins < 0 || mins > 59) return null;
  return hours * 60 + mins;
}

/** Formatta i minuti dalla mezzanotte nel formato leggibile `HH:MM`. */
function formatMinutesHHMM(mins: number): string {
  const clamped = ((Math.round(mins) % 1440) + 1440) % 1440;
  const hh = String(Math.floor(clamped / 60)).padStart(2, "0");
  const mm = String(clamped % 60).padStart(2, "0");
  return `${hh}:${mm}`;
}

/** Calcola la finestra alba/tramonto usando Open-Meteo se disponibile, oppure una stima stagionale locale. */
export function resolveSunWindow(
  sun?: SunSchedule | null,
  now = new Date(),
): { sunriseMin: number; sunsetMin: number; sunriseLabel: string; sunsetLabel: string; isExact: boolean } {
  const parsedSunrise = parseMinutesOfDay(sun?.sunrise);
  const parsedSunset = parseMinutesOfDay(sun?.sunset);
  if (parsedSunrise !== null && parsedSunset !== null && parsedSunrise < parsedSunset) {
    return {
      sunriseMin: parsedSunrise,
      sunsetMin: parsedSunset,
      sunriseLabel: formatMinutesHHMM(parsedSunrise),
      sunsetLabel: formatMinutesHHMM(parsedSunset),
      isExact: true,
    };
  }

  // Fallback stagionale astronomico approssimato (~42°N) in base al giorno dell'anno
  const startOfYear = new Date(now.getFullYear(), 0, 0);
  const dayOfYear = Math.floor((now.getTime() - startOfYear.getTime()) / 86_400_000);
  const cosVal = Math.cos(((dayOfYear - 172) * 2 * Math.PI) / 365);
  const sunriseMin = Math.round(395 - 65 * cosVal);
  const sunsetMin = Math.round(1125 + 100 * cosVal);
  return {
    sunriseMin,
    sunsetMin,
    sunriseLabel: formatMinutesHHMM(sunriseMin),
    sunsetLabel: formatMinutesHHMM(sunsetMin),
    isExact: false,
  };
}

/** Normalizza i valori di `modo_tema` migrando la vecchia opzione `"sistema"` ad `"auto"`. */
export function normalizeThemeModeId(modeId?: string | null): "chiaro" | "scuro" | "auto" {
  if (modeId === "chiaro") return "chiaro";
  if (modeId === "auto" || modeId === "sistema") return "auto";
  return "scuro";
}

/** Determina se la modalità chiara è attiva in base alla scelta utente o alla finestra alba/tramonto. */
export function isLightModeActive(
  modeId: string,
  sun?: SunSchedule | null,
  now = new Date(),
): boolean {
  if (modeId === "chiaro") return true;
  if (modeId === "auto" || modeId === "sistema") {
    const { sunriseMin, sunsetMin } = resolveSunWindow(sun, now);
    const nowMin = now.getHours() * 60 + now.getMinutes();
    return nowMin >= sunriseMin && nowMin < sunsetMin;
  }
  return false;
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
