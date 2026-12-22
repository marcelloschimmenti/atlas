/**
 * ATLAS HUD Frontend — Nucleo Olografico (`Variante 3C: Fluid Orbit`) & Indicatori Stato
 *
 * @module ui/components/HoloOrb
 *
 * @description
 * Componente della colonna centrale dell'HUD (`center-col`) responsabile di:
 * 1. Montare e pilotare in tempo reale il Canvas 2D ad alta fedeltà (`fluidOrbitRenderer`),
 *    evitando re-render React a ogni frame tramite lettura indiretta dello stato (`orbStateRef`).
 * 2. Mostrare le barre audio CSS (`wave-bars`) esclusivamente mentre ATLAS è in stato `active`
 *    (ascolto microfono o riproduzione vocale TTS).
 * 3. Presentare i due indicatori interattivi espandibili ai lati del titolo `ATLAS`:
 *    - sinistra: stato connessione/chiavi AI (`Online` / `Offline`);
 *    - destra: salute complessiva del sistema o messaggio live (`Pronto!`, `Attenzione!`,
 *      `Errore`, oppure testo operativo proveniente dallo streaming / voce).
 * 4. Visualizzare il saluto iniziale (`orb-greeting`) quando non c'è una chat attiva.
 *
 * Flusso dati:
 * - Riceve props reattive da `App` (`orbState`, `orbLabel`, `aiOnline`, `healthLevel`,
 *   `greeting`, `showGreeting`).
 * - `HoloOrb` è memoizzato con `React.memo` per limitare i render inutili durante gli
 *   aggiornamenti frequenti di altri pannelli HUD (statistiche, chat streaming, toast).
 *
 * Accessibilità (WCAG) & Prestazioni Mobile:
 * - Il canvas decorativo ha `aria-hidden="true"` perché tutte le informazioni semantiche
 *   sono esposte tramite bottoni dotati di `aria-label`, `aria-expanded` e regione `aria-live="polite"`.
 * - Il ciclo di animazione `requestAnimationFrame` rispetta `prefers-reduced-motion: reduce`,
 *   la visibilità della scheda (`document.hidden`) e la pausa modali (`body.has-open-modal`)
 *   direttamente dentro `fluidOrbitRenderer`.
 */

import { memo, useEffect, useRef, useState } from "react";
import type { OrbState } from "../../core/types";
import { mountFluidOrbitCanvas } from "./fluidOrbitRenderer";

// ============================================================================
// 1. Tipi Props HoloOrb
// ============================================================================

/**
 * Proprietà pubbliche del componente {@link HoloOrb}.
 */
export interface HoloOrbProps {
  /** Stato corrente del nucleo olografico (`"idle"`, `"thinking"` o `"active"`). */
  orbState: OrbState;
  /** Etichetta testuale dinamica mostrata quando il nucleo non è in stato `idle`. */
  orbLabel: string;
  /** Indica se almeno un provider AI online/locale è configurato e raggiungibile. */
  aiOnline: boolean;
  /** Livello aggregato di salute del sistema derivato da stato AI e notifiche attive. */
  healthLevel: "ok" | "warning" | "error";
  /** Frase di saluto opzionale mostrata sotto il titolo `ATLAS` nella schermata iniziale. */
  greeting?: string;
  /** Se `true`, rende visibile il saluto iniziale (in genere quando non ci sono messaggi). */
  showGreeting?: boolean;
}

// ============================================================================
// 2. Componente Principale HoloOrb
// ============================================================================

/**
 * Renderizza la colonna centrale dell'HUD con nucleo Canvas `Fluid Orbit 3C`,
 * indicatori di stato espandibili e saluto contestuale.
 *
 * @param props Proprietà di stato del nucleo, connettività e saluto iniziale.
 * @returns Sezione centrale `<section className="center-col">` memoizzata.
 *
 * @remarks
 * Effetti collaterali:
 * - Monta il loop Canvas 2D tramite `mountFluidOrbitCanvas` e ne esegue il cleanup allo smontaggio.
 * - Registra listener globali su `document` (`click` ed `Escape`) per richiudere gli indicatori espansi.
 */
