/**
 * ATLAS HUD Frontend - Costanti Estetiche, Chiavi API & Configurazione
 *
 * Ruolo del modulo:
 * Centralizza le costanti statiche condivise dall'HUD e dalle modali di impostazione:
 * - identificativo del modello AI predefinito;
 * - cataloghi di palette cromatiche, coppie di font e modalità tema chiaro/scuro/auto;
 * - metadati ed espressioni regolari per la validazione sintattica locale delle chiavi API.
 *
 * Dipendenze: tipi puri `ApiKeyFieldId` e `KeyValidationState` da `./types`.
 * Vincoli & sicurezza:
 * - Nessuna chiave segreta reale viene mai memorizzata in questo file.
 * - Le regex controllano esclusivamente il formato atteso dal provider per offrire
 *   feedback immediato all'utente nella UI prima di salvare la chiave nel Vault cifrato
 *   o in SQLite (`atlas.db`). Non sostituiscono la verifica autentica lato server.
 */

import type { ApiKeyFieldId, KeyValidationState } from "./types";

// ============================================================================
// 1. Configurazione AI Predefinita
// ============================================================================

/**
 * Identificativo univoco (`provider::modello`) usato come fallback predefinito
 * al primo avvio quando l'utente non ha ancora selezionato un modello esplicito.
 */
export const DEFAULT_AI_UID = "gemini::gemini-4-hydrogen";

// ============================================================================
// 2. Cataloghi Personalizzazione Aspetto HUD
// ============================================================================

/**
 * Descrittore di una palette cromatica dell'HUD per entrambe le varianti scura e chiara.
 * @property id - Chiave univoca persistita nelle preferenze utente.
 * @property nome - Nome visualizzato nella griglia della modale Aspetto.
 * @property desc - Breve descrizione stilistica della palette.
 * @property bg - Colore di sfondo esadecimale in modalità scura.
 * @property accent - Colore primario di accento in modalità scura.
 * @property secondary - Colore secondario di contrasto in modalità scura.
 * @property lightBg - Colore di sfondo esadecimale in modalità chiara.
 * @property lightAccent - Colore primario di accento in modalità chiara.
 * @property lightSecondary - Colore secondario di contrasto in modalità chiara.
 */
export interface ColoreHudOption {
  id: string;
  nome: string;
  desc: string;
  bg: string;
  accent: string;
  secondary: string;
  lightBg: string;
  lightAccent: string;
  lightSecondary: string;
}

/**
 * Descrittore di una combinazione tipografica selezionabile per l'HUD.
 * @property id - Chiave univoca persistita nelle preferenze utente.
 * @property nome - Nome della coppia di font mostrato nella UI.
 * @property desc - Etichetta descrittiva con i nomi delle famiglie tipografiche.
 * @property displayFont - Stack CSS `font-family` usato per titoli, loghi e badge HUD.
 * @property bodyFont - Stack CSS `font-family` usato per testi lunghi, chat e moduli.
 */
export interface FontHudOption {
  id: string;
  nome: string;
  desc: string;
  displayFont: string;
  bodyFont: string;
}

/**
 * Opzione per la scelta della modalità luminosa dell'interfaccia.
 * @property id - Identificativo canonico (`"chiaro"`, `"scuro"` o `"auto"`).
 * @property nome - Etichetta breve mostrata nella card tema.
 * @property desc - Descrizione sintetica del comportamento.
 * @property icon - Emoji rappresentativa visualizzata sulla card.
 */
export interface ModoTemaOption {
  id: "chiaro" | "scuro" | "auto";
  nome: string;
  desc: string;
  icon: string;
}

/**
 * Elenco ufficiale delle 5 palette cromatiche dell'HUD ATLAS.
 * Ogni voce garantisce una variante scura e una variante chiara ad alto contrasto.
 */
