/**
 * ATLAS HUD Frontend — Renderer Canvas 2D ad Alta Fedeltà (`Variante 3C: Fluid Orbit`)
 *
 * @module ui/components/fluidOrbitRenderer
 *
 * @description
 * Motore grafico procedurale che disegna in tempo reale il nucleo olografico ATLAS
 * (`3C Fluid Orbit`) direttamente su `<canvas>` 2D senza dipendenze WebGL:
 * 1. **Aura esterna respirante** con gradiente radiale adattivo al tema Chiaro/Scuro.
 * 2. **Passaggio posteriore dei nastri orbitali 3D** (`GOLD_RIBBON`, `CYAN_RIBBON`) composti
 *    da 7 filamenti ondulanti ciascuno e 2 comete luminose con coda sfumata.
 * 3. **Interno sfera di cristallo** (clip circolare): base vetro traslucido, 8 orbite interne
 *    di plasma viola/oro/ciano, nebulosa centrale, spirale a 6 bracci, cuore incandescente e
 *    14 particelle di pulviscolo interno orbitanti.
 * 4. **Guscio cristallo**: bagliore Fresnel interno, mezzaluna di riflesso vetroso (`evenodd`),
 *    riflesso inferiore destro e bordo esterno nitido con bloom morbido.
 * 5. **Passaggio anteriore dei nastri orbitali 3D** (sovrapposti al vetro con dissolvenza
 *    continua attorno a `z = 0` per evitare tagli netti) e **5 stelle concave a 4 punte**
 *    più 18 particelle di polvere esterna.
 *
 * Prestazioni, Fluidità Mobile & Accessibilità (`prefers-reduced-motion`):
 * - Il rapporto pixel (`devicePixelRatio`) viene limitato a `2` per evitare sovraccarico GPU
 *   sui display 3x/4x mobile mantenendo la nitidezza Retina.
 * - Il delta-time `dt` è limitato a `0.05 s` per prevenire salti bruschi dopo lo sblocco scheda.
 * - Il loop `requestAnimationFrame` si mette automaticamente in pausa (renderizzando un frame
 *   statico coerente) quando:
 *   - la scheda è nascosta (`document.hidden`);
 *   - una modale è aperta (`body.has-open-modal`) per riservare GPU/batteria al contenuto attivo;
 *   - l'utente ha attivato la preferenza di accessibilità `prefers-reduced-motion: reduce`.
 * - Un `MutationObserver` sulle classi di `document.body` forza il ridisegno istantaneo quando
 *   si alterna tema Scuro/Chiaro (`mode-light`) o stato modale (`has-open-modal`).
 */

import type { OrbState } from "../../core/types";

// ============================================================================
// 1. Costanti Geometriche & Configurazione Visiva
// ============================================================================

/** Dimensione logica quadrata (px CSS) dello spazio coordinate del canvas. */
const LOGICAL_SIZE = 320;
/** Ascissa del centro della sfera e delle orbite ellittiche. */
const CX = LOGICAL_SIZE / 2;
/** Ordinata del centro della sfera e delle orbite ellittiche. */
const CY = LOGICAL_SIZE / 2;
/** Raggio logico (px) della sfera di cristallo centrale. */
const SPHERE_R = 96;

/**
 * Configurazione parametrica di un nastro orbitale 3D multi-filamento.
 */
interface RibbonConfig {
  /** Semiasse orizzontale locale dell'orbita ellittica (px). */
  rx: number;
  /** Semiasse verticale locale dell'orbita ellittica (px). */
  ry: number;
  /** Inclinazione base del piano orbitale in radianti. */
  tiltRad: number;
  /** Senso di rotazione/propagazione di onde e comete (`+1` orario, `-1` antiorario). */
  pulseDir: number;
  /** Sfasamento deterministico che differenzia fase di precessione e onde del nastro. */
  seed: number;
  /** Colore RGB esterno (alone morbido) per tema Scuro. */
  rgbOuter: string;
  /** Colore RGB intermedio per tema Scuro. */
  rgbMid: string;
  /** Colore RGB nucleo brillante per tema Scuro. */
  rgbCore: string;
  /** Colore RGB esterno/intermedio calibrato per contrasto su tema Chiaro. */
  rgbLightOuter: string;
  /** Colore RGB nucleo calibrato per evitare saturazione bianca su tema Chiaro. */
  rgbLightCore: string;
}

/** Nastro orbitale dorato inclinato a +31° con rotazione oraria (`pulseDir = +1`). */
const GOLD_RIBBON: RibbonConfig = {
  rx: 135,
  ry: 46,
  tiltRad: (31 * Math.PI) / 180,
  pulseDir: 1,
  seed: 0.4,
  rgbOuter: "245, 158, 11",
  rgbMid: "251, 191, 36",
  rgbCore: "254, 243, 199",
  rgbLightOuter: "217, 119, 6",
  rgbLightCore: "254, 240, 138",
};

/** Nastro orbitale ciano inclinato a -27° con rotazione antioraria (`pulseDir = -1`). */
const CYAN_RIBBON: RibbonConfig = {
  rx: 138,
  ry: 49,
  tiltRad: (-27 * Math.PI) / 180,
  pulseDir: -1,
  seed: 2.3,
  rgbOuter: "14, 165, 233",
  rgbMid: "0, 229, 255",
  rgbCore: "224, 250, 255",
  rgbLightOuter: "2, 132, 199",
  rgbLightCore: "125, 211, 252",
};

/**
 * Descrittore di una stella scintillante a 4 punte concave posizionata attorno alla sfera.
 */
interface StarSpec {
  /** Coordinata X di ancoraggio nello spazio logico 320×320. */
  x: number;
  /** Coordinata Y di ancoraggio nello spazio logico 320×320. */
  y: number;
  /** Raggio punta-centro nominale (px). */
  size: number;
  /** Fase iniziale di scintillio, deriva e rotazione (radianti). */
  phase: number;
  /** Velocità angolare del battito di luminosità (`twinkle`). */
  speed: number;
  /** Ampiezza massima della deriva oscillatoria orizzontale (px). */
  driftX: number;
  /** Ampiezza massima della deriva oscillatoria verticale (px). */
  driftY: number;
  /** Tonalità cromatica della stella (`ice`, `gold`, `white`). */
  tint: "ice" | "gold" | "white";
}

/** Set precalcolato di 5 stelle distribuite sui quadranti attorno ai nastri orbitali. */
const QUADRANTS_STARS: StarSpec[] = [
  { x: 236, y: 72, size: 8.6, phase: 0.2, speed: 1.8, driftX: 2.3, driftY: 1.9, tint: "ice" },
  { x: 82, y: 240, size: 7.2, phase: 1.8, speed: 2.0, driftX: 2.1, driftY: 2.4, tint: "ice" },
  { x: 88, y: 86, size: 5.0, phase: 3.1, speed: 2.2, driftX: 1.9, driftY: 2.0, tint: "white" },
  { x: 236, y: 240, size: 4.7, phase: 4.4, speed: 1.9, driftX: 2.2, driftY: 1.7, tint: "ice" },
  { x: 263, y: 134, size: 3.6, phase: 2.5, speed: 2.4, driftX: 1.8, driftY: 2.3, tint: "gold" },
];

