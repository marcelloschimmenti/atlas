/**
 * ATLAS HUD Modal — Personalizzazione Aspetto (Tema, Colori, Font)
 *
 * Ruolo del file:
 *   Fornisce la modale interattiva che permette all'utente di configurare
 *   l'estetica complessiva dell'HUD di ATLAS scegliendo tra modalità tema
 *   (Scuro, Chiaro o Auto alba/tramonto), palette cromatica e coppia di font
 *   (display e corpo).
 *
 * Architettura e flusso dati:
 *   - All'apertura sincronizza una bozza locale (`draft`) con la configurazione
 *     persistita ricevuta via prop `saved`, normalizzando l'eventuale ID modalità
 *     legacy tramite `normalizeThemeModeId`.
 *   - Ogni selezione aggiorna immediatamente `draft` e invoca `onPreview` per
 *     applicare un'anteprima live sull'intera interfaccia senza scrivere subito
 *     su disco/SQLite.
 *   - L'annullamento (chiusura o pulsante "Annulla") delega a `onCancel`, che
 *     ripristina i token visivi precedenti nel componente padre.
 *   - Il salvataggio invoca `onSave(draft)` proteggendo il pulsante da doppi
 *     clic asincroni tramite lo stato `saving`.
 *
 * Componenti principali e dipendenze:
 *   - `AppearanceModal`: componente principale della modale.
 *   - `DraggableModal`: contenitore modale trascinabile condiviso.
 *   - `appearanceUtils`: calcolo della finestra solare (`resolveSunWindow`) e
 *     risoluzione del contrasto effettivo (`isLightModeActive`).
 *   - `constants`: cataloghi statici `MODI_TEMA_HUD`, `COLORI_HUD`, `FONT_HUD`.
 *
 * Vincoli di piattaforma:
 *   Nessun accesso diretto a rete, filesystem o Vault: opera esclusivamente in
 *   memoria tramite callback fornite dal livello superiore.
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
// 1. Tipi Props & Re-export Utility Tema
// ============================================================================

// Re-export di comodo per consentire ai consumer di importare tipi e helper
// solari direttamente dal modulo della modale senza dipendere dal path `core/`.
export { isLightModeActive, normalizeThemeModeId, resolveSunWindow, type AppearanceConfig, type SunSchedule };

/**
 * Proprietà accettate dal componente `AppearanceModal`.
 *
 * @property isOpen - Controlla la visibilità della modale nel DOM.
 * @property saved - Configurazione estetica attualmente persistita, usata per
 *   inizializzare la bozza locale ad ogni riapertura.
 * @property sunSchedule - Eventuali orari astronomici di alba e tramonto
 *   provenienti dal servizio meteo (formato locale); se assenti o nulli,
 *   `resolveSunWindow` applica una fascia oraria di fallback predefinita.
 * @property onPreview - Callback invocata ad ogni cambio di bozza per rendere
 *   immediatamente visibile l'anteprima dei token CSS sull'HUD.
 * @property onCancel - Callback eseguita alla chiusura senza salvataggio per
 *   ripristinare l'aspetto salvato in precedenza.
 * @property onSave - Callback asincrona o sincrona che persiste la bozza
 *   selezionata (tipicamente verso SQLite/impostazioni del backend).
 */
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

/**
 * Renderizza la modale di personalizzazione estetica dell'HUD.
 *
 * Gestisce la bozza temporanea delle preferenze (`draft`), la risoluzione
 * dinamica della finestra alba/tramonto per il tema "Auto" e l'adattamento
 * dei campioni colore (swatch) al contrasto chiaro/scuro effettivo.
 *
 * Effetti collaterali:
 *   - Invoca `onPreview` in tempo reale durante la navigazione tra le card.
 *   - Invoca `onSave` alla conferma utente, disabilitando temporaneamente il
 *     pulsante di salvataggio per evitare invii duplicati.
 */
export function AppearanceModal({ isOpen, saved, sunSchedule, onPreview, onCancel, onSave }: AppearanceModalProps) {
  // Bozza locale separata da `saved` per permettere annullamento istantaneo
  const [draft, setDraft] = useState<AppearanceConfig>(saved);
  // Blocca il pulsante di conferma finché la promise `onSave` è in corso
  const [saving, setSaving] = useState(false);

  // Riallinea la bozza ai valori salvati ogni volta che la modale si riapre
  // (o se `saved` cambia esternamente mentre è aperta), garantendo che il
  // campo `modeId` appartenga sempre al set valido supportato.
  useEffect(() => {
    if (isOpen) {
      setDraft({ ...saved, modeId: normalizeThemeModeId(saved.modeId) });
    }
  }, [isOpen, saved]);

  /**
   * Applica una modifica parziale alla bozza locale e notifica subito il padre
   * affinché aggiorni i CSS custom property in anteprima live.
   */
  const updateDraft = (patch: Partial<AppearanceConfig>) => {
    const next = { ...draft, ...patch };
    setDraft(next);
    onPreview(next);
  };

  // Calcola gli orari leggibili di alba/tramonto e stabilisce se la modalità
  // correntemente selezionata (incluso il ramo "auto" valutato sull'ora
  // corrente) corrisponde ad un aspetto chiaro o scuro.
  const sunWindow = resolveSunWindow(sunSchedule);
  const isLight = isLightModeActive(draft.modeId, sunSchedule);
  // Bordo ad alto contrasto calibrato sullo sfondo chiaro o scuro degli swatch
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
        {/* Sezione 1: scelta della modalità tema (scuro, chiaro, auto solare) */}
        <div className="customizer-section-title">1. MODALITÀ TEMA</div>
        <div className="mode-grid" id="mode-grid">
          {MODI_TEMA_HUD.map((m) => {
            // Per il tema "auto" mostra dinamicamente gli orari effettivi di alba
            // e tramonto calcolati da `resolveSunWindow` (es. città meteo attiva).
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

        {/* Sezione 2: palette colori con anteprima adattata al tema chiaro/scuro */}
        <div className="customizer-section-title">2. COMBINAZIONE COLORI</div>
        <div className="color-grid" id="color-grid">
          {COLORI_HUD.map((c) => {
            // Seleziona la variante cromatica corretta in base a `isLight`
            // affinché i tre pallini di anteprima rispecchino il tema reale.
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

        {/* Sezione 3: famiglia tipografica per titoli display e testo operativo */}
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

      {/* Footer azioni: annulla ripristina la config precedente, salva persiste */}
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
            // Il blocco `try/finally` assicura lo sblocco del pulsante anche
            // qualora `onSave` sollevi un'eccezione durante la persistenza.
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
