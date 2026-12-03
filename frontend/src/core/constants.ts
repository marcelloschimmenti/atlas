/**
 * ATLAS HUD Frontend - Costanti Estetiche, Chiavi API & Configurazione
 *
 * Centralizza cataloghi temi, layout wireframe, palette colori, font,
 * e regole di validazione per le chiavi API dei provider supportati.
 */

import type { ApiKeyFieldId, KeyValidationState } from "./types";

// ============================================================================
// 1. Configurazione AI Predefinita
// ============================================================================

export const DEFAULT_AI_UID = "gemini::gemini-4-hydrogen";

// ============================================================================
// 2. Cataloghi Personalizzazione Aspetto HUD
// ============================================================================

export interface LayoutBlockSpec {
  area: string;
  label?: string;
  isCore?: boolean;
}

export interface LayoutHudOption {
  id: string;
  nome: string;
  desc: string;
  wfClass: string;
  blocks: LayoutBlockSpec[];
}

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

export interface FontHudOption {
  id: string;
  nome: string;
  desc: string;
  displayFont: string;
  bodyFont: string;
}

export interface ModoTemaOption {
  id: "chiaro" | "scuro" | "sistema";
  nome: string;
  desc: string;
  icon: string;
}

export const LAYOUTS_HUD: LayoutHudOption[] = [
  {
    id: "classic",
    nome: "Classico 3 Colonne",
    desc: "Annotazioni a sinistra, Nucleo al centro",
    wfClass: "wf-classic",
    blocks: [
      { area: "w1", label: "MEM" },
      { area: "core", isCore: true },
      { area: "chat", label: "CHAT" },
    ],
  },
  {
    id: "command",
    nome: "Plancia Orizzontale",
    desc: "Nucleo + Chat sopra, Annotazioni sotto",
    wfClass: "wf-gold",
    blocks: [
      { area: "core", isCore: true },
      { area: "chat", label: "CHAT" },
      { area: "w1", label: "MEM" },
    ],
  },
  {
    id: "terminal",
    nome: "Terminale Centrale",
    desc: "Chat al centro, Nucleo e Annotazioni ai lati",
    wfClass: "wf-quantum",
    blocks: [
      { area: "core", isCore: true },
      { area: "chat", label: "CHAT" },
      { area: "w1", label: "MEM" },
    ],
  },
  {
    id: "tower",
    nome: "Torre Bicolonna",
    desc: "Nucleo+Chat a sinistra, Annotazioni a destra",
    wfClass: "wf-ultron",
    blocks: [
      { area: "core", isCore: true },
      { area: "chat", label: "CHAT" },
      { area: "w1", label: "MEM" },
    ],
  },
  {
    id: "overview",
    nome: "Dashboard Top",
    desc: "Annotazioni in alto, Nucleo+Chat sotto",
    wfClass: "wf-aether",
    blocks: [
      { area: "w1", label: "MEM" },
      { area: "core", isCore: true },
      { area: "chat", label: "CHAT" },
    ],
  },
];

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

export const MODI_TEMA_HUD: ModoTemaOption[] = [
  { id: "chiaro", nome: "Chiaro", desc: "Interfaccia luminosa diurna", icon: "☀️" },
  { id: "scuro", nome: "Scuro", desc: "HUD notturno ad alto contrasto", icon: "🌙" },
  { id: "sistema", nome: "Sistema", desc: "Segue il tema del dispositivo", icon: "💻" },
];

// ============================================================================
// 3. Validazione Chiavi API Provider
// ============================================================================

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

export const API_KEY_VALIDATORS: ApiKeyFieldMeta[] = [
  {
    key: "gemini_api_key",
    label: "Google Gemini",
    badgeText: "Obbligatoria",
    required: true,
    placeholder: "Incolla chiave API Google Gemini (AIza... o AQ...)",
    pattern: /^(?:AIza[A-Za-z0-9_-]{31,60}|AQ[A-Za-z0-9_.-]{20,})$/,
    defaultHint: "Richiesta — gratuita su aistudio.google.com",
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

/** Valida il valore di una chiave API rispetto al formato atteso del provider. */
export function validateApiKeyValue(meta: ApiKeyFieldMeta, rawValue: string): KeyValidationState {
  const val = rawValue.trim();
  if (!val) return "empty";
  return meta.pattern.test(val) ? "valid" : "invalid";
}