export const COLORI_HUD: ColoreHudOption[] = [
  {
    id: "holo-cyan",
    nome: "Holo Cyan",
    desc: "Ologramma classico blu & ambra",
    bg: "#04090f",
    accent: "#00e5ff",
    secondary: "#f59e0b",
    lightBg: "#eef4fb",
    lightAccent: "#0284c7",
    lightSecondary: "#d97706",
  },
  {
    id: "mark-gold",
    nome: "Mark LXXXV Gold",
    desc: "Oro titanio e rosso reattore",
    bg: "#0b0607",
    accent: "#fbbf24",
    secondary: "#ef4444",
    lightBg: "#fdf8f3",
    lightAccent: "#b45309",
    lightSecondary: "#dc2626",
  },
  {
    id: "quantum-green",
    nome: "Quantum Green",
    desc: "Verde smeraldo cyber-radar",
    bg: "#020a06",
    accent: "#10b981",
    secondary: "#a3e635",
    lightBg: "#f0fdf4",
    lightAccent: "#059669",
    lightSecondary: "#65a30d",
  },
  {
    id: "ultron-crimson",
    nome: "Ultron Crimson",
    desc: "Rosso cremisi e arancio plasma",
    bg: "#0a0305",
    accent: "#f43f5e",
    secondary: "#fb923c",
    lightBg: "#fff1f2",
    lightAccent: "#e11d48",
    lightSecondary: "#ea580c",
  },
  {
    id: "aether-minimal",
    nome: "Aether Vision",
    desc: "Vetro satinato indaco e ghiaccio",
    bg: "#0b1020",
    accent: "#a5b4fc",
    secondary: "#38bdf8",
    lightBg: "#f8fafc",
    lightAccent: "#4f46e5",
    lightSecondary: "#0284c7",
  },
];

/**
 * Elenco delle 5 coppie tipografiche configurabili dall'utente nella modale Aspetto.
 * Include opzioni sci-fi/olografiche e un preset orientato alla massima leggibilità.
 */
export const FONT_HUD: FontHudOption[] = [
  {
    id: "holo-hud",
    nome: "Holo HUD",
    desc: "Orbitron & Rajdhani (Predefinito)",
    displayFont: '"Orbitron", sans-serif',
    bodyFont: '"Rajdhani", sans-serif',
  },
  {
    id: "cyber-tech",
    nome: "Cyber Terminal",
    desc: "Share Tech Mono & Exo 2",
    displayFont: '"Share Tech Mono", monospace',
    bodyFont: '"Exo 2", sans-serif',
  },
  {
    id: "minimal-modern",
    nome: "Minimal Modern",
    desc: "Space Grotesk & Inter",
    displayFont: '"Space Grotesk", sans-serif',
    bodyFont: '"Inter", sans-serif',
  },
  {
    id: "tactical-sci",
    nome: "Tactical Sci-Fi",
    desc: "Audiowide & Chakra Petch",
    displayFont: '"Audiowide", sans-serif',
    bodyFont: '"Chakra Petch", sans-serif',
  },
  {
    id: "high-readability",
    nome: "Alta Leggibilità",
    desc: "Montserrat & Nunito Sans",
    displayFont: '"Montserrat", sans-serif',
    bodyFont: '"Nunito Sans", sans-serif',
  },
];

/**
 * Modalità di tema selezionabili dall'utente (`chiaro`, `scuro` oppure `auto` alba/tramonto).
 */
export const MODI_TEMA_HUD: ModoTemaOption[] = [
  { id: "chiaro", nome: "Chiaro", desc: "Interfaccia luminosa diurna", icon: "☀️" },
  { id: "scuro", nome: "Scuro", desc: "HUD notturno ad alto contrasto", icon: "🌙" },
  { id: "auto", nome: "Auto", desc: "Chiaro all'alba, scuro al tramonto", icon: "🌅" },
];

// ============================================================================
// 3. Validazione Chiavi API Provider
// ============================================================================

/**
 * Metadati UI e regola di validazione regex associati a un campo chiave API.
 * @property key - Identificativo del campo nel backend/Vault.
 * @property label - Nome leggibile del provider AI.
 * @property badgeText - Testo del badge di stato (`"Obbligatoria"` / `"Opzionale"`).
 * @property required - Se `true`, segnala che il provider è necessario per il percorso cloud base.
 * @property placeholder - Testo segnaposto mostrato nell'input vuoto.
 * @property pattern - Regex sintattica del formato chiave previsto dal provider.
 * @property defaultHint - Suggerimento informativo predefinito con portale gratuito/ufficiale.
 * @property invalidHint - Messaggio di errore mostrato se il formato non corrisponde alla regex.
 */