/**
 * Descrittore di un granello di pulviscolo luminoso su orbita quasi circolare modulata.
 */
interface OrbitDustDot {
  /** Raggio orbitale medio dal centro della sfera (px). */
  orbitR: number;
  /** Angolo di partenza sull'orbita (radianti). */
  baseAngle: number;
  /** Velocità angolare (rad/s simulato; segno determina il verso). */
  angularSpeed: number;
  /** Ampiezza della respirazione radiale (px). */
  radialAmp: number;
  /** Frequenza dell'oscillazione radiale. */
  radialFreq: number;
  /** Raggio del punto disegnato (px). */
  r: number;
  /** Opacità di picco del granello (`0..1`). */
  alpha: number;
  /** Fase iniziale per scintillio e oscillazione radiale (radianti). */
  phase: number;
  /** Famiglia cromatica adattata automaticamente a tema Scuro/Chiaro. */
  tint: "ice" | "gold" | "violet";
}

/** Pulviscolo orbitante esterno (18 punti deterministici distribuiti tra 108 e 146 px). */
const OUTER_DUST: OrbitDustDot[] = [
  { orbitR: 112, baseAngle: 0.35, angularSpeed: 0.085, radialAmp: 4.5, radialFreq: 1.1, r: 1.15, alpha: 0.78, phase: 0.4, tint: "ice" },
  { orbitR: 126, baseAngle: 0.95, angularSpeed: -0.072, radialAmp: 5.2, radialFreq: 0.9, r: 0.95, alpha: 0.68, phase: 1.2, tint: "gold" },
  { orbitR: 134, baseAngle: 1.55, angularSpeed: 0.064, radialAmp: 4.8, radialFreq: 1.2, r: 1.05, alpha: 0.72, phase: 2.0, tint: "ice" },
  { orbitR: 120, baseAngle: 2.18, angularSpeed: 0.095, radialAmp: 4.0, radialFreq: 1.4, r: 0.9, alpha: 0.62, phase: 2.7, tint: "violet" },
  { orbitR: 142, baseAngle: 2.74, angularSpeed: -0.058, radialAmp: 5.6, radialFreq: 0.8, r: 1.0, alpha: 0.66, phase: 3.5, tint: "ice" },
  { orbitR: 116, baseAngle: 3.38, angularSpeed: 0.088, radialAmp: 4.2, radialFreq: 1.3, r: 0.85, alpha: 0.6, phase: 4.1, tint: "gold" },
  { orbitR: 138, baseAngle: 3.92, angularSpeed: -0.068, radialAmp: 5.0, radialFreq: 1.0, r: 1.1, alpha: 0.74, phase: 0.9, tint: "ice" },
  { orbitR: 124, baseAngle: 4.46, angularSpeed: 0.078, radialAmp: 4.4, radialFreq: 1.15, r: 0.85, alpha: 0.58, phase: 5.1, tint: "violet" },
  { orbitR: 130, baseAngle: 5.04, angularSpeed: -0.082, radialAmp: 5.1, radialFreq: 0.95, r: 0.95, alpha: 0.68, phase: 1.6, tint: "ice" },
  { orbitR: 114, baseAngle: 5.62, angularSpeed: 0.092, radialAmp: 3.8, radialFreq: 1.25, r: 0.8, alpha: 0.62, phase: 3.9, tint: "gold" },
  { orbitR: 146, baseAngle: 0.68, angularSpeed: 0.052, radialAmp: 6.0, radialFreq: 0.75, r: 0.85, alpha: 0.56, phase: 2.3, tint: "ice" },
  { orbitR: 108, baseAngle: 1.88, angularSpeed: -0.098, radialAmp: 3.5, radialFreq: 1.35, r: 0.85, alpha: 0.64, phase: 4.7, tint: "ice" },
  { orbitR: 136, baseAngle: 2.98, angularSpeed: 0.066, radialAmp: 4.9, radialFreq: 1.05, r: 0.9, alpha: 0.6, phase: 0.7, tint: "gold" },
  { orbitR: 122, baseAngle: 4.14, angularSpeed: -0.075, radialAmp: 4.3, radialFreq: 1.2, r: 0.8, alpha: 0.58, phase: 3.1, tint: "violet" },
  { orbitR: 144, baseAngle: 5.32, angularSpeed: 0.056, radialAmp: 5.4, radialFreq: 0.85, r: 0.95, alpha: 0.64, phase: 5.8, tint: "ice" },
  { orbitR: 118, baseAngle: 6.02, angularSpeed: -0.084, radialAmp: 4.1, radialFreq: 1.3, r: 0.85, alpha: 0.62, phase: 1.9, tint: "ice" },
  { orbitR: 129, baseAngle: 1.24, angularSpeed: 0.071, radialAmp: 4.6, radialFreq: 1.08, r: 0.75, alpha: 0.54, phase: 4.4, tint: "gold" },
  { orbitR: 132, baseAngle: 3.64, angularSpeed: -0.062, radialAmp: 5.0, radialFreq: 0.92, r: 0.8, alpha: 0.56, phase: 2.8, tint: "ice" },
];

/** Pulviscolo stellare interno (14 punti deterministici racchiusi entro `SPHERE_R = 96 px`). */
const INNER_DUST: OrbitDustDot[] = [
  { orbitR: 36, baseAngle: 0.4, angularSpeed: 0.24, radialAmp: 2.8, radialFreq: 1.4, r: 0.95, alpha: 0.78, phase: 0.3, tint: "ice" },
  { orbitR: 48, baseAngle: 1.1, angularSpeed: -0.19, radialAmp: 3.2, radialFreq: 1.2, r: 0.85, alpha: 0.7, phase: 1.4, tint: "violet" },
  { orbitR: 62, baseAngle: 1.9, angularSpeed: 0.16, radialAmp: 3.5, radialFreq: 1.1, r: 1.05, alpha: 0.8, phase: 2.5, tint: "ice" },
  { orbitR: 74, baseAngle: 2.6, angularSpeed: -0.14, radialAmp: 3.0, radialFreq: 0.95, r: 0.9, alpha: 0.7, phase: 3.2, tint: "gold" },
  { orbitR: 54, baseAngle: 3.4, angularSpeed: 0.21, radialAmp: 3.1, radialFreq: 1.3, r: 0.95, alpha: 0.74, phase: 4.5, tint: "ice" },
  { orbitR: 68, baseAngle: 4.2, angularSpeed: 0.15, radialAmp: 3.4, radialFreq: 1.0, r: 0.85, alpha: 0.66, phase: 5.3, tint: "violet" },
  { orbitR: 42, baseAngle: 4.9, angularSpeed: -0.22, radialAmp: 2.6, radialFreq: 1.5, r: 0.8, alpha: 0.64, phase: 0.8, tint: "ice" },
  { orbitR: 79, baseAngle: 5.7, angularSpeed: 0.12, radialAmp: 2.9, radialFreq: 0.9, r: 0.85, alpha: 0.68, phase: 2.1, tint: "gold" },
  { orbitR: 58, baseAngle: 0.85, angularSpeed: 0.18, radialAmp: 3.3, radialFreq: 1.25, r: 0.75, alpha: 0.68, phase: 3.8, tint: "ice" },
  { orbitR: 71, baseAngle: 2.25, angularSpeed: -0.15, radialAmp: 3.1, radialFreq: 1.15, r: 0.8, alpha: 0.64, phase: 4.9, tint: "ice" },
  { orbitR: 46, baseAngle: 3.85, angularSpeed: 0.2, radialAmp: 2.7, radialFreq: 1.35, r: 0.75, alpha: 0.6, phase: 1.9, tint: "gold" },
  { orbitR: 83, baseAngle: 5.15, angularSpeed: -0.11, radialAmp: 2.5, radialFreq: 0.85, r: 0.8, alpha: 0.7, phase: 5.7, tint: "ice" },
  { orbitR: 32, baseAngle: 2.95, angularSpeed: 0.27, radialAmp: 2.2, radialFreq: 1.6, r: 0.8, alpha: 0.75, phase: 1.1, tint: "violet" },
  { orbitR: 65, baseAngle: 6.05, angularSpeed: -0.17, radialAmp: 3.0, radialFreq: 1.05, r: 0.85, alpha: 0.66, phase: 3.5, tint: "ice" },
];