export const HoloOrb = memo(function HoloOrb({
  orbState,
  orbLabel,
  aiOnline,
  healthLevel,
  greeting = "",
  showGreeting = false,
}: HoloOrbProps) {
  // Controlla quale pillola laterale accanto al titolo "ATLAS" è espansa manualmente dall'utente.
  const [expandedSide, setExpandedSide] = useState<"none" | "left" | "right">("none");

  // Riferimento DOM al canvas 2D su cui `fluidOrbitRenderer` disegna il nucleo olografico.
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  // Ref sincronizzato ad ogni render: consente al loop Canvas (montato una sola volta)
  // di leggere sempre lo stato `orbState` più recente senza riavviare l'animazione rAF.
  const orbStateRef = useRef<OrbState>(orbState);
  orbStateRef.current = orbState;

  // Montaggio unico del renderer Canvas 2D; la funzione restituita ferma rAF e listener.
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    return mountFluidOrbitCanvas(canvas, {
      getOrbState: () => orbStateRef.current,
    });
  }, []);

  // Chiusura automatica delle pillole di stato su click esterno o pressione del tasto Escape.
  useEffect(() => {
    const onDocClick = (e: MouseEvent) => {
      const t = e.target as HTMLElement | null;
      // Chiude solo se il click avviene al di fuori di qualsiasi indicatore `.orb-indicator`.
      if (t && !t.closest(".orb-indicator")) setExpandedSide("none");
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setExpandedSide("none");
      }
    };
    document.addEventListener("click", onDocClick);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("click", onDocClick);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, []);

  // Se l'AI è offline, lo stato effettivo dell'indicatore destro è sempre "error" anche in assenza di log.
  const effectiveHealth = !aiOnline ? "error" : healthLevel;
  // Testo sintetico visualizzato quando il nucleo è a riposo (`idle`).
  const idleHealthText =
    effectiveHealth === "error" ? "Errore" : effectiveHealth === "warning" ? "Attenzione!" : "Pronto!";
  // Durante `thinking`/`active` mostra la descrizione live dell'operazione in corso (`orbLabel`).
  const statusText = orbState === "idle" ? idleHealthText : orbLabel;
  // Classe CSS semantica usata per colore del led e bordo dell'indicatore destro.
  const healthClass =
    effectiveHealth === "error" ? "health-error" : effectiveHealth === "warning" ? "health-warning" : "health-ok";

  return (
    <section className="center-col">
      <div className="orb-brand-group">
        {/* Contenitore del nucleo olografico: espone le classi di stato per glow/dimensione CSS */}
        <div
          className={`orb-wrapper${orbState === "active" ? " active" : orbState === "thinking" ? " thinking active" : ""}`}
          id="orb-wrapper"
        >
          {/* Canvas 2D puramente decorativo gestito fuori dal ciclo di riconciliazione React */}
          <canvas ref={canvasRef} className="orb-canvas" aria-hidden="true" />
          {/* Barre equalizzatore mostrate solo durante attività vocale (ascolto o sintesi TTS) */}
          {orbState === "active" && (
            <div className="wave-bars" aria-hidden="true">
              <span /><span /><span /><span /><span />
            </div>
          )}
        </div>

        {/* Riga del brand: indicatore connettività (sx) · titolo ATLAS · indicatore salute/attività (dx) */}
        <div className="orb-title-row">
          {/* Pillola sinistra: mostraOnline/Offline; si espande al click/tap senza propagare al document */}
          <button
            type="button"
            className={`orb-indicator orb-indicator-left status-pill ${aiOnline ? "online" : "offline"}${expandedSide === "left" ? " expanded" : ""}`}
            id="online-status"
            aria-label={`Stato connessione: ${aiOnline ? "Online" : "Offline"}`}
            aria-expanded={expandedSide === "left"}
            title={aiOnline ? "Online" : "Offline"}
            onClick={(e) => {
              e.stopPropagation();
              setExpandedSide((prev) => (prev === "left" ? "none" : "left"));
            }}
          >
            <span className="orb-indicator-text" id="online-status-text">
              {aiOnline ? "Online" : "Offline"}
            </span>
            <span className="dot" />
          </button>

          <h1 className="orb-title">ATLAS</h1>

          {/* Pillola destra: si auto-espande fuori da `idle` e annuncia i cambi via `aria-live="polite"` */}
          <button
            type="button"
            className={`orb-indicator orb-indicator-right orb-status ${healthClass}${orbState !== "idle" ? " auto-expanded" : ""}${expandedSide === "right" ? " expanded" : ""}`}
            id="orb-status"
            aria-live="polite"
            aria-label={statusText}
            aria-expanded={expandedSide === "right"}
            title={statusText}
            onClick={(e) => {
              e.stopPropagation();
              setExpandedSide((prev) => (prev === "right" ? "none" : "right"));
            }}
          >
            <span className="dot" />
            <span className="orb-indicator-text" id="orb-status-text">{statusText}</span>
          </button>
        </div>

        {/* Saluto iniziale visibile solo sulla schermata idle senza conversazione aperta */}
        {greeting && (
          <p
            className={`orb-greeting${showGreeting ? " is-visible" : " is-hidden"}`}
            id="orb-greeting"
            aria-hidden={!showGreeting}
          >
            {greeting}
          </p>
        )}
      </div>
    </section>
  );
});