export interface ApiKeyFieldMeta {
  key: ApiKeyFieldId;
  label: string;
  badgeText: string;
  required: boolean;
  placeholder: string;
  pattern: RegExp;
  defaultHint: string;
  invalidHint: string;
}

/**
 * Catalogo dei validator client-side per le chiavi API dei provider cloud supportati.
 *
 * Nota sulle regex:
 * - Gemini: supporta sia le classiche chiavi `AIza...` (31..60 char alfanumerici/`_`/`-`)
 *   sia i nuovi token `AQ...` (almeno 20 char includendo il punto `.`).
 * - Groq: prefisso obbligatorio `gsk_` seguito da almeno 20 char validi.
 * - OpenAI: prefisso `sk-` con lookahead negativo `(?!ant-)` per evitare che una chiave
 *   Anthropic (`sk-ant-...`) incollata per errore venga scambiata per una chiave OpenAI valida.
 * - Anthropic: prefisso esplicito `sk-ant-` seguito da almeno 20 char validi.
 */
export const API_KEY_VALIDATORS: ApiKeyFieldMeta[] = [
  {
    key: "gemini_api_key",
    label: "Google Gemini",
    badgeText: "Opzionale",
    required: false,
    placeholder: "Incolla chiave API Google Gemini (AIza... o AQ...)",
    // Accetta sia chiavi standard Google AI Studio (`AIza`) sia formati recenti (`AQ`).
    pattern: /^(?:AIza[A-Za-z0-9_-]{31,60}|AQ[A-Za-z0-9_.-]{20,})$/,
    defaultHint: "Consigliata se non usi OpenRouter o AI locale — gratuita su aistudio.google.com",
    invalidHint: "Formato non valido: attesa una chiave Google Gemini che inizia con AIza... o AQ...",
  },
  {
    key: "groq_api_key",
    label: "Groq",
    badgeText: "Opzionale",
    required: false,
    placeholder: "Incolla chiave API Groq (gsk_...)",
    pattern: /^gsk_[A-Za-z0-9_-]{20,}$/,
    defaultHint: "Opzionale — gratuita su console.groq.com",
    invalidHint: "Formato non valido: attesa una chiave Groq che inizia con gsk_...",
  },
  {
    key: "openai_api_key",
    label: "OpenAI (ChatGPT)",
    badgeText: "Opzionale",
    required: false,
    placeholder: "Incolla chiave API OpenAI (sk-...)",
    // Il negative lookahead `(?!ant-)` impedisce collisioni di prefisso con le chiavi Anthropic.
    pattern: /^sk-(?!ant-)[A-Za-z0-9_-]{20,}$/,
    defaultHint: "Opzionale — platform.openai.com",
    invalidHint: "Formato non valido: attesa una chiave OpenAI che inizia con sk-...",
  },
  {
    key: "anthropic_api_key",
    label: "Anthropic (Claude)",
    badgeText: "Opzionale",
    required: false,
    placeholder: "Incolla chiave API Anthropic (sk-ant-...)",
    pattern: /^sk-ant-[A-Za-z0-9_-]{20,}$/,
    defaultHint: "Opzionale — console.anthropic.com",
    invalidHint: "Formato non valido: attesa una chiave Anthropic che inizia con sk-ant-...",
  },
];

/**
 * Valida sintatticamente il valore inserito dall'utente rispetto alla regex del provider.
 *
 * Esegue `trim()` prima del test per ignorare spazi accidentali dovuti al copia-incolla.
 * Non effettua chiamate di rete e non garantisce che la chiave sia attiva o dotata di quota.
 *
 * @param meta - Metadati e regex del campo API da verificare.
 * @param rawValue - Testo grezzo digitato o incollato dall'utente.
 * @returns `"empty"` se il campo è vuoto/solo spazi, `"valid"` se rispetta il pattern, altrimenti `"invalid"`.
 */
export function validateApiKeyValue(meta: ApiKeyFieldMeta, rawValue: string): KeyValidationState {
  const val = rawValue.trim();
  if (!val) return "empty";
  return meta.pattern.test(val) ? "valid" : "invalid";
}