// ============================================================================
// 2. Tipi Opzioni Renderer
// ============================================================================

/**
 * Opzioni richieste per montare il motore Canvas `Fluid Orbit 3C`.
 */
export interface FluidOrbitMountOptions {
  /** Funzione getter invocata a ogni frame per leggere lo stato corrente del nucleo (`idle`/`thinking`/`active`). */
  getOrbState: () => OrbState;
}

// ============================================================================
// 3. Helper Geometrici & Disegno Strati 3D
// ============================================================================

/**
 * Valuta la posizione 2D proiettata e la profondità pseudo-3D (`z`) di un punto
 * lungo un'orbita ellittica inclinata soggetta a precessione giroscopica e ondulazione armonica.
 *
 * @param cfg Parametri geometrici del nastro orbitale (oro o ciano).
 * @param u Parametro angolare lungo l'ellisse in `[0, 2π]`.
 * @param radialOffset Scostamento laterale del filamento rispetto all'asse centrale del nastro (px).
 * @param strandIdx Indice del filamento usato per sfasare l'ondulazione setosa ed evitare pattern rigidi.
 * @param t Tempo simulato corrente (secondi, già scalato per stato del nucleo).
 * @returns Coordinate canvas `{ x, y }` e profondità normalizzata `z` in `[-1, +1]` (`> 0` davanti al vetro).
 */
function sampleOrbitPoint(
  cfg: RibbonConfig,
  u: number,
  radialOffset: number,
  strandIdx: number,
  t: number,
): { x: number; y: number; z: number } {
  // Precessione lenta del piano orbitale (±0.085 rad ≈ ±4.9°).
  const dynamicTilt = cfg.tiltRad + Math.sin(t * 0.48 + cfg.seed) * 0.085;
  // Oscillazione dell'eccentricità per suggerire un'inclinazione verticale viva in 3D.
  const ryScale = 1 + Math.sin(t * 0.62 + cfg.seed * 1.7) * 0.09;
  // Sovrapposizione di due armoniche (modo 3 e modo 5) per produrre un moto fluido simile a seta.
  const wave =
    Math.sin(u * 3 - t * 1.9 * cfg.pulseDir + cfg.seed + strandIdx * 0.72) * 2.6 +
    Math.cos(u * 5 + t * 1.35 * cfg.pulseDir + strandIdx * 1.15) * 1.15;
  const rx = cfg.rx + radialOffset + wave * 0.68;
  const ry = cfg.ry * ryScale + radialOffset * 0.58 + wave * 0.55;
  // Coordinate nel sistema locale dell'ellisse.
  const lx = rx * Math.cos(u);
  const ly = ry * Math.sin(u);
  // Rotazione 2D del piano inclinato e traslazione sul centro della sfera.
  const cosT = Math.cos(dynamicTilt);
  const sinT = Math.sin(dynamicTilt);
  return {
    x: CX + lx * cosT - ly * sinT,
    y: CY + lx * sinT + ly * cosT,
    // `sin(u)` funge da profondità pseudo-3D: positivo nel semi-arco frontale, negativo dietro la sfera.
    z: Math.sin(u),
  };
}

/**
 * Disegna due comete luminose diametralmente opposte lungo un nastro orbitale,
 * sfumando coda e opacità in base alla profondità `z` rispetto alla sfera di cristallo.
 *
 * @param ctx Contesto di disegno 2D del canvas.
 * @param cfg Configurazione cromatica e geometrica del nastro.
 * @param isFront `true` per il passaggio sopra la sfera, `false` per il passaggio posteriore.
 * @param t Tempo simulato corrente (s).
 * @param stateBoost Fattore di energia (`0` idle, `0.65` active, `1.0` thinking).
 * @param lightMode Indica se il tema chiaro è attivo (sceglie colori ad alto contrasto).
 */
function drawRibbonComets(
  ctx: CanvasRenderingContext2D,
  cfg: RibbonConfig,
  isFront: boolean,
  t: number,
  stateBoost: number,
  lightMode: boolean,
): void {
  const tailSegments = 14;
  // In stati `active`/`thinking` le comete accelerano visibilmente per segnalare elaborazione.
  const cometSpeed = (1.28 + stateBoost * 0.62) * cfg.pulseDir;
  const cometColor = lightMode ? cfg.rgbLightCore : "255, 255, 255";
  const glowColor = lightMode ? cfg.rgbLightOuter : cfg.rgbCore;

  // Due comete opposte di π radianti mantengono bilanciamento visivo lungo l'orbita.
  for (let c = 0; c < 2; c++) {
    const headU = t * cometSpeed + cfg.seed * 1.3 + c * Math.PI;
    const offset = c === 0 ? -0.4 : 0.7;
    for (let s = 0; s < tailSegments; s++) {
      const k0 = s / tailSegments;
      const k1 = (s + 1) / tailSegments;
      // Coda di 0.58 rad che si estende dietro la testa rispettando il verso `pulseDir`.
      const u0 = headU - k0 * 0.58 * cfg.pulseDir;
      const u1 = headU - k1 * 0.58 * cfg.pulseDir;
      const p0 = sampleOrbitPoint(cfg, u0, offset, c + 8, t);
      const p1 = sampleOrbitPoint(cfg, u1, offset, c + 8, t);
      const pmZ = (p0.z + p1.z) * 0.5;
      // Occlusione morbida: salta il segmento quando appartiene nettamente all'altro emisfero.
      const signedDepth = isFront ? pmZ : -pmZ;
      if (signedDepth <= -0.12) continue;

      const depthFade = Math.min(1, Math.max(0, (signedDepth + 0.12) / 0.25));
      // Decadimento esponenziale lungo la coda per ottenere una testa brillante e scia sottile.
      const tailFade = Math.pow(1 - k0, 1.8);
      const alpha = Math.min(1, (isFront ? 0.92 : 0.42) * depthFade * tailFade);
      if (alpha < 0.02) continue;

      // Passata 1: alone esterno soffuso.
      ctx.strokeStyle = `rgba(${glowColor}, ${(alpha * 0.55).toFixed(3)})`;
      ctx.lineWidth = (isFront ? 5.2 : 3.4) * (1 - k0 * 0.6);
      ctx.beginPath();
      ctx.moveTo(p0.x, p0.y);
      ctx.lineTo(p1.x, p1.y);
      ctx.stroke();

      // Passata 2: filamento centrale nitido.
      ctx.strokeStyle = `rgba(${cometColor}, ${alpha.toFixed(3)})`;
      ctx.lineWidth = (isFront ? 2.2 : 1.3) * (1 - k0 * 0.55);
      ctx.beginPath();
      ctx.moveTo(p0.x, p0.y);
      ctx.lineTo(p1.x, p1.y);
      ctx.stroke();
    }
  }
}

/**
 * Disegna il semi-passaggio posteriore (`back`) o anteriore (`front`) di un fascio orbitale
 * composto da 7 filamenti concentrici con impulsi energetici e dissolvenza continua a `z = 0`.
 *
 * @param ctx Contesto 2D del canvas.
 * @param cfg Configurazione geometrica e cromatica del nastro.
 * @param pass Semispazio di profondità da renderizzare (`"back"` dietro la sfera, `"front"` davanti).
 * @param t Tempo simulato corrente (s).
 * @param stateBoost Fattore di intensità legato allo stato AI.
 * @param lightMode Se `true` usa `source-over` e tinte più scure per evitare aloni bianchi su sfondo chiaro.
 */
function drawRibbonPass(
  ctx: CanvasRenderingContext2D,
  cfg: RibbonConfig,
  pass: "back" | "front",
  t: number,
  stateBoost: number,
  lightMode: boolean,
): void {
  const isFront = pass === "front";
  const outerRgb = lightMode ? cfg.rgbLightOuter : cfg.rgbOuter;
  const midRgb = lightMode ? cfg.rgbLightOuter : cfg.rgbMid;
  const coreRgb = lightMode ? cfg.rgbLightCore : cfg.rgbCore;

  ctx.save();
  // Blending: additivo (`lighter`) davanti e `screen` dietro in Dark Mode; `source-over` in Light Mode.
  ctx.globalCompositeOperation = lightMode ? "source-over" : isFront ? "lighter" : "screen";
  ctx.lineCap = "round";
  ctx.lineJoin = "round";

  // Stratificazione di 7 filamenti: dall'alone largo di fondo fino all'anima centrale pulsante.
  const strands: Array<{
    offset: number;
    width: number;
    alpha: number;
    color: string;
    hasPulse: boolean;
  }> = [
    { offset: 0, width: isFront ? 12.5 : 9.5, alpha: lightMode ? (isFront ? 0.14 : 0.08) : (isFront ? 0.2 : 0.1), color: outerRgb, hasPulse: false },
    { offset: -2.6, width: isFront ? 4.4 : 3.4, alpha: lightMode ? (isFront ? 0.34 : 0.18) : (isFront ? 0.36 : 0.18), color: outerRgb, hasPulse: false },
    { offset: 2.8, width: isFront ? 3.8 : 2.8, alpha: lightMode ? (isFront ? 0.32 : 0.16) : (isFront ? 0.34 : 0.16), color: midRgb, hasPulse: false },
    { offset: 0, width: isFront ? 2.5 : 1.9, alpha: lightMode ? (isFront ? 0.72 : 0.32) : (isFront ? 0.72 : 0.32), color: midRgb, hasPulse: true },
    { offset: -1.1, width: isFront ? 1.25 : 0.95, alpha: lightMode ? (isFront ? 0.62 : 0.26) : (isFront ? 0.58 : 0.25), color: coreRgb, hasPulse: false },
    { offset: 1.2, width: isFront ? 1.1 : 0.85, alpha: lightMode ? (isFront ? 0.56 : 0.24) : (isFront ? 0.52 : 0.22), color: coreRgb, hasPulse: false },
    { offset: -0.2, width: isFront ? 1.35 : 0.9, alpha: lightMode ? (isFront ? 0.82 : 0.3) : (isFront ? 0.86 : 0.32), color: coreRgb, hasPulse: true },
  ];

  // Suddivisione in 116 segmenti per garantire curve ellittiche lisce senza spezzature visibili.
  const steps = 116;
  const du = (Math.PI * 2) / steps;
  // Due impulsi luminosi viaggianti sfasati di ~1.05π per asimmetria organica.
  const pulsePhaseA = t * 2.15 * cfg.pulseDir + cfg.seed;
  const pulsePhaseB = pulsePhaseA + Math.PI * 1.05;

  for (let sIdx = 0; sIdx < strands.length; sIdx++) {
    const strand = strands[sIdx];
    for (let i = 0; i < steps; i++) {
      const u0 = i * du;
      const u1 = (i + 1) * du;
      const um = (u0 + u1) * 0.5;
      const p0 = sampleOrbitPoint(cfg, u0, strand.offset, sIdx, t);
      const p1 = sampleOrbitPoint(cfg, u1, strand.offset, sIdx, t);
      const pmZ = (p0.z + p1.z) * 0.5;

      // Sfumatura morbida attorno a z = 0 per eliminare qualsiasi bordo di clipping sul vetro.
      const signedDepth = isFront ? pmZ : -pmZ;
      if (signedDepth <= -0.14) continue;
      const edgeFade = Math.min(1, Math.max(0, (signedDepth + 0.14) / 0.28));

      let pulseFactor = 1;
      if (strand.hasPulse) {
        // Picchi stretti ottenuti con potenze del coseno per creare treni d'onda brillanti.
        const waveA = Math.pow(0.5 + 0.5 * Math.cos(um - pulsePhaseA), 3.6);
        const waveB = Math.pow(0.5 + 0.5 * Math.cos(um - pulsePhaseB), 5.2) * 0.78;
        pulseFactor = 0.28 + (waveA + waveB) * (0.95 + 0.35 * stateBoost);
      }

      const finalAlpha = Math.min(1, strand.alpha * edgeFade * pulseFactor);
      if (finalAlpha < 0.015) continue;

      ctx.strokeStyle = `rgba(${strand.color}, ${finalAlpha.toFixed(3)})`;
      ctx.lineWidth = strand.width * (0.94 + 0.1 * edgeFade);
      ctx.beginPath();
      ctx.moveTo(p0.x, p0.y);
      ctx.lineTo(p1.x, p1.y);
      ctx.stroke();
    }
  }

  // Disegna le comete sovrapposte ai filamenti dello stesso semispazio Z.
  drawRibbonComets(ctx, cfg, isFront, t, stateBoost, lightMode);

  ctx.restore();
}

/**
 * Disegna il bagliore radiale soffuso attorno alla sfera di cristallo con respirazione sinusoidale.
 *
 * @param ctx Contesto 2D del canvas.
 * @param t Tempo simulato corrente (s).
 * @param stateBoost Espansione extra del raggio aureo negli stati attivi (`0..1`).
 * @param lightMode Adatta palette da neon ciano/viola a cielo azzurro/indaco su sfondo chiaro.
 */
function drawOuterAura(
  ctx: CanvasRenderingContext2D,
  t: number,
  stateBoost: number,
  lightMode: boolean,
): void {
  const breathe = 1 + Math.sin(t * 1.3) * 0.035 + stateBoost * 0.04;
  const auraR = (SPHERE_R + 48) * breathe;

  ctx.save();
  const aura = ctx.createRadialGradient(CX, CY, SPHERE_R * 0.45, CX, CY, auraR);
  if (lightMode) {
    aura.addColorStop(0, "rgba(2, 132, 199, 0.24)");
    aura.addColorStop(0.52, "rgba(56, 189, 248, 0.14)");
    aura.addColorStop(0.78, "rgba(99, 102, 241, 0.07)");
    aura.addColorStop(1, "rgba(2, 132, 199, 0)");
  } else {
    aura.addColorStop(0, "rgba(0, 229, 255, 0.26)");
    aura.addColorStop(0.45, "rgba(56, 189, 248, 0.14)");
    aura.addColorStop(0.75, "rgba(139, 92, 246, 0.08)");
    aura.addColorStop(1, "rgba(0, 229, 255, 0)");
  }
  ctx.fillStyle = aura;
  ctx.beginPath();
  ctx.arc(CX, CY, auraR, 0, Math.PI * 2);
  ctx.fill();
  ctx.restore();
}

/**
 * Disegna un'orbita ellittica interna di plasma ondulante interamente contenuta nel clip della sfera.
 *
 * @param ctx Contesto 2D del canvas (si presume già ritagliato sul disco della sfera).
 * @param rx Semiasse orizzontale locale (px).
 * @param ry Semiasse verticale locale (px).
 * @param tiltRad Inclinazione dell'orbita interna (radianti).
 * @param rgb Tripla RGB come stringa `"r, g, b"`.
 * @param width Spessore base del tratto (px).
 * @param alpha Opacità massima del plasma.
 * @param phase Fase di ondulazione e impulso viaggiante (radianti).
 */
function drawInternalPlasmaLoop(
  ctx: CanvasRenderingContext2D,
  rx: number,
  ry: number,
  tiltRad: number,
  rgb: string,
  width: number,
  alpha: number,
  phase: number,
): void {
  ctx.save();
  ctx.translate(CX, CY);
  ctx.rotate(tiltRad);
  ctx.lineCap = "round";

  const segs = 72;
  const du = (Math.PI * 2) / segs;
  for (let i = 0; i < segs; i++) {
    const u0 = i * du;
    const u1 = (i + 1) * du;
    const um = (u0 + u1) * 0.5;
    // Deformazione radiale a 3 lobi per conferire moto fluido organico alle correnti interne.
    const w0 = Math.sin(u0 * 3 + phase) * 1.9;
    const w1 = Math.sin(u1 * 3 + phase) * 1.9;
    const x0 = (rx + w0) * Math.cos(u0);
    const y0 = (ry + w0 * 0.7) * Math.sin(u0);
    const x1 = (rx + w1) * Math.cos(u1);
    const y1 = (ry + w1 * 0.7) * Math.sin(u1);

    const pulse = 0.5 + 0.5 * Math.pow(0.5 + 0.5 * Math.cos(um - phase * 1.2), 2.5);
    const a = Math.min(1, alpha * pulse);

    ctx.strokeStyle = `rgba(${rgb}, ${a.toFixed(3)})`;
    ctx.lineWidth = width * (0.75 + 0.35 * pulse);
    ctx.beginPath();
    ctx.moveTo(x0, y0);
    ctx.lineTo(x1, y1);
    ctx.stroke();
  }
  ctx.restore();
}

/**
 * Disegna l'interno della sfera di cristallo: base vetro traslucido adattata al tema,
 * correnti di plasma viola/oro/ciano, nebulosa centrale, spirale a 6 bracci, nucleo
 * incandescente e pulviscolo interno orbitante.
 *
 * @param ctx Contesto 2D del canvas.
 * @param t Tempo simulato corrente (s).
 * @param stateBoost Incremento di velocità e dimensione del nucleo in stato attivo/pensiero.
 * @param lightMode Se `true` usa vetro ghiaccio chiaro e blending calibrato `source-over`.
 */
function drawCrystalInterior(
  ctx: CanvasRenderingContext2D,
  t: number,
  stateBoost: number,
  lightMode: boolean,
): void {
  ctx.save();
  ctx.beginPath();
  ctx.arc(CX, CY, SPHERE_R, 0, Math.PI * 2);
  ctx.clip();

  // Base vetro cristallo: ossidiana-zaffiro in Scuro, cristallo ghiaccio traslucido in Chiaro
  const glassBase = ctx.createRadialGradient(CX - 14, CY - 14, 10, CX, CY, SPHERE_R);
  if (lightMode) {
    glassBase.addColorStop(0, "rgba(255, 255, 255, 0.92)");
    glassBase.addColorStop(0.45, "rgba(224, 242, 254, 0.82)");
    glassBase.addColorStop(0.8, "rgba(186, 230, 253, 0.76)");
    glassBase.addColorStop(1, "rgba(125, 211, 252, 0.86)");
  } else {
    glassBase.addColorStop(0, "rgba(42, 46, 98, 0.94)");
    glassBase.addColorStop(0.42, "rgba(18, 29, 64, 0.92)");
    glassBase.addColorStop(0.78, "rgba(9, 25, 52, 0.94)");
    glassBase.addColorStop(1, "rgba(16, 72, 114, 0.96)");
  }
  ctx.fillStyle = glassBase;
  ctx.fillRect(CX - SPHERE_R, CY - SPHERE_R, SPHERE_R * 2, SPHERE_R * 2);

  // Blending interno: additivo in Scuro, source-over calibrato in Chiaro per evitare saturazione bianca
  ctx.globalCompositeOperation = lightMode ? "source-over" : "lighter";

  // Loop viola / lavanda interni incrociati attorno al cuore
  drawInternalPlasmaLoop(ctx, 64, 34, -0.22 + t * 0.14, lightMode ? "124, 58, 237" : "168, 85, 247", 7.2, lightMode ? 0.22 : 0.28, t * 1.1);
  drawInternalPlasmaLoop(ctx, 64, 34, -0.22 + t * 0.14, lightMode ? "139, 92, 246" : "192, 132, 252", 2.4, lightMode ? 0.54 : 0.56, t * 1.1);
  drawInternalPlasmaLoop(ctx, 60, 30, 0.78 - t * 0.18, lightMode ? "109, 40, 217" : "139, 92, 246", 6.2, lightMode ? 0.18 : 0.24, t * 1.3 + 1.8);
  drawInternalPlasmaLoop(ctx, 60, 30, 0.78 - t * 0.18, lightMode ? "168, 85, 247" : "216, 180, 254", 1.9, lightMode ? 0.46 : 0.46, t * 1.3 + 1.8);
  drawInternalPlasmaLoop(ctx, 50, 24, -1.05 + t * 0.22, lightMode ? "124, 58, 237" : "167, 139, 250", 4.6, lightMode ? 0.2 : 0.22, t * 1.5 + 3.4);

  // Correnti oro interno (arco sinistro e spirale verso il basso)
  drawInternalPlasmaLoop(ctx, 74, 46, 0.96 + Math.sin(t * 0.4) * 0.05, lightMode ? "217, 119, 6" : "245, 158, 11", 8.5, lightMode ? 0.2 : 0.26, t * 1.2 + 0.6);
  drawInternalPlasmaLoop(ctx, 74, 46, 0.96 + Math.sin(t * 0.4) * 0.05, lightMode ? "245, 158, 11" : "251, 191, 36", 3.1, lightMode ? 0.56 : 0.54, t * 1.2 + 0.6);
  drawInternalPlasmaLoop(ctx, 72, 44, 0.99, lightMode ? "251, 191, 36" : "254, 243, 199", 1.3, lightMode ? 0.58 : 0.52, t * 1.2 + 0.6);

  // Correnti ciano interno (arco destro/inferiore e intersezione)
  drawInternalPlasmaLoop(ctx, 76, 48, -0.52 - Math.sin(t * 0.35) * 0.05, lightMode ? "2, 132, 199" : "14, 165, 233", 8.5, lightMode ? 0.22 : 0.28, -t * 1.35 + 2.1);
  drawInternalPlasmaLoop(ctx, 76, 48, -0.52 - Math.sin(t * 0.35) * 0.05, lightMode ? "14, 165, 233" : "56, 189, 248", 3.0, lightMode ? 0.58 : 0.58, -t * 1.35 + 2.1);
  drawInternalPlasmaLoop(ctx, 74, 46, -0.49, lightMode ? "56, 189, 248" : "224, 250, 255", 1.3, lightMode ? 0.56 : 0.54, -t * 1.35 + 2.1);

  // Alone centrale viola/ciano dietro la spirale bianca
  const centerNebula = ctx.createRadialGradient(CX, CY, 4, CX, CY, 62);
  if (lightMode) {
    centerNebula.addColorStop(0, "rgba(255, 255, 255, 0.96)");
    centerNebula.addColorStop(0.26, "rgba(125, 211, 252, 0.62)");
    centerNebula.addColorStop(0.55, "rgba(139, 92, 246, 0.28)");
    centerNebula.addColorStop(0.82, "rgba(14, 165, 233, 0.1)");
    centerNebula.addColorStop(1, "rgba(14, 165, 233, 0)");
  } else {
    centerNebula.addColorStop(0, "rgba(255, 255, 255, 0.95)");
    centerNebula.addColorStop(0.24, "rgba(186, 230, 253, 0.74)");
    centerNebula.addColorStop(0.52, "rgba(139, 92, 246, 0.38)");
    centerNebula.addColorStop(0.8, "rgba(56, 189, 248, 0.14)");
    centerNebula.addColorStop(1, "rgba(0, 0, 0, 0)");
  }
  ctx.fillStyle = centerNebula;
  ctx.beginPath();
  ctx.arc(CX, CY, 62, 0, Math.PI * 2);
  ctx.fill();

  // Bracci a spirale incandescenti del cuore centrale
  const armCount = 6;
  const spinPhase = t * (0.95 + stateBoost * 0.55);
  for (let arm = 0; arm < armCount; arm++) {
    const baseAngle = spinPhase + (arm * Math.PI * 2) / armCount;
    ctx.strokeStyle = lightMode
      ? arm % 2 === 0
        ? "rgba(2, 132, 199, 0.64)"
        : "rgba(124, 58, 237, 0.5)"
      : arm % 2 === 0
        ? "rgba(224, 250, 255, 0.52)"
        : "rgba(196, 181, 253, 0.42)";
    ctx.lineWidth = arm % 2 === 0 ? 3.2 : 2.4;
    ctx.lineCap = "round";
    ctx.beginPath();
    for (let s = 0; s <= 18; s++) {
      const k = s / 18;
      const r = 4 + k * 34;
      const a = baseAngle + k * 1.55;
      const px = CX + r * Math.cos(a);
      const py = CY + r * Math.sin(a);
      if (s === 0) ctx.moveTo(px, py);
      else ctx.lineTo(px, py);
    }
    ctx.stroke();
  }

  // Nucleo bianco incandescente compatto al centro
  const heartR = 23 + Math.sin(t * 2.1) * 1.8 + stateBoost * 2.5;
  const heartGrad = ctx.createRadialGradient(CX, CY, 0, CX, CY, heartR);
  if (lightMode) {
    heartGrad.addColorStop(0, "rgba(255, 255, 255, 1)");
    heartGrad.addColorStop(0.45, "rgba(224, 242, 254, 0.95)");
    heartGrad.addColorStop(0.78, "rgba(56, 189, 248, 0.52)");
    heartGrad.addColorStop(1, "rgba(14, 165, 233, 0)");
  } else {
    heartGrad.addColorStop(0, "rgba(255, 255, 255, 1)");
    heartGrad.addColorStop(0.45, "rgba(235, 252, 255, 0.94)");
    heartGrad.addColorStop(0.78, "rgba(125, 211, 252, 0.48)");
    heartGrad.addColorStop(1, "rgba(56, 189, 248, 0)");
  }
  ctx.fillStyle = heartGrad;
  ctx.beginPath();
  ctx.arc(CX, CY, heartR, 0, Math.PI * 2);
  ctx.fill();

  // Pulviscolo stellare fine orbitante dentro la sfera
  for (const d of INNER_DUST) {
    const angle = d.baseAngle + t * d.angularSpeed * (1 + stateBoost * 0.45);
    const radius = d.orbitR + Math.sin(t * d.radialFreq + d.phase) * d.radialAmp;
    const dx = CX + radius * Math.cos(angle);
    const dy = CY + radius * Math.sin(angle);
    const tw = 0.38 + 0.62 * (0.5 + 0.5 * Math.sin(t * 2.4 + d.phase));
    const dotRgb = lightMode
      ? d.tint === "gold"
        ? "217, 119, 6"
        : d.tint === "violet"
          ? "124, 58, 237"
          : "2, 132, 199"
      : d.tint === "gold"
        ? "254, 240, 138"
        : d.tint === "violet"
          ? "216, 180, 254"
          : "240, 249, 255";
    ctx.fillStyle = `rgba(${dotRgb}, ${(d.alpha * tw * (lightMode ? 0.85 : 1)).toFixed(3)})`;
    ctx.beginPath();
    ctx.arc(dx, dy, d.r, 0, Math.PI * 2);
    ctx.fill();
  }

  ctx.restore();
}

/**
 * Disegna il bordo Fresnel azzurro-ghiaccio, la mezzaluna speculare in alto a sinistra
 * e il riflesso inferiore destro che conferiscono volume vitreo alla sfera.
 *
 * @param ctx Contesto 2D del canvas.
 * @param lightMode Adatta opacità e colore del bordo esterno al tema Chiaro/Scuro.
 */
function drawCrystalShell(ctx: CanvasRenderingContext2D, lightMode: boolean): void {
  ctx.save();
  ctx.beginPath();
  ctx.arc(CX, CY, SPHERE_R, 0, Math.PI * 2);
  ctx.clip();

  // Bagliore Fresnel interno verso il perimetro del vetro
  const innerRim = ctx.createRadialGradient(CX, CY, SPHERE_R - 14, CX, CY, SPHERE_R);
  if (lightMode) {
    innerRim.addColorStop(0, "rgba(56, 189, 248, 0)");
    innerRim.addColorStop(0.55, "rgba(56, 189, 248, 0.14)");
    innerRim.addColorStop(0.88, "rgba(14, 165, 233, 0.34)");
    innerRim.addColorStop(1, "rgba(255, 255, 255, 0.88)");
  } else {
    innerRim.addColorStop(0, "rgba(56, 189, 248, 0)");
    innerRim.addColorStop(0.55, "rgba(56, 189, 248, 0.18)");
    innerRim.addColorStop(0.88, "rgba(125, 211, 252, 0.52)");
    innerRim.addColorStop(1, "rgba(224, 242, 254, 0.85)");
  }
  ctx.fillStyle = innerRim;
  ctx.beginPath();
  ctx.arc(CX, CY, SPHERE_R, 0, Math.PI * 2);
  ctx.fill();

  // Ampia mezzaluna di riflesso vetroso lucido in alto a sinistra
  ctx.save();
  ctx.beginPath();
  ctx.arc(CX, CY, SPHERE_R - 2, 0, Math.PI * 2);
  // Ritaglio mezzaluna tramite percorso composto (evenodd) rispetto a un cerchio spostato in basso-destra
  ctx.moveTo(CX + 11 + SPHERE_R - 3, CY + 14);
  ctx.arc(CX + 11, CY + 14, SPHERE_R - 3, 0, Math.PI * 2, true);
  ctx.clip("evenodd");

  const crescentGrad = ctx.createLinearGradient(CX - SPHERE_R, CY - SPHERE_R, CX + 10, CY + 10);
  crescentGrad.addColorStop(0, lightMode ? "rgba(255, 255, 255, 0.72)" : "rgba(255, 255, 255, 0.52)");
  crescentGrad.addColorStop(0.45, lightMode ? "rgba(255, 255, 255, 0.38)" : "rgba(224, 242, 254, 0.26)");
  crescentGrad.addColorStop(0.85, lightMode ? "rgba(224, 242, 254, 0.08)" : "rgba(186, 230, 253, 0.04)");
  crescentGrad.addColorStop(1, "rgba(255, 255, 255, 0)");
  ctx.fillStyle = crescentGrad;
  ctx.fillRect(CX - SPHERE_R, CY - SPHERE_R, SPHERE_R * 2, SPHERE_R * 2);
  ctx.restore();

  // Sottile riflesso inferiore destro sul vetro
  ctx.save();
  ctx.beginPath();
  ctx.arc(CX, CY, SPHERE_R - 2, 0.15, 1.35);
  ctx.strokeStyle = lightMode ? "rgba(255, 255, 255, 0.58)" : "rgba(186, 230, 253, 0.36)";
  ctx.lineWidth = 4.5;
  ctx.lineCap = "round";
  ctx.stroke();
  ctx.restore();

  ctx.restore();

  // Bordo esterno Fresnel nitido con leggero bloom
  ctx.save();
  ctx.strokeStyle = lightMode ? "rgba(2, 132, 199, 0.78)" : "rgba(186, 230, 253, 0.88)";
  ctx.lineWidth = 2.1;
  ctx.shadowColor = lightMode ? "rgba(2, 132, 199, 0.5)" : "rgba(56, 189, 248, 0.85)";
  ctx.shadowBlur = lightMode ? 10 : 14;
  ctx.beginPath();
  ctx.arc(CX, CY, SPHERE_R, 0, Math.PI * 2);
  ctx.stroke();
  ctx.restore();
}

/**
 * Disegna una stella nitida a 4 punte concave realizzata con 4 curve di Bézier quadratiche.
 *
 * @param ctx Contesto 2D del canvas.
 * @param x Coordinata centrale X (px).
 * @param y Coordinata centrale Y (px).
 * @param size Lunghezza dal centro a ogni punta (px).
 * @param rotation Rotazione attorno al centro (radianti).
 * @param alpha Opacità corrente (`0..1`).
 * @param tint Tonalità (`ice`, `gold` o `white`).
 * @param lightMode Adatta colore e intensità ombra al tema Chiaro/Scuro.
 */
function drawFourPointStar(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  size: number,
  rotation: number,
  alpha: number,
  tint: StarSpec["tint"],
  lightMode: boolean,
): void {
  const inner = size * 0.2;
  const fillColor = lightMode
    ? tint === "gold"
      ? `rgba(217, 119, 6, ${alpha.toFixed(3)})`
      : `rgba(2, 132, 199, ${alpha.toFixed(3)})`
    : tint === "gold"
      ? `rgba(254, 240, 138, ${alpha.toFixed(3)})`
      : `rgba(224, 250, 255, ${alpha.toFixed(3)})`;

  ctx.save();
  ctx.translate(x, y);
  ctx.rotate(rotation);
  ctx.fillStyle = fillColor;
  ctx.shadowColor = lightMode
    ? "rgba(2, 132, 199, 0.45)"
    : tint === "gold"
      ? "rgba(251, 191, 36, 0.85)"
      : "rgba(56, 189, 248, 0.9)";
  ctx.shadowBlur = size * 1.1;

  ctx.beginPath();
  ctx.moveTo(0, -size);
  ctx.quadraticCurveTo(inner, -inner, size, 0);
  ctx.quadraticCurveTo(inner, inner, 0, size);
  ctx.quadraticCurveTo(-inner, inner, -size, 0);
  ctx.quadraticCurveTo(-inner, -inner, 0, -size);
  ctx.closePath();
  ctx.fill();
  ctx.restore();
}

/**
 * Disegna le 5 stelle a 4 punte animate (scintillio, scala e deriva orbitale)
 * insieme ai 18 granelli di pulviscolo esterno attorno ai nastri.
 *
 * @param ctx Contesto 2D del canvas.
 * @param t Tempo simulato corrente (s).
 * @param stateBoost Incrementa frequenza di scintillio e velocità del pulviscolo in stato attivo/pensiero.
 * @param lightMode Se `true` usa tonalità più profonde ad alto contrasto sul tema chiaro.
 */
function drawStarsAndDust(
  ctx: CanvasRenderingContext2D,
  t: number,
  stateBoost: number,
  lightMode: boolean,
): void {
  for (const s of QUADRANTS_STARS) {
    const twinkle = 0.5 + 0.5 * Math.sin(t * (s.speed + stateBoost * 0.9) + s.phase);
    const scale = 0.72 + 0.46 * twinkle;
    const sx = s.x + Math.sin(t * 0.85 + s.phase) * s.driftX;
    const sy = s.y + Math.cos(t * 0.72 + s.phase * 1.3) * s.driftY;
    const rot = Math.sin(t * 0.65 + s.phase) * 0.14;
    drawFourPointStar(ctx, sx, sy, s.size * scale, rot, 0.44 + 0.56 * twinkle, s.tint, lightMode);
  }

  for (const d of OUTER_DUST) {
    const angle = d.baseAngle + t * d.angularSpeed * (1 + stateBoost * 0.5);
    const radius = d.orbitR + Math.sin(t * d.radialFreq + d.phase) * d.radialAmp;
    const dx = CX + radius * Math.cos(angle);
    const dy = CY + radius * Math.sin(angle);
    const tw = 0.32 + 0.68 * (0.5 + 0.5 * Math.sin(t * 2.5 + d.phase));
    const rgb = lightMode
      ? d.tint === "gold"
        ? "217, 119, 6"
        : d.tint === "violet"
          ? "124, 58, 237"
          : "2, 132, 199"
      : d.tint === "gold"
        ? "254, 240, 138"
        : d.tint === "violet"
          ? "216, 180, 254"
          : "224, 242, 254";
    ctx.fillStyle = `rgba(${rgb}, ${(d.alpha * tw * (lightMode ? 0.78 : 1)).toFixed(3)})`;
    ctx.beginPath();
    ctx.arc(dx, dy, d.r, 0, Math.PI * 2);
    ctx.fill();
  }
}

// ============================================================================
// 4. Montaggio & Ciclo di Animazione sul Canvas
// ============================================================================

/**
 * Monta e anima il nucleo `Fluid Orbit 3C` sul canvas fornito, gestendo:
 * - adattamento DPR (`<= 2`) su display HiDPI e resize finestra;
 * - accelerazione fluida della simulazione in base allo stato (`idle` / `active` / `thinking`);
 * - pausa automatica su scheda nascosta, modali aperte e `prefers-reduced-motion`;
 * - ridisegno istantaneo al cambio classi su `document.body` (es. toggle tema Chiaro/Scuro).
 *
 * @param canvas Elemento `<canvas>` di destinazione.
 * @param options Opzioni di collegamento allo stato del nucleo React.
 * @returns Funzione di cleanup che cancella `rAF`, listener DOM e `MutationObserver`.
 */
export function mountFluidOrbitCanvas(
  canvas: HTMLCanvasElement,
  options: FluidOrbitMountOptions,
): () => void {
  const ctx = canvas.getContext("2d");
  if (!ctx) return () => {};

  /** Sincronizza la risoluzione fisica del canvas al DPR (limitato a 2× per fluidità mobile). */
  const applyDpr = () => {
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const target = Math.round(LOGICAL_SIZE * dpr);
    if (canvas.width !== target || canvas.height !== target) {
      canvas.width = target;
      canvas.height = target;
    }
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  };
  applyDpr();

  let rafId: number | null = null;
  let lastTs = performance.now();
  // Tempo simulato accumulato: cresce a velocità diversa per stato senza salti quando `speedMult` cambia.
  let simTime = 0;

  // Preferenza di sistema WCAG per ridurre o fermare animazioni continue.
  const reducedMotionQuery =
    typeof window !== "undefined" && typeof window.matchMedia === "function"
      ? window.matchMedia("(prefers-reduced-motion: reduce)")
      : null;

  /** Stabilisce se sospendere il ciclo continuo `requestAnimationFrame` per accessibilità o risparmio energetico. */
  const isPaused = (): boolean =>
    typeof document !== "undefined" &&
    (document.hidden ||
      document.body.classList.contains("has-open-modal") ||
      Boolean(reducedMotionQuery?.matches));

  /** Avanza la simulazione di un passo limitato e ridisegna i 5 livelli grafici nell'ordine Z corretto. */
  const renderFrame = (now: number) => {
    // Clamp `dt` tra 1 ms e 50 ms per evitare salti temporali al ritorno da sleep/tab background.
    const dt = Math.min(0.05, Math.max(0.001, (now - lastTs) / 1000));
    lastTs = now;

    // Scala la velocità orbitale e l'energia visiva in base allo stato dell'assistente.
    const orbState = options.getOrbState();
    const speedMult = orbState === "thinking" ? 2.6 : orbState === "active" ? 1.9 : 1.0;
    const stateBoost = orbState === "thinking" ? 1.0 : orbState === "active" ? 0.65 : 0;
    simTime += dt * speedMult;

    const lightMode =
      typeof document !== "undefined" && document.body.classList.contains("mode-light");

    ctx.clearRect(0, 0, LOGICAL_SIZE, LOGICAL_SIZE);

    // 1. Aura soffusa di sfondo
    drawOuterAura(ctx, simTime, stateBoost, lightMode);
    // 2. Nastri orbitali posteriori (dietro la sfera di cristallo)
    drawRibbonPass(ctx, GOLD_RIBBON, "back", simTime, stateBoost, lightMode);
    drawRibbonPass(ctx, CYAN_RIBBON, "back", simTime, stateBoost, lightMode);
    // 3. Interno cristallo + vortici viola/oro/ciano + cuore a spirale
    drawCrystalInterior(ctx, simTime, stateBoost, lightMode);
    // 4. Bordo Fresnel & riflesso vetroso lucido
    drawCrystalShell(ctx, lightMode);
    // 5. Nastri orbitali anteriori (sopra la sfera) + stelle a 4 punte concave
    drawRibbonPass(ctx, GOLD_RIBBON, "front", simTime, stateBoost, lightMode);
    drawRibbonPass(ctx, CYAN_RIBBON, "front", simTime, stateBoost, lightMode);
    drawStarsAndDust(ctx, simTime, stateBoost, lightMode);
  };

  /** Tick del ciclo `requestAnimationFrame`: si auto-arresta subito se entra in stato di pausa. */
  const loop = (now: number) => {
    rafId = null;
    if (isPaused()) return;
    renderFrame(now);
    rafId = window.requestAnimationFrame(loop);
  };

  /** Avvia o mette in pausa il loop rAF mantenendo comunque un frame aggiornato visibile. */
  const syncAnimationState = () => {
    if (isPaused()) {
      if (rafId !== null) {
        window.cancelAnimationFrame(rafId);
        rafId = null;
      }
      renderFrame(performance.now());
      return;
    }
    if (rafId === null) {
      lastTs = performance.now();
      rafId = window.requestAnimationFrame(loop);
    }
  };

  // Primo frame immediato + osservazione modali/tema/visibilità
  renderFrame(performance.now());
  syncAnimationState();

  const onVisibility = () => syncAnimationState();
  const onReducedMotion = () => syncAnimationState();
  const onResize = () => {
    applyDpr();
    renderFrame(performance.now());
  };

  document.addEventListener("visibilitychange", onVisibility);
  window.addEventListener("resize", onResize);
  reducedMotionQuery?.addEventListener?.("change", onReducedMotion);

  // Ridisegna immediatamente al cambio delle classi sul body (`mode-light`, `has-open-modal`).
  const observer = new MutationObserver(() => {
    renderFrame(performance.now());
    syncAnimationState();
  });
  observer.observe(document.body, { attributes: true, attributeFilter: ["class"] });

  return () => {
    if (rafId !== null) {
      window.cancelAnimationFrame(rafId);
      rafId = null;
    }
    document.removeEventListener("visibilitychange", onVisibility);
    window.removeEventListener("resize", onResize);
    reducedMotionQuery?.removeEventListener?.("change", onReducedMotion);
    observer.disconnect();
  };
}
