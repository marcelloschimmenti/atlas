/**
 * Modulo centrale di intelligenza artificiale e servizi di sistema di ATLAS.
 *
 * Gestisce memoria persistente e chat salvate, discovery e connettori
 * multi-provider (Gemini, Groq, OpenAI, Anthropic) con streaming SSE,
 * ricerca web gratuita, meteo Open-Meteo, diagnostica hardware e sintesi
 * vocale server-side con Gemini TTS.
 */

import { execFileSync, spawn, spawnSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import { fileURLToPath } from "node:url";
import zlib from "node:zlib";
import { GoogleGenAI, ThinkingLevel } from "@google/genai";

// ============================================================================
// 1. Percorsi, Ambiente & Costanti
// ============================================================================

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
export const BASE_DIR = path.resolve(__dirname, "..");

/** Carica variabili locali da `.env` (senza sovrascrivere variabili già esportate in shell). */
function loadLocalDotEnvOnce(): void {
  const candidates = [path.join(process.cwd(), ".env"), path.join(BASE_DIR, ".env")];
  for (const envPath of candidates) {
    try {
      if (!fs.existsSync(envPath)) continue;
      const lines = fs.readFileSync(envPath, "utf-8").split(/\r?\n/);
      for (const rawLine of lines) {
        const line = rawLine.trim();
        if (!line || line.startsWith("#")) continue;
        const eq = line.indexOf("=");
        if (eq <= 0) continue;
        const key = line.slice(0, eq).trim().replace(/^export\s+/, "");
        let val = line.slice(eq + 1).trim();
        if (
          (val.startsWith("\"") && val.endsWith("\"")) ||
          (val.startsWith("'") && val.endsWith("'"))
        ) {
          val = val.slice(1, -1);
        }
        if (key && process.env[key] === undefined) {
          process.env[key] = val;
        }
      }
    } catch {
      // Ignora errori di lettura .env opzionale
    }
  }
}

loadLocalDotEnvOnce();

function resolveSharedDataDir(): string {
  const fromEnv = (process.env.ATLAS_DATA_DIR || "").trim();
  if (fromEnv) return path.resolve(fromEnv);

  if (process.platform === "win32") {
    const appData = process.env.APPDATA || path.join(os.homedir(), "AppData", "Roaming");
    return path.join(appData, "com.atlas.assistant");
  }
  if (process.platform === "darwin") {
    return path.join(os.homedir(), "Library", "Application Support", "com.atlas.assistant");
  }
  const xdgConfig = process.env.XDG_CONFIG_HOME || path.join(os.homedir(), ".config");
  return path.join(xdgConfig, "com.atlas.assistant");
}

export const DATA_DIR = resolveSharedDataDir();

try {
  fs.mkdirSync(DATA_DIR, { recursive: true });
} catch {
  // ignore if directory cannot be created
}

export const DEFAULT_GEMINI_MODEL = "gemini-4-hydrogen";
export const DEFAULT_CITTA_METEO = "Palermo";
export const VOCE_ATLAS = "Kore";

const FILE_DB = path.join(DATA_DIR, "atlas.db");
const FILE_DB_WAL = path.join(DATA_DIR, "atlas.db-wal");
const FILE_MEMORIA = path.join(DATA_DIR, "memoria_atlas.json");
const FILE_ROOT_LEGACY_MEMORIA = path.join(BASE_DIR, "memoria_atlas.json");
const FILE_VAULT = path.join(DATA_DIR, "vault.enc");
const FILE_DEVICE_KEY = path.join(DATA_DIR, ".atlas_device.key");
const BACKUP_KDF_ITERATIONS = 210_000;
const START_TIME = Date.now();

// ============================================================================
// 2. Tipi & Interfacce
// ============================================================================

export interface MeteoSetting {
  modo: "auto" | "manuale";
  citta: string;
  lat: number | null;
  lon: number | null;
  nome: string;
}

export interface Impostazioni {
  voce: string;
  voce_attiva: boolean;
  ragionamento_rapido: boolean;
  modo_tema: string;
  layout: string;
  colore: string;
  font: string;
  ai_provider: string;
  ai_model: string;
  gemini_model: string;
  gemini_api_key: string;
  groq_api_key: string;
  openai_api_key: string;
  anthropic_api_key: string;
  nome_utente: string;
  citta_default: string;
  meteo: MeteoSetting;
}

export interface FattoMemoria {
  id: number;
  data: string;
  testo: string;
}

export interface MessaggioChat {
  role: "user" | "model";
  text: string;
  time: string;
}

export interface ChatSalvata {
  id: string;
  titolo: string;
  creata_il: string;
  aggiornata_il: string;
  messaggi: MessaggioChat[];
  appunti?: FattoMemoria[];
}

export interface MemoriaAtlas {
  fatti: FattoMemoria[];
  conversazione: MessaggioChat[];
  chat_salvate: ChatSalvata[];
  chat_attiva_id: string | null;
  session_id?: string;
  session_updated_at?: string;
  voce?: string;
  impostazioni: Impostazioni;
}

export interface ActiveSessionSnapshotNode {
  session_id: string;
  chat_id: string | null;
  title: string;
  updated_at: string;
  device_id: string;
  device_kind: string;
  device_label: string;
  preview: string;
  messages_count: number;
  notes_count: number;
  conversazione: MessaggioChat[];
  appunti: FattoMemoria[];
}

export interface SessionHandoffCandidateNode {
  session_id: string;
  chat_id: string | null;
  title: string;
  updated_at: string;
  device_id: string;
  device_kind: string;
  device_label: string;
  provider: string;
  preview: string;
  messages_count: number;
  notes_count: number;
}

export interface SyncHistoryEntryNode {
  timestamp: string;
  provider: string;
  action: string;
  ok: boolean;
  summary: string;
}

export interface ContinuityStateNode {
  device_id: string;
  device_kind: string;
  device_label: string;
  session_id: string;
  session_updated_at: string;
  auto_sync_enabled: boolean;
  auto_sync_provider: string;
  auto_sync_ready: boolean;
  auto_sync_interval_minutes: number;
  auto_sync_pause_on_low_battery: boolean;
  auto_sync_allow_background: boolean;
  auto_sync_daily_backup_hour: number | null;
  sync_history: SyncHistoryEntryNode[];
  last_auto_sync_at: string;
  last_auto_sync_error: string;
  pending_handoff: SessionHandoffCandidateNode | null;
}

export interface FonteWeb {
  title: string;
  url: string;
}

export interface ModelloAi {
  uid: string;
  provider: string;
  provider_label: string;
  id: string;
  label: string;
}

export interface WeatherForecastDay {
  date: string;
  min_c: number | string;
  max_c: number | string;
  desc: string;
  weather_code: string;
  rain_chance: number;
  wind_kmph: number | string;
}

export interface WeatherData {
  citta: string;
  temp_c: number | string;
  feels_like_c: number | string;
  humidity: number | string;
  wind_kmph: number | string;
  desc: string;
  weather_code?: string;
  gps: boolean;
  manual?: boolean;
  forecast: WeatherForecastDay[];
  ok: boolean;
}

export type LivelloNotifica = "warning" | "error";

export interface NotificaSistema {
  id: number;
  livello: LivelloNotifica;
  sorgente: string;
  messaggio: string;
  timestamp: number;
  ora: string;
}

interface ContentTurn {
  role: "user" | "model";
  parts: Array<{ text: string }>;
}

// ============================================================================
// 3. Cataloghi Modelli & Cache
// ============================================================================

const PROVIDER_LABELS: Record<string, string> = {
  gemini: "Google Gemini",
  groq: "Groq (Gratuito)",
  openai: "ChatGPT (OpenAI)",
  anthropic: "Claude (Anthropic)",
};

const MODELLI_NON_CHAT_KEYWORDS = [
  "tts",
  "image",
  "imagen",
  "veo",
  "lyria",
  "robotics",
  "computer-use",
  "nano-banana",
  "transcribe",
  "embedding",
  "aqa",
  "live",
  "native-audio",
  "antigravity",
  "deep-research",
  "omni",
  "customtools",
  "decision",
];

const DEPRECATED_META_RE =
  /\b(deprecated|discontinued|retired|decommissioned|shut\s*down|no longer supported|end[- ]of[- ]life)\b/i;

const GEMINI_DEPRECATED_PREFIXES = [
  "gemini-1.",
  "gemini-2.0-",
  "gemini-2.5-",
  "gemma-1",
  "gemma-2",
];

const GEMINI_DEPRECATED_EXACT = new Set(["gemini-pro", "gemini-pro-vision"]);

const GROQ_DEPRECATED_PREFIXES = [
  "groq/compound",
  "llama3-",
  "llama-3.1-",
  "llama-3.2-",
  "llama-3.3-",
  "qwen/qwen3.6-",
  "qwen/qwen3-32b",
  "qwen-2.5-",
  "qwen-qwq",
  "mixtral-8x7b",
  "mistral-saba-",
  "gemma-7b",
  "gemma2-9b",
  "deepseek-r1-distill-",
];

const OPENAI_DEPRECATED_PREFIXES = [
  "gpt-3.5",
  "gpt-4-",
  "gpt-4o",
  "gpt-4.1",
  "chatgpt-4o",
  "o1",
  "o3",
  "o4-mini",
];

const OPENAI_DEPRECATED_RE = /^(?:gpt-4|gpt-5(?:$|-(?:mini|nano|pro|\d{4}-\d{2}-\d{2})))$/;

const ANTHROPIC_DEPRECATED_PREFIXES = [
  "claude-instant",
  "claude-2",
  "claude-3-",
  "claude-opus-4-0",
  "claude-opus-4-1",
  "claude-opus-4-2025",
  "claude-opus-4-5",
  "claude-sonnet-4-0",
  "claude-sonnet-4-2025",
  "claude-sonnet-4-5",
  "claude-haiku-4-0",
  "claude-haiku-4-2025",
];

const ANTHROPIC_DEPRECATED_EXACT = new Set([
  "claude-opus-4",
  "claude-sonnet-4",
  "claude-haiku-4",
]);

const VOCI_GEMINI: Array<{ id: string; label: string; style: string }> = [
  {
    id: "Kore",
    label: "Kore — Donna (Chiara ed elegante, Gemini TTS)",
    style: "Voce italiana naturale, chiara, sicura e leggermente brillante.",
  },
  {
    id: "Zephyr",
    label: "Zephyr — Donna (Dolce e fluida, Gemini TTS)",
    style: "Voce italiana calda, dolce e conversazionale.",
  },
  {
    id: "Charon",
    label: "Charon — Uomo (Tono caldo e composto, Gemini TTS)",
    style: "Voce maschile italiana composta, profonda ed elegante in stile assistente AI.",
  },
  {
    id: "Fenrir",
    label: "Fenrir — Uomo (Decisa e autorevole, Gemini TTS)",
    style: "Voce maschile italiana nitida, decisa e professionale.",
  },
  {
    id: "Puck",
    label: "Puck — Uomo (Vivace e brillante, Gemini TTS)",
    style: "Voce italiana espressiva, agile e brillante.",
  },
];

const LEGACY_VOICE_MAP: Record<string, string> = {
  "it-IT-IsabellaNeural": "Kore",
  "it-IT-ElsaNeural": "Zephyr",
  "it-IT-DiegoNeural": "Charon",
  "it-IT-GiuseppeMultilingualNeural": "Fenrir",
  "de-DE-FlorianMultilingualNeural": "Puck",
  "de-DE-SeraphinaMultilingualNeural": "Zephyr",
};

let ultimaPosizioneGps: { lat: number; lon: number; nome: string } | null = null;
const reverseGeoCache = new Map<string, string>();
const noThinkingConfigModels = new Set<string>();

let modelliGeminiCache: {
  key: string;
  ts: number;
  data: { models: Array<{ id: string; label: string }>; source: string; error: string | null } | null;
} = { key: "", ts: 0, data: null };

interface CatalogoModelliAi {
  models: ModelloAi[];
  providers_status: Record<string, { configured: boolean; source?: string; count: number; error: string | null }>;
  source: string;
  has_api_key: boolean;
  ai_online: boolean;
}

let multiModelliCache: {
  sig: string;
  ts: number;
  data: CatalogoModelliAi | null;
} = { sig: "", ts: 0, data: null };

let multiSyncInFlight: { sig: string; promise: Promise<CatalogoModelliAi> } | null = null;

const MAX_NOTIFICHE = 100;
const MSG_CHIAVI_API_OFFLINE =
  "Chiavi API mancanti o non valide: inserire o verificare le chiavi API salvate nel sistema";
let notificheSistema: NotificaSistema[] = [];
let notificaSeq = 0;
let logInterceptorInstalled = false;
let insideLogHook = false;
let aiOnlineVerificato = false;
let ultimoStatoAiOnline = false;
let apiKeysOfflineDismissed = false;
let apiKeysOfflineTs = Date.now();
let apiKeysOfflineOra = "";

let memoriaInMemory: MemoriaAtlas | null = null;
let memoriaCacheStamp = "";
let sqliteSchemaInitialized = false;

function createDefaultImpostazioni(): Impostazioni {
  return {
    voce: VOCE_ATLAS,
    voce_attiva: true,
    ragionamento_rapido: true,
    modo_tema: "scuro",
    layout: "classic",
    colore: "holo-cyan",
    font: "holo-hud",
    ai_provider: "gemini",
    ai_model: DEFAULT_GEMINI_MODEL,
    gemini_model: DEFAULT_GEMINI_MODEL,
    gemini_api_key: "",
    groq_api_key: "",
    openai_api_key: "",
    anthropic_api_key: "",
    nome_utente: "",
    citta_default: "",
    meteo: {
      modo: "auto",
      citta: "",
      lat: null,
      lon: null,
      nome: "",
    },
  };
}

function createDefaultMemoria(): MemoriaAtlas {
  return {
    fatti: [],
    conversazione: [],
    chat_salvate: [],
    chat_attiva_id: null,
    session_id: crypto.randomUUID(),
    session_updated_at: "",
    impostazioni: createDefaultImpostazioni(),
  };
}

function normalizeMemoria(raw: unknown): MemoriaAtlas {
  const def = createDefaultMemoria();
  if (!raw || typeof raw !== "object") return def;

  if (Array.isArray(raw)) {
    return {
      ...def,
      fatti: raw.map((item, idx) => ({
        id: idx + 1,
        data: "",
        testo: String(item ?? ""),
      })),
    };
  }

  const obj = raw as Record<string, unknown>;
  const rawImp = (obj.impostazioni && typeof obj.impostazioni === "object"
    ? obj.impostazioni
    : {}) as Record<string, unknown>;
  const rawMeteo = (rawImp.meteo && typeof rawImp.meteo === "object"
    ? rawImp.meteo
    : {}) as Record<string, unknown>;

  let colore = String(rawImp.colore || rawImp.tema || "holo-cyan");
  if (colore === "stark-cyan") colore = "holo-cyan";
  let font = String(rawImp.font || "holo-hud");
  if (font === "stark-hud") font = "holo-hud";

  const voceRaw = String(rawImp.voce || obj.voce || VOCE_ATLAS);
  const voce = normalizeVoiceId(voceRaw);

  const impostazioni: Impostazioni = {
    voce,
    voce_attiva: rawImp.voce_attiva !== undefined ? Boolean(rawImp.voce_attiva) : true,
    ragionamento_rapido: rawImp.ragionamento_rapido !== undefined ? Boolean(rawImp.ragionamento_rapido) : true,
    modo_tema: String(rawImp.modo_tema || "scuro"),
    layout: String(rawImp.layout || "classic"),
    colore,
    font,
    ai_provider: String(rawImp.ai_provider || "gemini"),
    ai_model: String(rawImp.ai_model || rawImp.gemini_model || DEFAULT_GEMINI_MODEL),
    gemini_model: String(rawImp.gemini_model || DEFAULT_GEMINI_MODEL),
    gemini_api_key: String(rawImp.gemini_api_key || "").trim(),
    groq_api_key: String(rawImp.groq_api_key || "").trim(),
    openai_api_key: String(rawImp.openai_api_key || "").trim(),
    anthropic_api_key: String(rawImp.anthropic_api_key || "").trim(),
    nome_utente: String(rawImp.nome_utente || ""),
    citta_default: String(rawImp.citta_default || ""),
    meteo: {
      modo: rawMeteo.modo === "manuale" ? "manuale" : "auto",
      citta: String(rawMeteo.citta || ""),
      lat: typeof rawMeteo.lat === "number" ? rawMeteo.lat : null,
      lon: typeof rawMeteo.lon === "number" ? rawMeteo.lon : null,
      nome: String(rawMeteo.nome || ""),
    },
  };

  const fatti = Array.isArray(obj.fatti) ? (obj.fatti as FattoMemoria[]) : [];
  const conversazione = Array.isArray(obj.conversazione) ? (obj.conversazione as MessaggioChat[]) : [];
  const chat_salvate = Array.isArray(obj.chat_salvate) ? (obj.chat_salvate as ChatSalvata[]) : [];
  const chat_attiva_id = typeof obj.chat_attiva_id === "string" ? obj.chat_attiva_id : null;
  const rawSid = typeof obj.session_id === "string" ? obj.session_id.trim() : "";
  const session_id = rawSid || (chat_attiva_id ? chat_attiva_id.trim() : "") || crypto.randomUUID();
  let session_updated_at = typeof obj.session_updated_at === "string" ? obj.session_updated_at.trim() : "";
  if (!session_updated_at && (conversazione.length > 0 || fatti.length > 0)) {
    session_updated_at = new Date().toISOString();
  }

  return {
    fatti,
    conversazione,
    chat_salvate,
    chat_attiva_id,
    session_id,
    session_updated_at,
    impostazioni,
  };
}

// ============================================================================
// 4. Memoria Persistente, Vault Cifrato AES-256-GCM & Backup `.atlasbak`
// ============================================================================

interface VaultSecretsNode {
  gemini_api_key: string;
  groq_api_key: string;
  openai_api_key: string;
  anthropic_api_key: string;
  google_refresh_token?: string;
  google_client_id?: string;
  google_client_secret?: string;
  google_email?: string;
  google_token_flow?: string;
  microsoft_client_id?: string;
  microsoft_refresh_token?: string;
  microsoft_email?: string;
  cloud_sync_passphrase?: string;
  cloud_sync_include_keys?: boolean;
  home_assistant_token?: string;
  hue_api_key?: string;
}

function getOrCreateDeviceKeyNode(): Buffer {
  try {
    if (fs.existsSync(FILE_DEVICE_KEY)) {
      const b64 = fs.readFileSync(FILE_DEVICE_KEY, "utf-8").trim();
      const buf = Buffer.from(b64, "base64");
      if (buf.length === 32) return buf;
    }
  } catch { }
  const key = crypto.randomBytes(32);
  try {
    fs.writeFileSync(FILE_DEVICE_KEY, key.toString("base64"), { encoding: "utf-8", mode: 0o600 });
  } catch { }
  return key;
}

function encryptAesGcmNode(key: Buffer, plain: Buffer): { nonce_b64: string; ciphertext_b64: string } {
  const nonce = crypto.randomBytes(12);
  const cipher = crypto.createCipheriv("aes-256-gcm", key, nonce);
  const enc = Buffer.concat([cipher.update(plain), cipher.final(), cipher.getAuthTag()]);
  return {
    nonce_b64: nonce.toString("base64"),
    ciphertext_b64: enc.toString("base64"),
  };
}

function decryptAesGcmNode(key: Buffer, nonceB64: string, ciphertextB64: string): Buffer {
  const nonce = Buffer.from(nonceB64.trim(), "base64");
  const raw = Buffer.from(ciphertextB64.trim(), "base64");
  if (nonce.length !== 12 || raw.length < 16) {
    throw new Error("Dati cifrati non validi.");
  }
  const tag = raw.subarray(raw.length - 16);
  const ct = raw.subarray(0, raw.length - 16);
  const decipher = crypto.createDecipheriv("aes-256-gcm", key, nonce);
  decipher.setAuthTag(tag);
  return Buffer.concat([decipher.update(ct), decipher.final()]);
}

function loadVaultSecretsNode(): VaultSecretsNode {
  const empty: VaultSecretsNode = {
    gemini_api_key: "",
    groq_api_key: "",
    openai_api_key: "",
    anthropic_api_key: "",
  };
  try {
    if (!fs.existsSync(FILE_VAULT)) return empty;
    const key = getOrCreateDeviceKeyNode();
    const wrapper = JSON.parse(fs.readFileSync(FILE_VAULT, "utf-8")) as {
      nonce_b64?: string;
      ciphertext_b64?: string;
    };
    if (!wrapper.nonce_b64 || !wrapper.ciphertext_b64) return empty;
    const plain = decryptAesGcmNode(key, wrapper.nonce_b64, wrapper.ciphertext_b64);
    const parsed = JSON.parse(plain.toString("utf-8")) as Partial<VaultSecretsNode>;
    return {
      ...empty,
      ...parsed,
      gemini_api_key: String(parsed.gemini_api_key || "").trim(),
      groq_api_key: String(parsed.groq_api_key || "").trim(),
      openai_api_key: String(parsed.openai_api_key || "").trim(),
      anthropic_api_key: String(parsed.anthropic_api_key || "").trim(),
    };
  } catch {
    return empty;
  }
}

function writeVaultFileNode(secrets: VaultSecretsNode): void {
  const key = getOrCreateDeviceKeyNode();
  const { nonce_b64, ciphertext_b64 } = encryptAesGcmNode(key, Buffer.from(JSON.stringify(secrets), "utf-8"));
  const wrapper = {
    version: 1,
    alg: "aes-256-gcm",
    nonce_b64,
    ciphertext_b64,
  };
  const tmp = `${FILE_VAULT}.tmp`;
  fs.writeFileSync(tmp, JSON.stringify(wrapper, null, 2), { encoding: "utf-8", mode: 0o600 });
  fs.renameSync(tmp, FILE_VAULT);
  memoriaCacheStamp = "";
}

function saveVaultSecretsNode(imp: Impostazioni): void {
  try {
    const existing = loadVaultSecretsNode();
    const next: VaultSecretsNode = {
      ...existing,
      gemini_api_key: (imp.gemini_api_key || "").trim(),
      groq_api_key: (imp.groq_api_key || "").trim(),
      openai_api_key: (imp.openai_api_key || "").trim(),
      anthropic_api_key: (imp.anthropic_api_key || "").trim(),
    };
    writeVaultFileNode(next);
  } catch { }
}

function updateVaultSecretsNode(mutator: (v: VaultSecretsNode) => void): VaultSecretsNode {
  const next = loadVaultSecretsNode();
  mutator(next);
  writeVaultFileNode(next);
  return next;
}

function sanitizeMemoriaForJson(memoria: MemoriaAtlas): MemoriaAtlas {
  const copy = structuredClone(memoria);
  copy.impostazioni.gemini_api_key = "";
  copy.impostazioni.groq_api_key = "";
  copy.impostazioni.openai_api_key = "";
  copy.impostazioni.anthropic_api_key = "";
  return copy;
}

function fileStampNode(filePath: string): string {
  try {
    const st = fs.statSync(filePath);
    return `${Math.trunc(st.mtimeMs * 1000)}:${st.size}`;
  } catch {
    return "0:0";
  }
}

function getStorageStampNode(): string {
  return [
    fileStampNode(FILE_DB),
    fileStampNode(FILE_DB_WAL),
    fileStampNode(FILE_VAULT),
    fileStampNode(FILE_DEVICE_KEY),
  ].join("|");
}

function withSqliteDbNode<T>(fn: (db: DatabaseSync) => T): T {
  fs.mkdirSync(DATA_DIR, { recursive: true });
  const db = new DatabaseSync(FILE_DB);
  try {
    db.exec(`
      PRAGMA busy_timeout = 5000;
      PRAGMA journal_mode = WAL;
      PRAGMA synchronous = NORMAL;
      PRAGMA foreign_keys = ON;
    `);
    db.exec(`
      CREATE TABLE IF NOT EXISTS kv_meta (
        key TEXT PRIMARY KEY,
        value TEXT NOT NULL
      );
      CREATE TABLE IF NOT EXISTS impostazioni (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        json_data TEXT NOT NULL
      );
      CREATE TABLE IF NOT EXISTS fatti (
        id INTEGER PRIMARY KEY,
        data TEXT NOT NULL,
        testo TEXT NOT NULL
      );
      CREATE VIRTUAL TABLE IF NOT EXISTS fatti_fts USING fts5(
        fatto_id UNINDEXED,
        testo
      );
      CREATE TABLE IF NOT EXISTS conversazione (
        seq INTEGER PRIMARY KEY AUTOINCREMENT,
        json_data TEXT NOT NULL
      );
      CREATE TABLE IF NOT EXISTS chat_salvate (
        id TEXT PRIMARY KEY,
        titolo TEXT NOT NULL,
        creata_il TEXT NOT NULL,
        aggiornata_il TEXT NOT NULL,
        messaggi_json TEXT NOT NULL,
        appunti_json TEXT NOT NULL DEFAULT '[]'
      );
      CREATE VIRTUAL TABLE IF NOT EXISTS chat_fts USING fts5(
        chat_id UNINDEXED,
        titolo,
        contenuto
      );
    `);
    const cols = db.prepare("PRAGMA table_info(chat_salvate)").all() as Array<{ name?: string }>;
    if (!cols.some((c) => c.name === "appunti_json")) {
      db.exec("ALTER TABLE chat_salvate ADD COLUMN appunti_json TEXT NOT NULL DEFAULT '[]'");
    }
    return fn(db);
  } finally {
    db.close();
  }
}

function readMetaFlagNode(db: DatabaseSync, key: string): string | null {
  const row = db.prepare("SELECT value FROM kv_meta WHERE key = ?").get(key) as
    | { value?: string }
    | undefined;
  return typeof row?.value === "string" ? row.value : null;
}

function setMetaFlagNode(db: DatabaseSync, key: string, value: string): void {
  db.prepare("INSERT OR REPLACE INTO kv_meta (key, value) VALUES (?, ?)").run(key, value);
}

function getMetaValueNode(key: string): string {
  ensureSqliteInitializedNode();
  try {
    return withSqliteDbNode((db) => readMetaFlagNode(db, key) || "");
  } catch {
    return "";
  }
}

function setMetaValueNode(key: string, value: string): void {
  ensureSqliteInitializedNode();
  try {
    withSqliteDbNode((db) => setMetaFlagNode(db, key, value));
  } catch { }
}

function deleteMetaValueNode(key: string): void {
  ensureSqliteInitializedNode();
  try {
    withSqliteDbNode((db) => {
      db.prepare("DELETE FROM kv_meta WHERE key = ?").run(key);
    });
  } catch { }
}

function getOrCreateDeviceIdNode(): string {
  const existing = getMetaValueNode("device_id").trim();
  if (existing) return existing;
  const fresh = crypto.randomUUID();
  setMetaValueNode("device_id", fresh);
  return fresh;
}

function writeMemoriaToDbNode(db: DatabaseSync, mem: MemoriaAtlas, migrated?: boolean): void {
  db.exec("BEGIN IMMEDIATE");
  try {
    const clean = sanitizeMemoriaForJson(mem);
    db.prepare("INSERT OR REPLACE INTO impostazioni (id, json_data) VALUES (1, ?)").run(
      JSON.stringify(clean.impostazioni),
    );

    db.exec("DELETE FROM fatti; DELETE FROM fatti_fts;");
    const insFact = db.prepare("INSERT INTO fatti (id, data, testo) VALUES (?, ?, ?)");
    const insFactFts = db.prepare("INSERT INTO fatti_fts (fatto_id, testo) VALUES (?, ?)");
    for (const f of clean.fatti) {
      insFact.run(Number(f.id), f.data || "", f.testo || "");
      insFactFts.run(String(f.id), f.testo || "");
    }

    db.exec("DELETE FROM conversazione;");
    const insMsg = db.prepare("INSERT INTO conversazione (json_data) VALUES (?)");
    for (const m of clean.conversazione) {
      insMsg.run(JSON.stringify(m));
    }

    db.exec("DELETE FROM chat_salvate; DELETE FROM chat_fts;");
    const insChat = db.prepare(
      "INSERT INTO chat_salvate (id, titolo, creata_il, aggiornata_il, messaggi_json, appunti_json) VALUES (?, ?, ?, ?, ?, ?)",
    );
    const insChatFts = db.prepare(
      "INSERT INTO chat_fts (chat_id, titolo, contenuto) VALUES (?, ?, ?)",
    );
    for (const c of clean.chat_salvate) {
      const appunti = Array.isArray(c.appunti) ? c.appunti : [];
      insChat.run(
        c.id,
        c.titolo || "",
        c.creata_il || "",
        c.aggiornata_il || "",
        JSON.stringify(c.messaggi || []),
        JSON.stringify(appunti),
      );
      const plain = [
        ...(c.messaggi || []).map((m) => String(m.text || "").trim()),
        ...appunti.map((a) => String(a.testo || "").trim()),
      ]
        .filter(Boolean)
        .join("\n");
      insChatFts.run(c.id, c.titolo || "", plain);
    }

    if (clean.chat_attiva_id) {
      setMetaFlagNode(db, "chat_attiva_id", clean.chat_attiva_id);
    } else {
      db.exec("DELETE FROM kv_meta WHERE key = 'chat_attiva_id'");
    }
    if (clean.session_id && clean.session_id.trim()) {
      setMetaFlagNode(db, "active_session_id", clean.session_id.trim());
    }
    if (clean.session_updated_at && clean.session_updated_at.trim()) {
      setMetaFlagNode(db, "active_session_updated_at", clean.session_updated_at.trim());
    } else {
      db.exec("DELETE FROM kv_meta WHERE key = 'active_session_updated_at'");
    }
    setMetaFlagNode(db, "initialized", "1");
    setMetaFlagNode(db, "schema_version", "1");
    if (migrated !== undefined) {
      setMetaFlagNode(db, "migrated_from_json", migrated ? "1" : "0");
    }
    db.exec("COMMIT");
  } catch (err) {
    try {
      db.exec("ROLLBACK");
    } catch { }
    throw err;
  }
}

function readMemoriaFromDbNode(db: DatabaseSync): MemoriaAtlas {
  const impRow = db.prepare("SELECT json_data FROM impostazioni WHERE id = 1").get() as
    | { json_data?: string }
    | undefined;
  let rawImp: unknown = {};
  if (typeof impRow?.json_data === "string") {
    try {
      rawImp = JSON.parse(impRow.json_data);
    } catch { }
  }

  const fattiRows = db.prepare("SELECT id, data, testo FROM fatti ORDER BY id ASC").all() as Array<{
    id: number;
    data: string;
    testo: string;
  }>;
  const fatti: FattoMemoria[] = fattiRows.map((r) => ({
    id: Math.max(0, Number(r.id)),
    data: String(r.data || ""),
    testo: String(r.testo || ""),
  }));

  const msgRows = db.prepare("SELECT json_data FROM conversazione ORDER BY seq ASC").all() as Array<{
    json_data: string;
  }>;
  const conversazione: MessaggioChat[] = [];
  for (const r of msgRows) {
    try {
      conversazione.push(JSON.parse(r.json_data) as MessaggioChat);
    } catch { }
  }

  const chatRows = db
    .prepare(
      "SELECT id, titolo, creata_il, aggiornata_il, messaggi_json, appunti_json FROM chat_salvate ORDER BY aggiornata_il DESC",
    )
    .all() as Array<{
    id: string;
    titolo: string;
    creata_il: string;
    aggiornata_il: string;
    messaggi_json: string;
    appunti_json?: string;
  }>;
  const chat_salvate: ChatSalvata[] = chatRows.map((c) => {
    let messaggi: MessaggioChat[] = [];
    let appunti: FattoMemoria[] = [];
    try {
      messaggi = JSON.parse(c.messaggi_json) as MessaggioChat[];
    } catch { }
    if (typeof c.appunti_json === "string") {
      try {
        appunti = JSON.parse(c.appunti_json) as FattoMemoria[];
      } catch { }
    }
    return {
      id: String(c.id),
      titolo: String(c.titolo || ""),
      creata_il: String(c.creata_il || ""),
      aggiornata_il: String(c.aggiornata_il || ""),
      messaggi,
      appunti,
    };
  });

  const activeId = readMetaFlagNode(db, "chat_attiva_id");
  const sessionId = (readMetaFlagNode(db, "active_session_id") || "").trim();
  const sessionUpdatedAt = (readMetaFlagNode(db, "active_session_updated_at") || "").trim();
  const norm = normalizeMemoria({
    fatti,
    conversazione,
    chat_salvate,
    chat_attiva_id: activeId && activeId.trim() ? activeId : null,
    session_id: sessionId,
    session_updated_at: sessionUpdatedAt,
    impostazioni: rawImp,
  });

  // Applica sempre le chiavi dal Vault cifrato condiviso
  const vault = loadVaultSecretsNode();
  norm.impostazioni.gemini_api_key = vault.gemini_api_key;
  norm.impostazioni.groq_api_key = vault.groq_api_key;
  norm.impostazioni.openai_api_key = vault.openai_api_key;
  norm.impostazioni.anthropic_api_key = vault.anthropic_api_key;
  return norm;
}

function ensureSqliteInitializedNode(): void {
  if (sqliteSchemaInitialized) return;
  try {
    withSqliteDbNode((db) => {
      if (readMetaFlagNode(db, "initialized") === "1") {
        if (!(readMetaFlagNode(db, "device_id") || "").trim()) {
          setMetaFlagNode(db, "device_id", crypto.randomUUID());
        }
        if (!(readMetaFlagNode(db, "active_session_id") || "").trim()) {
          const seedSid = (readMetaFlagNode(db, "chat_attiva_id") || "").trim() || crypto.randomUUID();
          setMetaFlagNode(db, "active_session_id", seedSid);
        }
        sqliteSchemaInitialized = true;
        return;
      }
      if (!(readMetaFlagNode(db, "device_id") || "").trim()) {
        setMetaFlagNode(db, "device_id", crypto.randomUUID());
      }

      const legacyCandidates = FILE_ROOT_LEGACY_MEMORIA !== FILE_MEMORIA
        ? [FILE_MEMORIA, FILE_ROOT_LEGACY_MEMORIA]
        : [FILE_MEMORIA];

      for (const candidate of legacyCandidates) {
        if (!fs.existsSync(candidate)) continue;
        try {
          const raw = JSON.parse(fs.readFileSync(candidate, "utf-8"));
          const norm = normalizeMemoria(raw);
          saveVaultSecretsNode(norm.impostazioni);
          writeMemoriaToDbNode(db, norm, true);
          try {
            const clean = sanitizeMemoriaForJson(norm);
            fs.writeFileSync(`${candidate}.migrated`, JSON.stringify(clean, null, 2), "utf-8");
            fs.unlinkSync(candidate);
          } catch { }
          sqliteSchemaInitialized = true;
          return;
        } catch { }
      }

      writeMemoriaToDbNode(db, createDefaultMemoria(), false);
      sqliteSchemaInitialized = true;
    });
  } catch {
    // Fallback in-memory se il filesystem non e' scrivibile
  }
}

/** Carica la memoria persistente condivisa da SQLite (`atlas.db`) + Vault cifrato (`vault.enc`). */
export function caricaMemoria(): MemoriaAtlas {
  ensureSqliteInitializedNode();
  const currentStamp = getStorageStampNode();
  if (memoriaInMemory && memoriaCacheStamp === currentStamp) {
    return structuredClone(memoriaInMemory);
  }
  try {
    const loaded = withSqliteDbNode((db) => readMemoriaFromDbNode(db));
    memoriaInMemory = loaded;
    memoriaCacheStamp = getStorageStampNode();
    return structuredClone(loaded);
  } catch {
    const def = createDefaultMemoria();
    const vault = loadVaultSecretsNode();
    def.impostazioni.gemini_api_key = vault.gemini_api_key;
    def.impostazioni.groq_api_key = vault.groq_api_key;
    def.impostazioni.openai_api_key = vault.openai_api_key;
    def.impostazioni.anthropic_api_key = vault.anthropic_api_key;
    memoriaInMemory = def;
    return structuredClone(def);
  }
}

/** Salva i segreti nel Vault cifrato condiviso e persiste i dati in SQLite (`atlas.db`). */
export function salvaMemoria(memoria: MemoriaAtlas): void {
  ensureSqliteInitializedNode();
  const norm = normalizeMemoria(memoria);
  saveVaultSecretsNode(norm.impostazioni);
  try {
    withSqliteDbNode((db) => {
      writeMemoriaToDbNode(db, norm);
    });
  } catch {
    // ephemeral / read-only filesystem fallback stays in memory
  }
  memoriaInMemory = structuredClone(norm);
  memoriaCacheStamp = getStorageStampNode();
}

export function ottieniImpostazioni(): Impostazioni {
  return caricaMemoria().impostazioni;
}

function chiaveValida(val: string | undefined): boolean {
  const v = (val || "").trim();
  return Boolean(v && !v.startsWith("INCOLLA_QUI"));
}

/** Restituisce la chiave API Google Gemini salvata nelle impostazioni persistenti. */
export function ottieniGeminiApiKey(): string {
  return (ottieniImpostazioni().gemini_api_key || "").trim();
}

/** Restituisce la chiave API Groq salvata nelle impostazioni persistenti. */
export function ottieniGroqApiKey(): string {
  return (ottieniImpostazioni().groq_api_key || "").trim();
}

/** Restituisce la chiave API OpenAI salvata nelle impostazioni persistenti. */
export function ottieniOpenAiApiKey(): string {
  return (ottieniImpostazioni().openai_api_key || "").trim();
}

/** Restituisce la chiave API Anthropic salvata nelle impostazioni persistenti. */
export function ottieniAnthropicApiKey(): string {
  return (ottieniImpostazioni().anthropic_api_key || "").trim();
}

function createGeminiClient(): GoogleGenAI {
  return new GoogleGenAI({
    apiKey: ottieniGeminiApiKey(),
    httpOptions: {
      headers: {
        "User-Agent": "aistudio-build",
      },
    },
  });
}

/** Verifica che un modello Gemini supporti la chat testuale escludendo le varianti non testuali. */
function modelloChatValido(modelId: string): boolean {
  const mid = (modelId || "").toLowerCase().trim();
  if (!mid) return false;
  if (MODELLI_NON_CHAT_KEYWORDS.some((k) => mid.includes(k))) return false;
  return true;
}

/** Rileva dai metadati restituiti dal provider se un modello è disattivato o deprecato. */
function haMetadatiDeprecazione(raw: Record<string, unknown> | null | undefined): boolean {
  if (!raw || typeof raw !== "object") return false;
  if (raw.active === false || raw.deprecated === true || raw.is_deprecated === true) {
    return true;
  }
  const state = String(raw.state ?? raw.status ?? "").trim().toLowerCase();
  if (state && /^(deprecated|retired|decommissioned|sunset|inactive)$/.test(state)) {
    return true;
  }
  const dateFields = [
    raw.deprecation_date,
    raw.deprecationTime,
    raw.deprecated_at,
    raw.retirement_date,
    raw.shutdown_date,
    raw.sunset_date,
  ];
  if (dateFields.some((val) => (typeof val === "string" ? val.trim().length > 0 : Boolean(val)))) {
    return true;
  }
  const desc = typeof raw.description === "string" ? raw.description : "";
  return Boolean(desc && DEPRECATED_META_RE.test(desc));
}

/** Verifica se un modello linguistico è deprecato tramite metadati API o regole per provider. */
function modelloDeprecato(
  provider: "gemini" | "groq" | "openai" | "anthropic",
  modelId: string,
  raw?: Record<string, unknown> | null,
): boolean {
  if (haMetadatiDeprecazione(raw)) return true;
  const low = (modelId || "").toLowerCase().trim();
  if (!low) return true;

  if (provider === "gemini") {
    return GEMINI_DEPRECATED_EXACT.has(low) || GEMINI_DEPRECATED_PREFIXES.some((p) => low.startsWith(p));
  }
  if (provider === "groq") {
    return GROQ_DEPRECATED_PREFIXES.some((p) => low.startsWith(p));
  }
  if (provider === "openai") {
    return OPENAI_DEPRECATED_RE.test(low) || OPENAI_DEPRECATED_PREFIXES.some((p) => low.startsWith(p));
  }
  return ANTHROPIC_DEPRECATED_EXACT.has(low) || ANTHROPIC_DEPRECATED_PREFIXES.some((p) => low.startsWith(p));
}

/** Estrae la tupla numerica di versione da un ID modello Gemini o Gemma. */
function estraiVersioneModello(modelId: string): number[] {
  const m = modelId.toLowerCase().match(/^(?:gemini|gemma)-(\d+(?:\.\d+)*)/);
  if (!m) return [];
  return m[1].split(".").map((n) => Number(n) || 0);
}

/** Ordina i modelli Gemini mettendo il modello predefinito per primo e poi per versione decrescente. */
function confrontaModelliGemini(a: { id: string }, b: { id: string }): number {
  if (a.id === DEFAULT_GEMINI_MODEL && b.id !== DEFAULT_GEMINI_MODEL) return -1;
  if (b.id === DEFAULT_GEMINI_MODEL && a.id !== DEFAULT_GEMINI_MODEL) return 1;

  const aIsGem = a.id.toLowerCase().startsWith("gemini-");
  const bIsGem = b.id.toLowerCase().startsWith("gemini-");
  if (aIsGem !== bIsGem) return aIsGem ? -1 : 1;

  const va = estraiVersioneModello(a.id);
  const vb = estraiVersioneModello(b.id);
  if (va.length > 0 && vb.length === 0) return -1;
  if (vb.length > 0 && va.length === 0) return 1;

  const maxLen = Math.max(va.length, vb.length);
  for (let i = 0; i < maxLen; i += 1) {
    const diff = (vb[i] ?? 0) - (va[i] ?? 0);
    if (diff !== 0) return diff;
  }

  return a.id.localeCompare(b.id, undefined, { numeric: true });
}

async function fetchJsonWithTimeout(url: string, init?: RequestInit, timeoutMs = 10000): Promise<{ status: number; ok: boolean; data: any; text: string }> {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  try {
    const resp = await fetch(url, { ...init, signal: controller.signal });
    const text = await resp.text();
    let data: any = {};
    try {
      data = JSON.parse(text);
    } catch {
      data = {};
    }
    return { status: resp.status, ok: resp.ok, data, text };
  } finally {
    clearTimeout(timer);
  }
}

// ============================================================================
// 5. Discovery Modelli Multi-Provider
// ============================================================================

/** Recupera e filtra i modelli chat disponibili su Google Gemini (cache di sessione). */
export async function ottieniModelliGemini(forceRefresh = false): Promise<{
  models: Array<{ id: string; label: string }>;
  source: string;
  error: string | null;
}> {
  const chiave = ottieniGeminiApiKey();
  if (!chiaveValida(chiave)) {
    return {
      models: [],
      source: "none",
      error: "Chiave API Gemini non configurata",
    };
  }

  if (forceRefresh) {
    modelliGeminiCache = { key: "", ts: 0, data: null };
  }

  const ora = Date.now();
  if (
    !forceRefresh &&
    modelliGeminiCache.data &&
    modelliGeminiCache.key === chiave
  ) {
    return modelliGeminiCache.data;
  }

  try {
    const modelli: Array<{ id: string; label: string }> = [];
    const seenIds = new Set<string>();
    let pageToken = "";
    let safetyPages = 0;

    while (safetyPages < 10) {
      safetyPages += 1;
      let url = `https://generativelanguage.googleapis.com/v1beta/models?key=${encodeURIComponent(chiave)}&pageSize=100`;
      if (pageToken) {
        url += `&pageToken=${encodeURIComponent(pageToken)}`;
      }
      const resp = await fetchJsonWithTimeout(url, undefined, 10000);
      if (!resp.ok) {
        modelliGeminiCache = { key: "", ts: 0, data: null };
        const msg = resp.data?.error?.message || resp.text || `HTTP ${resp.status}`;
        return { models: [], source: "error", error: msg };
      }
      for (const m of resp.data?.models || []) {
        const methods: string[] = m?.supportedGenerationMethods || [];
        if (!methods.includes("generateContent")) continue;
        const rawName = String(m?.name || "");
        const modelId = rawName.replace(/^models\//, "").trim();
        if (!modelloChatValido(modelId) || modelloDeprecato("gemini", modelId, m) || seenIds.has(modelId)) continue;
        seenIds.add(modelId);
        const display = String(m?.displayName || modelId).trim();
        modelli.push({ id: modelId, label: display });
      }
      pageToken = String(resp.data?.nextPageToken || "");
      if (!pageToken) break;
    }

    // Rimuove varianti `-preview` se Google espone gia' l'ID stabile equivalente
    const filtrati = modelli.filter((m) => {
      if (!m.id.endsWith("-preview")) return true;
      const stableId = m.id.slice(0, -"-preview".length);
      return !seenIds.has(stableId);
    });
    filtrati.sort(confrontaModelliGemini);

    const risultato = { models: filtrati, source: "api", error: null };
    modelliGeminiCache = { key: chiave, ts: ora, data: risultato };
    return risultato;
  } catch (err) {
    modelliGeminiCache = { key: "", ts: 0, data: null };
    return {
      models: [],
      source: "error",
      error: err instanceof Error ? err.message : String(err),
    };
  }
}

/** Recupera l'elenco reale dei modelli chat attivi dal provider Groq. */
async function ottieniModelliGroq(apiKey: string): Promise<[ModelloAi[], string | null]> {
  if (!chiaveValida(apiKey)) return [[], "Chiave Groq non configurata"];
  try {
    const resp = await fetchJsonWithTimeout(
      "https://api.groq.com/openai/v1/models",
      { headers: { Authorization: `Bearer ${apiKey}` } },
      8000,
    );
    if (!resp.ok) {
      return [[], resp.data?.error?.message || resp.text];
    }
    const skip = ["whisper", "distil-whisper", "tts", "orpheus", "playai", "prompt-guard", "llama-guard", "safeguard"];
    const seenIds = new Set<string>();
    const modelli: ModelloAi[] = [];
    for (const m of resp.data?.data || []) {
      const mid = String(m?.id || "").trim();
      if (!mid || seenIds.has(mid) || skip.some((k) => mid.toLowerCase().includes(k))) continue;
      if (modelloDeprecato("groq", mid, m)) continue;
      seenIds.add(mid);
      modelli.push({
        uid: `groq::${mid}`,
        provider: "groq",
        provider_label: PROVIDER_LABELS.groq,
        id: mid,
        label: mid,
      });
    }
    modelli.sort((a, b) => a.id.localeCompare(b.id, undefined, { numeric: true }));
    return [modelli, null];
  } catch (err) {
    return [[], err instanceof Error ? err.message : String(err)];
  }
}

/** Recupera tutti i modelli chat reali disponibili tramite la chiave OpenAI configurata. */
async function ottieniModelliOpenAi(apiKey: string): Promise<[ModelloAi[], string | null]> {
  if (!chiaveValida(apiKey)) return [[], "Chiave OpenAI non configurata"];
  try {
    const resp = await fetchJsonWithTimeout(
      "https://api.openai.com/v1/models",
      { headers: { Authorization: `Bearer ${apiKey}` } },
      8000,
    );
    if (!resp.ok) {
      return [[], resp.data?.error?.message || resp.text];
    }
    const skip = [
      "audio",
      "realtime",
      "transcribe",
      "tts",
      "image",
      "dall-e",
      "whisper",
      "embedding",
      "moderation",
      "sora",
      "search-api",
      "instruct",
      "codex",
      "babbage",
      "davinci",
    ];
    const seenIds = new Set<string>();
    const modelli: ModelloAi[] = [];
    for (const m of resp.data?.data || []) {
      const mid = String(m?.id || "").trim();
      const low = mid.toLowerCase();
      if (!mid || seenIds.has(mid) || skip.some((k) => low.includes(k))) continue;
      if (!low.startsWith("gpt-") && !low.startsWith("chatgpt-") && !/^o\d/.test(low)) continue;
      if (modelloDeprecato("openai", mid, m)) continue;
      seenIds.add(mid);
      modelli.push({
        uid: `openai::${mid}`,
        provider: "openai",
        provider_label: PROVIDER_LABELS.openai,
        id: mid,
        label: mid,
      });
    }
    modelli.sort((a, b) => a.id.localeCompare(b.id, undefined, { numeric: true }));
    return [modelli, null];
  } catch (err) {
    return [[], err instanceof Error ? err.message : String(err)];
  }
}

/** Recupera con paginazione completa tutti i modelli disponibili tramite la chiave Anthropic. */
async function ottieniModelliAnthropic(apiKey: string): Promise<[ModelloAi[], string | null]> {
  if (!chiaveValida(apiKey)) return [[], "Chiave Anthropic non configurata"];
  try {
    const seenIds = new Set<string>();
    const modelli: ModelloAi[] = [];
    let afterId = "";
    let safetyPages = 0;

    while (safetyPages < 10) {
      safetyPages += 1;
      let url = "https://api.anthropic.com/v1/models?limit=100";
      if (afterId) {
        url += `&after_id=${encodeURIComponent(afterId)}`;
      }
      const resp = await fetchJsonWithTimeout(
        url,
        {
          headers: {
            "x-api-key": apiKey,
            "anthropic-version": "2023-06-01",
          },
        },
        8000,
      );
      if (!resp.ok) {
        return [[], resp.data?.error?.message || resp.text || `HTTP ${resp.status}`];
      }
      for (const m of resp.data?.data || []) {
        const mid = String(m?.id || "").trim();
        if (!mid || seenIds.has(mid) || modelloDeprecato("anthropic", mid, m)) continue;
        seenIds.add(mid);
        modelli.push({
          uid: `anthropic::${mid}`,
          provider: "anthropic",
          provider_label: PROVIDER_LABELS.anthropic,
          id: mid,
          label: String(m?.display_name || mid).trim(),
        });
      }
      if (!resp.data?.has_more || !resp.data?.last_id) break;
      afterId = String(resp.data.last_id);
    }

    modelli.sort((a, b) => b.id.localeCompare(a.id, undefined, { numeric: true }));
    return [modelli, null];
  } catch (err) {
    return [[], err instanceof Error ? err.message : String(err)];
  }
}

/** Aggrega in parallelo i modelli reali disponibili da tutti i provider configurati sul server. */
export async function ottieniTuttiModelliAi(forceRefresh = false): Promise<CatalogoModelliAi> {
  const gKey = ottieniGeminiApiKey();
  const grKey = ottieniGroqApiKey();
  const oaKey = ottieniOpenAiApiKey();
  const anKey = ottieniAnthropicApiKey();

  const sig = `${gKey}|${grKey}|${oaKey}|${anKey}`;
  // Cooldown minimo per evitare chiamate ripetute in React StrictMode o mount ravvicinati
  const FORCE_REFRESH_COOLDOWN_MS = 15_000;
  if (multiModelliCache.data && multiModelliCache.sig === sig) {
    const withinCooldown =
      multiModelliCache.data.ai_online && Date.now() - multiModelliCache.ts < FORCE_REFRESH_COOLDOWN_MS;
    if (!forceRefresh || withinCooldown) {
      return multiModelliCache.data;
    }
  }
  if (forceRefresh) {
    modelliGeminiCache = { key: "", ts: 0, data: null };
    multiModelliCache = { sig: "", ts: 0, data: null };
  }

  if (multiSyncInFlight && multiSyncInFlight.sig === sig) {
    return multiSyncInFlight.promise;
  }

  const syncPromise = (async (): Promise<CatalogoModelliAi> => {
    const ora = Date.now();
    const providers_status: Record<string, { configured: boolean; source?: string; count: number; error: string | null }> = {};

    const [gemTask, groqTask, oaTask, anTask] = await Promise.all([
      chiaveValida(gKey) ? ottieniModelliGemini(forceRefresh) : Promise.resolve(null),
      chiaveValida(grKey) ? ottieniModelliGroq(grKey) : Promise.resolve(null),
      chiaveValida(oaKey) ? ottieniModelliOpenAi(oaKey) : Promise.resolve(null),
      chiaveValida(anKey) ? ottieniModelliAnthropic(anKey) : Promise.resolve(null),
    ]);

    const tutti: ModelloAi[] = [];
    const seenUids = new Set<string>();
    const aggiungiModelli = (lista: ModelloAi[]) => {
      for (const m of lista) {
        if (seenUids.has(m.uid)) continue;
        seenUids.add(m.uid);
        tutti.push(m);
      }
    };

    if (gemTask) {
      const gemModels: ModelloAi[] = gemTask.models.map((m) => ({
        uid: `gemini::${m.id}`,
        provider: "gemini",
        provider_label: PROVIDER_LABELS.gemini,
        id: m.id,
        label: m.label,
      }));
      aggiungiModelli(gemModels);
      providers_status.gemini = {
        configured: true,
        source: gemTask.source,
        count: gemModels.length,
        error: gemTask.error,
      };
      if (gemTask.error) {
        registraNotifica("error", PROVIDER_LABELS.gemini, gemTask.error);
      }
    } else {
      providers_status.gemini = { configured: false, count: 0, error: "Chiave non configurata" };
    }

    if (groqTask) {
      const [grModels, grErr] = groqTask;
      aggiungiModelli(grModels);
      providers_status.groq = {
        configured: true,
        source: grErr ? "error" : "api",
        count: grModels.length,
        error: grErr,
      };
      if (grErr) {
        registraNotifica("error", PROVIDER_LABELS.groq, grErr);
      }
    } else {
      providers_status.groq = { configured: false, count: 0, error: "Chiave non configurata" };
    }

    if (oaTask) {
      const [oaModels, oaErr] = oaTask;
      aggiungiModelli(oaModels);
      providers_status.openai = {
        configured: true,
        source: oaErr ? "error" : "api",
        count: oaModels.length,
        error: oaErr,
      };
      if (oaErr) {
        registraNotifica("error", PROVIDER_LABELS.openai, oaErr);
      }
    } else {
      providers_status.openai = { configured: false, count: 0, error: "Chiave non configurata" };
    }

    if (anTask) {
      const [anModels, anErr] = anTask;
      aggiungiModelli(anModels);
      providers_status.anthropic = {
        configured: true,
        source: anErr ? "error" : "api",
        count: anModels.length,
        error: anErr,
      };
      if (anErr) {
        registraNotifica("error", PROVIDER_LABELS.anthropic, anErr);
      }
    } else {
      providers_status.anthropic = { configured: false, count: 0, error: "Chiave non configurata" };
    }

    const has_api_key = hasAnyProviderKey();
    const ai_online = Object.values(providers_status).some(
      (p) => p.configured && p.source === "api" && !p.error,
    );
    if (!ai_online && (!aiOnlineVerificato || ultimoStatoAiOnline)) {
      apiKeysOfflineDismissed = false;
      apiKeysOfflineTs = ora;
      apiKeysOfflineOra = formatTimeWithSecondsNow();
    } else if (ai_online) {
      apiKeysOfflineDismissed = false;
    }
    aiOnlineVerificato = true;
    ultimoStatoAiOnline = ai_online;

    const source = !has_api_key ? "none" : (ai_online ? "api" : "error");

    const risultato: CatalogoModelliAi = { models: tutti, providers_status, source, has_api_key, ai_online };
    multiModelliCache = { sig, ts: ora, data: risultato };
    return risultato;
  })();

  multiSyncInFlight = { sig, promise: syncPromise };
  try {
    return await syncPromise;
  } finally {
    if (multiSyncInFlight?.promise === syncPromise) {
      multiSyncInFlight = null;
    }
  }
}

/** Determina la coppia [provider, modello] attiva coerentemente con il catalogo sincronizzato. */
export async function ottieniModelloAiAttivo(modelsOverride?: ModelloAi[]): Promise<[string, string]> {
  const imp = ottieniImpostazioni();
  let provider = (imp.ai_provider || "gemini").trim().toLowerCase();
  if (!(provider in PROVIDER_LABELS)) provider = "gemini";

  let modello = (imp.ai_model || "").trim();
  if (!modello && provider === "gemini") {
    modello = (imp.gemini_model || "").trim();
  }

  const tutti = modelsOverride ?? (await ottieniTuttiModelliAi()).models ?? [];
  const uidAtteso = modello ? `${provider}::${modello}` : "";
  if (uidAtteso && tutti.some((m) => m.uid === uidAtteso)) {
    return [provider, modello];
  }

  const sameProv = tutti.find((m) => m.provider === provider);
  if (sameProv) return [sameProv.provider, sameProv.id];

  const defaultGem = tutti.find((m) => m.uid === `gemini::${DEFAULT_GEMINI_MODEL}`);
  if (defaultGem) return ["gemini", DEFAULT_GEMINI_MODEL];

  if (tutti.length > 0) return [tutti[0].provider, tutti[0].id];
  return ["gemini", DEFAULT_GEMINI_MODEL];
}

// ============================================================================
// 6. Impostazioni, Utente & Validazione Meteo
// ============================================================================

/** Restituisce il nome utente configurato o stringa vuota se non ancora impostato. */
export function ottieniNomeUtente(): string {
  const salvato = (ottieniImpostazioni().nome_utente || "").trim();
  if (salvato) return salvato;
  return "";
}

export function validaNodoMeteo(meteoRaw: unknown): MeteoSetting | null {
  if (!meteoRaw || typeof meteoRaw !== "object") return null;
  const m = meteoRaw as Record<string, unknown>;
  const modo = String(m.modo || "").trim().toLowerCase();
  if (modo !== "auto" && modo !== "manuale") return null;

  const citta = String(m.citta || "").trim();
  const nome = String(m.nome || "").trim();
  let latVal: number | null = null;
  let lonVal: number | null = null;

  if (m.lat !== null && m.lat !== undefined && m.lon !== null && m.lon !== undefined && typeof m.lat !== "boolean" && typeof m.lon !== "boolean") {
    const la = Number(m.lat);
    const lo = Number(m.lon);
    if (!Number.isNaN(la) && !Number.isNaN(lo)) {
      latVal = la;
      lonVal = lo;
    }
  }

  if (modo === "manuale" && !citta && (latVal === null || lonVal === null)) {
    return null;
  }

  return {
    modo: modo as "auto" | "manuale",
    citta,
    lat: latVal,
    lon: lonVal,
    nome,
  };
}

export function ottieniCittaDefault(): string {
  const meteoValido = validaNodoMeteo(ottieniImpostazioni().meteo);
  if (meteoValido && meteoValido.modo === "manuale") {
    return meteoValido.nome || meteoValido.citta || DEFAULT_CITTA_METEO;
  }
  return DEFAULT_CITTA_METEO;
}

/** Restituisce tutte le impostazioni salvate arricchite dallo stato risolto di provider, modelli e meteo. */
export async function ottieniImpostazioniComplete(forceRefresh = false) {
  const imp = { ...ottieniImpostazioni() };
  const meteoValido = validaNodoMeteo(imp.meteo);
  const catalog = await ottieniTuttiModelliAi(forceRefresh);
  const [activeProvider, activeModel] = await ottieniModelloAiAttivo(catalog.models);
  const nomeUtente = ottieniNomeUtente();

  const hasGemini = chiaveValida(ottieniGeminiApiKey());
  const hasGroq = chiaveValida(ottieniGroqApiKey());
  const hasOpenAi = chiaveValida(ottieniOpenAiApiKey());
  const hasAnthropic = chiaveValida(ottieniAnthropicApiKey());

  return {
    ...imp,
    resolved: {
      nome_utente: nomeUtente,
      nome_sistema: "",
      nome_richiesto: !nomeUtente,
      ai_provider: activeProvider,
      ai_model: activeModel,
      ai_uid: catalog.models.length > 0 ? `${activeProvider}::${activeModel}` : "",
      gemini_model: activeProvider === "gemini" ? activeModel : DEFAULT_GEMINI_MODEL,
      citta_default: ottieniCittaDefault(),
      meteo_valido: meteoValido !== null,
      has_api_key: hasGemini || hasGroq || hasOpenAi || hasAnthropic,
      ai_online: Boolean(catalog.ai_online),
      models_catalog: catalog,
      providers: {
        gemini: hasGemini,
        groq: hasGroq,
        openai: hasOpenAi,
        anthropic: hasAnthropic,
      },
    },
  };
}

/** Aggiorna parzialmente le impostazioni utente e salva su memoria persistente. */
export function aggiornaImpostazioni(nuove: Record<string, unknown>): Impostazioni {
  const memoria = caricaMemoria();
  const imp = memoria.impostazioni;

  if (typeof nuove.voce === "string" && nuove.voce.trim()) {
    imp.voce = normalizeVoiceId(nuove.voce.trim());
    memoria.voce = imp.voce;
  }
  if ("voce_attiva" in nuove) imp.voce_attiva = Boolean(nuove.voce_attiva);
  if ("ragionamento_rapido" in nuove) imp.ragionamento_rapido = Boolean(nuove.ragionamento_rapido);
  if (typeof nuove.modo_tema === "string" && nuove.modo_tema.trim()) imp.modo_tema = nuove.modo_tema.trim();
  if (typeof nuove.layout === "string" && nuove.layout.trim()) imp.layout = nuove.layout.trim();
  if (typeof nuove.colore === "string" && nuove.colore.trim()) imp.colore = nuove.colore.trim();
  if (typeof nuove.font === "string" && nuove.font.trim()) imp.font = nuove.font.trim();

  const stringFields: Array<
    keyof Pick<
      Impostazioni,
      | "ai_provider"
      | "ai_model"
      | "gemini_model"
      | "gemini_api_key"
      | "groq_api_key"
      | "openai_api_key"
      | "anthropic_api_key"
      | "nome_utente"
      | "citta_default"
    >
  > = [
    "ai_provider",
    "ai_model",
    "gemini_model",
    "gemini_api_key",
    "groq_api_key",
    "openai_api_key",
    "anthropic_api_key",
    "nome_utente",
    "citta_default",
  ];
  for (const field of stringFields) {
    if (field in nuove && nuove[field] !== null && nuove[field] !== undefined) {
      imp[field] = String(nuove[field]).trim();
    }
  }

  if ("ai_model" in nuove && (imp.ai_provider || "gemini") === "gemini") {
    imp.gemini_model = imp.ai_model;
  } else if ("gemini_model" in nuove && !("ai_model" in nuove)) {
    imp.ai_provider = "gemini";
    imp.ai_model = imp.gemini_model;
  }

  if (nuove.meteo && typeof nuove.meteo === "object") {
    const incoming = nuove.meteo as Record<string, unknown>;
    if ("modo" in incoming) imp.meteo.modo = incoming.modo === "manuale" ? "manuale" : "auto";
    if ("citta" in incoming) imp.meteo.citta = String(incoming.citta ?? "");
    if ("nome" in incoming) imp.meteo.nome = String(incoming.nome ?? "");
    if ("lat" in incoming) imp.meteo.lat = incoming.lat === null || incoming.lat === "" ? null : Number(incoming.lat);
    if ("lon" in incoming) imp.meteo.lon = incoming.lon === null || incoming.lon === "" ? null : Number(incoming.lon);
  }

  salvaMemoria(memoria);
  if (
    "gemini_api_key" in nuove ||
    "groq_api_key" in nuove ||
    "openai_api_key" in nuove ||
    "anthropic_api_key" in nuove
  ) {
    resetCaches();
  }
  return imp;
}

function formatDateTimeNow(): string {
  const d = new Date();
  const dd = String(d.getDate()).padStart(2, "0");
  const mm = String(d.getMonth() + 1).padStart(2, "0");
  const yyyy = d.getFullYear();
  const hh = String(d.getHours()).padStart(2, "0");
  const min = String(d.getMinutes()).padStart(2, "0");
  return `${dd}/${mm}/${yyyy} ${hh}:${min}`;
}

function formatIsoDateTimeNow(): string {
  const d = new Date();
  const yyyy = d.getFullYear();
  const mm = String(d.getMonth() + 1).padStart(2, "0");
  const dd = String(d.getDate()).padStart(2, "0");
  const hh = String(d.getHours()).padStart(2, "0");
  const min = String(d.getMinutes()).padStart(2, "0");
  return `${yyyy}-${mm}-${dd} ${hh}:${min}`;
}

function formatTimeNow(): string {
  const d = new Date();
  const hh = String(d.getHours()).padStart(2, "0");
  const min = String(d.getMinutes()).padStart(2, "0");
  return `${hh}:${min}`;
}

function formatTimeWithSecondsNow(): string {
  const d = new Date();
  const hh = String(d.getHours()).padStart(2, "0");
  const min = String(d.getMinutes()).padStart(2, "0");
  const ss = String(d.getSeconds()).padStart(2, "0");
  return `${hh}:${min}:${ss}`;
}

function stringifyLogArgs(args: unknown[]): string {
  return args
    .map((a) => {
      if (a instanceof Error) return a.message || a.name;
      if (typeof a === "string") return a;
      try {
        return JSON.stringify(a);
      } catch {
        return String(a);
      }
    })
    .join(" ")
    .replace(/\s+/g, " ")
    .trim();
}

/**
 * Registra un avviso (`warning`) o errore (`error`) in testa al registro notifiche,
 * deduplicando messaggi identici ravvicinati entro 5 secondi.
 */
export function registraNotifica(livello: LivelloNotifica, sorgente: string, messaggio: string): void {
  const testo = String(messaggio || "").replace(/\s+/g, " ").trim().slice(0, 360);
  if (!testo) return;

  const ora = Date.now();
  const oraStr = formatTimeWithSecondsNow();
  const src = String(sorgente || "Sistema").trim() || "Sistema";

  const idxDup = notificheSistema.findIndex(
    (n) => n.livello === livello && n.sorgente === src && n.messaggio === testo && ora - n.timestamp < 5000,
  );
  if (idxDup !== -1) {
    const existing = notificheSistema.splice(idxDup, 1)[0];
    existing.timestamp = ora;
    existing.ora = oraStr;
    notificheSistema.unshift(existing);
    return;
  }

  notificaSeq += 1;
  notificheSistema.unshift({
    id: notificaSeq,
    livello,
    sorgente: src,
    messaggio: testo,
    timestamp: ora,
    ora: oraStr,
  });
  if (notificheSistema.length > MAX_NOTIFICHE) {
    notificheSistema = notificheSistema.slice(0, MAX_NOTIFICHE);
  }
}

/** Restituisce le notifiche ordinate dalla più recente alla più vecchia e il livello globale. */
export function ottieniNotificheSistema() {
  const apiKeysOffline = !hasAnyProviderKey() || (aiOnlineVerificato && !ultimoStatoAiOnline);
  const items: NotificaSistema[] = [...notificheSistema];
  if (apiKeysOffline && !apiKeysOfflineDismissed) {
    items.push({
      id: 0,
      livello: "error",
      sorgente: "Chiavi API",
      messaggio: MSG_CHIAVI_API_OFFLINE,
      timestamp: apiKeysOfflineTs,
      ora: apiKeysOfflineOra || formatTimeWithSecondsNow(),
    });
    items.sort((a, b) => (b.timestamp - a.timestamp) || (b.id - a.id));
  }

  let errorCount = 0;
  let warningCount = 0;
  for (const item of items) {
    if (item.livello === "error") errorCount += 1;
    else if (item.livello === "warning") warningCount += 1;
  }
  const level: "error" | "warning" | "ok" =
    errorCount > 0 || apiKeysOffline ? "error" : warningCount > 0 ? "warning" : "ok";
  return {
    items,
    counts: {
      error: errorCount,
      warning: warningCount,
      total: errorCount + warningCount,
    },
    level,
  };
}

/** Svuota tutte le notifiche di log elencate mantenendo lo stato salute coerente con l'eventuale offline. */
export function pulisciNotificheSistema() {
  notificheSistema = [];
  apiKeysOfflineDismissed = true;
  return ottieniNotificheSistema();
}

/**
 * Intercetta `console.warn`, `console.error` ed eccezioni Node non gestite
 * per popolare automaticamente il menu notifiche dell'HUD.
 */
export function installaIntercettoreLog(): void {
  if (logInterceptorInstalled) return;
  logInterceptorInstalled = true;

  const origWarn = console.warn.bind(console);
  const origError = console.error.bind(console);

  console.warn = (...args: unknown[]) => {
    if (!insideLogHook) {
      insideLogHook = true;
      try {
        registraNotifica("warning", "Server", stringifyLogArgs(args));
      } finally {
        insideLogHook = false;
      }
    }
    origWarn(...args);
  };

  console.error = (...args: unknown[]) => {
    if (!insideLogHook) {
      insideLogHook = true;
      try {
        registraNotifica("error", "Server", stringifyLogArgs(args));
      } finally {
        insideLogHook = false;
      }
    }
    origError(...args);
  };

  process.on("unhandledRejection", (reason) => {
    const msg = reason instanceof Error ? reason.message : String(reason);
    registraNotifica("error", "Server", `Promise non gestita: ${msg}`);
  });

  process.on("uncaughtExceptionMonitor", (err) => {
    registraNotifica("error", "Server", `Eccezione non gestita: ${err?.message || String(err)}`);
  });
}

// ============================================================================
// 7. Annotazioni & Cronologia Chat
// ============================================================================

function syncActiveSavedChatNode(memoria: MemoriaAtlas): void {
  if (!memoria.chat_attiva_id) return;
  const existing = memoria.chat_salvate.find((item) => item.id === memoria.chat_attiva_id);
  if (existing) {
    existing.messaggi = [...(memoria.conversazione || [])];
    existing.appunti = [...(memoria.fatti || [])];
    existing.aggiornata_il = formatIsoDateTimeNow();
  }
}

function touchActiveSessionNode(memoria: MemoriaAtlas): void {
  if (!memoria.session_id || !memoria.session_id.trim()) {
    memoria.session_id = crypto.randomUUID();
  }
  memoria.session_updated_at = new Date().toISOString();
}

const MAX_TOMBSTONES_NODE = 500;
const META_DELETED_CHATS_NODE = "sync_deleted_chats_json";
const META_DELETED_FACTS_NODE = "sync_deleted_facts_json";

function loadTombstoneMapNode(key: string): Record<string, string> {
  const raw = getMetaValueNode(key);
  if (!raw) return {};
  try {
    const parsed = JSON.parse(raw) as unknown;
    if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
      const out: Record<string, string> = {};
      for (const [k, v] of Object.entries(parsed as Record<string, unknown>)) {
        if (typeof v === "string" && k.trim()) out[k.trim()] = v.trim();
      }
      return out;
    }
  } catch { }
  return {};
}

function saveTombstoneMapNode(key: string, map: Record<string, string>): void {
  const entries = Object.entries(map);
  if (entries.length > MAX_TOMBSTONES_NODE) {
    entries.sort((a, b) => b[1].localeCompare(a[1]));
    entries.length = MAX_TOMBSTONES_NODE;
  }
  const capped = Object.fromEntries(entries);
  setMetaValueNode(key, JSON.stringify(capped));
}

function recordDeletedChatNode(chatId: string): void {
  const clean = String(chatId || "").trim();
  if (!clean) return;
  const map = loadTombstoneMapNode(META_DELETED_CHATS_NODE);
  map[clean] = new Date().toISOString();
  saveTombstoneMapNode(META_DELETED_CHATS_NODE, map);
}

function recordDeletedFactNode(text: string): void {
  const clean = String(text || "").trim().toLowerCase();
  if (!clean) return;
  const map = loadTombstoneMapNode(META_DELETED_FACTS_NODE);
  map[clean] = new Date().toISOString();
  saveTombstoneMapNode(META_DELETED_FACTS_NODE, map);
}

function clearDeletedFactNode(text: string): void {
  const clean = String(text || "").trim().toLowerCase();
  if (!clean) return;
  const map = loadTombstoneMapNode(META_DELETED_FACTS_NODE);
  if (clean in map) {
    delete map[clean];
    saveTombstoneMapNode(META_DELETED_FACTS_NODE, map);
  }
}

/** Aggiunge un nuovo appunto legato alla chat attiva. */
export function aggiungiFatto(testo: string): FattoMemoria {
  clearDeletedFactNode(testo);
  const memoria = caricaMemoria();
  const nuovoId = memoria.fatti.reduce((max, f) => Math.max(max, f.id || 0), 0) + 1;
  const voce: FattoMemoria = {
    id: nuovoId,
    data: formatDateTimeNow(),
    testo: testo.trim(),
  };
  memoria.fatti.push(voce);
  touchActiveSessionNode(memoria);
  syncActiveSavedChatNode(memoria);
  salvaMemoria(memoria);
  return voce;
}

export function eliminaFatto(fattoId: number): boolean {
  const memoria = caricaMemoria();
  const deleted = memoria.fatti.find((f) => f.id === fattoId);
  const prima = memoria.fatti.length;
  memoria.fatti = memoria.fatti.filter((f) => f.id !== fattoId);
  if (memoria.fatti.length < prima) {
    if (deleted?.testo) recordDeletedFactNode(deleted.testo);
    touchActiveSessionNode(memoria);
    syncActiveSavedChatNode(memoria);
    salvaMemoria(memoria);
    return true;
  }
  return false;
}

export function cancellaConversazione(): void {
  const memoria = caricaMemoria();
  memoria.conversazione = [];
  memoria.chat_attiva_id = null;
  memoria.session_id = crypto.randomUUID();
  memoria.session_updated_at = "";
  salvaMemoria(memoria);
}

export function troncaConversazione(keepCount: number): MessaggioChat[] {
  const memoria = caricaMemoria();
  const n = Math.max(0, Math.floor(Number(keepCount) || 0));
  memoria.conversazione = memoria.conversazione.slice(0, n);
  touchActiveSessionNode(memoria);
  syncActiveSavedChatNode(memoria);
  salvaMemoria(memoria);
  return memoria.conversazione;
}

function titoloFallback(messaggi: MessaggioChat[], appunti: FattoMemoria[] = []): string {
  for (const msg of messaggi) {
    if (msg.role === "user" && msg.text.trim()) {
      const testo = msg.text.replace(/\s+/g, " ").trim();
      if (testo.length <= 45) return testo;
      const slice = testo.slice(0, 45);
      const lastSpace = slice.lastIndexOf(" ");
      const taglio = lastSpace > 10 ? slice.slice(0, lastSpace).trim() : slice;
      return `${taglio}...`;
    }
  }
  const firstNote = appunti.find((a) => a.testo.trim());
  if (firstNote) {
    const testo = firstNote.testo.replace(/\s+/g, " ").trim();
    return testo.length <= 45 ? testo : `${testo.slice(0, 45)}...`;
  }
  return "Nuova conversazione";
}

async function generaTitoloChat(messaggi: MessaggioChat[], appunti: FattoMemoria[] = []): Promise<string> {
  if (!messaggi.length) return titoloFallback(messaggi, appunti);
  if (!chiaveValida(ottieniGeminiApiKey())) return titoloFallback(messaggi, appunti);

  const estratto = messaggi
    .slice(0, 6)
    .filter((m) => m.text && m.text.trim())
    .map((m) => `${m.role === "user" ? "Utente" : "ATLAS"}: ${m.text.replace(/\s+/g, " ").trim().slice(0, 220)}`)
    .join("\n");

  if (!estratto) return titoloFallback(messaggi, appunti);

  const istruzione =
    "Genera un titolo sintetico in italiano (massimo 5-6 parole, senza virgolette, senza punto finale e senza emoji) che riassuma l'argomento principale della conversazione.";

  try {
    const raw = await chiamaAi(istruzione, [{ role: "user", parts: [{ text: estratto }] }]);
    const titolo = raw
      .replace(/[\r\n]+/g, " ")
      .replace(/^["'«»“”.,:;!?\-\s]+|["'«»“”.,:;!?\-\s]+$/g, "")
      .trim();
    return titolo ? titolo.slice(0, 60) : titoloFallback(messaggi, appunti);
  } catch {
    return titoloFallback(messaggi, appunti);
  }
}

async function salvaChatCorrenteInMemoria(memoria: MemoriaAtlas): Promise<ChatSalvata | null> {
  const conversazione = memoria.conversazione || [];
  const appunti = memoria.fatti || [];
  if (!conversazione.length && !appunti.length) return null;

  const oraStr = formatIsoDateTimeNow();
  const attivaId = memoria.chat_attiva_id;
  const messaggiCopia = [...conversazione];
  const appuntiCopia = [...appunti];

  if (attivaId) {
    const existing = memoria.chat_salvate.find((item) => item.id === attivaId);
    if (existing) {
      existing.messaggi = messaggiCopia;
      existing.appunti = appuntiCopia;
      existing.aggiornata_il = oraStr;
      if (!existing.titolo) {
        existing.titolo = await generaTitoloChat(messaggiCopia, appuntiCopia);
      }
      return existing;
    }
  }

  const sid = (memoria.session_id || "").trim();
  const newId = sid && !memoria.chat_salvate.some((c) => c.id === sid)
    ? sid
    : crypto.randomBytes(6).toString("hex");

  const nuova: ChatSalvata = {
    id: newId,
    titolo: await generaTitoloChat(messaggiCopia, appuntiCopia),
    creata_il: oraStr,
    aggiornata_il: oraStr,
    messaggi: messaggiCopia,
    appunti: appuntiCopia,
  };
  memoria.chat_salvate.unshift(nuova);
  return nuova;
}

function riassuntoChat(chat: ChatSalvata) {
  return {
    id: chat.id,
    titolo: chat.titolo || "Conversazione",
    creata_il: chat.creata_il || "",
    aggiornata_il: chat.aggiornata_il || "",
    count: (chat.messaggi || []).length,
    appunti_count: (chat.appunti || []).length,
  };
}

export async function biforcaChat(keepCount: number): Promise<MessaggioChat[]> {
  const memoria = caricaMemoria();
  const conv = [...memoria.conversazione];
  await salvaChatCorrenteInMemoria(memoria);
  const n = Math.max(0, Math.floor(Number(keepCount) || 0));
  memoria.conversazione = conv.slice(0, n);
  memoria.chat_attiva_id = null;
  memoria.session_id = crypto.randomUUID();
  memoria.session_updated_at =
    memoria.conversazione.length > 0 || memoria.fatti.length > 0 ? new Date().toISOString() : "";
  salvaMemoria(memoria);
  return memoria.conversazione;
}

export async function salvaENuovaChat() {
  const memoria = caricaMemoria();
  const salvata = await salvaChatCorrenteInMemoria(memoria);
  if (!salvata && !memoria.conversazione.length && !memoria.fatti.length && memoria.chat_attiva_id === null) {
    return null;
  }
  memoria.conversazione = [];
  memoria.fatti = [];
  memoria.chat_attiva_id = null;
  memoria.session_id = crypto.randomUUID();
  memoria.session_updated_at = "";
  salvaMemoria(memoria);
  return salvata ? riassuntoChat(salvata) : null;
}

export function ottieniChatSalvate() {
  const memoria = caricaMemoria();
  const chats = [...(memoria.chat_salvate || [])].sort((a, b) =>
    (b.aggiornata_il || "").localeCompare(a.aggiornata_il || ""),
  );
  return {
    chats: chats.map(riassuntoChat),
    active_id: memoria.chat_attiva_id,
  };
}

export async function apriChatSalvata(chatId: string): Promise<ChatSalvata | null> {
  const memoria = caricaMemoria();
  const target = memoria.chat_salvate.find((c) => c.id === chatId) || null;
  if (!target) return null;

  if (memoria.chat_attiva_id !== chatId) {
    await salvaChatCorrenteInMemoria(memoria);
    memoria.conversazione = [...(target.messaggi || [])];
    memoria.fatti = [...(target.appunti || [])];
    memoria.chat_attiva_id = target.id;
    memoria.session_id = target.id;
    memoria.session_updated_at = new Date().toISOString();
    salvaMemoria(memoria);
  }
  return target;
}

export function eliminaChatSalvata(chatId: string): boolean {
  const memoria = caricaMemoria();
  const prima = memoria.chat_salvate.length;
  memoria.chat_salvate = memoria.chat_salvate.filter((c) => c.id !== chatId);
  if (memoria.chat_salvate.length < prima) {
    recordDeletedChatNode(chatId);
    if (memoria.chat_attiva_id === chatId) {
      memoria.chat_attiva_id = null;
    }
    salvaMemoria(memoria);
    return true;
  }
  return false;
}

// ============================================================================
// 8. Diagnostica di Sistema
// ============================================================================

interface CpuTicks {
  idle: number;
  total: number;
}

function readCpuTicks(): CpuTicks {
  const cpus = os.cpus();
  let idle = 0;
  let total = 0;
  for (const cpu of cpus) {
    const t = cpu.times;
    idle += t.idle;
    total += t.user + t.nice + t.sys + t.idle + t.irq;
  }
  return { idle, total };
}

let prevCpuTicks = readCpuTicks();

/** Rileva utilizzo CPU, RAM, spazio disco e uptime del sistema host. */
export function ottieniStatoPc() {
  const curr = readCpuTicks();
  const idleDelta = curr.idle - prevCpuTicks.idle;
  const totalDelta = curr.total - prevCpuTicks.total;
  prevCpuTicks = curr;

  let cpuPercent = 0;
  if (totalDelta > 0) {
    cpuPercent = Math.max(0, Math.min(100, ((totalDelta - idleDelta) / totalDelta) * 100));
  } else {
    const coreCount = Math.max(1, os.cpus().length);
    cpuPercent = Math.max(0, Math.min(100, (os.loadavg()[0] / coreCount) * 100));
  }

  const totalMem = os.totalmem();
  const freeMem = os.freemem();
  const usedMem = Math.max(0, totalMem - freeMem);
  const ramPercent = totalMem > 0 ? (usedMem / totalMem) * 100 : 0;

  let diskUsedGb = 0;
  let diskTotalGb = 0;
  let diskPercent = 0;
  try {
    const st = fs.statfsSync("/");
    const totalBytes = st.blocks * st.bsize;
    const freeBytes = st.bfree * st.bsize;
    const usedBytes = Math.max(0, totalBytes - freeBytes);
    diskTotalGb = Math.round((totalBytes / 1024 ** 3) * 10) / 10;
    diskUsedGb = Math.round((usedBytes / 1024 ** 3) * 10) / 10;
    diskPercent = totalBytes > 0 ? Math.round((usedBytes / totalBytes) * 1000) / 10 : 0;
  } catch {
    // ignore disk stat errors
  }

  return {
    cpu: Math.round(cpuPercent * 10) / 10,
    ram_percent: Math.round(ramPercent * 10) / 10,
    ram_used_gb: Math.round((usedMem / 1024 ** 3) * 10) / 10,
    ram_total_gb: Math.round((totalMem / 1024 ** 3) * 10) / 10,
    disk_percent: diskPercent,
    disk_used_gb: diskUsedGb,
    disk_total_gb: diskTotalGb,
    battery_percent: null as number | null,
    battery_plugged: null as boolean | null,
    uptime_seconds: Math.floor((Date.now() - START_TIME) / 1000),
  };
}

export interface InstalledApp {
  id: string;
  name: string;
  target: string;
  category: string;
}

export interface DeviceProfile {
  device_kind: string;
  device_label: string;
  os_name: string;
  os_version: string;
  arch: string;
  host_name: string;
  manufacturer: string;
  cpu_brand: string;
  cpu_cores: number;
  ram_total_gb: number;
  ram_available_gb: number;
  disk_total_gb: number;
  disk_free_gb: number;
  installed_apps_count: number;
  installed_apps: InstalledApp[];
  runtime: string;
}

export type DeviceContextOverride = Partial<Omit<DeviceProfile, "installed_apps_count">>;

export interface LaunchAppResponse {
  ok: boolean;
  app_name: string;
  message: string;
  target?: string;
  delegated_to_client: boolean;
}

let cachedAppsStamp = 0;
let cachedAppsList: InstalledApp[] = [];
let deviceContextOverride: DeviceContextOverride | null = null;

function labelForDeviceKind(kind: string): string {
  switch (kind) {
    case "desktop":
      return "PC Desktop";
    case "smartphone":
      return "Smartphone";
    case "tablet":
      return "Tablet";
    case "fire_tv":
      return "Amazon Fire TV";
    case "smart_tv":
      return "Smart TV";
    case "car":
      return "Automobile (Android Auto)";
    default:
      return "Dispositivo ATLAS";
  }
}

function collectLnkRecursive(dir: string, depth: number, out: Array<{ name: string; target: string }>): void {
  if (depth > 4 || !fs.existsSync(dir)) return;
  let entries: fs.Dirent[] = [];
  try {
    entries = fs.readdirSync(dir, { withFileTypes: true });
  } catch {
    return;
  }
  for (const ent of entries) {
    const full = path.join(dir, ent.name);
    if (ent.isDirectory()) {
      collectLnkRecursive(full, depth + 1, out);
    } else if (ent.isFile() && ent.name.toLowerCase().endsWith(".lnk")) {
      const stem = ent.name.slice(0, -4).trim();
      const low = stem.toLowerCase();
      if (
        !stem ||
        low.includes("uninstall") ||
        low.includes("disinstalla") ||
        low.includes("readme") ||
        low.includes("manual") ||
        low.includes("documentation") ||
        low.startsWith("help ")
      ) {
        continue;
      }
      out.push({ name: stem, target: full });
    }
  }
}

function scanPlatformAppsNode(): InstalledApp[] {
  if (process.platform === "win32") {
    const base: InstalledApp[] = [
      { id: "notepad", name: "Blocco note", target: "notepad.exe", category: "system" },
      { id: "calc", name: "Calcolatrice", target: "calc.exe", category: "system" },
      { id: "explorer", name: "Esplora file", target: "explorer.exe", category: "system" },
      { id: "paint", name: "Paint", target: "mspaint.exe", category: "system" },
      { id: "settings", name: "Impostazioni", target: "ms-settings:", category: "system" },
      { id: "taskmgr", name: "Gestione attività", target: "taskmgr.exe", category: "system" },
      { id: "terminal", name: "Terminale", target: "wt.exe", category: "system" },
      { id: "cmd", name: "Prompt dei comandi", target: "cmd.exe", category: "system" },
      { id: "snippingtool", name: "Strumento di cattura", target: "snippingtool.exe", category: "system" },
    ];
    const seen = new Set(base.map((a) => a.name.toLowerCase()));
    const links: Array<{ name: string; target: string }> = [];
    for (const root of [
      process.env.ProgramData ? path.join(process.env.ProgramData, "Microsoft/Windows/Start Menu/Programs") : "",
      process.env.APPDATA ? path.join(process.env.APPDATA, "Microsoft/Windows/Start Menu/Programs") : "",
    ]) {
      if (root) collectLnkRecursive(root, 0, links);
    }
    for (const item of links) {
      const key = item.name.toLowerCase();
      if (seen.has(key)) continue;
      seen.add(key);
      base.push({
        id: key.replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, ""),
        name: item.name,
        target: item.target,
        category: "installed",
      });
    }
    return base.sort((a, b) => a.name.localeCompare(b.name, "it")).slice(0, 250);
  }
  if (process.platform === "darwin") {
    const apps: InstalledApp[] = [];
    const seen = new Set<string>();
    for (const [dir, category] of [
      ["/System/Applications", "system"],
      ["/Applications", "installed"],
    ] as const) {
      if (!fs.existsSync(dir)) continue;
      for (const name of fs.readdirSync(dir)) {
        if (!name.endsWith(".app")) continue;
        const clean = name.slice(0, -4);
        if (seen.has(clean.toLowerCase())) continue;
        seen.add(clean.toLowerCase());
        apps.push({ id: clean.toLowerCase(), name: clean, target: path.join(dir, name), category });
      }
    }
    return apps.sort((a, b) => a.name.localeCompare(b.name, "it")).slice(0, 250);
  }
  const apps: InstalledApp[] = [];
  const seen = new Set<string>();
  for (const [dir, category] of [
    ["/usr/share/applications", "system"],
    [path.join(os.homedir(), ".local/share/applications"), "installed"],
  ] as const) {
    if (!fs.existsSync(dir)) continue;
    for (const file of fs.readdirSync(dir)) {
      if (!file.endsWith(".desktop")) continue;
      try {
        const raw = fs.readFileSync(path.join(dir, file), "utf-8");
        if (/^NoDisplay=true$/im.test(raw) || /^Hidden=true$/im.test(raw)) continue;
        const nameMatch = raw.match(/^Name=(.+)$/m);
        const execMatch = raw.match(/^Exec=(.+)$/m);
        if (!nameMatch || !execMatch) continue;
        const cleanName = nameMatch[1].trim();
        const cleanTarget = execMatch[1].trim().split(/\s+/).filter((t) => !t.startsWith("%")).join(" ");
        if (!cleanName || !cleanTarget || seen.has(cleanName.toLowerCase())) continue;
        seen.add(cleanName.toLowerCase());
        apps.push({
          id: file.replace(/\.desktop$/, "").toLowerCase(),
          name: cleanName,
          target: cleanTarget,
          category,
        });
      } catch { }
    }
  }
  return apps.sort((a, b) => a.name.localeCompare(b.name, "it")).slice(0, 250);
}

function getInstalledAppsNode(forceRefresh = false): InstalledApp[] {
  if (deviceContextOverride?.installed_apps && deviceContextOverride.installed_apps.length > 0) {
    return deviceContextOverride.installed_apps;
  }
  if (!forceRefresh && cachedAppsList.length > 0 && Date.now() - cachedAppsStamp < 300_000) {
    return cachedAppsList;
  }
  cachedAppsList = scanPlatformAppsNode();
  cachedAppsStamp = Date.now();
  return cachedAppsList;
}

/** Aggiorna il contesto dispositivo corrente dai metadati rilevati dal client. */
export function aggiornaContestoDispositivo(ov: DeviceContextOverride): DeviceProfile {
  const prev = deviceContextOverride || {};
  deviceContextOverride = {
    ...prev,
    ...Object.fromEntries(Object.entries(ov || {}).filter(([, v]) => v !== undefined && v !== null && v !== "")),
    installed_apps:
      Array.isArray(ov?.installed_apps) && ov.installed_apps.length > 0
        ? ov.installed_apps.slice(0, 250)
        : prev.installed_apps,
  };
  return ottieniProfiloDispositivo(false);
}

/** Restituisce il profilo hardware, OS e catalogo app del dispositivo in esecuzione. */
export function ottieniProfiloDispositivo(forceRefresh = false): DeviceProfile {
  const ov = deviceContextOverride || {};
  const cpus = os.cpus();
  const cpuBrand = ov.cpu_brand || cpus[0]?.model?.trim() || "Processore generico";
  const cpuCores = ov.cpu_cores && ov.cpu_cores > 0 ? ov.cpu_cores : Math.max(1, cpus.length);
  const totalMemGb = Math.round((os.totalmem() / 1024 ** 3) * 10) / 10;
  const availMemGb = Math.round((os.freemem() / 1024 ** 3) * 10) / 10;
  const stats = ottieniStatoPc();
  const apps = getInstalledAppsNode(forceRefresh);
  const kind = ov.device_kind || "desktop";
  return {
    device_kind: kind,
    device_label: ov.device_label || labelForDeviceKind(kind),
    os_name:
      ov.os_name ||
      (process.platform === "win32" ? "Windows" : process.platform === "darwin" ? "macOS" : "Linux"),
    os_version: ov.os_version || os.release(),
    arch: ov.arch || process.arch,
    host_name: ov.host_name || os.hostname(),
    manufacturer: ov.manufacturer || "",
    cpu_brand: cpuBrand,
    cpu_cores: cpuCores,
    ram_total_gb: ov.ram_total_gb ?? totalMemGb,
    ram_available_gb: ov.ram_available_gb ?? availMemGb,
    disk_total_gb: ov.disk_total_gb ?? stats.disk_total_gb,
    disk_free_gb:
      ov.disk_free_gb ?? Math.max(0, Math.round((stats.disk_total_gb - stats.disk_used_gb) * 10) / 10),
    installed_apps_count: apps.length,
    installed_apps: apps,
    runtime: ov.runtime || "node-express",
  };
}

function normalizeAppLookup(s: string): string {
  return s
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9\s]/g, " ")
    .replace(/\s+/g, " ");
}

/** Avvia un'applicazione di sistema o installata sul PC locale (o delega a client mobile). */
export function avviaApp(query: string): LaunchAppResponse {
  const clean = String(query || "").trim();
  if (!clean) {
    return {
      ok: false,
      app_name: "",
      message: "Specifica il nome dell'applicazione da aprire.",
      delegated_to_client: false,
    };
  }
  const profile = ottieniProfiloDispositivo(false);
  const apps = profile.installed_apps;
  const normQ = normalizeAppLookup(clean);
  const aliasMap: Record<string, string[]> = {
    calcolatrice: ["calcolatrice", "calc"],
    calc: ["calcolatrice", "calc"],
    notepad: ["blocco note", "notepad"],
    "blocco note": ["blocco note", "notepad"],
    explorer: ["esplora file", "explorer"],
    browser: ["google chrome", "chrome", "microsoft edge", "edge", "firefox"],
  };
  const candidates = [normQ, ...(aliasMap[normQ] || [])];
  let match: InstalledApp | undefined;
  for (const c of candidates) {
    match =
      apps.find((a) => normalizeAppLookup(a.name) === c || normalizeAppLookup(a.id) === c) ||
      apps.find((a) => normalizeAppLookup(a.name).startsWith(c)) ||
      apps.find((a) => normalizeAppLookup(a.name).includes(c));
    if (match) break;
  }

  if (profile.device_kind === "smartphone" || profile.device_kind === "tablet" || profile.device_kind === "fire_tv") {
    return {
      ok: true,
      app_name: match?.name || clean,
      message: `Avvio di ${match?.name || clean} sul dispositivo...`,
      target: match?.target || clean,
      delegated_to_client: true,
    };
  }

  if (!match) {
    return {
      ok: false,
      app_name: clean,
      message: `Applicazione '${clean}' non trovata tra le app rilevate sul dispositivo.`,
      delegated_to_client: false,
    };
  }

  try {
    if (process.platform === "win32") {
      const child = spawn("cmd", ["/C", "start", "", match.target], {
        detached: true,
        stdio: "ignore",
        windowsHide: true,
      });
      child.unref();
    } else if (process.platform === "darwin") {
      const child = spawn("open", ["-a", match.target], { detached: true, stdio: "ignore" });
      child.unref();
    } else {
      const [bin, ...args] = match.target.split(/\s+/);
      const child = spawn(bin, args, { detached: true, stdio: "ignore" });
      child.unref();
    }
    return {
      ok: true,
      app_name: match.name,
      message: `Applicazione ${match.name} avviata.`,
      target: match.target,
      delegated_to_client: false,
    };
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    return {
      ok: false,
      app_name: match.name,
      message: `Impossibile avviare ${match.name}: ${msg}`,
      target: match.target,
      delegated_to_client: false,
    };
  }
}

// ============================================================================
// 9. Meteo Open-Meteo & Geocoding
// ============================================================================

function wmoToInfo(code: unknown): [string, string] {
  const c = Number(code);
  if (Number.isNaN(c)) return ["Variabile", "116"];
  if (c === 0) return ["Sereno", "113"];
  if (c === 1) return ["Prevalentemente sereno", "116"];
  if (c === 2) return ["Parzialmente nuvoloso", "116"];
  if (c === 3) return ["Nuvoloso", "122"];
  if (c === 45 || c === 48) return ["Nebbia", "248"];
  if ([51, 53, 55, 56, 57].includes(c)) return ["Pioviggine", "266"];
  if ([61, 63, 65, 66, 67, 80, 81, 82].includes(c)) return ["Pioggia", "296"];
  if ([71, 73, 75, 77, 85, 86].includes(c)) return ["Neve", "332"];
  if (c >= 95) return ["Temporale", "200"];
  return ["Variabile", "116"];
}

export async function suggerisciLocalita(query: string) {
  const q = (query || "").trim();
  if (q.length < 2) return [];
  try {
    const url = `https://geocoding-api.open-meteo.com/v1/search?name=${encodeURIComponent(q)}&count=6&language=it&format=json`;
    const resp = await fetchJsonWithTimeout(url, undefined, 5000);
    if (resp.ok) {
      const results = resp.data?.results || [];
      return results
        .filter((item: any) => Boolean(item?.name))
        .map((item: any) => ({
          name: String(item.name || ""),
          admin1: String(item.admin1 || ""),
          country: String(item.country || ""),
          lat: item.latitude,
          lon: item.longitude,
        }));
    }
  } catch {
    // ignore
  }
  return [];
}

async function reverseGeocodeNome(lat: string, lon: string): Promise<string> {
  const latNum = Number(lat);
  const lonNum = Number(lon);
  const key =
    !Number.isNaN(latNum) && !Number.isNaN(lonNum)
      ? `${latNum.toFixed(3)},${lonNum.toFixed(3)}`
      : `${lat.trim()},${lon.trim()}`;

  const cached = reverseGeoCache.get(key);
  if (cached) return cached;

  let nome = "";
  try {
    const url = `https://nominatim.openstreetmap.org/reverse?format=jsonv2&lat=${encodeURIComponent(lat)}&lon=${encodeURIComponent(lon)}&accept-language=it`;
    const resp = await fetchJsonWithTimeout(url, { headers: { "User-Agent": "ATLAS-Assistant/1.5" } }, 4000);
    if (resp.ok) {
      const addr = resp.data?.address || {};
      nome = String(
        addr.village || addr.hamlet || addr.suburb || addr.town || addr.city || addr.municipality || "",
      ).trim();
    }
  } catch {
    // fallback below
  }

  if (!nome) {
    try {
      const url = `https://api.bigdatacloud.net/data/reverse-geocode-client?latitude=${encodeURIComponent(lat)}&longitude=${encodeURIComponent(lon)}&localityLanguage=it`;
      const resp = await fetchJsonWithTimeout(url, undefined, 4000);
      if (resp.ok) {
        const d = resp.data || {};
        nome = String(d.locality || d.city || d.principalSubdivision || "").trim();
      }
    } catch {
      // ignore
    }
  }

  if (nome) reverseGeoCache.set(key, nome);
  return nome;
}

async function geocodeCittaOpenMeteo(query: string): Promise<[number, number, string] | null> {
  const q = (query || "").trim();
  if (!q) return null;
  try {
    const url = `https://geocoding-api.open-meteo.com/v1/search?name=${encodeURIComponent(q)}&count=1&language=it&format=json`;
    const resp = await fetchJsonWithTimeout(url, undefined, 5000);
    if (resp.ok) {
      const item = (resp.data?.results || [])[0];
      if (item && item.latitude !== undefined && item.longitude !== undefined) {
        return [Number(item.latitude), Number(item.longitude), String(item.name || q).trim()];
      }
    }
  } catch {
    // ignore
  }
  return null;
}

/** Recupera meteo attuale e previsioni 3 giorni tramite Open-Meteo con geocoding e reverse geocoding. */
export async function ottieniMeteoDettagliato(opts?: {
  citta?: string | null;
  lat?: string | null;
  lon?: string | null;
  nomeLabel?: string | null;
}): Promise<WeatherData> {
  const citta = opts?.citta || null;
  const lat = opts?.lat || null;
  const lon = opts?.lon || null;
  const nomeLabel = opts?.nomeLabel || null;

  let targetLat: number | null = null;
  let targetLon: number | null = null;
  let fallbackLabel = "Posizione GPS";
  let usedCachedGps = false;

  if (lat && lon) {
    const la = Number(String(lat).trim());
    const lo = Number(String(lon).trim());
    if (!Number.isNaN(la) && !Number.isNaN(lo)) {
      targetLat = la;
      targetLon = lo;
    }
    fallbackLabel = nomeLabel || "Posizione GPS";
  } else {
    const cittaDefault = ottieniCittaDefault();
    const meteoSalvato = validaNodoMeteo(ottieniImpostazioni().meteo);
    if (!citta && meteoSalvato && meteoSalvato.modo === "manuale") {
      if (meteoSalvato.lat !== null && meteoSalvato.lon !== null) {
        targetLat = meteoSalvato.lat;
        targetLon = meteoSalvato.lon;
        fallbackLabel = meteoSalvato.nome || meteoSalvato.citta || cittaDefault;
      } else if (meteoSalvato.citta) {
        const queryTarget = meteoSalvato.citta.trim();
        fallbackLabel = queryTarget;
        const geo = await geocodeCittaOpenMeteo(queryTarget);
        if (geo) [targetLat, targetLon, fallbackLabel] = geo;
      } else if (ultimaPosizioneGps) {
        targetLat = ultimaPosizioneGps.lat;
        targetLon = ultimaPosizioneGps.lon;
        fallbackLabel = ultimaPosizioneGps.nome;
        usedCachedGps = true;
      } else {
        fallbackLabel = cittaDefault;
        const geo = await geocodeCittaOpenMeteo(cittaDefault);
        if (geo) [targetLat, targetLon, fallbackLabel] = geo;
      }
    } else if (!citta && ultimaPosizioneGps) {
      // Riusa le coordinate GPS già risolte evitando fallimenti geocoding su frazioni locali
      targetLat = ultimaPosizioneGps.lat;
      targetLon = ultimaPosizioneGps.lon;
      fallbackLabel = ultimaPosizioneGps.nome;
      usedCachedGps = true;
    } else {
      const queryTarget = (citta || cittaDefault).trim();
      fallbackLabel = queryTarget;
      const geo = await geocodeCittaOpenMeteo(queryTarget);
      if (geo) [targetLat, targetLon, fallbackLabel] = geo;
    }
  }

  if (targetLat !== null && targetLon !== null) {
    try {
      const params = new URLSearchParams({
        latitude: String(targetLat),
        longitude: String(targetLon),
        current: "temperature_2m,apparent_temperature,relative_humidity_2m,wind_speed_10m,weather_code",
        daily: "weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,wind_speed_10m_max",
        timezone: "auto",
        forecast_days: "4",
      });
      const resp = await fetchJsonWithTimeout(`https://api.open-meteo.com/v1/forecast?${params.toString()}`, undefined, 8000);
      if (resp.ok) {
        const data = resp.data || {};
        const curr = data.current || {};
        let nomeCitta: string;
        if (nomeLabel) {
          nomeCitta = nomeLabel;
        } else if (lat && lon) {
          nomeCitta = (await reverseGeocodeNome(String(targetLat), String(targetLon))) || fallbackLabel;
        } else {
          nomeCitta = fallbackLabel;
        }

        if (lat && lon && nomeCitta) {
          ultimaPosizioneGps = { lat: targetLat, lon: targetLon, nome: nomeCitta };
        }

        const [desc, wwoCode] = wmoToInfo(curr.weather_code);
        const daily = data.daily || {};
        const times: string[] = daily.time || [];
        const tMin: Array<number | null> = daily.temperature_2m_min || [];
        const tMax: Array<number | null> = daily.temperature_2m_max || [];
        const dCodes: Array<number | null> = daily.weather_code || [];
        const dRain: Array<number | null> = daily.precipitation_probability_max || [];
        const dWind: Array<number | null> = daily.wind_speed_10m_max || [];

        const previsioni: WeatherForecastDay[] = times.slice(0, 3).map((dStr, i) => {
          const [dDesc, dWwo] = wmoToInfo(dCodes[i]);
          return {
            date: dStr,
            min_c: tMin[i] !== null && tMin[i] !== undefined ? Math.round(tMin[i]!) : "--",
            max_c: tMax[i] !== null && tMax[i] !== undefined ? Math.round(tMax[i]!) : "--",
            desc: dDesc,
            weather_code: dWwo,
            rain_chance: dRain[i] !== null && dRain[i] !== undefined ? Math.round(dRain[i]!) : 0,
            wind_kmph: dWind[i] !== null && dWind[i] !== undefined ? Math.round(dWind[i]!) : "--",
          };
        });

        const tempVal = curr.temperature_2m;
        const feelsVal = curr.apparent_temperature;
        const humVal = curr.relative_humidity_2m;
        const windVal = curr.wind_speed_10m;

        if (nomeCitta) {
          registraCittaAbitudiniNode(nomeCitta);
        }
        return {
          citta: nomeCitta,
          temp_c: tempVal !== null && tempVal !== undefined ? Math.round(tempVal) : "--",
          feels_like_c:
            feelsVal !== null && feelsVal !== undefined
              ? Math.round(feelsVal)
              : tempVal !== null && tempVal !== undefined
                ? Math.round(tempVal)
                : "--",
          humidity: humVal !== null && humVal !== undefined ? Math.round(humVal) : "--",
          wind_kmph: windVal !== null && windVal !== undefined ? Math.round(windVal) : "--",
          desc,
          weather_code: wwoCode,
          gps: Boolean((lat && lon) || usedCachedGps),
          forecast: previsioni,
          ok: true,
        };
      }
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      registraNotifica("warning", "Meteo", `Servizio meteo non raggiungibile (${msg})`);
    }
  }

  if (lat && lon) {
    return ottieniMeteoDettagliato({ citta: ottieniCittaDefault() });
  }

  registraNotifica("warning", "Meteo", `Dati meteo non disponibili per ${fallbackLabel}`);

  return {
    citta: fallbackLabel,
    temp_c: "--",
    feels_like_c: "--",
    humidity: "--",
    wind_kmph: "--",
    desc: "Non disponibile",
    gps: false,
    forecast: [],
    ok: false,
  };
}

// ============================================================================
// 10. Ricerca Web, Azioni & Ragionamento Multi-Provider / SSE
// ============================================================================

function decodeHtmlEntities(str: string): string {
  return str
    .replace(/&amp;/g, "&")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&#39;/g, "'")
    .replace(/&#x27;/g, "'")
    .replace(/&nbsp;/g, " ")
    .replace(/<[^>]+>/g, "")
    .replace(/\s+/g, " ")
    .trim();
}

function cleanDdgUrl(rawUrl: string): string {
  if (rawUrl.includes("uddg=")) {
    try {
      const parsed = new URL(rawUrl.startsWith("http") ? rawUrl : `https://duckduckgo.com${rawUrl}`);
      const uddg = parsed.searchParams.get("uddg");
      if (uddg) return uddg;
    } catch {
      // ignore
    }
  }
  return rawUrl;
}

/** Esegue una ricerca web gratuita su DuckDuckGo HTML con fallback su Wikipedia IT. */
export async function cercaOnline(query: string, maxResults = 4): Promise<Array<{ title: string; snippet: string; url: string }>> {
  const risultati: Array<{ title: string; snippet: string; url: string }> = [];
  const headers = {
    "User-Agent":
      "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36",
    "Content-Type": "application/x-www-form-urlencoded",
  };

  try {
    const body = new URLSearchParams({ q: query, kl: "it-it" }).toString();
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), 9000);
    const resp = await fetch("https://html.duckduckgo.com/html/", {
      method: "POST",
      headers,
      body,
      signal: controller.signal,
    });
    clearTimeout(timer);
    if (resp.ok) {
      const htmlText = await resp.text();
      const blocks = htmlText.split(/class="result\b/);
      for (const block of blocks.slice(1)) {
        const titleMatch = block.match(/class="result__a"[^>]*href="([^"]+)"[^>]*>([\s\S]*?)<\/a>/i);
        const snippetMatch = block.match(/class="result__snippet"[^>]*>([\s\S]*?)<\/(?:a|div|span)>/i);
        if (titleMatch && snippetMatch) {
          const title = decodeHtmlEntities(titleMatch[2]);
          const snippet = decodeHtmlEntities(snippetMatch[1]);
          const url = cleanDdgUrl(decodeHtmlEntities(titleMatch[1]));
          if (title && snippet) {
            risultati.push({ title, snippet, url });
            if (risultati.length >= maxResults) break;
          }
        }
      }
    }
  } catch {
    // fallback to Wikipedia
  }

  if (risultati.length === 0) {
    try {
      const wikiUrl = `https://it.wikipedia.org/api/rest_v1/page/summary/${encodeURIComponent(query)}`;
      const resp = await fetchJsonWithTimeout(wikiUrl, { headers: { "User-Agent": headers["User-Agent"] } }, 6000);
      if (resp.ok && resp.data?.extract) {
        risultati.push({
          title: String(resp.data.title || query),
          snippet: String(resp.data.extract).slice(0, 400),
          url: String(resp.data?.content_urls?.desktop?.page || ""),
        });
      }
    } catch {
      // ignore
    }
  }

  return risultati;
}

// --- Local Actions ---

async function eseguiAzione(tagAzione: string): Promise<string | null> {
  const firstColon = tagAzione.indexOf(":");
  const tipo = (firstColon === -1 ? tagAzione : tagAzione.slice(0, firstColon)).trim().toUpperCase();
  const argomento = firstColon === -1 ? "" : tagAzione.slice(firstColon + 1).trim();

  if (tipo === "STATO_PC" || tipo === "INFO_SISTEMA") {
    const st = ottieniStatoPc();
    const prof = ottieniProfiloDispositivo(false);
    return `${prof.device_label} (${prof.os_name} ${prof.os_version}): CPU ${prof.cpu_brand} (${prof.cpu_cores} core) al ${st.cpu}%, RAM ${st.ram_used_gb}/${st.ram_total_gb} GB (${st.ram_percent}%), disco libero ${prof.disk_free_gb}/${prof.disk_total_gb} GB, ${prof.installed_apps_count} app rilevate.`;
  }
  if (tipo === "METEO") {
    const m = await ottieniMeteoDettagliato({ citta: argomento || ottieniCittaDefault() });
    if (m.ok) {
      return `A ${m.citta} ci sono ${m.temp_c}°C, ${m.desc}.`;
    }
    return "Servizio meteo temporaneamente non raggiungibile.";
  }
  if (tipo === "MEMORIZZA" && argomento) {
    aggiungiFatto(argomento);
    return null;
  }
  if (tipo === "IMPOSTA_NOME" && argomento) {
    aggiornaImpostazioni({ nome_utente: argomento.trim() });
    return null;
  }
  if (tipo === "APRI_APP" && argomento) {
    const res = avviaApp(argomento);
    return res.delegated_to_client ? null : res.message;
  }
  if (tipo === "APRI_URL" && (argomento.startsWith("http://") || argomento.startsWith("https://"))) {
    return `Puoi aprire il collegamento direttamente: ${argomento}`;
  }
  if (tipo === "MEDIA") {
    const low = argomento.toLowerCase();
    const cmd =
      ["play", "pausa", "pause", "play_pause", "play/pausa", ""].includes(low)
        ? "play_pause"
        : ["next", "avanti", "successiva", "next_track"].includes(low)
          ? "next_track"
          : ["prev", "indietro", "precedente", "prev_track"].includes(low)
            ? "prev_track"
            : low === "stop"
              ? "stop"
              : ["mute", "muto", "silenzia", "volume_mute"].includes(low)
                ? "volume_mute"
                : ["up", "alza", "volume_up"].includes(low)
                  ? "volume_up"
                  : ["down", "abbassa", "volume_down"].includes(low)
                    ? "volume_down"
                    : low;
    return eseguiControlloMedia(cmd).message;
  }
  if (tipo === "VOLUME") {
    const low = argomento.toLowerCase();
    const numeric = Number(low.replace("%", "").trim());
    if (Number.isFinite(numeric) && low.replace("%", "").trim() !== "") {
      return eseguiControlloMedia("volume_set", Math.max(0, Math.min(100, Math.round(numeric)))).message;
    }
    const cmd =
      low.includes("mute") || low.includes("muto") || low.includes("silenz")
        ? "volume_mute"
        : low.includes("down") || low.includes("abbass") || low.includes("giu") || low.includes("meno")
          ? "volume_down"
          : "volume_up";
    return eseguiControlloMedia(cmd).message;
  }
  if (tipo === "LUMINOSITA" || tipo === "LUMINOSITÀ") {
    const parsed = Number(argomento.replace("%", "").trim());
    const level = Number.isFinite(parsed) ? parsed : 70;
    return impostaLuminositaSchermo(level).message;
  }
  if (tipo === "SCREENSHOT") {
    try {
      const analyze = argomento.length > 0;
      const prompt =
        argomento.toLowerCase() === "analizza"
          ? "Descrivi e analizza brevemente in italiano cosa è visibile in questo screenshot dello schermo."
          : argomento || undefined;
      const shot = await catturaScreenshot(analyze, prompt);
      if (shot.analysis) {
        return `${shot.message} (${shot.path})\n\nAnalisi visiva:\n${shot.analysis}`;
      }
      return `${shot.message} Percorso: ${shot.path}`;
    } catch (err) {
      return err instanceof Error ? err.message : String(err);
    }
  }
  if (tipo === "FILE_CERCA") {
    const found = cercaFileLocali(argomento, 8);
    if (found.files.length === 0) {
      return `Nessun file trovato per '${argomento}' nelle cartelle autorizzate (${found.allowed_dirs.join(", ")}).`;
    }
    return (
      "File trovati nelle cartelle autorizzate:\n" +
      found.files.map((f) => `• ${f.name} (${(f.size_bytes / 1024).toFixed(1)} KB) — ${f.path}`).join("\n")
    );
  }
  if (tipo === "FILE_LEGGI" && argomento) {
    try {
      const fileRes = leggiFileLocale(argomento, 8000);
      try {
        const sum = await riassumiTestoBreveNode(fileRes.name, fileRes.content);
        return `File: ${fileRes.name} (${fileRes.path})\n${sum}`;
      } catch {
        return `Contenuto di ${fileRes.name}:\n${fileRes.content.slice(0, 1800)}`;
      }
    } catch (err) {
      return err instanceof Error ? err.message : String(err);
    }
  }
  if (tipo === "CALENDARIO_LISTA") {
    const cloud = ottieniStatoCloudSync();
    if (!cloud.connected && !cloud.microsoft_connected) {
      return "Nessun account Google o Microsoft collegato: aprilo da ☰ → Memoria & Backup.";
    }
    const ov = await ottieniPanoramicaWorkspace();
    if (ov.calendar_events.length === 0) {
      return ov.calendar_error || "Non hai eventi in programma nei prossimi 7 giorni.";
    }
    const both = cloud.connected && cloud.microsoft_connected;
    return (
      "Prossimi impegni in calendario:\n" +
      ov.calendar_events
        .slice(0, 8)
        .map((e) => {
          const tag = both ? (e.provider === "microsoft" ? "[Microsoft] " : "[Google] ") : "";
          return `• ${tag}${e.summary} (${e.start})`;
        })
        .join("\n")
    );
  }
  if (tipo === "ATTIVITA_LISTA") {
    const cloud = ottieniStatoCloudSync();
    if (!cloud.connected && !cloud.microsoft_connected) {
      return "Nessun account Google o Microsoft collegato: aprilo da ☰ → Memoria & Backup.";
    }
    const ov = await ottieniPanoramicaWorkspace();
    if (ov.tasks.length === 0) {
      return ov.tasks_error || "Non ci sono attività aperte al momento.";
    }
    const both = cloud.connected && cloud.microsoft_connected;
    return (
      "Attività aperte:\n" +
      ov.tasks
        .slice(0, 10)
        .map((t) => {
          const tag = both ? (t.provider === "microsoft" ? "[Microsoft] " : "[Google] ") : "";
          return t.due ? `• ${tag}${t.title} (scadenza ${t.due.slice(0, 10)})` : `• ${tag}${t.title}`;
        })
        .join("\n")
    );
  }
  if (tipo === "GMAIL_LISTA" || tipo === "MAIL_LISTA") {
    const cloud = ottieniStatoCloudSync();
    if (!cloud.connected && !cloud.microsoft_connected) {
      return "Nessun account Google o Microsoft collegato: aprilo da ☰ → Memoria & Backup.";
    }
    if (!cloud.google_gmail_enabled && !cloud.microsoft_connected) {
      return "La lettura Gmail OAuth richiede un Client ID personale in Avanzate (Strada A). Collega Microsoft in ☰ → Memoria & Backup per leggere Outlook Email con 1 clic.";
    }
    const emails: GmailSummaryNode[] = [];
    const errs: string[] = [];
    if (cloud.google_gmail_enabled) {
      try {
        const token = await exchangeGoogleRefreshTokenNode(loadVaultSecretsNode());
        emails.push(...(await listGmailMessagesNode(token, argomento, 6)));
      } catch (err) {
        errs.push(err instanceof Error ? err.message : String(err));
      }
    }
    if (cloud.microsoft_connected) {
      try {
        const msToken = await getMicrosoftAccessTokenNode();
        emails.push(...(await listMsEmailsNode(msToken, argomento, 6)));
      } catch (err) {
        errs.push(err instanceof Error ? err.message : String(err));
      }
    }
    if (emails.length === 0) {
      return errs.length > 0 ? errs.join(" · ") : "Nessuna email trovata per questa richiesta.";
    }
    const both = cloud.google_gmail_enabled && cloud.microsoft_connected;
    return (
      "Ultime email:\n" +
      emails
        .slice(0, 6)
        .map((m) => {
          const prov = both ? (m.provider === "microsoft" ? "[Outlook] " : "[Gmail] ") : "";
          return `• ${prov}${m.unread ? "[Non letta] " : ""}${m.subject} — ${m.from}`;
        })
        .join("\n")
    );
  }
  if (tipo === "CLOUD_CERCA") {
    const cloud = ottieniStatoCloudSync();
    if (!cloud.connected && !cloud.microsoft_connected) {
      return "Nessun account Google o Microsoft collegato: aprilo da ☰ → Memoria & Backup.";
    }
    const found = await cercaDocumentiCloud(argomento, undefined, 10);
    if (found.documents.length === 0) {
      const errs = [
        found.google_error ? `Google: ${found.google_error}` : "",
        found.microsoft_error ? `Microsoft: ${found.microsoft_error}` : "",
      ].filter(Boolean);
      if (errs.length > 0) return errs.join(" · ");
      return argomento
        ? `Nessun documento cloud trovato per '${argomento}'.`
        : "Nessun documento recente trovato su Google Drive / OneDrive.";
    }
    return (
      "Documenti cloud trovati:\n" +
      found.documents
        .slice(0, 8)
        .map((d) => {
          const tag = d.provider === "microsoft" ? "[OneDrive]" : "[Drive]";
          const kb = d.size_bytes > 0 ? ` (${(d.size_bytes / 1024).toFixed(1)} KB)` : "";
          return `• ${tag} ${d.name}${kb} — ID: ${d.provider}|${d.id}`;
        })
        .join("\n")
    );
  }
  if (tipo === "CLOUD_LEGGI" && argomento) {
    const cloud = ottieniStatoCloudSync();
    if (!cloud.connected && !cloud.microsoft_connected) {
      return "Nessun account Google o Microsoft collegato: aprilo da ☰ → Memoria & Backup.";
    }
    let prov = "";
    let fileId = "";
    let nameHint = "";
    let mimeHint = "";
    const sepIdx = argomento.indexOf("|");
    if (sepIdx !== -1) {
      prov = argomento.slice(0, sepIdx).trim();
      fileId = argomento.slice(sepIdx + 1).trim();
    } else {
      const found = await cercaDocumentiCloud(argomento, undefined, 3);
      const first = found.documents[0];
      if (!first) return `Nessun documento cloud trovato corrispondente a '${argomento}'.`;
      prov = first.provider;
      fileId = first.id;
      nameHint = first.name;
      mimeHint = first.mime_type;
    }
    try {
      const res = await leggiDocumentoCloud(prov, fileId, nameHint, mimeHint, true);
      const provLabel = res.provider === "microsoft" ? "OneDrive" : "Google Drive";
      return res.summary
        ? `Documento ${res.name} (${provLabel}):\n${res.summary}`
        : `Testo estratto da ${res.name}:\n${res.content.slice(0, 1800)}`;
    } catch (err) {
      return err instanceof Error ? err.message : String(err);
    }
  }
  if (tipo === "DOMOTICA" && argomento) {
    try {
      const parsed = JSON.parse(argomento) as Record<string, unknown>;
      const devId = String(parsed.device_id || parsed.id || parsed.name || "").trim();
      const command = String(parsed.command || parsed.action || "toggle").trim();
      const res = await eseguiComandoSmartHome(devId, command, parsed.value, false);
      return res.message;
    } catch (err) {
      return err instanceof Error ? err.message : String(err);
    }
  }
  if (tipo === "DOMOTICA_SCENA" && argomento) {
    try {
      const res = await eseguiScenaSmartHome(argomento, false);
      return res.message;
    } catch (err) {
      return err instanceof Error ? err.message : String(err);
    }
  }
  return null;
}

// Connettori AI multi-provider (Gemini, OpenAI-compatible, Anthropic)

function ottieniRagionamentoRapido(): boolean {
  return Boolean(ottieniImpostazioni().ragionamento_rapido ?? true);
}

function supportsThinkingLevel(modelId: string): boolean {
  const low = modelId.toLowerCase();
  return low.startsWith("gemini-4-") || low.startsWith("gemini-3");
}

function buildGeminiConfig(modelId: string, systemInstruction: string, fastMode: boolean) {
  const config: Record<string, unknown> = { systemInstruction };
  if (supportsThinkingLevel(modelId) && !noThinkingConfigModels.has(modelId)) {
    config.thinkingConfig = {
      thinkingLevel: fastMode ? ThinkingLevel.LOW : ThinkingLevel.HIGH,
    };
  }
  return config;
}

async function chiamaGeminiModello(
  modello: string,
  systemInstruction: string,
  contents: ContentTurn[],
  fastMode: boolean,
): Promise<string> {
  const ai = createGeminiClient();
  try {
    const response = await ai.models.generateContent({
      model: modello,
      contents,
      config: buildGeminiConfig(modello, systemInstruction, fastMode),
    });
    return (response.text ?? "").trim();
  } catch (err: any) {
    const msg = err?.message || String(err);
    if (supportsThinkingLevel(modello) && !noThinkingConfigModels.has(modello) && (err?.status === 400 || msg.includes("400"))) {
      noThinkingConfigModels.add(modello);
      const retry = await ai.models.generateContent({
        model: modello,
        contents,
        config: { systemInstruction },
      });
      return (retry.text ?? "").trim();
    }
    throw err;
  }
}

async function* streamGeminiModello(
  modello: string,
  systemInstruction: string,
  contents: ContentTurn[],
  fastMode: boolean,
): AsyncGenerator<string> {
  const ai = createGeminiClient();
  let stream;
  try {
    stream = await ai.models.generateContentStream({
      model: modello,
      contents,
      config: buildGeminiConfig(modello, systemInstruction, fastMode),
    });
  } catch (err: any) {
    const msg = err?.message || String(err);
    if (supportsThinkingLevel(modello) && !noThinkingConfigModels.has(modello) && (err?.status === 400 || msg.includes("400"))) {
      noThinkingConfigModels.add(modello);
      stream = await ai.models.generateContentStream({
        model: modello,
        contents,
        config: { systemInstruction },
      });
    } else {
      throw err;
    }
  }

  for await (const chunk of stream) {
    const txt = chunk.text;
    if (txt) yield txt;
  }
}

function toOpenAiMessages(systemInstruction: string, contents: ContentTurn[]) {
  const messages: Array<{ role: string; content: string }> = [{ role: "system", content: systemInstruction }];
  for (const item of contents) {
    const role = item.role === "model" ? "assistant" : "user";
    const text = item.parts.map((p) => p.text).filter(Boolean).join("\n");
    if (text) messages.push({ role, content: text });
  }
  return messages;
}

async function chiamaOpenAiCompatible(
  baseUrl: string,
  apiKey: string,
  modelId: string,
  systemInstruction: string,
  contents: ContentTurn[],
): Promise<string> {
  const resp = await fetchJsonWithTimeout(
    `${baseUrl.replace(/\/$/, "")}/chat/completions`,
    {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        Authorization: `Bearer ${apiKey}`,
      },
      body: JSON.stringify({
        model: modelId,
        messages: toOpenAiMessages(systemInstruction, contents),
      }),
    },
    25000,
  );
  if (!resp.ok) {
    throw new Error(`[${resp.status}] ${resp.data?.error?.message || resp.text}`);
  }
  return String(resp.data?.choices?.[0]?.message?.content || "").trim();
}

async function* streamOpenAiCompatible(
  baseUrl: string,
  apiKey: string,
  modelId: string,
  systemInstruction: string,
  contents: ContentTurn[],
): AsyncGenerator<string> {
  const resp = await fetch(`${baseUrl.replace(/\/$/, "")}/chat/completions`, {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      Authorization: `Bearer ${apiKey}`,
    },
    body: JSON.stringify({
      model: modelId,
      messages: toOpenAiMessages(systemInstruction, contents),
      stream: true,
    }),
  });
  if (!resp.ok || !resp.body) {
    const errText = await resp.text();
    throw new Error(`[${resp.status}] ${errText}`);
  }

  const reader = resp.body.getReader();
  const decoder = new TextDecoder("utf-8");
  let buf = "";
  while (true) {
    const { done, value } = await reader.read();
    if (done) break;
    buf += decoder.decode(value, { stream: true });
    const lines = buf.split(/\r?\n/);
    buf = lines.pop() || "";
    for (const line of lines) {
      if (!line.startsWith("data:")) continue;
      const raw = line.slice(5).trim();
      if (!raw || raw === "[DONE]") continue;
      try {
        const obj = JSON.parse(raw);
        const delta = obj?.choices?.[0]?.delta?.content;
        if (delta) yield String(delta);
      } catch {
        // ignore partial JSON
      }
    }
  }
}

async function chiamaAnthropic(
  apiKey: string,
  modelId: string,
  systemInstruction: string,
  contents: ContentTurn[],
): Promise<string> {
  const messages = contents
    .map((item) => ({
      role: item.role === "model" ? "assistant" : "user",
      content: item.parts.map((p) => p.text).filter(Boolean).join("\n"),
    }))
    .filter((m) => m.content);

  const resp = await fetchJsonWithTimeout(
    "https://api.anthropic.com/v1/messages",
    {
      method: "POST",
      headers: {
        "x-api-key": apiKey,
        "anthropic-version": "2023-06-01",
        "Content-Type": "application/json",
      },
      body: JSON.stringify({
        model: modelId,
        max_tokens: 2048,
        system: systemInstruction,
        messages,
      }),
    },
    25000,
  );
  if (!resp.ok) {
    throw new Error(`[${resp.status}] ${resp.data?.error?.message || resp.text}`);
  }
  const blocks: Array<{ type: string; text?: string }> = resp.data?.content || [];
  return blocks
    .filter((b) => b.type === "text" && b.text)
    .map((b) => b.text)
    .join("")
    .trim();
}

async function* streamAnthropic(
  apiKey: string,
  modelId: string,
  systemInstruction: string,
  contents: ContentTurn[],
): AsyncGenerator<string> {
  const messages = contents
    .map((item) => ({
      role: item.role === "model" ? "assistant" : "user",
      content: item.parts.map((p) => p.text).filter(Boolean).join("\n"),
    }))
    .filter((m) => m.content);

  const resp = await fetch("https://api.anthropic.com/v1/messages", {
    method: "POST",
    headers: {
      "x-api-key": apiKey,
      "anthropic-version": "2023-06-01",
      "Content-Type": "application/json",
    },
    body: JSON.stringify({
      model: modelId,
      max_tokens: 2048,
      system: systemInstruction,
      messages,
      stream: true,
    }),
  });
  if (!resp.ok || !resp.body) {
    const errText = await resp.text();
    throw new Error(`[${resp.status}] ${errText}`);
  }

  const reader = resp.body.getReader();
  const decoder = new TextDecoder("utf-8");
  let buf = "";
  while (true) {
    const { done, value } = await reader.read();
    if (done) break;
    buf += decoder.decode(value, { stream: true });
    const lines = buf.split(/\r?\n/);
    buf = lines.pop() || "";
    for (const line of lines) {
      if (!line.startsWith("data:")) continue;
      const raw = line.slice(5).trim();
      if (!raw) continue;
      try {
        const obj = JSON.parse(raw);
        if (obj?.type === "content_block_delta" && obj?.delta?.text) {
          yield String(obj.delta.text);
        }
      } catch {
        // ignore
      }
    }
  }
}

async function chiamaAi(systemInstruction: string, contents: ContentTurn[]): Promise<string> {
  const [provider, modello] = await ottieniModelloAiAttivo();
  const fastMode = ottieniRagionamentoRapido();
  const gKey = ottieniGeminiApiKey();
  const grKey = ottieniGroqApiKey();
  const oaKey = ottieniOpenAiApiKey();
  const anKey = ottieniAnthropicApiKey();

  const tentativi: Array<[string, string]> = [[provider, modello]];
  if (provider === "gemini") {
    for (const fb of ["gemini-4-hydrogen", "gemini-3.1-flash-lite", "gemini-flash-latest"]) {
      if (!tentativi.some(([p, m]) => p === "gemini" && m === fb)) {
        tentativi.push(["gemini", fb]);
      }
    }
  }

  const runAttempt = async (prov: string, mod: string): Promise<string | null> => {
    if (prov === "gemini") {
      if (!chiaveValida(gKey)) return null;
      return chiamaGeminiModello(mod, systemInstruction, contents, fastMode);
    }
    if (prov === "groq") {
      if (!chiaveValida(grKey)) return null;
      return chiamaOpenAiCompatible("https://api.groq.com/openai/v1", grKey, mod, systemInstruction, contents);
    }
    if (prov === "openai") {
      if (!chiaveValida(oaKey)) return null;
      return chiamaOpenAiCompatible("https://api.openai.com/v1", oaKey, mod, systemInstruction, contents);
    }
    if (prov === "anthropic") {
      if (!chiaveValida(anKey)) return null;
      return chiamaAnthropic(anKey, mod, systemInstruction, contents);
    }
    return null;
  };

  let ultimoErrore = "Nessun provider AI disponibile";
  for (const [prov, mod] of tentativi) {
    try {
      const res = await runAttempt(prov, mod);
      if (res !== null) return res;
    } catch (err) {
      ultimoErrore = err instanceof Error ? err.message : String(err);
    }
  }

  throw new Error(ultimoErrore);
}

async function* streamAi(systemInstruction: string, contents: ContentTurn[]): AsyncGenerator<string> {
  const [provider, modello] = await ottieniModelloAiAttivo();
  const fastMode = ottieniRagionamentoRapido();
  const gKey = ottieniGeminiApiKey();
  const grKey = ottieniGroqApiKey();
  const oaKey = ottieniOpenAiApiKey();
  const anKey = ottieniAnthropicApiKey();

  const tentativi: Array<[string, string]> = [[provider, modello]];
  if (provider === "gemini") {
    for (const fb of ["gemini-4-hydrogen", "gemini-3.1-flash-lite", "gemini-flash-latest"]) {
      if (!tentativi.some(([p, m]) => p === "gemini" && m === fb)) {
        tentativi.push(["gemini", fb]);
      }
    }
  }

  const openStream = (prov: string, mod: string): AsyncGenerator<string> | null => {
    if (prov === "gemini" && chiaveValida(gKey)) {
      return streamGeminiModello(mod, systemInstruction, contents, fastMode);
    }
    if (prov === "groq" && chiaveValida(grKey)) {
      return streamOpenAiCompatible("https://api.groq.com/openai/v1", grKey, mod, systemInstruction, contents);
    }
    if (prov === "openai" && chiaveValida(oaKey)) {
      return streamOpenAiCompatible("https://api.openai.com/v1", oaKey, mod, systemInstruction, contents);
    }
    if (prov === "anthropic" && chiaveValida(anKey)) {
      return streamAnthropic(anKey, mod, systemInstruction, contents);
    }
    return null;
  };

  let ultimoErrore = "Nessun provider AI disponibile";
  for (const [prov, mod] of tentativi) {
    let emitted = false;
    try {
      const gen = openStream(prov, mod);
      if (!gen) continue;
      for await (const chunk of gen) {
        emitted = true;
        yield chunk;
      }
      if (emitted) return;
    } catch (err) {
      ultimoErrore = err instanceof Error ? err.message : String(err);
      if (emitted) throw err;
    }
  }

  throw new Error(ultimoErrore);
}

function formattaContestoMeteo(weatherContext: WeatherData | null | undefined): string {
  if (!weatherContext || !weatherContext.ok) {
    return "Località GPS non disponibile al momento.";
  }
  if (!weatherContext.gps && !weatherContext.manual) {
    return "Località GPS non ancora rilevata.";
  }
  const citta = weatherContext.citta || "Località attuale";
  const origine = weatherContext.gps ? "GPS" : "impostazione manuale";
  const righe = [
    `Località attuale (${origine}): ${citta}.`,
    `Meteo attuale: ${weatherContext.temp_c ?? "--"}°C (percepita ${weatherContext.feels_like_c ?? "--"}°C), ` +
      `${weatherContext.desc ?? "--"}, umidità ${weatherContext.humidity ?? "--"}%, ` +
      `vento ${weatherContext.wind_kmph ?? "--"} km/h.`,
  ];
  const forecast = weatherContext.forecast || [];
  if (forecast.length > 0) {
    const prev = forecast
      .slice(0, 3)
      .map(
        (d) =>
          `${d.date || ""}: ${d.desc || "--"} (${d.min_c ?? "--"}°/${d.max_c ?? "--"}°C, pioggia ${d.rain_chance ?? 0}%, vento ${d.wind_kmph ?? "--"} km/h)`,
      );
    righe.push(`Previsioni prossimi giorni: ${prev.join("; ")}`);
  }
  return righe.join("\n");
}

function formattaContestoDispositivoNode(device: DeviceProfile, stats: ReturnType<typeof ottieniStatoPc>): string {
  const osDesc = device.os_version ? `${device.os_name} (${device.os_version})` : device.os_name;
  const righe = [
    `Dispositivo in uso: ${device.device_label} [tipo: ${device.device_kind}].`,
    `Sistema Operativo: ${osDesc} · Architettura: ${device.arch}.`,
    `Hardware: CPU ${device.cpu_brand} (${device.cpu_cores} core) · CPU uso ${stats.cpu}% · RAM ${stats.ram_used_gb}/${Math.max(device.ram_total_gb, stats.ram_total_gb)} GB (${stats.ram_percent}%) · Disco libero ${device.disk_free_gb}/${Math.max(device.disk_total_gb, stats.disk_total_gb)} GB.`,
  ];
  const modelInfo = [device.manufacturer, device.host_name].filter(Boolean).join(" ");
  if (modelInfo) righe.push(`Modello / Host: ${modelInfo}.`);
  if (device.installed_apps.length > 0) {
    const preview = device.installed_apps.slice(0, 45).map((a) => a.name).join(", ");
    const extra = device.installed_apps_count > 45 ? ` (e altre ${device.installed_apps_count - 45})` : "";
    righe.push(`Applicazioni di sistema e installate (${device.installed_apps_count} totali): ${preview}${extra}.`);
  } else {
    righe.push("Applicazioni rilevate: elenco non ancora disponibile sul dispositivo.");
  }
  return righe.join("\n");
}

function buildSystemInstruction(
  memoria: MemoriaAtlas,
  weatherContext: WeatherData | null | undefined,
  smartHomeBlock = "",
): string {
  const nomeUtente = ottieniNomeUtente();
  const oraAttuale = formatDateTimeNow();
  const fattiTesto = memoria.fatti.length
    ? memoria.fatti
        .slice(-20)
        .map((f) => `- ${f.testo}`)
        .join("\n")
    : "Nessun fatto memorizzato al momento.";

  const istruzioneNome = nomeUtente
    ? `L'utente si chiama '${nomeUtente}'. Conosci il suo nome, ma NON pronunciare né scrivere mai il suo nome nelle risposte (nemmeno nei saluti), a meno che non te lo chieda esplicitamente.`
    : "Non conosci ancora il nome dell'utente. Se l'utente si presenta o dice come chiamarlo, rispondi chiamandolo con quel nome e aggiungi alla fine della risposta: [AZIONE:IMPOSTA_NOME:NomeUtente]";

  const contestoMeteo = formattaContestoMeteo(weatherContext);
  const device = ottieniProfiloDispositivo(false);
  const stats = ottieniStatoPc();
  const contestoDispositivo = formattaContestoDispositivoNode(device, stats);
  const cloud = ottieniStatoCloudSync();
  const wsParts: string[] = [];
  if (cloud.connected) {
    const gmailNote = cloud.google_gmail_enabled
      ? "Calendar, Tasks, Gmail e Drive"
      : "Calendar, Tasks e Drive (Gmail disattivato su Client ID pubblico Strada A)";
    wsParts.push(`Google CONNESSO (${cloud.google_email || "account collegato"}): ${gmailNote}`);
  }
  if (cloud.microsoft_connected) {
    wsParts.push(
      `Microsoft CONNESSO (${cloud.microsoft_email || "account collegato"}): Calendario Outlook, Microsoft To Do, Outlook Mail e OneDrive`,
    );
  }
  const statoWorkspace =
    wsParts.length > 0
      ? wsParts.join("\n")
      : "Workspace Cloud: NON CONNESSO (se l'utente chiede calendario, attività o email, invitalo ad aprire ☰ → Memoria & Backup e premere Accedi con Google o Accedi con Microsoft).";
  const bloccoAbitudini = costruisciBloccoAbitudiniPromptNode();
  const sezioneAbitudini = bloccoAbitudini
    ? `ABITUDINI E CONTESTO PROATTIVO UTENTE (appresi localmente sul dispositivo):\n${bloccoAbitudini}\n\n`
    : "";
  const allowedDirs = ottieniCartelleFileAutorizzateNode();
  const cartelleAutorizzate = allowedDirs.length
    ? allowedDirs.slice(0, 5).join(", ")
    : "Nessuna cartella locale autorizzata.";
  const sezioneDomotica = smartHomeBlock.trim() ? `${smartHomeBlock.trim()}\n\n` : "";

  return (
    `Sei ATLAS, un assistente personale AI elegante, brillante e preciso. ` +
    `Parli sempre in italiano con tono chiaro, sicuro, leggermente ironico ma sempre utile. ` +
    `${istruzioneNome} Data e ora attuali: ${oraAttuale}.\n\n` +
    `DISPOSITIVO E SISTEMA ATTUALE:\n${contestoDispositivo}\n` +
    `Cartelle locali autorizzate per file/documenti: ${cartelleAutorizzate}\n\n` +
    `POSIZIONE E METEO LOCALE:\n${contestoMeteo}\n\n` +
    `INTEGRAZIONI WORKSPACE:\n${statoWorkspace}\n\n` +
    `${sezioneDomotica}` +
    `${sezioneAbitudini}` +
    `MEMORIA A LUNGO TERMINE (appunti della chat corrente):\n${fattiTesto}\n\n` +
    `REGOLE DI RAGIONAMENTO:\n` +
    `- Rispondi in modo chiaro e naturale (2-4 frasi per risposte vocali, senza markdown pesante come ** o #).\n` +
    `- Se l'utente chiede su che dispositivo stai girando, hardware, CPU, RAM, OS o quali app sono installate, usa direttamente i dati in DISPOSITIVO E SISTEMA ATTUALE.\n` +
    `- Se l'utente chiede che tempo fa o le previsioni senza specificare una città: se in POSIZIONE E METEO LOCALE hai i dati della località attuale, usali direttamente per rispondere; se invece la località GPS non è disponibile, chiedi gentilmente di quale località desidera le previsioni.\n` +
    `- Se la domanda richiede altre informazioni aggiornate, notizie, meteo di una città diversa o dati reali dal web che non conosci con certezza, rispondi SOLO con: [RICERCA:query ottimizzata per Google/DuckDuckGo]\n` +
    `- Se l'utente ti chiede di ricordare qualcosa di personale, preferenze o appunti, aggiungi alla fine: [AZIONE:MEMORIZZA:fatto sintetico]\n` +
    `- Se l'utente chiede di aprire un'applicazione di sistema o installata o eseguire un comando sul dispositivo, aggiungi alla fine uno di questi tag:\n` +
    `  [AZIONE:APRI_APP:nome] (usa il nome esatto dall'elenco applicazioni se presente)\n` +
    `  [AZIONE:APRI_URL:https://...]\n` +
    `  [AZIONE:STATO_PC]\n` +
    `  [AZIONE:INFO_SISTEMA]\n` +
    `  [AZIONE:METEO:citta]\n` +
    `  [AZIONE:MEDIA:play_pause|next|prev|stop|mute] oppure [AZIONE:VOLUME:up|down|mute|0-100]\n` +
    `  [AZIONE:LUMINOSITA:10-100]\n` +
    `  [AZIONE:SCREENSHOT] (oppure [AZIONE:SCREENSHOT:analizza ...] se l'utente chiede di descrivere o analizzare lo schermo)\n` +
    `  [AZIONE:FILE_CERCA:testo_o_nome] (cerca solo nelle cartelle locali autorizzate)\n` +
    `  [AZIONE:FILE_LEGGI:percorso_completo_file] (legge e riassume un file di testo autorizzato)\n` +
    `- Azioni locali con CONFERMA ESPLICITA obbligatoria in chat (usare SOLO se richieste dall'utente):\n` +
    `  [AZIONE:SISTEMA_BLOCCA]\n` +
    `  [AZIONE:SISTEMA_SOSPENDI]\n` +
    `  [AZIONE:FILE_RINOMINA:{"path":"...","new_name":"nuovo_nome.ext"}]\n` +
    `  [AZIONE:FILE_SPOSTA:{"path":"...","destination_dir":"cartella_autorizzata"}]\n` +
    `- Se l'utente chiede di consultare Calendario, Attività/To Do, Email o Documenti su Google Drive / OneDrive (sola lettura), aggiungi alla fine:\n` +
    `  [AZIONE:CALENDARIO_LISTA]\n` +
    `  [AZIONE:ATTIVITA_LISTA]\n` +
    `  [AZIONE:MAIL_LISTA:query] (accetta anche [AZIONE:GMAIL_LISTA:query])\n` +
    `  [AZIONE:CLOUD_CERCA:query] (cerca documenti su Google Drive e OneDrive; query vuota per i recenti)\n` +
    `  [AZIONE:CLOUD_LEGGI:nome_documento_o_provider|id] (legge e riassume al volo un documento su Google Drive o OneDrive)\n` +
    `- Se l'utente chiede di CREARE/MODIFICARE un evento su Calendario, AGGIUNGERE/COMPLETARE un'attività o SCRIVERE una bozza email (richiede sempre conferma esplicita in chat; puoi includere "provider":"google"|"microsoft" se specificato), descrivi brevemente cosa stai per preparare e aggiungi alla fine uno di questi tag JSON validi:\n` +
    `  [AZIONE:CALENDARIO_CREA:{"summary":"Titolo","start":"YYYY-MM-DDTHH:MM:SS+01:00","end":"YYYY-MM-DDTHH:MM:SS+01:00","location":"","description":""}]\n` +
    `  [AZIONE:CALENDARIO_MODIFICA:{"event_id":"id","summary":"Titolo","start":"...","end":"...","location":""}]\n` +
    `  [AZIONE:ATTIVITA_CREA:{"title":"Titolo","notes":"","due":"YYYY-MM-DD"}]\n` +
    `  [AZIONE:ATTIVITA_COMPLETA:{"task_id":"id","title":"Titolo"}]\n` +
    `  [AZIONE:MAIL_BOZZA:{"to":"email@esempio.com","subject":"Oggetto","body":"Testo bozza"}]\n` +
    `- Se l'utente chiede di controllare luci, prese, termostati, tapparelle, serrature, allarmi o scene di casa (per serrature/allarmi o \`unlock\`/\`disarm\` parte sempre conferma in chat), aggiungi alla fine:\n` +
    `  [AZIONE:DOMOTICA:{"device_id":"id_o_nome","command":"turn_on|turn_off|toggle|set_brightness|set_temperature|open|close|lock|unlock|arm|disarm","value":null}]\n` +
    `  [AZIONE:DOMOTICA_SCENA:nome_o_id_scena]\n`
  );
}

function hasAnyProviderKey(): boolean {
  return (
    chiaveValida(ottieniGeminiApiKey()) ||
    chiaveValida(ottieniGroqApiKey()) ||
    chiaveValida(ottieniOpenAiApiKey()) ||
    chiaveValida(ottieniAnthropicApiKey())
  );
}

/** Elabora un messaggio utente in modalità sincrona con ricerca web e azioni locali opzionali. */
export async function ragionaERispondi(messaggioUtente: string, weatherContext?: WeatherData | null) {
  if (!hasAnyProviderKey()) {
    return {
      risposta:
        "Non risulta configurata nessuna API Key. Apri il menu ☰ → Chiavi per inserire e salvare la tua chiave Google Gemini (o di un altro provider).",
      fonti: [] as FonteWeb[],
      azione: null as string | null,
      nome_utente: ottieniNomeUtente(),
    };
  }

  registraInterazioneAbitudiniNode(messaggioUtente);
  const memoria = caricaMemoria();
  const shBlock = costruisciBloccoPromptSmartHome(await ottieniStatoSmartHome());
  const istruzioniSistema = buildSystemInstruction(memoria, weatherContext, shBlock);
  const contents: ContentTurn[] = memoria.conversazione.slice(-14).map((msg) => ({
    role: msg.role,
    parts: [{ text: msg.text }],
  }));
  contents.push({ role: "user", parts: [{ text: messaggioUtente }] });

  let fonti: FonteWeb[] = [];
  let azioneEseguita: string | null = null;

  try {
    const primaRisposta = await chiamaAi(istruzioniSistema, contents);
    let rispostaFinale = primaRisposta;

    const matchRicerca = primaRisposta.match(/\[RICERCA:([^\]]+)\]/i);
    if (matchRicerca) {
      const query = matchRicerca[1].trim();
      const risultatiWeb = await cercaOnline(query);
      fonti = risultatiWeb.filter((r) => r.url).map((r) => ({ title: r.title, url: r.url }));
      const contestoWeb = risultatiWeb.length
        ? risultatiWeb.map((r) => `- ${r.title}: ${r.snippet} (Fonte: ${r.url})`).join("\n")
        : "Nessun risultato trovato online.";

      contents.push({ role: "model", parts: [{ text: primaRisposta }] });
      contents.push({
        role: "user",
        parts: [
          {
            text:
              `Ecco i risultati della ricerca online per '${query}':\n${contestoWeb}\n\n` +
              `Ora rispondi all'utente sintetizzando questi dati in stile ATLAS, senza usare il tag [RICERCA:...].`,
          },
        ],
      });
      rispostaFinale = await chiamaAi(istruzioniSistema, contents);
    }

    const matchAzione = rispostaFinale.match(/\[AZIONE:([^\]]+)\]/i);
    let testoPulito = rispostaFinale
      .replace(/\[AZIONE:[^\]]+\]/gi, "")
      .replace(/\[RICERCA:[^\]]+\]/gi, "")
      .trim();

    let pendingAction: PendingActionNode | null = null;
    if (matchAzione) {
      azioneEseguita = matchAzione[1];
      const colon = azioneEseguita.indexOf(":");
      const actType = (colon === -1 ? azioneEseguita : azioneEseguita.slice(0, colon)).trim().toUpperCase();
      const actArg = colon === -1 ? "" : azioneEseguita.slice(colon + 1).trim();
      const maybePending =
        parsePendingWorkspaceActionNode(actType, actArg) ||
        parsePendingDeviceActionNode(actType, actArg) ||
        (actType === "DOMOTICA" ? parsePendingSmartHomeActionNode(actArg) : null);
      if (maybePending) {
        pendingAction = maybePending;
      } else {
        const esito = await eseguiAzione(azioneEseguita);
        if (esito) {
          testoPulito = `${testoPulito}\n${esito}`.trim();
        }
      }
    }

    const memAgg = caricaMemoria();
    const oraMsg = formatTimeNow();
    memAgg.conversazione.push({ role: "user", text: messaggioUtente, time: oraMsg });
    memAgg.conversazione.push({ role: "model", text: testoPulito, time: oraMsg });
    memAgg.conversazione = memAgg.conversazione.slice(-60);
    touchActiveSessionNode(memAgg);
    syncActiveSavedChatNode(memAgg);
    salvaMemoria(memAgg);

    return {
      risposta: testoPulito,
      fonti,
      azione: azioneEseguita,
      pending_action: pendingAction,
      nome_utente: ottieniNomeUtente(),
    };
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    registraNotifica("error", "AI Chat", msg);
    return {
      risposta: `Mi dispiace, si è verificato un errore nei sistemi: ${msg}`,
      fonti: [] as FonteWeb[],
      azione: null as string | null,
      nome_utente: ottieniNomeUtente(),
    };
  }
}

function safeVisibleLen(buf: string, checkRicerca = true): number {
  const stripped = buf.trimStart();
  if (checkRicerca) {
    const up = stripped.toUpperCase();
    if (up.length < 10 && "[RICERCA:".startsWith(up)) return 0;
    if (up.startsWith("[RICERCA:")) return 0;
  }
  const idx = buf.lastIndexOf("[");
  if (idx !== -1 && !buf.slice(idx).includes("]")) {
    const tail = buf.slice(idx).toUpperCase();
    if (
      "[AZIONE:".startsWith(tail) ||
      tail.startsWith("[AZIONE:") ||
      "[RICERCA:".startsWith(tail) ||
      tail.startsWith("[RICERCA:")
    ) {
      return idx;
    }
  }
  return buf.length;
}

/** Generatore asincrono SSE: emette delta testuali filtrando i tag `[RICERCA:...]` e `[AZIONE:...]`. */
export async function* ragionaERispondiStream(messaggioUtente: string, weatherContext?: WeatherData | null) {
  if (!hasAnyProviderKey()) {
    yield {
      type: "done",
      risposta:
        "Non risulta configurata nessuna API Key. Apri il menu ☰ → Chiavi per inserire e salvare la tua chiave Google Gemini (o di un altro provider).",
      fonti: [] as FonteWeb[],
      azione: null as string | null,
      nome_utente: ottieniNomeUtente(),
    };
    return;
  }

  registraInterazioneAbitudiniNode(messaggioUtente);
  const memoria = caricaMemoria();
  const shBlock = costruisciBloccoPromptSmartHome(await ottieniStatoSmartHome());
  const istruzioniSistema = buildSystemInstruction(memoria, weatherContext, shBlock);
  const contents: ContentTurn[] = memoria.conversazione.slice(-14).map((msg) => ({
    role: msg.role,
    parts: [{ text: msg.text }],
  }));
  contents.push({ role: "user", parts: [{ text: messaggioUtente }] });

  let fonti: FonteWeb[] = [];
  let azioneEseguita: string | null = null;

  try {
    let rawBuf = "";
    let emittedLen = 0;
    let isSearch = false;

    for await (const chunk of streamAi(istruzioniSistema, contents)) {
      rawBuf += chunk;
      if (!isSearch && rawBuf.trimStart().toUpperCase().startsWith("[RICERCA:")) {
        isSearch = true;
      }
      if (isSearch) continue;
      const cleanNow = rawBuf.replace(/\[AZIONE:[^\]]*\]/gi, "");
      const safeEnd = safeVisibleLen(cleanNow, true);
      if (safeEnd > emittedLen) {
        const delta = cleanNow.slice(emittedLen, safeEnd);
        emittedLen = safeEnd;
        if (delta) yield { type: "delta", text: delta };
      }
    }

    const matchRicerca = rawBuf.match(/\[RICERCA:([^\]]+)\]/i);
    if (matchRicerca) {
      const query = matchRicerca[1].trim();
      yield { type: "status", text: "Ricerca sul web in corso..." };
      const risultatiWeb = await cercaOnline(query);
      fonti = risultatiWeb.filter((r) => r.url).map((r) => ({ title: r.title, url: r.url }));
      const contestoWeb = risultatiWeb.length
        ? risultatiWeb.map((r) => `- ${r.title}: ${r.snippet} (Fonte: ${r.url})`).join("\n")
        : "Nessun risultato trovato online.";

      contents.push({ role: "model", parts: [{ text: rawBuf }] });
      contents.push({
        role: "user",
        parts: [
          {
            text:
              `Ecco i risultati della ricerca online per '${query}':\n${contestoWeb}\n\n` +
              `Ora rispondi all'utente sintetizzando questi dati in stile ATLAS, senza usare il tag [RICERCA:...].`,
          },
        ],
      });

      rawBuf = "";
      emittedLen = 0;
      yield { type: "status", text: "Sintesi della risposta..." };
      for await (const chunk of streamAi(istruzioniSistema, contents)) {
        rawBuf += chunk;
        const cleanNow = rawBuf.replace(/\[AZIONE:[^\]]*\]/gi, "").replace(/\[RICERCA:[^\]]*\]/gi, "");
        const safeEnd = safeVisibleLen(cleanNow, false);
        if (safeEnd > emittedLen) {
          const delta = cleanNow.slice(emittedLen, safeEnd);
          emittedLen = safeEnd;
          if (delta) yield { type: "delta", text: delta };
        }
      }
    }

    const matchAzione = rawBuf.match(/\[AZIONE:([^\]]+)\]/i);
    let testoPulito = rawBuf
      .replace(/\[AZIONE:[^\]]+\]/gi, "")
      .replace(/\[RICERCA:[^\]]+\]/gi, "")
      .trim();

    let pendingAction: PendingActionNode | null = null;
    if (matchAzione) {
      azioneEseguita = matchAzione[1];
      const colon = azioneEseguita.indexOf(":");
      const actType = (colon === -1 ? azioneEseguita : azioneEseguita.slice(0, colon)).trim().toUpperCase();
      const actArg = colon === -1 ? "" : azioneEseguita.slice(colon + 1).trim();
      const maybePending =
        parsePendingWorkspaceActionNode(actType, actArg) ||
        parsePendingDeviceActionNode(actType, actArg) ||
        (actType === "DOMOTICA" ? parsePendingSmartHomeActionNode(actArg) : null);
      if (maybePending) {
        pendingAction = maybePending;
      } else {
        const esito = await eseguiAzione(azioneEseguita);
        if (esito) {
          testoPulito = `${testoPulito}\n${esito}`.trim();
        }
      }
    }

    const memAgg = caricaMemoria();
    const oraMsg = formatTimeNow();
    memAgg.conversazione.push({ role: "user", text: messaggioUtente, time: oraMsg });
    memAgg.conversazione.push({ role: "model", text: testoPulito, time: oraMsg });
    memAgg.conversazione = memAgg.conversazione.slice(-60);
    touchActiveSessionNode(memAgg);
    syncActiveSavedChatNode(memAgg);
    salvaMemoria(memAgg);

    yield {
      type: "done",
      risposta: testoPulito,
      fonti,
      azione: azioneEseguita,
      pending_action: pendingAction,
      nome_utente: ottieniNomeUtente(),
    };
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    registraNotifica("error", "AI Stream", msg);
    yield {
      type: "done",
      risposta: `Mi dispiace, si è verificato un errore nei sistemi: ${msg}`,
      fonti: [] as FonteWeb[],
      azione: null as string | null,
      nome_utente: ottieniNomeUtente(),
    };
  }
}

// ============================================================================
// 11. Sintesi Vocale Gemini TTS & Reset Cache
// ============================================================================

function normalizeVoiceId(voiceId: string): string {
  const trimmed = (voiceId || "").trim();
  if (VOCI_GEMINI.some((v) => v.id === trimmed)) return trimmed;
  if (trimmed in LEGACY_VOICE_MAP) return LEGACY_VOICE_MAP[trimmed];
  return VOCE_ATLAS;
}

export function ottieniVociDisponibili() {
  return VOCI_GEMINI.map((v) => ({ id: v.id, label: v.label }));
}

export function ottieniVoceCorrente(): string {
  return normalizeVoiceId(ottieniImpostazioni().voce || VOCE_ATLAS);
}

export function impostaVoceCorrente(voceId: string): string {
  const normalized = normalizeVoiceId(voceId);
  aggiornaImpostazioni({ voce: normalized });
  return normalized;
}

/** Sintetizza in audio WAV il testo richiesto tramite Gemini TTS (`gemini-3.8-flash-lite-tts`). */
export async function generaAudio(testo: string, voce?: string | null): Promise<{ audio: Buffer; mimetype: string }> {
  if (!chiaveValida(ottieniGeminiApiKey())) {
    throw new Error("Chiave Google Gemini non configurata: impostala da menu ☰ → Chiavi.");
  }

  const voiceId = normalizeVoiceId(voce || ottieniVoceCorrente());
  const voiceMeta = VOCI_GEMINI.find((v) => v.id === voiceId) || VOCI_GEMINI[0];
  const ai = createGeminiClient();

  const response = await ai.models.generateContent({
    model: "gemini-3.8-flash-lite-tts",
    contents: [
      {
        role: "user",
        parts: [
          {
            text: testo,
            speechMetadata: {
              style: voiceMeta.style,
            },
          } as any,
        ],
      },
    ],
    config: {
      responseModalities: ["AUDIO"],
      speechConfig: {
        voiceConfig: {
          prebuiltVoiceConfig: {
            voiceName: voiceId,
          },
        },
      },
    },
  });

  const base64Audio = response.candidates?.[0]?.content?.parts?.[0]?.inlineData?.data;
  if (!base64Audio) {
    throw new Error("Nessun dato audio restituito dal modello TTS.");
  }

  return {
    audio: Buffer.from(base64Audio, "base64"),
    mimetype: "audio/wav",
  };
}

/** Azzera le cache dei cataloghi modelli per forzare una nuova interrogazione ai provider. */
export function resetCaches(): void {
  modelliGeminiCache = { key: "", ts: 0, data: null };
  multiModelliCache = { sig: "", ts: 0, data: null };
  multiSyncInFlight = null;
  aiOnlineVerificato = false;
  ultimoStatoAiOnline = false;
  apiKeysOfflineDismissed = false;
}

/** Restituisce stato dello storage SQLite condiviso e del Vault cifrato. */
export function ottieniStatoStorage() {
  const mem = caricaMemoria();
  const vault = loadVaultSecretsNode();
  const protectedKeysCount = [
    vault.gemini_api_key,
    vault.groq_api_key,
    vault.openai_api_key,
    vault.anthropic_api_key,
  ].filter((k) => chiaveValida(k)).length;

  let migratedFromJson = false;
  let schemaVersion = 1;
  try {
    withSqliteDbNode((db) => {
      migratedFromJson = readMetaFlagNode(db, "migrated_from_json") === "1";
      const v = Number(readMetaFlagNode(db, "schema_version") || "1");
      if (Number.isFinite(v) && v > 0) schemaVersion = v;
    });
  } catch { }

  return {
    engine: "SQLite (WAL + FTS5)",
    db_file: "atlas.db",
    vault_backend: "Vault condiviso AES-256-GCM",
    encrypted_vault: fs.existsSync(FILE_VAULT) || protectedKeysCount > 0,
    migrated_from_json: migratedFromJson,
    facts_count: mem.fatti.length,
    saved_chats_count: mem.chat_salvate.length,
    protected_keys_count: protectedKeysCount,
    schema_version: schemaVersion,
  };
}

/** Cerca annotazioni e chat salvate tramite indice FTS5 condiviso su SQLite. */
export function cercaInMemoria(query: string, limit = 20) {
  const q = query.trim();
  const maxHits = Math.max(1, Math.min(50, limit));
  if (!q) return { query: q, hits: [] };

  ensureSqliteInitializedNode();
  const hits: Array<{ kind: string; id: string; title: string; snippet: string; date: string }> = [];
  const ftsQuery = q
    .split(/\s+/)
    .map((t) => t.replace(/["'`*]/g, "").trim())
    .filter(Boolean)
    .map((t) => `"${t}"*`)
    .join(" ");

  try {
    withSqliteDbNode((db) => {
      if (ftsQuery) {
        try {
          const factRows = db
            .prepare(
              "SELECT f.id, f.data, f.testo FROM fatti_fts JOIN fatti f ON CAST(fatti_fts.fatto_id AS INTEGER) = f.id WHERE fatti_fts MATCH ? LIMIT ?",
            )
            .all(ftsQuery, maxHits) as Array<{ id: number; data: string; testo: string }>;
          for (const r of factRows) {
            hits.push({
              kind: "fact",
              id: String(r.id),
              title: "Appunto",
              snippet: String(r.testo || "").slice(0, 140),
              date: String(r.data || ""),
            });
          }

          if (hits.length < maxHits) {
            const rem = maxHits - hits.length;
            const chatRows = db
              .prepare(
                "SELECT c.id, c.titolo, COALESCE(NULLIF(c.aggiornata_il, ''), c.creata_il) AS dt, f.contenuto FROM chat_fts f JOIN chat_salvate c ON f.chat_id = c.id WHERE chat_fts MATCH ? LIMIT ?",
              )
              .all(ftsQuery, rem) as Array<{
              id: string;
              titolo: string;
              dt: string;
              contenuto: string;
            }>;
            for (const c of chatRows) {
              hits.push({
                kind: "chat",
                id: String(c.id),
                title: String(c.titolo || ""),
                snippet: String(c.contenuto || "").slice(0, 140),
                date: String(c.dt || ""),
              });
            }
          }
          return;
        } catch {
          hits.length = 0;
        }
      }

      const like = `%${q}%`;
      const factRows = db
        .prepare("SELECT id, data, testo FROM fatti WHERE testo LIKE ? ORDER BY id DESC LIMIT ?")
        .all(like, maxHits) as Array<{ id: number; data: string; testo: string }>;
      for (const r of factRows) {
        hits.push({
          kind: "fact",
          id: String(r.id),
          title: "Appunto",
          snippet: String(r.testo || "").slice(0, 140),
          date: String(r.data || ""),
        });
      }
      if (hits.length < maxHits) {
        const rem = maxHits - hits.length;
        const chatRows = db
          .prepare(
            "SELECT id, titolo, COALESCE(NULLIF(aggiornata_il, ''), creata_il) AS dt, messaggi_json FROM chat_salvate WHERE titolo LIKE ? OR messaggi_json LIKE ? ORDER BY aggiornata_il DESC LIMIT ?",
          )
          .all(like, like, rem) as Array<{
          id: string;
          titolo: string;
          dt: string;
          messaggi_json: string;
        }>;
        for (const c of chatRows) {
          hits.push({
            kind: "chat",
            id: String(c.id),
            title: String(c.titolo || ""),
            snippet: String(c.messaggi_json || "").slice(0, 140),
            date: String(c.dt || ""),
          });
        }
      }
    });
    return { query: q, hits };
  } catch {
    return { query: q, hits };
  }
}

function buildSessionPreviewNode(messaggi: MessaggioChat[], appunti: FattoMemoria[]): string {
  const lastMsg = [...(messaggi || [])].reverse().find((m) => String(m.text || "").trim());
  const raw = lastMsg?.text
    || [...(appunti || [])].reverse().find((a) => String(a.testo || "").trim())?.testo
    || "";
  const compact = String(raw).replace(/\s+/g, " ").trim();
  if (compact.length <= 120) return compact;
  return `${compact.slice(0, 120).trimEnd()}...`;
}

function handoffTokenNode(sessionId: string, updatedAt: string): string {
  return `${String(sessionId || "").trim()}::${String(updatedAt || "").trim()}`;
}

/** Costruisce lo snapshot della sessione locale attiva, se contiene messaggi o appunti. */
export function buildLocalActiveSessionNode(): ActiveSessionSnapshotNode | null {
  const mem = caricaMemoria();
  if (!mem.conversazione.length && !mem.fatti.length) return null;
  const prof = ottieniProfiloDispositivo(false);
  const existing = mem.chat_attiva_id
    ? mem.chat_salvate.find((c) => c.id === mem.chat_attiva_id)
    : undefined;
  const title = (existing?.titolo || "").trim() || titoloFallback(mem.conversazione, mem.fatti);
  const updatedAt = (mem.session_updated_at || "").trim() || new Date().toISOString();
  return {
    session_id: (mem.session_id || "").trim() || crypto.randomUUID(),
    chat_id: mem.chat_attiva_id || null,
    title,
    updated_at: updatedAt,
    device_id: getOrCreateDeviceIdNode(),
    device_kind: prof.device_kind || "desktop",
    device_label: prof.device_label || "Questo dispositivo",
    preview: buildSessionPreviewNode(mem.conversazione, mem.fatti),
    messages_count: mem.conversazione.length,
    notes_count: mem.fatti.length,
    conversazione: mem.conversazione,
    appunti: mem.fatti,
  };
}

/** Esporta annotazioni, chat e impostazioni (più chiavi se protette da passphrase) in `.atlasbak`. */
export function esportaBackupAtlas(
  passphrase?: string | null,
  includeKeys = false,
  explicitActiveSession?: ActiveSessionSnapshotNode | null,
) {
  const pass = (passphrase || "").trim();
  if (includeKeys && pass.length < 8) {
    throw new Error("Per includere le chiavi API è obbligatoria una passphrase di almeno 8 caratteri.");
  }
  if (pass && pass.length < 8) {
    throw new Error("La passphrase deve contenere almeno 8 caratteri.");
  }

  const mem = caricaMemoria();
  const cleanImp = sanitizeMemoriaForJson(mem).impostazioni;
  const activeSession =
    explicitActiveSession === undefined ? buildLocalActiveSessionNode() : explicitActiveSession;
  const payload: Record<string, unknown> = {
    version: 1,
    exported_at: new Date().toISOString(),
    fatti: mem.fatti,
    chat_salvate: mem.chat_salvate,
    impostazioni: cleanImp,
    deleted_chats: loadTombstoneMapNode(META_DELETED_CHATS_NODE),
    deleted_facts: loadTombstoneMapNode(META_DELETED_FACTS_NODE),
  };
  if (activeSession) {
    payload.active_session = activeSession;
  }

  if (includeKeys) {
    const vault = loadVaultSecretsNode();
    payload.chiavi = {
      gemini_api_key: vault.gemini_api_key,
      groq_api_key: vault.groq_api_key,
      openai_api_key: vault.openai_api_key,
      anthropic_api_key: vault.anthropic_api_key,
    };
  }

  let envelope: Record<string, unknown>;
  if (pass) {
    const salt = crypto.randomBytes(16);
    const derived = crypto.pbkdf2Sync(pass, salt, BACKUP_KDF_ITERATIONS, 32, "sha256");
    const { nonce_b64, ciphertext_b64 } = encryptAesGcmNode(
      derived,
      Buffer.from(JSON.stringify(payload), "utf-8"),
    );
    envelope = {
      format: "atlas-backup",
      version: 1,
      created_at: new Date().toISOString(),
      encrypted: true,
      kdf: "pbkdf2-sha256",
      iterations: BACKUP_KDF_ITERATIONS,
      salt_b64: salt.toString("base64"),
      nonce_b64,
      includes_keys: includeKeys,
      ciphertext_b64,
    };
  } else {
    envelope = {
      format: "atlas-backup",
      version: 1,
      created_at: new Date().toISOString(),
      encrypted: false,
      includes_keys: false,
      payload,
    };
  }

  const dateTag = new Date().toISOString().slice(0, 10);
  return {
    ok: true,
    filename: `atlas-backup-${dateTag}.atlasbak`,
    content: JSON.stringify(envelope, null, 2),
    encrypted: Boolean(pass),
    includes_keys: includeKeys,
  };
}

/** Ripristina un backup `.atlasbak` con supporto tombstones ed estrazione `active_session` remota. */
export function importaBackupAtlasWithSession(
  rawContent: string,
  passphrase?: string | null,
  mode = "merge",
  fromCloudSync = false,
): {
  ok: boolean;
  mode: string;
  facts_imported: number;
  chats_imported: number;
  keys_imported: number;
  active_session: ActiveSessionSnapshotNode | null;
} {
  const trimmed = (rawContent || "").trim();
  if (!trimmed) {
    throw new Error("Il file di backup è vuoto.");
  }
  let rawVal: Record<string, unknown>;
  try {
    rawVal = JSON.parse(trimmed) as Record<string, unknown>;
  } catch {
    throw new Error("Il file selezionato non è un backup JSON/.atlasbak valido.");
  }

  let payload: Record<string, unknown>;
  if (rawVal.format === "atlas-backup") {
    if (rawVal.encrypted) {
      const pass = (passphrase || "").trim();
      if (!pass) {
        throw new Error("Questo backup è cifrato: inserisci la passphrase per ripristinarlo.");
      }
      const saltB64 = String(rawVal.salt_b64 || "");
      const nonceB64 = String(rawVal.nonce_b64 || "");
      const ctB64 = String(rawVal.ciphertext_b64 || "");
      const iters = Math.max(10_000, Math.min(2_000_000, Number(rawVal.iterations || BACKUP_KDF_ITERATIONS)));
      const salt = Buffer.from(saltB64, "base64");
      const derived = crypto.pbkdf2Sync(pass, salt, iters, 32, "sha256");
      try {
        const plain = decryptAesGcmNode(derived, nonceB64, ctB64);
        payload = JSON.parse(plain.toString("utf-8")) as Record<string, unknown>;
      } catch {
        throw new Error("Decifratura fallita: passphrase errata o file corrotto.");
      }
    } else {
      payload = (rawVal.payload || {}) as Record<string, unknown>;
    }
  } else {
    payload = rawVal;
  }

  const normMode = mode.trim().toLowerCase() === "replace" ? "replace" : "merge";
  const incomingFacts = Array.isArray(payload.fatti) ? (payload.fatti as FattoMemoria[]) : [];
  const incomingChats = Array.isArray(payload.chat_salvate) ? (payload.chat_salvate as ChatSalvata[]) : [];
  const incomingKeys = payload.chiavi && typeof payload.chiavi === "object"
    ? (payload.chiavi as Record<string, unknown>)
    : null;
  const incomingDeletedChats: Record<string, string> =
    payload.deleted_chats && typeof payload.deleted_chats === "object" && !Array.isArray(payload.deleted_chats)
      ? Object.fromEntries(
          Object.entries(payload.deleted_chats as Record<string, unknown>)
            .filter(([k, v]) => k.trim() && typeof v === "string")
            .map(([k, v]) => [k.trim(), String(v).trim()]),
        )
      : {};
  const incomingDeletedFacts: Record<string, string> =
    payload.deleted_facts && typeof payload.deleted_facts === "object" && !Array.isArray(payload.deleted_facts)
      ? Object.fromEntries(
          Object.entries(payload.deleted_facts as Record<string, unknown>)
            .filter(([k, v]) => k.trim() && typeof v === "string")
            .map(([k, v]) => [k.trim().toLowerCase(), String(v).trim()]),
        )
      : {};
  const rawSess = payload.active_session && typeof payload.active_session === "object"
    ? (payload.active_session as ActiveSessionSnapshotNode)
    : null;
  const incomingSession: ActiveSessionSnapshotNode | null =
    rawSess && typeof rawSess.session_id === "string" && rawSess.session_id.trim()
      ? {
          session_id: String(rawSess.session_id || "").trim(),
          chat_id: typeof rawSess.chat_id === "string" ? rawSess.chat_id : null,
          title: String(rawSess.title || ""),
          updated_at: String(rawSess.updated_at || ""),
          device_id: String(rawSess.device_id || ""),
          device_kind: String(rawSess.device_kind || "desktop"),
          device_label: String(rawSess.device_label || "Altro dispositivo"),
          preview: String(rawSess.preview || ""),
          messages_count: Number(rawSess.messages_count || 0),
          notes_count: Number(rawSess.notes_count || 0),
          conversazione: Array.isArray(rawSess.conversazione) ? rawSess.conversazione : [],
          appunti: Array.isArray(rawSess.appunti) ? rawSess.appunti : [],
        }
      : null;

  const mem = caricaMemoria();
  let factsImported = 0;
  let chatsImported = 0;
  let keysImported = 0;

  if (normMode === "replace") {
    mem.fatti = incomingFacts.map((f, idx) => ({ ...f, id: idx + 1 }));
    factsImported = mem.fatti.length;
    mem.chat_salvate = incomingChats;
    chatsImported = mem.chat_salvate.length;
    mem.conversazione = [];
    mem.chat_attiva_id = null;
  } else {
    const mergedDeletedChats = loadTombstoneMapNode(META_DELETED_CHATS_NODE);
    for (const [cid, ts] of Object.entries(incomingDeletedChats)) {
      if (!mergedDeletedChats[cid] || ts > mergedDeletedChats[cid]) {
        mergedDeletedChats[cid] = ts;
      }
    }
    if (Object.keys(mergedDeletedChats).length > 0) {
      saveTombstoneMapNode(META_DELETED_CHATS_NODE, mergedDeletedChats);
      mem.chat_salvate = mem.chat_salvate.filter((c) => !(c.id.trim() in mergedDeletedChats));
      if (mem.chat_attiva_id && mem.chat_attiva_id.trim() in mergedDeletedChats) {
        mem.chat_attiva_id = null;
      }
    }

    const mergedDeletedFacts = loadTombstoneMapNode(META_DELETED_FACTS_NODE);
    for (const [ftext, ts] of Object.entries(incomingDeletedFacts)) {
      if (!mergedDeletedFacts[ftext] || ts > mergedDeletedFacts[ftext]) {
        mergedDeletedFacts[ftext] = ts;
      }
    }
    if (Object.keys(mergedDeletedFacts).length > 0) {
      saveTombstoneMapNode(META_DELETED_FACTS_NODE, mergedDeletedFacts);
    }
    if (Object.keys(incomingDeletedFacts).length > 0) {
      mem.fatti = mem.fatti.filter((f) => !(f.testo.trim().toLowerCase() in incomingDeletedFacts));
    }

    const localDevId = getOrCreateDeviceIdNode();
    const shouldMergeActiveFacts = !fromCloudSync
      ? true
      : !incomingSession
        ? true
        : incomingSession.device_id.trim() !== localDevId.trim()
          && incomingSession.session_id.trim() === String(mem.session_id || "").trim();

    if (shouldMergeActiveFacts) {
      const existingTexts = new Set(mem.fatti.map((f) => f.testo.trim().toLowerCase()));
      let nextId = mem.fatti.reduce((mx, f) => Math.max(mx, f.id), 0);
      for (const f of incomingFacts) {
        const clean = String(f.testo || "").trim();
        const low = clean.toLowerCase();
        if (!clean || low in mergedDeletedFacts || existingTexts.has(low)) continue;
        existingTexts.add(low);
        nextId += 1;
        mem.fatti.push({ id: nextId, data: String(f.data || ""), testo: clean });
        factsImported += 1;
      }
    }

    for (const c of incomingChats) {
      if (c.id.trim() in mergedDeletedChats) continue;
      const idx = mem.chat_salvate.findIndex((x) => x.id === c.id);
      if (idx === -1) {
        mem.chat_salvate.push(c);
        chatsImported += 1;
      } else if ((c.aggiornata_il || "") > (mem.chat_salvate[idx].aggiornata_il || "")) {
        mem.chat_salvate[idx] = c;
        chatsImported += 1;
      }
    }
  }

  if (incomingKeys) {
    for (const field of ["gemini_api_key", "groq_api_key", "openai_api_key", "anthropic_api_key"] as const) {
      const v = typeof incomingKeys[field] === "string" ? incomingKeys[field].trim() : "";
      const current = String(mem.impostazioni[field] || "").trim();
      if (v && (normMode === "replace" || current !== v)) {
        mem.impostazioni[field] = v;
        keysImported += 1;
      }
    }
  }

  salvaMemoria(mem);
  if (keysImported > 0) {
    resetCaches();
  }

  return {
    ok: true,
    mode: normMode,
    facts_imported: factsImported,
    chats_imported: chatsImported,
    keys_imported: keysImported,
    active_session: incomingSession,
  };
}

/** Ripristina un backup `.atlasbak` in modalità `merge` o `replace`. */
export function importaBackupAtlas(rawContent: string, passphrase?: string | null, mode = "merge") {
  const res = importaBackupAtlasWithSession(rawContent, passphrase, mode);
  return {
    ok: res.ok,
    mode: res.mode,
    facts_imported: res.facts_imported,
    chats_imported: res.chats_imported,
    keys_imported: res.keys_imported,
  };
}

interface StoredPendingHandoffNode {
  provider: string;
  snapshot: ActiveSessionSnapshotNode;
}

function evaluateAndStoreHandoffNode(remote: ActiveSessionSnapshotNode, provider: string): boolean {
  if (!remote.session_id.trim() || !remote.device_id.trim()) return false;
  if (!remote.conversazione.length && !remote.appunti.length) return false;
  const localDevId = getOrCreateDeviceIdNode();
  if (remote.device_id.trim() === localDevId.trim()) return false;

  const deletedChats = loadTombstoneMapNode(META_DELETED_CHATS_NODE);
  if (
    remote.session_id.trim() in deletedChats
    || (remote.chat_id && remote.chat_id.trim() in deletedChats)
  ) {
    return false;
  }

  const token = handoffTokenNode(remote.session_id, remote.updated_at);
  if (getMetaValueNode("handoff_handled_token") === token) return false;

  const mem = caricaMemoria();
  const hasLocalContent = mem.conversazione.length > 0 || mem.fatti.length > 0;
  if (
    hasLocalContent
    && remote.session_id.trim() === String(mem.session_id || "").trim()
    && remote.updated_at.trim() <= String(mem.session_updated_at || "").trim()
  ) {
    return false;
  }

  const existingRaw = getMetaValueNode("pending_handoff_json");
  if (existingRaw) {
    try {
      const existing = JSON.parse(existingRaw) as StoredPendingHandoffNode;
      if (String(existing.snapshot?.updated_at || "").trim() > remote.updated_at.trim()) {
        return false;
      }
    } catch { }
  }

  setMetaValueNode("pending_handoff_json", JSON.stringify({ provider, snapshot: remote }));
  return true;
}

function getPendingHandoffCandidateNode(): SessionHandoffCandidateNode | null {
  const raw = getMetaValueNode("pending_handoff_json");
  if (!raw) return null;
  try {
    const parsed = JSON.parse(raw) as StoredPendingHandoffNode;
    const snap = parsed.snapshot;
    if (!snap || snap.device_id.trim() === getOrCreateDeviceIdNode().trim()) {
      deleteMetaValueNode("pending_handoff_json");
      return null;
    }
    const token = handoffTokenNode(snap.session_id, snap.updated_at);
    if (getMetaValueNode("handoff_handled_token") === token) {
      deleteMetaValueNode("pending_handoff_json");
      return null;
    }
    return {
      session_id: snap.session_id,
      chat_id: snap.chat_id || null,
      title: snap.title || "Conversazione",
      updated_at: snap.updated_at,
      device_id: snap.device_id,
      device_kind: snap.device_kind,
      device_label: snap.device_label,
      provider: parsed.provider,
      preview: snap.preview || buildSessionPreviewNode(snap.conversazione || [], snap.appunti || []),
      messages_count: Math.max((snap.conversazione || []).length, Number(snap.messages_count || 0)),
      notes_count: Math.max((snap.appunti || []).length, Number(snap.notes_count || 0)),
    };
  } catch {
    deleteMetaValueNode("pending_handoff_json");
    return null;
  }
}

// ============================================================================
// 13. OAuth 2.0 Multi-Provider (Google Strada A + Microsoft) & Sync Cloud E2EE
// ============================================================================

const GOOGLE_AUTH_URL = "https://accounts.google.com/o/oauth2/v2/auth";
const GOOGLE_DEVICE_CODE_URL = "https://oauth2.googleapis.com/device/code";
const GOOGLE_TOKEN_URL = "https://oauth2.googleapis.com/token";
const GOOGLE_USERINFO_URL = "https://www.googleapis.com/oauth2/v2/userinfo";
const GOOGLE_DRIVE_FILES_URL = "https://www.googleapis.com/drive/v3/files";
const GOOGLE_DRIVE_UPLOAD_URL = "https://www.googleapis.com/upload/drive/v3/files";

const GOOGLE_SCOPES_PKCE_STANDARD =
  "https://www.googleapis.com/auth/drive.appdata https://www.googleapis.com/auth/drive.file https://www.googleapis.com/auth/userinfo.email https://www.googleapis.com/auth/calendar.events https://www.googleapis.com/auth/tasks";
const GOOGLE_SCOPES_PKCE_BYO =
  "https://www.googleapis.com/auth/drive.appdata https://www.googleapis.com/auth/drive.readonly https://www.googleapis.com/auth/userinfo.email https://www.googleapis.com/auth/calendar.events https://www.googleapis.com/auth/tasks https://www.googleapis.com/auth/gmail.readonly https://www.googleapis.com/auth/gmail.compose";
const GOOGLE_SCOPES_DEVICE =
  "https://www.googleapis.com/auth/drive.appdata https://www.googleapis.com/auth/userinfo.email";

const MS_AUTH_URL = "https://login.microsoftonline.com/common/oauth2/v2.0/authorize";
const MS_DEVICE_CODE_URL = "https://login.microsoftonline.com/common/oauth2/v2.0/devicecode";
const MS_TOKEN_URL = "https://login.microsoftonline.com/common/oauth2/v2.0/token";
const MS_ME_URL = "https://graph.microsoft.com/v1.0/me";
const MS_ONEDRIVE_SYNC_URL =
  "https://graph.microsoft.com/v1.0/me/drive/special/approot:/atlas-sync-v1.atlasbak:/content";
const MS_SCOPES =
  "openid profile email offline_access User.Read Files.Read Files.ReadWrite.AppFolder Calendars.ReadWrite Tasks.ReadWrite Mail.Read Mail.ReadWrite";

const DRIVE_SYNC_FILENAME = "atlas-sync-v1.atlasbak";

const cloudAuthState: {
  in_progress: boolean;
  provider: string;
  flow: string;
  verification_url: string;
  user_code: string;
  error: string;
  cancelFn: (() => void) | null;
} = {
  in_progress: false,
  provider: "",
  flow: "",
  verification_url: "",
  user_code: "",
  error: "",
  cancelFn: null,
};

function envStrNode(name: string): string {
  return String(process.env[name] || "").trim();
}

function resolveGoogleCredsNode(
  secrets: VaultSecretsNode,
  flow: string,
): { clientId: string; clientSecret: string; isCustom: boolean } {
  const customId = String(secrets.google_client_id || "").trim();
  if (customId) {
    return {
      clientId: customId,
      clientSecret: String(secrets.google_client_secret || "").trim(),
      isCustom: true,
    };
  }
  if (flow.trim().toLowerCase() === "device") {
    const tvId = envStrNode("ATLAS_GOOGLE_TV_CLIENT_ID");
    if (tvId) {
      return {
        clientId: tvId,
        clientSecret: envStrNode("ATLAS_GOOGLE_TV_CLIENT_SECRET"),
        isCustom: false,
      };
    }
  }
  return {
    clientId: envStrNode("ATLAS_GOOGLE_CLIENT_ID"),
    clientSecret: envStrNode("ATLAS_GOOGLE_CLIENT_SECRET"),
    isCustom: false,
  };
}

function resolveMicrosoftClientIdNode(secrets: VaultSecretsNode): { clientId: string; isCustom: boolean } {
  const customId = String(secrets.microsoft_client_id || "").trim();
  if (customId) {
    return { clientId: customId, isCustom: true };
  }
  return { clientId: envStrNode("ATLAS_MICROSOFT_CLIENT_ID"), isCustom: false };
}

function normalizeCloudProviderNode(provider: string): "google" | "microsoft" {
  const clean = String(provider || "").trim().toLowerCase();
  if (!clean || clean === "google" || clean === "google_drive" || clean === "gdrive") return "google";
  if (clean === "microsoft" || clean === "onedrive" || clean === "ms" || clean === "outlook") return "microsoft";
  throw new Error(`Provider cloud non supportato: ${provider}`);
}

function readCloudMetaNode(): {
  last_sync_at: string;
  last_sync_summary: string;
  ms_last_sync_at: string;
  ms_last_sync_summary: string;
  active_provider: string;
} {
  ensureSqliteInitializedNode();
  try {
    return withSqliteDbNode((db) => ({
      last_sync_at: readMetaFlagNode(db, "cloud_last_sync_at") || "",
      last_sync_summary: readMetaFlagNode(db, "cloud_last_sync_summary") || "",
      ms_last_sync_at: readMetaFlagNode(db, "cloud_ms_last_sync_at") || "",
      ms_last_sync_summary: readMetaFlagNode(db, "cloud_ms_last_sync_summary") || "",
      active_provider: readMetaFlagNode(db, "cloud_active_provider") || "",
    }));
  } catch {
    return {
      last_sync_at: "",
      last_sync_summary: "",
      ms_last_sync_at: "",
      ms_last_sync_summary: "",
      active_provider: "",
    };
  }
}

function writeCloudMetaNode(provider: "google" | "microsoft", lastSyncAt: string, lastSyncSummary: string): void {
  ensureSqliteInitializedNode();
  try {
    withSqliteDbNode((db) => {
      if (provider === "microsoft") {
        setMetaFlagNode(db, "cloud_ms_last_sync_at", lastSyncAt);
        setMetaFlagNode(db, "cloud_ms_last_sync_summary", lastSyncSummary);
      } else {
        setMetaFlagNode(db, "cloud_last_sync_at", lastSyncAt);
        setMetaFlagNode(db, "cloud_last_sync_summary", lastSyncSummary);
      }
      setMetaFlagNode(db, "cloud_active_provider", provider);
    });
  } catch { }
}

function setActiveCloudProviderMetaNode(provider: string): void {
  ensureSqliteInitializedNode();
  try {
    withSqliteDbNode((db) => {
      setMetaFlagNode(db, "cloud_active_provider", provider);
    });
  } catch { }
}

function maskClientIdNode(clientId: string): string {
  const clean = clientId.trim();
  if (!clean) return "";
  if (clean.length <= 16) return "***";
  return `${clean.slice(0, 8)}...${clean.slice(-10)}`;
}

function oauthCallbackHtmlNode(ok: boolean, providerLabel: string, message: string): string {
  const color = ok ? "#00e5ff" : "#ff5252";
  const title = ok ? `Accesso ${providerLabel} completato` : "Autenticazione non riuscita";
  return `<!doctype html><html lang="it"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>ATLAS OAuth</title><style>body{margin:0;min-height:100vh;display:flex;align-items:center;justify-content:center;background:#050a14;color:#e6f4ff;font-family:system-ui,sans-serif;padding:20px}.card{max-width:460px;width:100%;background:#0a1526;border:1px solid ${color};border-radius:14px;padding:24px;text-align:center}h1{margin:0 0 10px;font-size:20px;color:${color}}p{margin:0;line-height:1.5;font-size:14px;color:#b8d4ea}.btn{display:none;margin:18px auto 0;padding:11px 20px;border-radius:10px;background:#00e5ff;color:#02101a;font-weight:700;font-size:14px;text-decoration:none;max-width:220px}</style></head><body><div class="card"><h1>${title}</h1><p>${message}</p><a id="back-atlas" class="btn" href="intent://#Intent;action=android.intent.action.MAIN;category=android.intent.category.LAUNCHER;package=com.atlas.assistant;end">Torna su ATLAS</a></div><script>if(/Android/i.test(navigator.userAgent)){document.getElementById('back-atlas').style.display='inline-block';}</script></body></html>`;
}

function normalizeAutoSyncProviderNode(raw: string): "auto" | "google" | "microsoft" | "both" {
  const clean = String(raw || "").trim().toLowerCase();
  if (!clean || clean === "auto") return "auto";
  if (clean === "google" || clean === "google_drive" || clean === "gdrive") return "google";
  if (clean === "microsoft" || clean === "onedrive" || clean === "ms") return "microsoft";
  if (clean === "both" || clean === "all" || clean === "entrambi") return "both";
  throw new Error(`Provider auto-sync non valido: ${raw}. Usa 'auto', 'google', 'microsoft' o 'both'.`);
}

function readAutoSyncPrefsNode(): { enabled: boolean; provider: "auto" | "google" | "microsoft" | "both" } {
  const rawEn = getMetaValueNode("cloud_auto_sync_enabled").trim().toLowerCase();
  const enabled = !["0", "false", "off", "no"].includes(rawEn);
  let provider: "auto" | "google" | "microsoft" | "both" = "auto";
  try {
    provider = normalizeAutoSyncProviderNode(getMetaValueNode("cloud_auto_sync_provider"));
  } catch { }
  return { enabled, provider };
}

function resolveAutoSyncTargetsNode(
  pref: "auto" | "google" | "microsoft" | "both",
  activeProvider: string,
  googleConnected: boolean,
  msConnected: boolean,
): Array<"google" | "microsoft"> {
  if (pref === "both") {
    const out: Array<"google" | "microsoft"> = [];
    if (googleConnected) out.push("google");
    if (msConnected) out.push("microsoft");
    return out;
  }
  if (pref === "google") return googleConnected ? ["google"] : [];
  if (pref === "microsoft") return msConnected ? ["microsoft"] : [];
  const out: Array<"google" | "microsoft"> = [];
  if (activeProvider === "microsoft") {
    if (msConnected) out.push("microsoft");
    if (googleConnected) out.push("google");
  } else {
    if (googleConnected) out.push("google");
    if (msConnected) out.push("microsoft");
  }
  return out;
}

let autoSyncInFlightNode = false;

/** Restituisce lo stato corrente della sincronizzazione multi-provider Google + Microsoft. */
export function ottieniStatoCloudSync() {
  const secrets = loadVaultSecretsNode();
  const meta = readCloudMetaNode();

  const googleBuiltinAvailable = Boolean(envStrNode("ATLAS_GOOGLE_CLIENT_ID") || envStrNode("ATLAS_GOOGLE_TV_CLIENT_ID"));
  const googleUsingCustom = Boolean(String(secrets.google_client_id || "").trim());
  const gCreds = resolveGoogleCredsNode(secrets, String(secrets.google_token_flow || ""));
  const gRefresh = String(secrets.google_refresh_token || "").trim();
  const googleConnected = Boolean(gCreds.clientId && gRefresh);
  const googleGmailEnabled = googleConnected && googleUsingCustom;

  const msBuiltinAvailable = Boolean(envStrNode("ATLAS_MICROSOFT_CLIENT_ID"));
  const msResolved = resolveMicrosoftClientIdNode(secrets);
  const msRefresh = String(secrets.microsoft_refresh_token || "").trim();
  const msConnected = Boolean(msResolved.clientId && msRefresh);

  let activeProvider = "";
  if (meta.active_provider === "microsoft" && msConnected) activeProvider = "microsoft";
  else if (meta.active_provider === "google" && googleConnected) activeProvider = "google";
  else if (googleConnected) activeProvider = "google";
  else if (msConnected) activeProvider = "microsoft";

  const hasSavedPassphrase = Boolean(String(secrets.cloud_sync_passphrase || "").trim());
  const savedIncludeKeys = hasSavedPassphrase && Boolean(secrets.cloud_sync_include_keys);
  const autoPrefs = readAutoSyncPrefsNode();
  const targets = resolveAutoSyncTargetsNode(autoPrefs.provider, activeProvider, googleConnected, msConnected);
  const autoSyncReady = autoPrefs.enabled && hasSavedPassphrase && targets.length > 0;
  const deviceId = getOrCreateDeviceIdNode();
  const sessionId = String(caricaMemoria().session_id || "");

  return {
    provider: activeProvider === "microsoft" ? "onedrive" : "google_drive",
    active_provider: activeProvider,
    configured: Boolean(gCreds.clientId),
    has_client_secret: Boolean(gCreds.clientSecret || envStrNode("ATLAS_GOOGLE_CLIENT_SECRET")),
    client_id_preview: maskClientIdNode(gCreds.clientId),
    connected: googleConnected,
    google_email: String(secrets.google_email || ""),
    google_builtin_available: googleBuiltinAvailable,
    google_using_custom_client: googleUsingCustom,
    google_gmail_enabled: googleGmailEnabled,
    microsoft_builtin_available: msBuiltinAvailable,
    microsoft_using_custom_client: msResolved.isCustom,
    microsoft_configured: Boolean(msResolved.clientId),
    microsoft_client_id_preview: maskClientIdNode(msResolved.clientId),
    microsoft_connected: msConnected,
    microsoft_email: String(secrets.microsoft_email || ""),
    microsoft_last_sync_at: meta.ms_last_sync_at,
    microsoft_last_sync_summary: meta.ms_last_sync_summary,
    auth_in_progress: cloudAuthState.in_progress,
    auth_provider: cloudAuthState.provider,
    auth_flow: cloudAuthState.flow,
    verification_url: cloudAuthState.verification_url,
    user_code: cloudAuthState.user_code,
    auth_error: cloudAuthState.error,
    last_sync_at: meta.last_sync_at,
    last_sync_summary: meta.last_sync_summary,
    has_saved_passphrase: hasSavedPassphrase,
    saved_include_keys: savedIncludeKeys,
    auto_sync_enabled: autoPrefs.enabled,
    auto_sync_provider: autoPrefs.provider,
    auto_sync_ready: autoSyncReady,
    device_id: deviceId,
    session_id: sessionId,
  };
}

/** Salva o dimentica nel Vault cifrato locale la passphrase E2EE per la sync cloud. */
export function salvaPassphraseCloud(passphrase?: string | null, includeKeys = false) {
  const clean = (passphrase || "").trim();
  if (!clean) {
    updateVaultSecretsNode((v) => {
      v.cloud_sync_passphrase = "";
      v.cloud_sync_include_keys = false;
    });
    return ottieniStatoCloudSync();
  }
  if (clean.length < 8) {
    throw new Error("La passphrase E2EE da salvare deve avere almeno 8 caratteri.");
  }
  updateVaultSecretsNode((v) => {
    v.cloud_sync_passphrase = clean;
    v.cloud_sync_include_keys = Boolean(includeKeys);
  });
  return ottieniStatoCloudSync();
}

/** Configura (o ripristina se vuoto) le credenziali OAuth BYO per Google o Microsoft. */
export function configuraCloudOAuth(provider: string, clientId: string, clientSecret?: string | null) {
  const normProv = normalizeCloudProviderNode(provider);
  const trimmedId = (clientId || "").trim();
  annullaGoogleOAuth();

  if (normProv === "microsoft") {
    if (!trimmedId && !envStrNode("ATLAS_MICROSOFT_CLIENT_ID")) {
      throw new Error("Inserisci un Microsoft Application (Client) ID valido.");
    }
    updateVaultSecretsNode((v) => {
      const changed = String(v.microsoft_client_id || "").trim() !== trimmedId;
      v.microsoft_client_id = trimmedId;
      if (changed) {
        v.microsoft_refresh_token = "";
        v.microsoft_email = "";
      }
    });
  } else {
    if (!trimmedId && !envStrNode("ATLAS_GOOGLE_CLIENT_ID") && !envStrNode("ATLAS_GOOGLE_TV_CLIENT_ID")) {
      throw new Error("Inserisci un Google OAuth Client ID valido.");
    }
    updateVaultSecretsNode((v) => {
      const changed = String(v.google_client_id || "").trim() !== trimmedId;
      v.google_client_id = trimmedId;
      if (!trimmedId) {
        v.google_client_secret = "";
      } else if (typeof clientSecret === "string") {
        const sec = clientSecret.trim();
        if (sec) v.google_client_secret = sec;
        else if (changed) v.google_client_secret = "";
      }
      if (changed) {
        v.google_refresh_token = "";
        v.google_email = "";
        v.google_token_flow = "";
      }
    });
  }
  cloudAuthState.error = "";
  return ottieniStatoCloudSync();
}

/** Compatibilità legacy: configura credenziali BYO Google OAuth nel Vault cifrato. */
export function configuraGoogleOAuth(clientId: string, clientSecret?: string | null) {
  if (!(clientId || "").trim()) {
    throw new Error("Inserisci un Google OAuth Client ID valido.");
  }
  return configuraCloudOAuth("google", clientId, clientSecret);
}

/** Annulla l'autenticazione OAuth eventualmente in corso. */
export function annullaGoogleOAuth(): boolean {
  const wasActive = cloudAuthState.in_progress;
  const cancel = cloudAuthState.cancelFn;
  cloudAuthState.cancelFn = null;
  cloudAuthState.in_progress = false;
  cloudAuthState.provider = "";
  cloudAuthState.flow = "";
  cloudAuthState.verification_url = "";
  cloudAuthState.user_code = "";
  if (wasActive) {
    cloudAuthState.error = "Autenticazione annullata dall'utente.";
  }
  if (cancel) cancel();
  return wasActive;
}

/** Disconnette Google o Microsoft rimuovendo refresh token ed email dal Vault. */
export function disconnettiCloud(provider: string) {
  const normProv = normalizeCloudProviderNode(provider);
  annullaGoogleOAuth();
  updateVaultSecretsNode((v) => {
    if (normProv === "microsoft") {
      v.microsoft_refresh_token = "";
      v.microsoft_email = "";
    } else {
      v.google_refresh_token = "";
      v.google_email = "";
      v.google_token_flow = "";
    }
  });
  const meta = readCloudMetaNode();
  if (meta.active_provider === normProv) {
    const secrets = loadVaultSecretsNode();
    if (normProv === "google" && String(secrets.microsoft_refresh_token || "").trim()) {
      setActiveCloudProviderMetaNode("microsoft");
    } else if (normProv === "microsoft" && String(secrets.google_refresh_token || "").trim()) {
      setActiveCloudProviderMetaNode("google");
    } else {
      setActiveCloudProviderMetaNode("");
    }
  }
  cloudAuthState.error = "";
  return ottieniStatoCloudSync();
}

/** Compatibilità legacy: disconnette l'account Google. */
export function disconnettiGoogle() {
  return disconnettiCloud("google");
}

async function fetchGoogleEmailNode(accessToken: string): Promise<string> {
  try {
    const res = await fetch(GOOGLE_USERINFO_URL, {
      headers: { Authorization: `Bearer ${accessToken}` },
      signal: AbortSignal.timeout(15_000),
    });
    if (!res.ok) return "";
    const json = (await res.json()) as { email?: string };
    return String(json.email || "").trim();
  } catch {
    return "";
  }
}

async function fetchMicrosoftEmailNode(accessToken: string): Promise<string> {
  try {
    const res = await fetch(MS_ME_URL, {
      headers: { Authorization: `Bearer ${accessToken}` },
      signal: AbortSignal.timeout(15_000),
    });
    if (!res.ok) return "";
    const json = (await res.json()) as { mail?: string; userPrincipalName?: string };
    return String(json.mail || json.userPrincipalName || "").trim();
  } catch {
    return "";
  }
}

/** Avvia il login OAuth per `provider` (`google` | `microsoft`) con `flow` (`pkce` | `device`). */
export async function avviaCloudOAuth(provider: string, flow = "pkce") {
  const normProv = normalizeCloudProviderNode(provider);
  const normFlow = flow.trim().toLowerCase() === "device" ? "device" : "pkce";
  const secrets = loadVaultSecretsNode();
  annullaGoogleOAuth();

  const isMs = normProv === "microsoft";
  const provLabel = isMs ? "Microsoft" : "Google";
  let clientId = "";
  let clientSecret = "";
  let isCustom = false;
  if (isMs) {
    const r = resolveMicrosoftClientIdNode(secrets);
    clientId = r.clientId;
    isCustom = r.isCustom;
    if (!clientId) {
      throw new Error("Client ID Microsoft non configurato. Inseriscilo in Avanzate nella sezione Cloud.");
    }
  } else {
    const r = resolveGoogleCredsNode(secrets, normFlow);
    clientId = r.clientId;
    clientSecret = r.clientSecret;
    isCustom = r.isCustom;
    if (!clientId) {
      throw new Error("Client ID Google non configurato. Inseriscilo in Avanzate nella sezione Cloud.");
    }
  }

  if (normFlow === "device") {
    const deviceUrl = isMs ? MS_DEVICE_CODE_URL : GOOGLE_DEVICE_CODE_URL;
    const tokenUrl = isMs ? MS_TOKEN_URL : GOOGLE_TOKEN_URL;
    const scopes = isMs ? MS_SCOPES : GOOGLE_SCOPES_DEVICE;
    const body = new URLSearchParams({ client_id: clientId, scope: scopes });
    const res = await fetch(deviceUrl, {
      method: "POST",
      headers: { "Content-Type": "application/x-www-form-urlencoded" },
      body,
      signal: AbortSignal.timeout(20_000),
    });
    const data = (await res.json()) as {
      device_code?: string;
      user_code?: string;
      verification_url?: string;
      verification_uri?: string;
      expires_in?: number;
      interval?: number;
      error?: string;
      error_description?: string;
    };
    const verUrl = data.verification_url || data.verification_uri || "";
    if (data.error || !data.device_code || !data.user_code || !verUrl) {
      throw new Error(
        `Avvio Device Flow ${provLabel} rifiutato: ${data.error_description || data.error || "risposta incompleta"}`,
      );
    }

    let aborted = false;
    cloudAuthState.in_progress = true;
    cloudAuthState.provider = normProv;
    cloudAuthState.flow = "device";
    cloudAuthState.verification_url = verUrl;
    cloudAuthState.user_code = data.user_code;
    cloudAuthState.error = "";
    cloudAuthState.cancelFn = () => {
      aborted = true;
    };

    const expiresIn = Number(data.expires_in || 600);
    let intervalMs = Math.max(3, Number(data.interval || 5)) * 1000;
    const deadline = Date.now() + expiresIn * 1000;
    const deviceCode = data.device_code;

    void (async () => {
      try {
        while (Date.now() < deadline && !aborted) {
          await new Promise((r) => setTimeout(r, intervalMs));
          if (aborted) break;

          const params = new URLSearchParams({
            client_id: clientId,
            device_code: deviceCode,
            grant_type: "urn:ietf:params:oauth:grant-type:device_code",
          });
          if (clientSecret) params.set("client_secret", clientSecret);

          const tokenRes = await fetch(tokenUrl, {
            method: "POST",
            headers: { "Content-Type": "application/x-www-form-urlencoded" },
            body: params,
            signal: AbortSignal.timeout(20_000),
          });
          const tok = (await tokenRes.json()) as {
            access_token?: string;
            refresh_token?: string;
            error?: string;
            error_description?: string;
          };

          if (!tok.error && tok.access_token && tok.refresh_token) {
            if (isMs) {
              const email = await fetchMicrosoftEmailNode(tok.access_token);
              updateVaultSecretsNode((v) => {
                v.microsoft_refresh_token = tok.refresh_token || "";
                v.microsoft_email = email;
              });
            } else {
              const email = await fetchGoogleEmailNode(tok.access_token);
              updateVaultSecretsNode((v) => {
                v.google_refresh_token = tok.refresh_token || "";
                v.google_email = email;
                v.google_token_flow = "device";
              });
            }
            if (!readCloudMetaNode().active_provider) {
              setActiveCloudProviderMetaNode(normProv);
            }
            cloudAuthState.in_progress = false;
            cloudAuthState.provider = "";
            cloudAuthState.flow = "";
            cloudAuthState.verification_url = "";
            cloudAuthState.user_code = "";
            cloudAuthState.error = "";
            cloudAuthState.cancelFn = null;
            return;
          }

          if (tok.error === "authorization_pending") continue;
          if (tok.error === "slow_down") {
            intervalMs = Math.min(30_000, intervalMs + 5000);
            continue;
          }
          throw new Error(tok.error_description || tok.error || `Errore ${provLabel} OAuth.`);
        }
        if (!aborted) {
          throw new Error(`Tempo scaduto per completare il codice dispositivo ${provLabel}.`);
        }
      } catch (err) {
        cloudAuthState.in_progress = false;
        cloudAuthState.provider = "";
        cloudAuthState.cancelFn = null;
        if (!aborted) {
          cloudAuthState.error = err instanceof Error ? err.message : String(err);
        }
      }
    })();

    return {
      ok: true,
      flow: "device",
      auth_url: verUrl,
      verification_url: verUrl,
      user_code: data.user_code,
      expires_in: expiresIn,
    };
  }

  // Flusso PKCE loopback locale (127.0.0.1 per Google, localhost per Microsoft)
  const verifier = crypto.randomBytes(32).toString("base64url");
  const challenge = crypto.createHash("sha256").update(verifier).digest("base64url");
  const expectedState = crypto.randomBytes(16).toString("base64url");

  let aborted = false;
  let timer: ReturnType<typeof setTimeout> | null = null;
  const srv: http.Server = http.createServer();

  const port = await new Promise<number>((resolve, reject) => {
    srv.once("error", reject);
    srv.listen(0, "127.0.0.1", () => {
      const addr = srv.address();
      if (addr && typeof addr === "object") resolve(addr.port);
      else reject(new Error("Impossibile determinare la porta loopback OAuth."));
    });
  });

  const redirectUri = isMs ? `http://localhost:${port}` : `http://127.0.0.1:${port}/callback`;
  const authUrl = isMs
    ? `${MS_AUTH_URL}?${new URLSearchParams({
        client_id: clientId,
        redirect_uri: redirectUri,
        response_type: "code",
        response_mode: "query",
        scope: MS_SCOPES,
        code_challenge: challenge,
        code_challenge_method: "S256",
        prompt: "select_account",
        state: expectedState,
      }).toString()}`
    : `${GOOGLE_AUTH_URL}?${new URLSearchParams({
        client_id: clientId,
        redirect_uri: redirectUri,
        response_type: "code",
        scope: isCustom ? GOOGLE_SCOPES_PKCE_BYO : GOOGLE_SCOPES_PKCE_STANDARD,
        code_challenge: challenge,
        code_challenge_method: "S256",
        access_type: "offline",
        prompt: "consent",
        state: expectedState,
      }).toString()}`;

  const cleanupServer = () => {
    if (timer) {
      clearTimeout(timer);
      timer = null;
    }
    try {
      srv.close();
    } catch { }
  };

  cloudAuthState.in_progress = true;
  cloudAuthState.provider = normProv;
  cloudAuthState.flow = "pkce";
  cloudAuthState.verification_url = authUrl;
  cloudAuthState.user_code = "";
  cloudAuthState.error = "";
  cloudAuthState.cancelFn = () => {
    aborted = true;
    cleanupServer();
  };

  timer = setTimeout(() => {
    cleanupServer();
    cloudAuthState.in_progress = false;
    cloudAuthState.provider = "";
    cloudAuthState.cancelFn = null;
    if (!aborted) {
      cloudAuthState.error = `Tempo scaduto in attesa del login ${provLabel} dal browser.`;
    }
  }, 180_000);

  srv.on("request", async (req, res) => {
    try {
      const parsed = new URL(req.url || "/", redirectUri);
      if (parsed.pathname === "/favicon.ico") {
        res.statusCode = 404;
        res.end();
        return;
      }
      const errParam = parsed.searchParams.get("error");
      if (errParam) {
        res.writeHead(400, { "Content-Type": "text/html; charset=utf-8" });
        res.end(oauthCallbackHtmlNode(false, provLabel, `Accesso ${provLabel} negato (${errParam}).`));
        cleanupServer();
        cloudAuthState.in_progress = false;
        cloudAuthState.provider = "";
        cloudAuthState.cancelFn = null;
        cloudAuthState.error = `${provLabel} OAuth negato: ${errParam}`;
        return;
      }
      const code = parsed.searchParams.get("code") || "";
      const state = parsed.searchParams.get("state") || "";
      if (!code || state !== expectedState) {
        res.writeHead(400, { "Content-Type": "text/html; charset=utf-8" });
        res.end(oauthCallbackHtmlNode(false, provLabel, "Parametri OAuth mancanti o state non valido."));
        cleanupServer();
        cloudAuthState.in_progress = false;
        cloudAuthState.provider = "";
        cloudAuthState.cancelFn = null;
        cloudAuthState.error = "Parametri OAuth mancanti o state non valido.";
        return;
      }

      res.writeHead(200, { "Content-Type": "text/html; charset=utf-8" });
      res.end(
        oauthCallbackHtmlNode(
          true,
          provLabel,
          `Collegamento con ${provLabel} completato! Puoi chiudere questa finestra e tornare su ATLAS.`,
        ),
      );
      cleanupServer();

      const params = new URLSearchParams({
        client_id: clientId,
        code,
        code_verifier: verifier,
        grant_type: "authorization_code",
        redirect_uri: redirectUri,
      });
      if (isMs) params.set("scope", MS_SCOPES);
      else if (clientSecret) params.set("client_secret", clientSecret);

      const tokenRes = await fetch(isMs ? MS_TOKEN_URL : GOOGLE_TOKEN_URL, {
        method: "POST",
        headers: { "Content-Type": "application/x-www-form-urlencoded" },
        body: params,
        signal: AbortSignal.timeout(20_000),
      });
      const tok = (await tokenRes.json()) as {
        access_token?: string;
        refresh_token?: string;
        error?: string;
        error_description?: string;
      };
      if (tok.error || !tok.access_token || !tok.refresh_token) {
        throw new Error(
          tok.error_description ||
            tok.error ||
            `${provLabel} non ha restituito refresh_token. Riprova concedendo i permessi.`,
        );
      }

      if (isMs) {
        const email = await fetchMicrosoftEmailNode(tok.access_token);
        updateVaultSecretsNode((v) => {
          v.microsoft_refresh_token = tok.refresh_token || "";
          v.microsoft_email = email;
        });
      } else {
        const email = await fetchGoogleEmailNode(tok.access_token);
        updateVaultSecretsNode((v) => {
          v.google_refresh_token = tok.refresh_token || "";
          v.google_email = email;
          v.google_token_flow = "pkce";
        });
      }
      if (!readCloudMetaNode().active_provider) {
        setActiveCloudProviderMetaNode(normProv);
      }
      cloudAuthState.in_progress = false;
      cloudAuthState.provider = "";
      cloudAuthState.flow = "";
      cloudAuthState.verification_url = "";
      cloudAuthState.user_code = "";
      cloudAuthState.error = "";
      cloudAuthState.cancelFn = null;
    } catch (err) {
      cloudAuthState.in_progress = false;
      cloudAuthState.provider = "";
      cloudAuthState.cancelFn = null;
      if (!aborted) {
        cloudAuthState.error = err instanceof Error ? err.message : String(err);
      }
    }
  });

  return {
    ok: true,
    flow: "pkce",
    auth_url: authUrl,
    verification_url: "",
    user_code: "",
    expires_in: 180,
  };
}

/** Compatibilità legacy: avvia il login Google OAuth (`pkce` o `device`). */
export async function avviaGoogleOAuth(flow = "pkce") {
  return avviaCloudOAuth("google", flow);
}

async function exchangeGoogleRefreshTokenNode(secrets: VaultSecretsNode): Promise<string> {
  const creds = resolveGoogleCredsNode(secrets, String(secrets.google_token_flow || ""));
  const refreshToken = String(secrets.google_refresh_token || "").trim();
  if (!creds.clientId || !refreshToken) {
    throw new Error("Account Google non collegato. Esegui prima Accedi con Google.");
  }
  const params = new URLSearchParams({
    client_id: creds.clientId,
    refresh_token: refreshToken,
    grant_type: "refresh_token",
  });
  if (creds.clientSecret) params.set("client_secret", creds.clientSecret);

  const res = await fetch(GOOGLE_TOKEN_URL, {
    method: "POST",
    headers: { "Content-Type": "application/x-www-form-urlencoded" },
    body: params,
    signal: AbortSignal.timeout(20_000),
  });
  const data = (await res.json()) as {
    access_token?: string;
    error?: string;
    error_description?: string;
  };
  if (data.error || !data.access_token) {
    if (data.error === "invalid_grant") {
      throw new Error("Sessione Google revocata o scaduta: disconnetti e ricollega Google.");
    }
    throw new Error(data.error_description || data.error || "Rinnovo token Google fallito.");
  }
  return data.access_token;
}

async function getMicrosoftAccessTokenNode(): Promise<string> {
  const secrets = loadVaultSecretsNode();
  const { clientId } = resolveMicrosoftClientIdNode(secrets);
  const refreshToken = String(secrets.microsoft_refresh_token || "").trim();
  if (!clientId || !refreshToken) {
    throw new Error("Account Microsoft non collegato. Esegui prima Accedi con Microsoft.");
  }
  const params = new URLSearchParams({
    client_id: clientId,
    refresh_token: refreshToken,
    grant_type: "refresh_token",
    scope: MS_SCOPES,
  });
  const res = await fetch(MS_TOKEN_URL, {
    method: "POST",
    headers: { "Content-Type": "application/x-www-form-urlencoded" },
    body: params,
    signal: AbortSignal.timeout(20_000),
  });
  const data = (await res.json()) as {
    access_token?: string;
    refresh_token?: string;
    error?: string;
    error_description?: string;
  };
  if (data.error || !data.access_token) {
    if (data.error === "invalid_grant") {
      throw new Error("Sessione Microsoft revocata o scaduta: disconnetti e ricollega Microsoft.");
    }
    throw new Error(data.error_description || data.error || "Rinnovo token Microsoft fallito.");
  }
  if (data.refresh_token && data.refresh_token.trim() && data.refresh_token !== refreshToken) {
    updateVaultSecretsNode((v) => {
      v.microsoft_refresh_token = data.refresh_token!.trim();
    });
  }
  return data.access_token;
}

async function downloadOneDriveBackupNode(accessToken: string): Promise<string | null> {
  const res = await fetch(MS_ONEDRIVE_SYNC_URL, {
    headers: { Authorization: `Bearer ${accessToken}` },
    signal: AbortSignal.timeout(30_000),
  });
  if (res.status === 404) return null;
  if (!res.ok) {
    throw new Error(`Errore lettura OneDrive AppFolder (${res.status}).`);
  }
  return await res.text();
}

async function uploadOneDriveBackupNode(accessToken: string, content: string): Promise<void> {
  const res = await fetch(MS_ONEDRIVE_SYNC_URL, {
    method: "PUT",
    headers: {
      Authorization: `Bearer ${accessToken}`,
      "Content-Type": "application/json; charset=UTF-8",
    },
    body: content,
    signal: AbortSignal.timeout(30_000),
  });
  if (!res.ok) {
    throw new Error(`Errore caricamento snapshot su OneDrive (${res.status}).`);
  }
}

function formatGoogleDriveErrorNode(status: number, body: string, operazione: string): string {
  const low = body.toLowerCase();
  let apiMsg = "";
  try {
    const parsed = JSON.parse(body) as { error?: { message?: string } };
    apiMsg = String(parsed?.error?.message || "").trim();
  } catch { }
  if (status === 401 || low.includes("invalid_grant")) {
    return `Sessione Google scaduta (${operazione}): disconnetti e ricollega Google.`;
  }
  if (status === 403 && (low.includes("accessnotconfigured") || low.includes("has not been used in project"))) {
    return "Google Drive API non abilitata sul progetto Google Cloud Console.";
  }
  if (status === 403 && (low.includes("insufficient") || low.includes("scope") || low.includes("permission"))) {
    return "Permesso Google Drive appDataFolder mancante: disconnetti e ricollega Google spuntando tutte le caselle nella schermata di consenso.";
  }
  return apiMsg
    ? `Errore Google Drive (${operazione}, HTTP ${status}): ${apiMsg}`
    : `Errore Google Drive (${operazione}, HTTP ${status}).`;
}

async function findDriveBackupNode(accessToken: string): Promise<string | null> {
  const q = encodeURIComponent(`name='${DRIVE_SYNC_FILENAME}' and trashed=false`);
  const url = `${GOOGLE_DRIVE_FILES_URL}?spaces=appDataFolder&q=${q}&fields=files(id,name,modifiedTime)&pageSize=1`;
  const res = await fetch(url, {
    headers: { Authorization: `Bearer ${accessToken}` },
    signal: AbortSignal.timeout(20_000),
  });
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(formatGoogleDriveErrorNode(res.status, text, "lettura appDataFolder"));
  }
  const data = (await res.json()) as { files?: Array<{ id: string }> };
  return data.files?.[0]?.id || null;
}

async function downloadDriveFileNode(accessToken: string, fileId: string): Promise<string> {
  const res = await fetch(`${GOOGLE_DRIVE_FILES_URL}/${fileId}?alt=media`, {
    headers: { Authorization: `Bearer ${accessToken}` },
    signal: AbortSignal.timeout(30_000),
  });
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(formatGoogleDriveErrorNode(res.status, text, "download snapshot"));
  }
  return await res.text();
}

async function uploadDriveFileNode(
  accessToken: string,
  existingFileId: string | null,
  content: string,
): Promise<void> {
  const boundary = `atlas_sync_${crypto.randomBytes(8).toString("hex")}`;
  const metadata = existingFileId
    ? JSON.stringify({ name: DRIVE_SYNC_FILENAME })
    : JSON.stringify({ name: DRIVE_SYNC_FILENAME, parents: ["appDataFolder"] });
  const body =
    `--${boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n${metadata}\r\n` +
    `--${boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n${content}\r\n` +
    `--${boundary}--\r\n`;

  const url = existingFileId
    ? `${GOOGLE_DRIVE_UPLOAD_URL}/${existingFileId}?uploadType=multipart&fields=id`
    : `${GOOGLE_DRIVE_UPLOAD_URL}?uploadType=multipart&fields=id`;

  const res = await fetch(url, {
    method: existingFileId ? "PATCH" : "POST",
    headers: {
      Authorization: `Bearer ${accessToken}`,
      "Content-Type": `multipart/related; boundary=${boundary}`,
    },
    body,
    signal: AbortSignal.timeout(30_000),
  });
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(formatGoogleDriveErrorNode(res.status, text, "caricamento snapshot"));
  }
}

/** Esegue `sync`, `push` o `pull` sul provider scelto (`google` o `microsoft`). */
export async function sincronizzaCloud(
  provider = "google",
  action = "sync",
  passphrase?: string | null,
  includeKeys = false,
) {
  const normProv = normalizeCloudProviderNode(provider);
  const isMs = normProv === "microsoft";
  const cloudLabel = isMs ? "OneDrive" : "Google Drive";
  const normAction =
    action.trim().toLowerCase() === "push"
      ? "push"
      : action.trim().toLowerCase() === "pull"
        ? "pull"
        : "sync";
  const secrets = loadVaultSecretsNode();
  const savedPass = String(secrets.cloud_sync_passphrase || "").trim();
  const cleanPass = (passphrase || "").trim() || savedPass || null;
  if (includeKeys && (!cleanPass || cleanPass.length < 8)) {
    throw new Error(
      `Per sincronizzare le chiavi API su ${cloudLabel} inserisci una passphrase E2EE di almeno 8 caratteri.`,
    );
  }
  const accessToken = isMs
    ? await getMicrosoftAccessTokenNode()
    : await exchangeGoogleRefreshTokenNode(secrets);
  const driveRemoteId = isMs ? null : await findDriveBackupNode(accessToken);

  let factsImported = 0;
  let chatsImported = 0;
  let keysImported = 0;
  let remoteRaw: string | null = null;

  if (normAction === "pull" || normAction === "sync") {
    if (isMs) {
      remoteRaw = await downloadOneDriveBackupNode(accessToken);
    } else if (driveRemoteId) {
      remoteRaw = await downloadDriveFileNode(accessToken, driveRemoteId);
    }
    if (normAction === "pull" && remoteRaw === null) {
      throw new Error(`Nessun backup trovato su ${cloudLabel} (AppFolder).`);
    }
  }

  const hadRemote = remoteRaw !== null;
  let remoteSession: ActiveSessionSnapshotNode | null = null;
  let handoffDetected = false;
  if (remoteRaw !== null) {
    const imp = importaBackupAtlasWithSession(remoteRaw, cleanPass, "merge", true);
    factsImported = imp.facts_imported;
    chatsImported = imp.chats_imported;
    keysImported = imp.keys_imported;
    remoteSession = imp.active_session;
    if (remoteSession && evaluateAndStoreHandoffNode(remoteSession, normProv)) {
      handoffDetected = true;
    }
  }

  let summary = "";
  if (normAction === "pull") {
    if (factsImported === 0 && chatsImported === 0 && keysImported === 0) {
      summary = `Scaricato da ${cloudLabel}: nessuna novità (archivio locale già allineato).`;
    } else {
      summary = `Scaricato da ${cloudLabel}: +${factsImported} appunti, +${chatsImported} chat, +${keysImported} chiavi.`;
    }
  } else {
    const localSession = buildLocalActiveSessionNode();
    const localDevId = getOrCreateDeviceIdNode();
    const preserveRemote = Boolean(
      remoteSession && (
        (!localSession && remoteSession.device_id.trim() !== localDevId.trim())
        || (localSession
          && remoteSession.device_id.trim() !== localSession.device_id.trim()
          && remoteSession.updated_at.trim() > localSession.updated_at.trim())
      ),
    );
    const sessionToUpload = preserveRemote ? remoteSession : localSession;
    const exported = esportaBackupAtlas(cleanPass, includeKeys, sessionToUpload);
    if (isMs) {
      await uploadOneDriveBackupNode(accessToken, exported.content);
    } else {
      await uploadDriveFileNode(accessToken, driveRemoteId, exported.content);
    }

    const memAfter = caricaMemoria();
    const cloudChats = memAfter.chat_salvate.length;
    const cloudFacts = memAfter.fatti.length;
    const cloudActiveMsgs = sessionToUpload?.conversazione?.length ?? 0;
    const cloudKeys = exported.includes_keys ? ottieniStatoStorage().protected_keys_count : 0;
    const kb = (Buffer.byteLength(exported.content, "utf8") / 1024).toFixed(1);
    const enc = exported.encrypted ? "E2EE" : "non cifrato";
    const inventory = `Sul cloud: ${cloudChats} chat, ${cloudFacts} appunti, ${cloudActiveMsgs} msg attivi, ${cloudKeys} chiavi`;

    if (normAction === "push") {
      summary = `Caricato su ${cloudLabel} (${enc}, ${kb} KB) · ${inventory}.`;
    } else if (!hadRemote) {
      summary = `Primo snapshot su ${cloudLabel} (${enc}, ${kb} KB) · ${inventory}.`;
    } else if (factsImported > 0 || chatsImported > 0 || keysImported > 0) {
      summary = `Sync ${cloudLabel} (${enc}, ${kb} KB) · Uniti dal cloud: +${factsImported} appunti, +${chatsImported} chat, +${keysImported} chiavi · ${inventory}.`;
    } else {
      summary = `Sync ${cloudLabel} (${enc}, ${kb} KB) · Già allineato · ${inventory}.`;
    }
  }

  const now = new Date();
  const dd = String(now.getDate()).padStart(2, "0");
  const mm = String(now.getMonth() + 1).padStart(2, "0");
  const hh = String(now.getHours()).padStart(2, "0");
  const min = String(now.getMinutes()).padStart(2, "0");
  const syncedAt = `${dd}/${mm}/${now.getFullYear()} ${hh}:${min}`;
  writeCloudMetaNode(normProv, syncedAt, summary);
  appendSyncHistoryNode(normProv === "microsoft" ? "OneDrive" : "Google Drive", normAction, true, summary);

  return {
    ok: true,
    action: normAction,
    message: summary,
    synced_at: syncedAt,
    facts_imported: factsImported,
    chats_imported: chatsImported,
    keys_imported: keysImported,
    handoff_detected: handoffDetected,
  };
}

function loadSyncHistoryNode(): SyncHistoryEntryNode[] {
  const raw = getMetaValueNode("cloud_sync_history_json");
  if (!raw) return [];
  try {
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? (parsed as SyncHistoryEntryNode[]) : [];
  } catch {
    return [];
  }
}

function appendSyncHistoryNode(provider: string, action: string, ok: boolean, summary: string): void {
  const history = loadSyncHistoryNode();
  const d = new Date();
  const pad = (n: number) => String(n).padStart(2, "0");
  history.unshift({
    timestamp: `${pad(d.getDate())}/${pad(d.getMonth() + 1)} ${pad(d.getHours())}:${pad(d.getMinutes())}`,
    provider,
    action,
    ok,
    summary: String(summary || "").slice(0, 160),
  });
  if (history.length > 10) history.length = 10;
  setMetaValueNode("cloud_sync_history_json", JSON.stringify(history));
}

function readAutoSyncIntervalNode(): number {
  const raw = getMetaValueNode("cloud_auto_sync_interval_min").trim();
  if (!raw) return 5;
  const parsed = Number(raw);
  if (!Number.isFinite(parsed)) return 5;
  if (parsed <= 0) return 0;
  return Math.max(1, Math.min(1440, Math.round(parsed)));
}

function readMetaBoolDefaultTrueNode(key: string): boolean {
  const raw = getMetaValueNode(key).trim().toLowerCase();
  return !["0", "false", "off", "no"].includes(raw);
}

function readDailyBackupHourNode(): number | null {
  const raw = getMetaValueNode("cloud_auto_sync_daily_hour").trim();
  if (!raw) return null;
  const h = Number(raw);
  return Number.isInteger(h) && h >= 0 && h <= 23 ? h : null;
}

/** Restituisce lo stato attuale della continuità cross-device e dell'eventuale handoff. */
export function ottieniStatoContinuita(): ContinuityStateNode {
  const cloud = ottieniStatoCloudSync();
  const mem = caricaMemoria();
  const prof = ottieniProfiloDispositivo(false);
  return {
    device_id: cloud.device_id,
    device_kind: prof.device_kind || "desktop",
    device_label: prof.device_label || "Questo dispositivo",
    session_id: String(mem.session_id || ""),
    session_updated_at: String(mem.session_updated_at || ""),
    auto_sync_enabled: cloud.auto_sync_enabled,
    auto_sync_provider: cloud.auto_sync_provider,
    auto_sync_ready: cloud.auto_sync_ready,
    auto_sync_interval_minutes: readAutoSyncIntervalNode(),
    auto_sync_pause_on_low_battery: readMetaBoolDefaultTrueNode("cloud_auto_sync_pause_low_batt"),
    auto_sync_allow_background: readMetaBoolDefaultTrueNode("cloud_auto_sync_allow_bg"),
    auto_sync_daily_backup_hour: readDailyBackupHourNode(),
    sync_history: loadSyncHistoryNode(),
    last_auto_sync_at: getMetaValueNode("cloud_last_auto_sync_at"),
    last_auto_sync_error: getMetaValueNode("cloud_last_auto_sync_error"),
    pending_handoff: getPendingHandoffCandidateNode(),
  };
}

export interface AutoSyncOptionsNode {
  interval_minutes?: number;
  pause_on_low_battery?: boolean;
  allow_background?: boolean;
  daily_backup_hour?: number | null;
}

/** Configura preferenze e scheduler auto-sync E2EE e restituisce lo stato aggiornato. */
export function configuraAutoSync(
  enabled: boolean,
  provider?: string | null,
  options?: AutoSyncOptionsNode,
): ContinuityStateNode {
  setMetaValueNode("cloud_auto_sync_enabled", enabled ? "1" : "0");
  if (typeof provider === "string") {
    const norm = normalizeAutoSyncProviderNode(provider);
    setMetaValueNode("cloud_auto_sync_provider", norm);
  }
  if (typeof options?.interval_minutes === "number" && Number.isFinite(options.interval_minutes)) {
    const normMin =
      options.interval_minutes <= 0 ? 0 : Math.max(1, Math.min(1440, Math.round(options.interval_minutes)));
    setMetaValueNode("cloud_auto_sync_interval_min", String(normMin));
  }
  if (typeof options?.pause_on_low_battery === "boolean") {
    setMetaValueNode("cloud_auto_sync_pause_low_batt", options.pause_on_low_battery ? "1" : "0");
  }
  if (typeof options?.allow_background === "boolean") {
    setMetaValueNode("cloud_auto_sync_allow_bg", options.allow_background ? "1" : "0");
  }
  if (options && "daily_backup_hour" in options) {
    const h = options.daily_backup_hour;
    if (typeof h === "number" && Number.isInteger(h) && h >= 0 && h <= 23) {
      setMetaValueNode("cloud_auto_sync_daily_hour", String(h));
    } else {
      deleteMetaValueNode("cloud_auto_sync_daily_hour");
    }
  }
  deleteMetaValueNode("cloud_last_auto_sync_error");
  return ottieniStatoContinuita();
}

/** Esegue un ciclo sicuro di auto-sync E2EE (`check` o `push`) rispettando scheduler e batteria. */
export async function eseguiAutoSync(reason = "check") {
  const normReason = reason.trim().toLowerCase() === "push" ? "push" : "check";
  const statsNow = ottieniStatoPc();
  const isLowBattery =
    typeof statsNow.battery_percent === "number" &&
    statsNow.battery_plugged === false &&
    statsNow.battery_percent <= 20;
  if (readMetaBoolDefaultTrueNode("cloud_auto_sync_pause_low_batt") && isLowBattery && normReason === "check") {
    return {
      ok: true,
      skipped: true,
      reason: "In pausa per batteria scarica (<= 20%)",
      providers_synced: [] as string[],
      facts_imported: 0,
      chats_imported: 0,
      keys_imported: 0,
      handoff_detected: false,
      continuity: ottieniStatoContinuita(),
    };
  }
  const status = ottieniStatoCloudSync();
  if (status.auth_in_progress) {
    return {
      ok: true,
      skipped: true,
      reason: "Autenticazione OAuth in corso",
      providers_synced: [] as string[],
      facts_imported: 0,
      chats_imported: 0,
      keys_imported: 0,
      handoff_detected: false,
      continuity: ottieniStatoContinuita(),
    };
  }
  if (!status.auto_sync_enabled) {
    return {
      ok: true,
      skipped: true,
      reason: "Auto-sync disattivato nelle impostazioni",
      providers_synced: [] as string[],
      facts_imported: 0,
      chats_imported: 0,
      keys_imported: 0,
      handoff_detected: false,
      continuity: ottieniStatoContinuita(),
    };
  }
  if (!status.has_saved_passphrase) {
    return {
      ok: true,
      skipped: true,
      reason: "Passphrase E2EE non salvata nel Vault locale",
      providers_synced: [] as string[],
      facts_imported: 0,
      chats_imported: 0,
      keys_imported: 0,
      handoff_detected: false,
      continuity: ottieniStatoContinuita(),
    };
  }

  const targets = resolveAutoSyncTargetsNode(
    normalizeAutoSyncProviderNode(status.auto_sync_provider),
    status.active_provider,
    status.connected,
    status.microsoft_connected,
  );
  if (!targets.length) {
    return {
      ok: true,
      skipped: true,
      reason: "Nessun provider cloud connesso",
      providers_synced: [] as string[],
      facts_imported: 0,
      chats_imported: 0,
      keys_imported: 0,
      handoff_detected: false,
      continuity: ottieniStatoContinuita(),
    };
  }
  if (autoSyncInFlightNode) {
    return {
      ok: true,
      skipped: true,
      reason: "Sincronizzazione già in corso",
      providers_synced: [] as string[],
      facts_imported: 0,
      chats_imported: 0,
      keys_imported: 0,
      handoff_detected: false,
      continuity: ottieniStatoContinuita(),
    };
  }

  autoSyncInFlightNode = true;
  const dailyHour = readDailyBackupHourNode();
  const todayIsoDaily = formatLocalIsoDateNode(new Date());
  const currentHourDaily = new Date().getHours();
  const dailyDue =
    dailyHour !== null &&
    currentHourDaily >= dailyHour &&
    getMetaValueNode("cloud_auto_sync_daily_last_date") !== todayIsoDaily;

  const action = normReason === "push" || dailyDue ? "sync" : "pull";
  const includeKeys = status.saved_include_keys;
  const providersSynced: string[] = [];
  let factsImported = 0;
  let chatsImported = 0;
  let keysImported = 0;
  let handoffDetected = false;
  const errors: string[] = [];

  try {
    for (const prov of targets) {
      try {
        const res = await sincronizzaCloud(prov, action, null, includeKeys);
        providersSynced.push(prov);
        factsImported += res.facts_imported;
        chatsImported += res.chats_imported;
        keysImported += res.keys_imported;
        if (res.handoff_detected) handoffDetected = true;
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        if (normReason === "check" && msg.includes("Nessun backup trovato su")) {
          providersSynced.push(prov);
        } else {
          appendSyncHistoryNode(prov === "microsoft" ? "OneDrive" : "Google Drive", action, false, msg);
          errors.push(`${prov}: ${msg}`);
        }
      }
    }
  } finally {
    autoSyncInFlightNode = false;
  }

  const now = new Date();
  const dd = String(now.getDate()).padStart(2, "0");
  const mm = String(now.getMonth() + 1).padStart(2, "0");
  const hh = String(now.getHours()).padStart(2, "0");
  const min = String(now.getMinutes()).padStart(2, "0");
  if (providersSynced.length > 0) {
    setMetaValueNode("cloud_last_auto_sync_at", `${dd}/${mm}/${now.getFullYear()} ${hh}:${min}`);
    if (dailyDue && errors.length === 0) {
      setMetaValueNode("cloud_auto_sync_daily_last_date", todayIsoDaily);
    }
  }
  if (errors.length === 0) {
    deleteMetaValueNode("cloud_last_auto_sync_error");
  } else {
    setMetaValueNode("cloud_last_auto_sync_error", errors.join(" | "));
  }

  return {
    ok: errors.length === 0,
    skipped: false,
    reason: errors.length === 0 ? normReason : errors.join(" | "),
    providers_synced: providersSynced,
    facts_imported: factsImported,
    chats_imported: chatsImported,
    keys_imported: keysImported,
    handoff_detected: handoffDetected,
    continuity: ottieniStatoContinuita(),
  };
}

/** Accetta l'handoff pendente archiviando l'eventuale sessione locale e caricando quella remota. */
export async function accettaHandoffSessione() {
  const raw = getMetaValueNode("pending_handoff_json");
  if (!raw) {
    const memNow = caricaMemoria();
    return {
      ok: true,
      applied: false,
      message: "Nessuna sessione remota in attesa di handoff.",
      memory: {
        fatti: memNow.fatti,
        conversazione: memNow.conversazione,
        chat_salvate: memNow.chat_salvate.map(riassuntoChat),
        chat_attiva_id: memNow.chat_attiva_id,
        session_id: memNow.session_id,
        session_updated_at: memNow.session_updated_at,
      },
      continuity: ottieniStatoContinuita(),
    };
  }

  const parsed = JSON.parse(raw) as StoredPendingHandoffNode;
  const snap = parsed.snapshot;
  const mem = caricaMemoria();

  if (
    (mem.conversazione.length > 0 || mem.fatti.length > 0)
    && String(mem.session_id || "").trim() !== String(snap.session_id || "").trim()
  ) {
    await salvaChatCorrenteInMemoria(mem);
  }

  mem.conversazione = [...(snap.conversazione || [])];
  mem.fatti = [...(snap.appunti || [])];
  mem.session_id = String(snap.session_id || "").trim() || crypto.randomUUID();
  mem.session_updated_at = String(snap.updated_at || "").trim() || new Date().toISOString();
  const targetChat =
    (snap.chat_id && mem.chat_salvate.find((c) => c.id === snap.chat_id)?.id)
    || mem.chat_salvate.find((c) => c.id === mem.session_id)?.id
    || null;
  mem.chat_attiva_id = targetChat;
  syncActiveSavedChatNode(mem);
  salvaMemoria(mem);

  setMetaValueNode("handoff_handled_token", handoffTokenNode(snap.session_id, snap.updated_at));
  deleteMetaValueNode("pending_handoff_json");

  const memAfter = caricaMemoria();
  const label = (snap.device_label || "").trim() || "altro dispositivo";
  return {
    ok: true,
    applied: true,
    message: `Sessione ripresa da ${label}.`,
    memory: {
      fatti: memAfter.fatti,
      conversazione: memAfter.conversazione,
      chat_salvate: memAfter.chat_salvate.map(riassuntoChat),
      chat_attiva_id: memAfter.chat_attiva_id,
      session_id: memAfter.session_id,
      session_updated_at: memAfter.session_updated_at,
    },
    continuity: ottieniStatoContinuita(),
  };
}

/** Ignora l'attuale banner di handoff registrando il token già gestito. */
export function ignoraHandoffSessione(): ContinuityStateNode {
  const raw = getMetaValueNode("pending_handoff_json");
  if (raw) {
    try {
      const parsed = JSON.parse(raw) as StoredPendingHandoffNode;
      setMetaValueNode(
        "handoff_handled_token",
        handoffTokenNode(parsed.snapshot.session_id, parsed.snapshot.updated_at),
      );
    } catch { }
    deleteMetaValueNode("pending_handoff_json");
  }
  return ottieniStatoContinuita();
}

/** Compatibilità legacy: esegue `sync`, `push` o `pull` su Google Drive. */
export async function sincronizzaGoogleDrive(
  action = "sync",
  passphrase?: string | null,
  includeKeys = false,
) {
  return sincronizzaCloud("google", action, passphrase, includeKeys);
}

// ============================================================================
// 14. Workspace Multi-Provider (Google & Microsoft Graph) & Guardrail Azioni
// ============================================================================

export interface CalendarEventNode {
  id: string;
  provider: string;
  summary: string;
  start: string;
  end: string;
  location: string;
  description: string;
  html_link: string;
  all_day: boolean;
}

export interface GoogleTaskItemNode {
  id: string;
  provider: string;
  list_id: string;
  title: string;
  notes: string;
  due: string;
  completed: boolean;
}

export interface GmailSummaryNode {
  id: string;
  provider: string;
  thread_id: string;
  from: string;
  subject: string;
  date: string;
  snippet: string;
  unread: boolean;
}

export interface WorkspaceOverviewNode {
  connected: boolean;
  google_email: string;
  microsoft_connected: boolean;
  microsoft_email: string;
  gmail_available: boolean;
  calendar_events: CalendarEventNode[];
  tasks: GoogleTaskItemNode[];
  recent_emails: GmailSummaryNode[];
  calendar_error: string | null;
  tasks_error: string | null;
  gmail_error: string | null;
}

export interface PendingActionNode {
  id: string;
  kind: string;
  title: string;
  summary: string;
  payload: Record<string, unknown>;
}

export interface WorkspaceActionResultNode {
  ok: boolean;
  kind: string;
  message: string;
  item_id?: string;
  html_link?: string;
}

const CALENDAR_EVENTS_URL = "https://www.googleapis.com/calendar/v3/calendars/primary/events";
const TASKS_DEFAULT_URL = "https://tasks.googleapis.com/tasks/v1/lists/@default/tasks";
const GMAIL_MESSAGES_URL = "https://gmail.googleapis.com/gmail/v1/users/me/messages";
const GMAIL_DRAFTS_URL = "https://gmail.googleapis.com/gmail/v1/users/me/drafts";
const MS_GRAPH_BASE = "https://graph.microsoft.com/v1.0";

async function parseGoogleWorkspaceResponseNode(res: Response, servizio: string): Promise<any> {
  const text = await res.text().catch(() => "");
  if (res.ok) {
    return text.trim() ? JSON.parse(text) : {};
  }
  const low = text.toLowerCase();
  if (res.status === 401 || low.includes("invalid_grant")) {
    throw new Error(`Sessione Google scaduta per ${servizio}: ricollega Google da ☰ → Memoria & Backup.`);
  }
  if (res.status === 403 && (low.includes("insufficient") || low.includes("scope") || low.includes("permission"))) {
    throw new Error(`Permessi mancanti per ${servizio}. Ricollega Google da ☰ → Memoria & Backup.`);
  }
  if (res.status === 403 && low.includes("accessnotconfigured")) {
    throw new Error(`API ${servizio} non ancora abilitata su Google Cloud Console.`);
  }
  try {
    const parsed = JSON.parse(text) as { error?: { message?: string } };
    if (parsed.error?.message) throw new Error(`Errore ${servizio}: ${parsed.error.message}`);
  } catch (e) {
    if (e instanceof Error && e.message.startsWith("Errore ")) throw e;
  }
  throw new Error(`Errore ${servizio} (HTTP ${res.status}).`);
}

async function parseMsGraphResponseNode(res: Response, servizio: string): Promise<any> {
  const text = await res.text().catch(() => "");
  if (res.ok) {
    return text.trim() ? JSON.parse(text) : {};
  }
  if (res.status === 401) {
    throw new Error(`Sessione Microsoft scaduta per ${servizio}: ricollega Microsoft da ☰ → Memoria & Backup.`);
  }
  if (res.status === 403) {
    throw new Error(`Permessi Microsoft Graph mancanti per ${servizio}. Ricollega Microsoft.`);
  }
  try {
    const parsed = JSON.parse(text) as { error?: { message?: string } };
    if (parsed.error?.message) throw new Error(`Errore ${servizio}: ${parsed.error.message}`);
  } catch (e) {
    if (e instanceof Error && e.message.startsWith("Errore ")) throw e;
  }
  throw new Error(`Errore ${servizio} (HTTP ${res.status}).`);
}

function formatMsGraphIsoUtcNode(raw: string, allDay: boolean): string {
  const clean = String(raw || "").trim();
  if (!clean) return "";
  if (allDay) return clean.slice(0, 10);
  const noFrac = clean.split(".")[0] || clean;
  return noFrac.endsWith("Z") || noFrac.includes("+") ? noFrac : `${noFrac}Z`;
}

function buildCalendarStartEndNode(startRaw: string, endRaw: string) {
  if (/^\d{4}-\d{2}-\d{2}$/.test(startRaw)) {
    const d = new Date(`${startRaw}T00:00:00Z`);
    if (Number.isNaN(d.getTime())) throw new Error(`Data non valida ('${startRaw}').`);
    const nextDay = new Date(d.getTime() + 86_400_000).toISOString().slice(0, 10);
    return {
      start: { date: startRaw },
      end: { date: endRaw || nextDay },
    };
  }
  const sd = new Date(startRaw);
  if (Number.isNaN(sd.getTime())) {
    throw new Error(`Formato data/ora non valido ('${startRaw}'): usa ISO 8601.`);
  }
  const ed = endRaw ? new Date(endRaw) : new Date(sd.getTime() + 3_600_000);
  if (Number.isNaN(ed.getTime())) {
    throw new Error(`Formato fine evento non valido ('${endRaw}').`);
  }
  return {
    start: { dateTime: sd.toISOString() },
    end: { dateTime: ed.toISOString() },
  };
}

function buildMsCalendarStartEndNode(startRaw: string, endRaw: string) {
  if (/^\d{4}-\d{2}-\d{2}$/.test(startRaw)) {
    const d = new Date(`${startRaw}T00:00:00Z`);
    if (Number.isNaN(d.getTime())) throw new Error(`Data non valida ('${startRaw}').`);
    const nextDay = new Date(d.getTime() + 86_400_000).toISOString().slice(0, 10);
    return {
      start: { dateTime: `${startRaw}T00:00:00`, timeZone: "UTC" },
      end: { dateTime: `${endRaw || nextDay}T00:00:00`, timeZone: "UTC" },
      isAllDay: true,
    };
  }
  const sd = new Date(startRaw);
  if (Number.isNaN(sd.getTime())) {
    throw new Error(`Formato data/ora non valido ('${startRaw}'): usa ISO 8601.`);
  }
  const ed = endRaw ? new Date(endRaw) : new Date(sd.getTime() + 3_600_000);
  if (Number.isNaN(ed.getTime())) {
    throw new Error(`Formato fine evento non valido ('${endRaw}').`);
  }
  return {
    start: { dateTime: sd.toISOString().slice(0, 19), timeZone: "UTC" },
    end: { dateTime: ed.toISOString().slice(0, 19), timeZone: "UTC" },
    isAllDay: false,
  };
}

function mapCalendarEventNode(item: any): CalendarEventNode {
  const startDt = String(item?.start?.dateTime || "");
  const startDate = String(item?.start?.date || "");
  const endDt = String(item?.end?.dateTime || "");
  const endDate = String(item?.end?.date || "");
  return {
    id: String(item?.id || ""),
    provider: "google",
    summary: String(item?.summary || "(Senza titolo)"),
    start: startDt || startDate,
    end: endDt || endDate,
    location: String(item?.location || ""),
    description: String(item?.description || ""),
    html_link: String(item?.htmlLink || ""),
    all_day: !startDt && Boolean(startDate),
  };
}

function mapMsCalendarEventNode(item: any): CalendarEventNode {
  const allDay = Boolean(item?.isAllDay);
  return {
    id: String(item?.id || ""),
    provider: "microsoft",
    summary: String(item?.subject || "(Senza titolo)").trim() || "(Senza titolo)",
    start: formatMsGraphIsoUtcNode(String(item?.start?.dateTime || ""), allDay),
    end: formatMsGraphIsoUtcNode(String(item?.end?.dateTime || ""), allDay),
    location: String(item?.location?.displayName || ""),
    description: String(item?.bodyPreview || ""),
    html_link: String(item?.webLink || ""),
    all_day: allDay,
  };
}

async function listCalendarEventsNode(token: string, daysAhead = 7, maxResults = 15): Promise<CalendarEventNode[]> {
  const now = new Date();
  const max = new Date(now.getTime() + daysAhead * 86_400_000);
  const qs = new URLSearchParams({
    singleEvents: "true",
    orderBy: "startTime",
    timeMin: now.toISOString(),
    timeMax: max.toISOString(),
    maxResults: String(maxResults),
  });
  const res = await fetch(`${CALENDAR_EVENTS_URL}?${qs.toString()}`, {
    headers: { Authorization: `Bearer ${token}` },
    signal: AbortSignal.timeout(20_000),
  });
  const val = await parseGoogleWorkspaceResponseNode(res, "Google Calendar");
  return Array.isArray(val.items) ? val.items.map(mapCalendarEventNode) : [];
}

async function listMsCalendarEventsNode(token: string, daysAhead = 7, maxResults = 15): Promise<CalendarEventNode[]> {
  const now = new Date();
  const max = new Date(now.getTime() + daysAhead * 86_400_000);
  const url = `${MS_GRAPH_BASE}/me/calendarView?startDateTime=${encodeURIComponent(now.toISOString())}&endDateTime=${encodeURIComponent(max.toISOString())}&$top=${maxResults}&$orderby=start/dateTime`;
  const res = await fetch(url, {
    headers: {
      Authorization: `Bearer ${token}`,
      Prefer: 'outlook.timezone="UTC"',
    },
    signal: AbortSignal.timeout(20_000),
  });
  const val = await parseMsGraphResponseNode(res, "Calendario Microsoft");
  return Array.isArray(val.value) ? val.value.map(mapMsCalendarEventNode) : [];
}

async function listGoogleTasksNode(token: string, showCompleted = false): Promise<GoogleTaskItemNode[]> {
  const qs = new URLSearchParams({
    showCompleted: String(showCompleted),
    showHidden: String(showCompleted),
    maxResults: "30",
  });
  const res = await fetch(`${TASKS_DEFAULT_URL}?${qs.toString()}`, {
    headers: { Authorization: `Bearer ${token}` },
    signal: AbortSignal.timeout(20_000),
  });
  const val = await parseGoogleWorkspaceResponseNode(res, "Google Tasks");
  const items = Array.isArray(val.items) ? val.items : [];
  return items.map((t: any) => ({
    id: String(t?.id || ""),
    provider: "google",
    list_id: "@default",
    title: String(t?.title || "(Senza titolo)"),
    notes: String(t?.notes || ""),
    due: String(t?.due || ""),
    completed: String(t?.status || "").toLowerCase() === "completed",
  }));
}

async function getMsDefaultTodoListIdNode(token: string): Promise<string> {
  const res = await fetch(`${MS_GRAPH_BASE}/me/todo/lists`, {
    headers: { Authorization: `Bearer ${token}` },
    signal: AbortSignal.timeout(20_000),
  });
  const val = await parseMsGraphResponseNode(res, "Microsoft To Do");
  const lists: any[] = Array.isArray(val.value) ? val.value : [];
  const chosen =
    lists.find((l) => String(l?.wellknownListName || "").toLowerCase() === "defaultlist") || lists[0];
  const id = String(chosen?.id || "").trim();
  if (!id) throw new Error("Nessun elenco Microsoft To Do trovato.");
  return id;
}

async function listMsTasksNode(token: string, showCompleted = false): Promise<GoogleTaskItemNode[]> {
  const listId = await getMsDefaultTodoListIdNode(token);
  let url = `${MS_GRAPH_BASE}/me/todo/lists/${encodeURIComponent(listId)}/tasks?$top=30`;
  if (!showCompleted) {
    url += "&$filter=status%20ne%20%27completed%27";
  }
  const res = await fetch(url, {
    headers: { Authorization: `Bearer ${token}` },
    signal: AbortSignal.timeout(20_000),
  });
  const val = await parseMsGraphResponseNode(res, "Microsoft To Do");
  const items = Array.isArray(val.value) ? val.value : [];
  return items.map((t: any) => ({
    id: String(t?.id || ""),
    provider: "microsoft",
    list_id: listId,
    title: String(t?.title || "(Senza titolo)"),
    notes: String(t?.body?.content || ""),
    due: formatMsGraphIsoUtcNode(String(t?.dueDateTime?.dateTime || ""), false),
    completed: String(t?.status || "").toLowerCase() === "completed",
  }));
}

async function listGmailMessagesNode(token: string, query = "", maxResults = 8): Promise<GmailSummaryNode[]> {
  const qs = new URLSearchParams({ maxResults: String(maxResults) });
  if (query.trim()) qs.set("q", query.trim());
  const res = await fetch(`${GMAIL_MESSAGES_URL}?${qs.toString()}`, {
    headers: { Authorization: `Bearer ${token}` },
    signal: AbortSignal.timeout(20_000),
  });
  const listVal = await parseGoogleWorkspaceResponseNode(res, "Gmail");
  const ids: string[] = Array.isArray(listVal.messages)
    ? listVal.messages.map((m: any) => String(m?.id || "")).filter(Boolean)
    : [];
  const results: GmailSummaryNode[] = [];
  for (const id of ids) {
    const msgRes = await fetch(
      `${GMAIL_MESSAGES_URL}/${encodeURIComponent(id)}?format=metadata&metadataHeaders=From&metadataHeaders=Subject&metadataHeaders=Date`,
      {
        headers: { Authorization: `Bearer ${token}` },
        signal: AbortSignal.timeout(20_000),
      },
    );
    const m = await parseGoogleWorkspaceResponseNode(msgRes, "Gmail");
    const hdrs: Array<{ name?: string; value?: string }> = Array.isArray(m?.payload?.headers) ? m.payload.headers : [];
    const findHdr = (n: string) =>
      String(hdrs.find((h) => String(h?.name || "").toLowerCase() === n.toLowerCase())?.value || "").trim();
    const labels: string[] = Array.isArray(m?.labelIds) ? m.labelIds : [];
    results.push({
      id: String(m?.id || id),
      provider: "google",
      thread_id: String(m?.threadId || ""),
      from: findHdr("From"),
      subject: findHdr("Subject") || "(Senza oggetto)",
      date: findHdr("Date"),
      snippet: String(m?.snippet || ""),
      unread: labels.includes("UNREAD"),
    });
  }
  return results;
}

async function listMsEmailsNode(token: string, query = "", maxResults = 8): Promise<GmailSummaryNode[]> {
  const fetchLimit = query.trim() ? 20 : maxResults;
  const url = `${MS_GRAPH_BASE}/me/mailFolders/inbox/messages?$top=${fetchLimit}&$select=id,subject,from,receivedDateTime,bodyPreview,isRead&$orderby=receivedDateTime%20desc`;
  const res = await fetch(url, {
    headers: { Authorization: `Bearer ${token}` },
    signal: AbortSignal.timeout(20_000),
  });
  const val = await parseMsGraphResponseNode(res, "Outlook Mail");
  const items: any[] = Array.isArray(val.value) ? val.value : [];
  const cleanQ = query.trim().toLowerCase();
  const mapped: GmailSummaryNode[] = items.map((m) => {
    const name = String(m?.from?.emailAddress?.name || "").trim();
    const address = String(m?.from?.emailAddress?.address || "").trim();
    const from = name && address && name !== address ? `${name} <${address}>` : name || address;
    return {
      id: String(m?.id || ""),
      provider: "microsoft",
      thread_id: String(m?.conversationId || ""),
      from,
      subject: String(m?.subject || "").trim() || "(Senza oggetto)",
      date: String(m?.receivedDateTime || ""),
      snippet: String(m?.bodyPreview || ""),
      unread: !Boolean(m?.isRead ?? true),
    };
  });
  return mapped
    .filter((m) => {
      if (!cleanQ) return true;
      if (cleanQ.includes("unread")) return m.unread;
      return (
        m.subject.toLowerCase().includes(cleanQ) ||
        m.from.toLowerCase().includes(cleanQ) ||
        m.snippet.toLowerCase().includes(cleanQ)
      );
    })
    .slice(0, maxResults);
}

function parsePendingWorkspaceActionNode(tipo: string, arg: string): PendingActionNode | null {
  if (!arg.trim()) return null;
  let payload: Record<string, unknown>;
  try {
    const parsed = JSON.parse(arg);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return null;
    payload = parsed as Record<string, unknown>;
  } catch {
    return null;
  }
  const id = `act-${crypto.randomUUID()}`;
  if (tipo === "CALENDARIO_CREA") {
    const summary = String(payload.summary || "").trim();
    const start = String(payload.start || "").trim();
    if (!summary || !start) return null;
    const loc = String(payload.location || "").trim();
    return {
      id,
      kind: "calendar_create",
      title: "Creare evento su Calendario?",
      summary: `Evento: "${summary}" · Inizio: ${start}${loc ? ` · Luogo: ${loc}` : ""}`,
      payload,
    };
  }
  if (tipo === "CALENDARIO_MODIFICA") {
    const eventId = String(payload.event_id || payload.id || "").trim();
    if (!eventId) return null;
    const label = String(payload.summary || eventId);
    const start = String(payload.start || "").trim();
    return {
      id,
      kind: "calendar_update",
      title: "Modificare evento su Calendario?",
      summary: start ? `Aggiornare "${label}" · Nuovo orario: ${start}` : `Aggiornare evento "${label}"`,
      payload,
    };
  }
  if (tipo === "ATTIVITA_CREA") {
    const title = String(payload.title || "").trim();
    if (!title) return null;
    const due = String(payload.due || "").trim();
    return {
      id,
      kind: "task_create",
      title: "Aggiungere attività?",
      summary: due ? `Nuova attività: "${title}" · Scadenza: ${due}` : `Nuova attività: "${title}"`,
      payload,
    };
  }
  if (tipo === "ATTIVITA_COMPLETA") {
    const taskId = String(payload.task_id || payload.id || "").trim();
    if (!taskId) return null;
    const title = String(payload.title || taskId);
    return {
      id,
      kind: "task_complete",
      title: "Segnare completata l'attività?",
      summary: `Attività: "${title}"`,
      payload,
    };
  }
  if (tipo === "GMAIL_BOZZA" || tipo === "MAIL_BOZZA") {
    const to = String(payload.to || "").trim();
    const subject = String(payload.subject || "").trim();
    if (!to || !subject) return null;
    return {
      id,
      kind: "gmail_draft",
      title: "Salvare bozza email?",
      summary: `A: ${to} · Oggetto: "${subject}"`,
      payload,
    };
  }
  return null;
}

/** Restituisce eventi calendario, attività e ultime email da Google e/o Microsoft. */
export async function ottieniPanoramicaWorkspace(): Promise<WorkspaceOverviewNode> {
  const status = ottieniStatoCloudSync();
  if (!status.connected && !status.microsoft_connected) {
    return {
      connected: false,
      google_email: status.google_email,
      microsoft_connected: false,
      microsoft_email: status.microsoft_email,
      gmail_available: false,
      calendar_events: [],
      tasks: [],
      recent_emails: [],
      calendar_error: null,
      tasks_error: null,
      gmail_error: null,
    };
  }

  const calendarEvents: CalendarEventNode[] = [];
  const tasks: GoogleTaskItemNode[] = [];
  const recentEmails: GmailSummaryNode[] = [];
  const calErrs: string[] = [];
  const taskErrs: string[] = [];
  const mailErrs: string[] = [];

  if (status.connected) {
    try {
      const token = await exchangeGoogleRefreshTokenNode(loadVaultSecretsNode());
      const jobs: Array<Promise<unknown>> = [
        listCalendarEventsNode(token, 7, 15),
        listGoogleTasksNode(token, false),
      ];
      if (status.google_gmail_enabled) {
        jobs.push(listGmailMessagesNode(token, "", 8));
      }
      const res = await Promise.allSettled(jobs);
      if (res[0].status === "fulfilled") calendarEvents.push(...(res[0].value as CalendarEventNode[]));
      else calErrs.push(String((res[0].reason as Error)?.message || res[0].reason));
      if (res[1].status === "fulfilled") tasks.push(...(res[1].value as GoogleTaskItemNode[]));
      else taskErrs.push(String((res[1].reason as Error)?.message || res[1].reason));
      if (res[2]) {
        if (res[2].status === "fulfilled") recentEmails.push(...(res[2].value as GmailSummaryNode[]));
        else mailErrs.push(String((res[2].reason as Error)?.message || res[2].reason));
      }
    } catch (err) {
      calErrs.push(err instanceof Error ? err.message : String(err));
    }
  }

  if (status.microsoft_connected) {
    try {
      const msToken = await getMicrosoftAccessTokenNode();
      const [msCal, msTask, msMail] = await Promise.allSettled([
        listMsCalendarEventsNode(msToken, 7, 15),
        listMsTasksNode(msToken, false),
        listMsEmailsNode(msToken, "", 8),
      ]);
      if (msCal.status === "fulfilled") calendarEvents.push(...msCal.value);
      else calErrs.push(String((msCal.reason as Error)?.message || msCal.reason));
      if (msTask.status === "fulfilled") tasks.push(...msTask.value);
      else taskErrs.push(String((msTask.reason as Error)?.message || msTask.reason));
      if (msMail.status === "fulfilled") recentEmails.push(...msMail.value);
      else mailErrs.push(String((msMail.reason as Error)?.message || msMail.reason));
    } catch (err) {
      calErrs.push(err instanceof Error ? err.message : String(err));
    }
  }

  calendarEvents.sort((a, b) => a.start.localeCompare(b.start));

  const gmailAvailable = Boolean(status.google_gmail_enabled || status.microsoft_connected);
  if (status.connected && !gmailAvailable && mailErrs.length === 0) {
    mailErrs.push(
      "Gmail richiede Client ID personale in Avanzate (Strada A). Collega Microsoft per usare Outlook Email con 1 clic.",
    );
  }

  return {
    connected: status.connected,
    google_email: status.google_email,
    microsoft_connected: status.microsoft_connected,
    microsoft_email: status.microsoft_email,
    gmail_available: gmailAvailable,
    calendar_events: calendarEvents,
    tasks,
    recent_emails: recentEmails,
    calendar_error: calErrs.length > 0 ? calErrs.join(" · ") : null,
    tasks_error: taskErrs.length > 0 ? taskErrs.join(" · ") : null,
    gmail_error: mailErrs.length > 0 ? mailErrs.join(" · ") : null,
  };
}

/** Esegue una scrittura Workspace (Google o Microsoft) previa conferma dell'utente. */
export async function eseguiAzioneWorkspace(action: PendingActionNode): Promise<WorkspaceActionResultNode> {
  if (action?.kind?.startsWith("system_") || action?.kind?.startsWith("file_")) {
    return eseguiAzioneDispositivoConfermata(action);
  }
  if (action?.kind === "smarthome_command") {
    return eseguiAzioneSmartHomeConfermata(action);
  }
  const status = ottieniStatoCloudSync();
  const p = action?.payload || {};
  const requestedProv = String(p.provider || "").trim().toLowerCase();

  let targetProv: "google" | "microsoft";
  if (requestedProv === "microsoft") {
    if (!status.microsoft_connected) throw new Error("Account Microsoft non collegato in ☰ → Memoria & Backup.");
    targetProv = "microsoft";
  } else if (requestedProv === "google") {
    if (!status.connected) throw new Error("Account Google non collegato in ☰ → Memoria & Backup.");
    targetProv = "google";
  } else if (action.kind === "gmail_draft") {
    if (status.microsoft_connected && !status.google_gmail_enabled) targetProv = "microsoft";
    else if (status.google_gmail_enabled) targetProv = "google";
    else if (status.microsoft_connected) targetProv = "microsoft";
    else {
      throw new Error(
        "Per salvare bozze email collega Microsoft (1 clic) oppure configura Gmail BYO in Avanzate.",
      );
    }
  } else if (status.connected) {
    targetProv = "google";
  } else if (status.microsoft_connected) {
    targetProv = "microsoft";
  } else {
    throw new Error("Nessun account Google o Microsoft collegato in ☰ → Memoria & Backup.");
  }

  if (targetProv === "microsoft") {
    const msToken = await getMicrosoftAccessTokenNode();
    if (action.kind === "calendar_create") {
      const summary = String(p.summary || "").trim();
      const startRaw = String(p.start || "").trim();
      const endRaw = String(p.end || "").trim();
      if (!summary || !startRaw) throw new Error("Titolo e inizio evento obbligatori.");
      const { start, end, isAllDay } = buildMsCalendarStartEndNode(startRaw, endRaw);
      const body: Record<string, unknown> = { subject: summary, start, end, isAllDay };
      if (String(p.location || "").trim()) body.location = { displayName: String(p.location).trim() };
      if (String(p.description || "").trim()) body.body = { contentType: "Text", content: String(p.description).trim() };
      const res = await fetch(`${MS_GRAPH_BASE}/me/events`, {
        method: "POST",
        headers: { Authorization: `Bearer ${msToken}`, "Content-Type": "application/json" },
        body: JSON.stringify(body),
        signal: AbortSignal.timeout(20_000),
      });
      const ev = mapMsCalendarEventNode(await parseMsGraphResponseNode(res, "Calendario Microsoft"));
      return {
        ok: true,
        kind: action.kind,
        message: `Evento '${ev.summary}' creato su Calendario Microsoft.`,
        item_id: ev.id,
        html_link: ev.html_link || undefined,
      };
    }
    if (action.kind === "calendar_update") {
      const eventId = String(p.event_id || p.id || "").trim();
      if (!eventId) throw new Error("ID evento mancante.");
      const body: Record<string, unknown> = {};
      if (String(p.summary || "").trim()) body.subject = String(p.summary).trim();
      if (String(p.location || "").trim()) body.location = { displayName: String(p.location).trim() };
      if (String(p.description || "").trim()) body.body = { contentType: "Text", content: String(p.description).trim() };
      if (String(p.start || "").trim()) {
        const { start, end, isAllDay } = buildMsCalendarStartEndNode(String(p.start).trim(), String(p.end || "").trim());
        body.start = start;
        body.isAllDay = isAllDay;
        if (String(p.end || "").trim()) body.end = end;
      }
      const res = await fetch(`${MS_GRAPH_BASE}/me/events/${encodeURIComponent(eventId)}`, {
        method: "PATCH",
        headers: { Authorization: `Bearer ${msToken}`, "Content-Type": "application/json" },
        body: JSON.stringify(body),
        signal: AbortSignal.timeout(20_000),
      });
      const ev = mapMsCalendarEventNode(await parseMsGraphResponseNode(res, "Calendario Microsoft"));
      return {
        ok: true,
        kind: action.kind,
        message: `Evento '${ev.summary}' aggiornato su Calendario Microsoft.`,
        item_id: ev.id,
        html_link: ev.html_link || undefined,
      };
    }
    if (action.kind === "task_create") {
      const title = String(p.title || "").trim();
      if (!title) throw new Error("Titolo attività obbligatorio.");
      const listId = await getMsDefaultTodoListIdNode(msToken);
      const body: Record<string, unknown> = { title };
      if (String(p.notes || "").trim()) body.body = { content: String(p.notes).trim(), contentType: "text" };
      const dueRaw = String(p.due || "").trim();
      if (dueRaw) {
        const isoDue = /^\d{4}-\d{2}-\d{2}$/.test(dueRaw) ? `${dueRaw}T00:00:00.000Z` : dueRaw;
        body.dueDateTime = { dateTime: isoDue, timeZone: "UTC" };
      }
      const res = await fetch(`${MS_GRAPH_BASE}/me/todo/lists/${encodeURIComponent(listId)}/tasks`, {
        method: "POST",
        headers: { Authorization: `Bearer ${msToken}`, "Content-Type": "application/json" },
        body: JSON.stringify(body),
        signal: AbortSignal.timeout(20_000),
      });
      const val = await parseMsGraphResponseNode(res, "Microsoft To Do");
      return {
        ok: true,
        kind: action.kind,
        message: `Attività '${String(val.title || title)}' aggiunta a Microsoft To Do.`,
        item_id: String(val.id || ""),
      };
    }
    if (action.kind === "task_complete") {
      const taskId = String(p.task_id || p.id || "").trim();
      if (!taskId) throw new Error("ID attività mancante.");
      const rawList = String(p.list_id || "").trim();
      const listId = rawList && rawList !== "@default" ? rawList : await getMsDefaultTodoListIdNode(msToken);
      const completed = p.completed === undefined ? true : Boolean(p.completed);
      const res = await fetch(
        `${MS_GRAPH_BASE}/me/todo/lists/${encodeURIComponent(listId)}/tasks/${encodeURIComponent(taskId)}`,
        {
          method: "PATCH",
          headers: { Authorization: `Bearer ${msToken}`, "Content-Type": "application/json" },
          body: JSON.stringify({ status: completed ? "completed" : "notStarted" }),
          signal: AbortSignal.timeout(20_000),
        },
      );
      const val = await parseMsGraphResponseNode(res, "Microsoft To Do");
      return {
        ok: true,
        kind: action.kind,
        message: completed
          ? `Attività '${String(val.title || taskId)}' completata su Microsoft To Do.`
          : `Attività '${String(val.title || taskId)}' riaperta su Microsoft To Do.`,
        item_id: String(val.id || taskId),
      };
    }
    if (action.kind === "gmail_draft") {
      const to = String(p.to || "").trim();
      const subject = String(p.subject || "").trim();
      const bodyText = String(p.body || "").trim();
      if (!to || !subject) throw new Error("Destinatario e oggetto obbligatori per la bozza Outlook.");
      const res = await fetch(`${MS_GRAPH_BASE}/me/messages`, {
        method: "POST",
        headers: { Authorization: `Bearer ${msToken}`, "Content-Type": "application/json" },
        body: JSON.stringify({
          subject,
          body: { contentType: "Text", content: bodyText },
          toRecipients: [{ emailAddress: { address: to } }],
        }),
        signal: AbortSignal.timeout(20_000),
      });
      const val = await parseMsGraphResponseNode(res, "Outlook Mail");
      return {
        ok: true,
        kind: action.kind,
        message: `Bozza Outlook '${subject}' salvata nelle Bozze (nessun invio automatico).`,
        item_id: String(val.id || ""),
      };
    }
    throw new Error(`Tipo di azione Workspace non supportato: ${action.kind}`);
  }

  if (action.kind === "gmail_draft" && !status.google_gmail_enabled) {
    throw new Error("Gmail OAuth richiede un Client ID personale nella sezione Avanzate.");
  }

  const token = await exchangeGoogleRefreshTokenNode(loadVaultSecretsNode());
  if (action.kind === "calendar_create") {
    const summary = String(p.summary || "").trim();
    const startRaw = String(p.start || "").trim();
    const endRaw = String(p.end || "").trim();
    if (!summary || !startRaw) throw new Error("Titolo e inizio evento obbligatori.");
    const { start, end } = buildCalendarStartEndNode(startRaw, endRaw);
    const body: Record<string, unknown> = { summary, start, end };
    if (String(p.location || "").trim()) body.location = String(p.location).trim();
    if (String(p.description || "").trim()) body.description = String(p.description).trim();
    const res = await fetch(CALENDAR_EVENTS_URL, {
      method: "POST",
      headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
      body: JSON.stringify(body),
      signal: AbortSignal.timeout(20_000),
    });
    const ev = mapCalendarEventNode(await parseGoogleWorkspaceResponseNode(res, "Google Calendar"));
    return {
      ok: true,
      kind: action.kind,
      message: `Evento '${ev.summary}' creato su Google Calendar.`,
      item_id: ev.id,
      html_link: ev.html_link || undefined,
    };
  }

  if (action.kind === "calendar_update") {
    const eventId = String(p.event_id || p.id || "").trim();
    if (!eventId) throw new Error("ID evento mancante.");
    const body: Record<string, unknown> = {};
    if (String(p.summary || "").trim()) body.summary = String(p.summary).trim();
    if (String(p.location || "").trim()) body.location = String(p.location).trim();
    if (String(p.description || "").trim()) body.description = String(p.description).trim();
    if (String(p.start || "").trim()) {
      const { start, end } = buildCalendarStartEndNode(String(p.start).trim(), String(p.end || "").trim());
      body.start = start;
      if (String(p.end || "").trim()) body.end = end;
    }
    const res = await fetch(`${CALENDAR_EVENTS_URL}/${encodeURIComponent(eventId)}`, {
      method: "PATCH",
      headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
      body: JSON.stringify(body),
      signal: AbortSignal.timeout(20_000),
    });
    const ev = mapCalendarEventNode(await parseGoogleWorkspaceResponseNode(res, "Google Calendar"));
    return {
      ok: true,
      kind: action.kind,
      message: `Evento '${ev.summary}' aggiornato su Google Calendar.`,
      item_id: ev.id,
      html_link: ev.html_link || undefined,
    };
  }

  if (action.kind === "task_create") {
    const title = String(p.title || "").trim();
    if (!title) throw new Error("Titolo attività obbligatorio.");
    const body: Record<string, unknown> = { title };
    if (String(p.notes || "").trim()) body.notes = String(p.notes).trim();
    const dueRaw = String(p.due || "").trim();
    if (dueRaw) {
      body.due = /^\d{4}-\d{2}-\d{2}$/.test(dueRaw) ? `${dueRaw}T00:00:00.000Z` : dueRaw;
    }
    const res = await fetch(TASKS_DEFAULT_URL, {
      method: "POST",
      headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
      body: JSON.stringify(body),
      signal: AbortSignal.timeout(20_000),
    });
    const val = await parseGoogleWorkspaceResponseNode(res, "Google Tasks");
    return {
      ok: true,
      kind: action.kind,
      message: `Attività '${String(val.title || title)}' aggiunta a Google Tasks.`,
      item_id: String(val.id || ""),
    };
  }

  if (action.kind === "task_complete") {
    const taskId = String(p.task_id || p.id || "").trim();
    const listId = String(p.list_id || "@default").trim() || "@default";
    const completed = p.completed === undefined ? true : Boolean(p.completed);
    if (!taskId) throw new Error("ID attività mancante.");
    const res = await fetch(
      `https://tasks.googleapis.com/tasks/v1/lists/${encodeURIComponent(listId)}/tasks/${encodeURIComponent(taskId)}`,
      {
        method: "PATCH",
        headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
        body: JSON.stringify(completed ? { status: "completed" } : { status: "needsAction", completed: null }),
        signal: AbortSignal.timeout(20_000),
      },
    );
    const val = await parseGoogleWorkspaceResponseNode(res, "Google Tasks");
    return {
      ok: true,
      kind: action.kind,
      message: completed
        ? `Attività '${String(val.title || taskId)}' completata su Google Tasks.`
        : `Attività '${String(val.title || taskId)}' riaperta su Google Tasks.`,
      item_id: String(val.id || taskId),
    };
  }

  if (action.kind === "gmail_draft") {
    const to = String(p.to || "").trim();
    const subject = String(p.subject || "").trim();
    const bodyText = String(p.body || "").trim();
    if (!to || !subject) throw new Error("Destinatario e oggetto obbligatori per la bozza Gmail.");
    const encodedSubj = `=?UTF-8?B?${Buffer.from(subject, "utf8").toString("base64")}?=`;
    const mime =
      `To: ${to}\r\nSubject: ${encodedSubj}\r\nMIME-Version: 1.0\r\n` +
      `Content-Type: text/plain; charset=UTF-8\r\nContent-Transfer-Encoding: 8bit\r\n\r\n${bodyText}`;
    const raw = Buffer.from(mime, "utf8").toString("base64url");
    const res = await fetch(GMAIL_DRAFTS_URL, {
      method: "POST",
      headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
      body: JSON.stringify({ message: { raw } }),
      signal: AbortSignal.timeout(20_000),
    });
    const val = await parseGoogleWorkspaceResponseNode(res, "Gmail");
    return {
      ok: true,
      kind: action.kind,
      message: `Bozza Gmail '${subject}' salvata nelle Bozze (nessun invio automatico).`,
      item_id: String(val.id || ""),
    };
  }

  throw new Error(`Tipo di azione Workspace non supportato: ${action.kind}`);
}

// ============================================================================
// 15. Motore Proattivo, Abitudini & Briefing Mattutino (Fase 4)
// ============================================================================

export interface ProactivePreferencesNode {
  enabled: boolean;
  native_notifications: boolean;
  morning_briefing_enabled: boolean;
  morning_briefing_hour: number;
  calendar_weather_alerts: boolean;
  calendar_lead_minutes: number;
  quiet_hours_start: number;
  quiet_hours_end: number;
  battery_alerts: boolean;
  urgent_email_alerts: boolean;
  priority_senders: string;
  briefing_refresh_minutes: number;
}

export interface UrgentEmailItemNode {
  id: string;
  provider: string;
  from: string;
  subject: string;
  reason: string;
}

export interface UserHabitsSummaryNode {
  total_interactions: number;
  peak_hour: number | null;
  typical_active_window: string;
  top_topics: string[];
  favorite_cities: string[];
  last_interaction_at: string;
}

export interface ProactiveAlertNode {
  id: string;
  kind: string;
  severity: "info" | "warning";
  title: string;
  body: string;
  created_at: string;
  action_prompt: string;
  dismissed: boolean;
}

export interface MorningBriefingSnapshotNode {
  date: string;
  generated_at: string;
  greeting: string;
  weather_summary: string;
  events_count: number;
  events_summary: string[];
  tasks_count: number;
  tasks_summary: string[];
  unread_emails_count: number;
  urgent_emails_count: number;
  urgent_emails: UrgentEmailItemNode[];
  weather_agenda_advice: string[];
  spoken_script: string;
  notes_count: number;
  highlights: string[];
  chat_prompt: string;
}

export interface ProactiveStateNode {
  prefs: ProactivePreferencesNode;
  habits: UserHabitsSummaryNode;
  alerts: ProactiveAlertNode[];
  briefing: MorningBriefingSnapshotNode | null;
  quiet_hours_active: boolean;
  last_evaluated_at: string;
}

export interface ProactiveEvaluateResponseNode {
  state: ProactiveStateNode;
  new_alerts: ProactiveAlertNode[];
}

interface StoredHabitsNode {
  total_interactions: number;
  hour_counts: number[];
  topic_counts: Record<string, number>;
  city_counts: Record<string, number>;
  last_interaction_at: string;
}

const META_PROACTIVE_PREFS = "proactive_prefs_json";
const META_PROACTIVE_HABITS = "proactive_habits_json";
const META_PROACTIVE_ALERTS = "proactive_alerts_json";
const META_PROACTIVE_BRIEFING = "proactive_briefing_json";
const META_PROACTIVE_LAST_EVAL = "proactive_last_eval_at";

const DEFAULT_PROACTIVE_PREFS: ProactivePreferencesNode = {
  enabled: true,
  native_notifications: true,
  morning_briefing_enabled: true,
  morning_briefing_hour: 8,
  calendar_weather_alerts: true,
  calendar_lead_minutes: 45,
  quiet_hours_start: 22,
  quiet_hours_end: 7,
  battery_alerts: true,
  urgent_email_alerts: true,
  priority_senders: "",
  briefing_refresh_minutes: 30,
};

function sanitizeProactivePrefsNode(raw?: Partial<ProactivePreferencesNode> | null): ProactivePreferencesNode {
  const merged = { ...DEFAULT_PROACTIVE_PREFS, ...(raw || {}) };
  const clamp = (n: number, min: number, max: number) => Math.max(min, Math.min(max, Math.round(Number(n) || min)));
  const rawRefresh = Number(merged.briefing_refresh_minutes);
  const refreshMinutes =
    Number.isFinite(rawRefresh) && rawRefresh === 0
      ? 0
      : clamp(Number.isFinite(rawRefresh) ? rawRefresh : 30, 5, 720);
  return {
    enabled: Boolean(merged.enabled),
    native_notifications: Boolean(merged.native_notifications),
    morning_briefing_enabled: Boolean(merged.morning_briefing_enabled),
    morning_briefing_hour: clamp(merged.morning_briefing_hour, 5, 12),
    calendar_weather_alerts: Boolean(merged.calendar_weather_alerts),
    calendar_lead_minutes: clamp(merged.calendar_lead_minutes, 10, 240),
    quiet_hours_start: ((Math.round(Number(merged.quiet_hours_start) || 0) % 24) + 24) % 24,
    quiet_hours_end: ((Math.round(Number(merged.quiet_hours_end) || 0) % 24) + 24) % 24,
    battery_alerts: Boolean(merged.battery_alerts),
    urgent_email_alerts: merged.urgent_email_alerts !== false,
    priority_senders: String(merged.priority_senders || "").trim(),
    briefing_refresh_minutes: refreshMinutes,
  };
}

function briefingGreetingBucketNode(hour: number): number {
  if (hour < 13) return 0;
  if (hour < 18) return 1;
  return 2;
}

function briefingNeedsPeriodicRefreshNode(
  now: Date,
  existing: MorningBriefingSnapshotNode | null,
  refreshMinutes: number,
): boolean {
  if (refreshMinutes === 0) return false;
  if (!existing) return true;
  if (existing.date !== formatLocalIsoDateNode(now)) return true;
  const gen = new Date(String(existing.generated_at || ""));
  if (Number.isNaN(gen.getTime())) return true;
  if (briefingGreetingBucketNode(gen.getHours()) !== briefingGreetingBucketNode(now.getHours())) {
    return true;
  }
  return (now.getTime() - gen.getTime()) / 60_000 >= refreshMinutes;
}

function classifyUrgentEmailsNode(emails: GmailSummaryNode[], prioritySenders: string): UrgentEmailItemNode[] {
  const vipTokens = prioritySenders
    .split(/[,;]/)
    .map((s) => s.trim().toLowerCase())
    .filter((s) => s.length >= 2);
  const urgentKeywords = [
    "urgente", "urgent", "asap", "scadenza", "deadline", "entro oggi", "importante",
    "important", "azione richiesta", "action required", "fattura", "pagamento", "bonifico",
    "volo", "treno", "sicurezza", "allerta",
  ];
  const replyHints = ["conferma", "rispond", "in attesa", "fammi sapere"];

  const ranked: Array<{ prio: number; item: UrgentEmailItemNode }> = [];
  for (const m of emails) {
    if (!m.unread) continue;
    const fromLow = (m.from || "").toLowerCase();
    const subjLow = (m.subject || "").toLowerCase();
    const snipLow = (m.snippet || "").toLowerCase();
    const isVip = vipTokens.length > 0 && vipTokens.some((t) => fromLow.includes(t) || subjLow.includes(t));
    const isKw = urgentKeywords.some((k) => subjLow.includes(k) || snipLow.includes(k));
    const needsReply = subjLow.includes("?") || replyHints.some((h) => snipLow.includes(h));
    if (!isVip && !isKw && !needsReply) continue;
    const prio = isVip ? 0 : isKw ? 1 : 2;
    const reason = isVip ? "Mittente prioritario" : isKw ? "Urgente / Scadenza" : "Richiede risposta";
    ranked.push({
      prio,
      item: {
        id: m.id,
        provider: m.provider || "google",
        from: (m.from || "").trim(),
        subject: (m.subject || "").trim() || "(Senza oggetto)",
        reason,
      },
    });
  }
  ranked.sort((a, b) => a.prio - b.prio);
  return ranked.slice(0, 4).map((r) => r.item);
}

function isQuietHoursNode(hour: number, start: number, end: number): boolean {
  const h = ((hour % 24) + 24) % 24;
  const s = ((start % 24) + 24) % 24;
  const e = ((end % 24) + 24) % 24;
  if (s === e) return false;
  return s < e ? h >= s && h < e : h >= s || h < e;
}

function loadProactivePrefsNode(): ProactivePreferencesNode {
  const raw = getMetaValueNode(META_PROACTIVE_PREFS);
  if (!raw) return { ...DEFAULT_PROACTIVE_PREFS };
  try {
    return sanitizeProactivePrefsNode(JSON.parse(raw) as Partial<ProactivePreferencesNode>);
  } catch {
    return { ...DEFAULT_PROACTIVE_PREFS };
  }
}

function loadHabitsNode(): StoredHabitsNode {
  const fallback: StoredHabitsNode = {
    total_interactions: 0,
    hour_counts: new Array(24).fill(0),
    topic_counts: {},
    city_counts: {},
    last_interaction_at: "",
  };
  const raw = getMetaValueNode(META_PROACTIVE_HABITS);
  if (!raw) return fallback;
  try {
    const parsed = JSON.parse(raw) as Partial<StoredHabitsNode>;
    const hours = Array.isArray(parsed.hour_counts) ? parsed.hour_counts.slice(0, 24) : [];
    while (hours.length < 24) hours.push(0);
    return {
      total_interactions: Math.max(0, Number(parsed.total_interactions) || 0),
      hour_counts: hours.map((n) => Math.max(0, Number(n) || 0)),
      topic_counts: parsed.topic_counts && typeof parsed.topic_counts === "object" ? parsed.topic_counts : {},
      city_counts: parsed.city_counts && typeof parsed.city_counts === "object" ? parsed.city_counts : {},
      last_interaction_at: String(parsed.last_interaction_at || ""),
    };
  } catch {
    return fallback;
  }
}

function detectTopicsNode(text: string): string[] {
  const lower = text.toLowerCase();
  if (lower.trim().length < 3) return [];
  const rules: Array<[string, string[]]> = [
    ["Programmazione & Tech", ["codice", "rust", "typescript", "javascript", "python", "git", "bug", "errore", "server", "api", "database", "android", "tauri", "app", "pc"]],
    ["Calendario & Impegni", ["calendario", "appuntamento", "riunione", "meeting", "evento", "domani", "oggi", "agenda", "scadenza", "ricorda", "promemoria"]],
    ["Email & Comunicazioni", ["email", "mail", "gmail", "outlook", "posta", "messaggio", "bozza", "rispondi", "mittente"]],
    ["Meteo & Spostamenti", ["meteo", "tempo", "pioggia", "sole", "ombrello", "temperatura", "traffico", "strada", "percorso", "viaggio", "treno", "volo"]],
    ["Lavoro & Produttività", ["lavoro", "progetto", "cliente", "task", "attività", "presentazione", "report", "ufficio", "fattura"]],
    ["Finanza & Spese", ["euro", "banca", "spesa", "budget", "stipendio", "invest", "azioni", "crypto", "prezzo"]],
    ["Salute & Sport", ["palestra", "corsa", "allenamento", "medico", "salute", "sonno", "dieta", "cibo", "ricetta"]],
    ["Studio & Ricerca", ["spiega", "studia", "università", "esame", "libro", "articolo", "storia", "scienza", "traduci"]],
  ];
  const matched: string[] = [];
  for (const [label, kws] of rules) {
    if (kws.some((kw) => lower.includes(kw))) matched.push(label);
    if (matched.length >= 3) break;
  }
  return matched;
}

function registraInterazioneAbitudiniNode(message: string): void {
  const habits = loadHabitsNode();
  const hr = Math.max(0, Math.min(23, new Date().getHours()));
  habits.total_interactions += 1;
  habits.hour_counts[hr] = (habits.hour_counts[hr] || 0) + 1;
  for (const topic of detectTopicsNode(message)) {
    habits.topic_counts[topic] = (habits.topic_counts[topic] || 0) + 1;
  }
  habits.last_interaction_at = new Date().toISOString();
  setMetaValueNode(META_PROACTIVE_HABITS, JSON.stringify(habits));
}

function registraCittaAbitudiniNode(city: string): void {
  const clean = city.trim();
  if (!clean || clean === "--" || clean.toLowerCase() === "posizione gps") return;
  const habits = loadHabitsNode();
  habits.city_counts[clean] = (habits.city_counts[clean] || 0) + 1;
  setMetaValueNode(META_PROACTIVE_HABITS, JSON.stringify(habits));
}

function summarizeHabitsNode(raw: StoredHabitsNode): UserHabitsSummaryNode {
  let peakHour: number | null = null;
  let bestCount = 0;
  for (let i = 0; i < 24; i += 1) {
    if ((raw.hour_counts[i] || 0) > bestCount) {
      bestCount = raw.hour_counts[i] || 0;
      peakHour = i;
    }
  }
  const activeWindow =
    peakHour === null
      ? "In fase di apprendimento"
      : peakHour >= 5 && peakHour <= 8
        ? "Mattina presto (05:00-09:00)"
        : peakHour >= 9 && peakHour <= 12
          ? "Mattina (09:00-13:00)"
          : peakHour >= 13 && peakHour <= 17
            ? "Pomeriggio (13:00-18:00)"
            : peakHour >= 18 && peakHour <= 21
              ? "Sera (18:00-22:00)"
              : "Notte (22:00-05:00)";

  const topTopics = Object.entries(raw.topic_counts)
    .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
    .slice(0, 4)
    .map(([k]) => k);
  const favoriteCities = Object.entries(raw.city_counts)
    .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
    .slice(0, 3)
    .map(([k]) => k);

  return {
    total_interactions: raw.total_interactions,
    peak_hour: peakHour,
    typical_active_window: activeWindow,
    top_topics: topTopics,
    favorite_cities: favoriteCities,
    last_interaction_at: raw.last_interaction_at,
  };
}

function loadProactiveAlertsNode(): ProactiveAlertNode[] {
  const raw = getMetaValueNode(META_PROACTIVE_ALERTS);
  if (!raw) return [];
  try {
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? (parsed as ProactiveAlertNode[]) : [];
  } catch {
    return [];
  }
}

function loadProactiveBriefingNode(): MorningBriefingSnapshotNode | null {
  const raw = getMetaValueNode(META_PROACTIVE_BRIEFING);
  if (!raw) return null;
  try {
    return JSON.parse(raw) as MorningBriefingSnapshotNode;
  } catch {
    return null;
  }
}

function formatLocalIsoDateNode(d: Date): string {
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

function costruisciBloccoAbitudiniPromptNode(): string {
  const habits = summarizeHabitsNode(loadHabitsNode());
  const alerts = loadProactiveAlertsNode().filter((a) => !a.dismissed).slice(0, 3);
  const briefing = loadProactiveBriefingNode();
  const today = formatLocalIsoDateNode(new Date());
  const lines: string[] = [];

  if (habits.total_interactions > 0) {
    lines.push(
      `- Interazioni totali sul dispositivo: ${habits.total_interactions} (fascia più attiva: ${habits.typical_active_window}).`,
    );
  }
  if (habits.top_topics.length > 0) {
    lines.push(`- Temi ricorrenti dell'utente: ${habits.top_topics.join(", ")}.`);
  }
  if (habits.favorite_cities.length > 0) {
    lines.push(`- Località consultate di frequente: ${habits.favorite_cities.join(", ")}.`);
  }
  if (briefing && briefing.date === today && briefing.highlights.length > 0) {
    lines.push(`- Briefing di oggi (${briefing.date}): ${briefing.highlights.slice(0, 3).join(" | ")}.`);
  }
  if (alerts.length > 0) {
    lines.push(`- Avvisi proattivi attualmente aperti: ${alerts.map((a) => a.title).join("; ")}.`);
  }
  return lines.join("\n");
}

/** Restituisce stato completo, abitudini, alert e briefing del motore proattivo. */
export function ottieniStatoProattivo(): ProactiveStateNode {
  const prefs = loadProactivePrefsNode();
  const habits = summarizeHabitsNode(loadHabitsNode());
  const quietHoursActive = isQuietHoursNode(new Date().getHours(), prefs.quiet_hours_start, prefs.quiet_hours_end);
  const alerts = loadProactiveAlertsNode().filter((a) => !a.dismissed).slice(0, 15);
  const briefing = loadProactiveBriefingNode();
  const lastEvaluatedAt = getMetaValueNode(META_PROACTIVE_LAST_EVAL);
  return {
    prefs,
    habits,
    alerts,
    briefing,
    quiet_hours_active: quietHoursActive,
    last_evaluated_at: lastEvaluatedAt,
  };
}

/** Salva le preferenze proattive in `kv_meta` e restituisce lo stato aggiornato. */
export function salvaPreferenzeProattive(prefs: Partial<ProactivePreferencesNode>): ProactiveStateNode {
  const clean = sanitizeProactivePrefsNode(prefs);
  setMetaValueNode(META_PROACTIVE_PREFS, JSON.stringify(clean));
  return ottieniStatoProattivo();
}

/** Chiude un alert proattivo mantenendo la deduplicazione giornaliera. */
export function chiudiAlertProattivo(alertId: string): ProactiveStateNode {
  const target = alertId.trim();
  if (target) {
    const alerts = loadProactiveAlertsNode();
    let changed = false;
    for (const a of alerts) {
      if (a.id === target && !a.dismissed) {
        a.dismissed = true;
        changed = true;
      }
    }
    if (changed) {
      setMetaValueNode(META_PROACTIVE_ALERTS, JSON.stringify(alerts));
    }
  }
  return ottieniStatoProattivo();
}

/** Azzera tutte le abitudini locali apprese su questo dispositivo. */
export function azzeraAbitudiniProattive(): ProactiveStateNode {
  deleteMetaValueNode(META_PROACTIVE_HABITS);
  return ottieniStatoProattivo();
}

/** Valuta le regole proattive (Briefing Mattutino, meteo+calendario, scadenze, batteria). */
export async function valutaMotoreProattivo(
  forceBriefing = false,
  weatherContext?: WeatherData | null,
): Promise<ProactiveEvaluateResponseNode> {
  const prefs = loadProactivePrefsNode();
  const now = new Date();
  const nowHour = now.getHours();
  const quietNow = isQuietHoursNode(nowHour, prefs.quiet_hours_start, prefs.quiet_hours_end);

  if (!prefs.enabled && !forceBriefing) {
    return { state: ottieniStatoProattivo(), new_alerts: [] };
  }
  if (quietNow && !forceBriefing) {
    setMetaValueNode(META_PROACTIVE_LAST_EVAL, now.toISOString());
    return { state: ottieniStatoProattivo(), new_alerts: [] };
  }

  let resolvedWeather: WeatherData | null = weatherContext && weatherContext.ok ? weatherContext : null;
  if (!resolvedWeather) {
    try {
      const w = await ottieniMeteoDettagliato({});
      if (w.ok) resolvedWeather = w;
    } catch { }
  }

  const cloud = ottieniStatoCloudSync();
  let events: CalendarEventNode[] = [];
  let tasks: GoogleTaskItemNode[] = [];
  let emails: GmailSummaryNode[] = [];
  if (cloud.connected || cloud.microsoft_connected) {
    try {
      const ov = await ottieniPanoramicaWorkspace();
      events = ov.calendar_events;
      tasks = ov.tasks;
      emails = ov.recent_emails;
    } catch { }
  }

  const stats = ottieniStatoPc();
  const mem = caricaMemoria();
  const storedAlerts = loadProactiveAlertsNode();
  let briefing = loadProactiveBriefingNode();
  const newAlerts: ProactiveAlertNode[] = [];
  const todayIso = formatLocalIsoDateNode(now);

  const pushUnique = (cand: ProactiveAlertNode) => {
    if (storedAlerts.some((a) => a.id === cand.id)) return;
    newAlerts.push(cand);
    storedAlerts.unshift(cand);
  };

  // 1. Briefing Mattutino (automatico nella finestra mattutina, on-demand o refresh periodico silenzioso)
  const alreadyToday = briefing?.date === todayIso;
  const autoDue =
    prefs.morning_briefing_enabled &&
    !quietNow &&
    !alreadyToday &&
    nowHour >= prefs.morning_briefing_hour &&
    nowHour < 13;
  const periodicRefreshDue =
    prefs.enabled && briefingNeedsPeriodicRefreshNode(now, briefing, prefs.briefing_refresh_minutes);

  if (forceBriefing || autoDue || periodicRefreshDue) {
    const nome = ottieniNomeUtente().trim();
    const baseSaluto = nowHour < 13 ? "Buongiorno" : nowHour < 18 ? "Buon pomeriggio" : "Buonasera";
    const greeting = nome ? `${baseSaluto} ${nome}, ecco il tuo briefing di oggi.` : `${baseSaluto}! Ecco il tuo riepilogo di oggi.`;
    const weatherSummary = resolvedWeather
      ? (() => {
          const f0 = resolvedWeather.forecast?.[0];
          const extra = f0 ? ` · min ${f0.min_c}°/max ${f0.max_c}°C · pioggia ${f0.rain_chance}%` : "";
          return `${resolvedWeather.citta}: ${resolvedWeather.temp_c}°C, ${resolvedWeather.desc}${extra}`;
        })()
      : "Meteo locale non disponibile al momento.";

    const eventsSummary = events
      .filter((ev) => {
        const d = ev.all_day ? null : new Date(ev.start);
        if (ev.all_day) return ev.start.startsWith(todayIso);
        return d && !Number.isNaN(d.getTime()) && formatLocalIsoDateNode(d) === todayIso;
      })
      .map((ev) => {
        if (ev.all_day) return `Tutto il giorno — ${ev.summary}`;
        const d = new Date(ev.start);
        const hhmm = d.toLocaleTimeString("it-IT", { hour: "2-digit", minute: "2-digit" });
        return `${hhmm} — ${ev.summary}${ev.location ? ` (${ev.location})` : ""}`;
      });

    const openTasks = tasks.filter((t) => !t.completed);
    const tasksSummary = openTasks.slice(0, 5).map((t) => (t.due ? `${t.title} (scad. ${t.due.slice(0, 10)})` : t.title));
    const unreadEmailsCount = emails.filter((e) => e.unread).length;
    const urgentEmails = classifyUrgentEmailsNode(emails, prefs.priority_senders);
    const urgentEmailsCount = urgentEmails.length;
    const notesCount = mem.fatti.length;

    const weatherAgendaAdvice: string[] = [];
    if (resolvedWeather) {
      const f0 = resolvedWeather.forecast?.[0];
      const chance = f0?.rain_chance ?? 0;
      const dLow = (resolvedWeather.desc || "").toLowerCase();
      const windN = Number(resolvedWeather.wind_kmph);
      const tempN = Number(resolvedWeather.temp_c);
      let condNote = "";
      if (["piogg", "temporal", "rovesc", "pioviggin", "neve"].some((w) => dLow.includes(w)) || chance >= 50) {
        condNote = `${resolvedWeather.desc}${chance > 0 ? ` (${chance}%)` : ""}: porta ombrello o parti con anticipo`;
      } else if (Number.isFinite(windN) && windN >= 35) {
        condNote = `vento forte (${Math.round(windN)} km/h): attenzione negli spostamenti`;
      } else if (Number.isFinite(tempN) && tempN <= 6) {
        condNote = `temperatura rigida (${Math.round(tempN)}°C): vestiti pesante`;
      } else if (Number.isFinite(tempN) && tempN >= 33) {
        condNote = `caldo intenso (${Math.round(tempN)}°C): evita ore centrali esposte`;
      }
      if (condNote) {
        for (const ev of events) {
          if (ev.all_day || !ev.start) continue;
          const d = new Date(ev.start);
          if (Number.isNaN(d.getTime()) || formatLocalIsoDateNode(d) !== todayIso) continue;
          const hhmm = d.toLocaleTimeString("it-IT", { hour: "2-digit", minute: "2-digit" });
          const place = ev.location ? ` (${ev.location})` : "";
          weatherAgendaAdvice.push(`${hhmm} ${ev.summary}${place} — ${condNote}`);
          if (weatherAgendaAdvice.length >= 3) break;
        }
      }
    }

    const highlights = [`Meteo: ${weatherSummary}`];
    highlights.push(
      eventsSummary.length > 0
        ? `Agenda oggi (${eventsSummary.length} impegni): ${eventsSummary.slice(0, 2).join(" · ")}`
        : "Agenda oggi: nessun evento imminente rilevato.",
    );
    if (weatherAgendaAdvice.length > 0) {
      highlights.push(`Incrocio Meteo × Agenda: ${weatherAgendaAdvice[0]}`);
    }
    if (urgentEmails.length > 0) {
      highlights.push(
        `Email urgenti (${urgentEmailsCount}): ${urgentEmails.slice(0, 2).map((u) => `${u.subject} (${u.reason})`).join(", ")}`,
      );
    } else if (unreadEmailsCount > 0) {
      highlights.push(`Posta in arrivo: ${unreadEmailsCount} email non lette.`);
    }
    if (openTasks.length > 0) highlights.push(`Attività aperte: ${openTasks.length} da completare.`);
    if (notesCount > 0) highlights.push(`Appunti salvati nella chat attiva: ${notesCount}.`);

    const speechParts: string[] = [greeting];
    if (resolvedWeather) {
      speechParts.push(`A ${resolvedWeather.citta} ci sono ${resolvedWeather.temp_c} gradi con ${resolvedWeather.desc.toLowerCase()}.`);
    }
    if (eventsSummary.length === 0) {
      speechParts.push("Oggi non risultano eventi in calendario.");
    } else {
      speechParts.push(`Hai ${eventsSummary.length} ${eventsSummary.length === 1 ? "impegno" : "impegni"} in agenda oggi, il primo è ${eventsSummary[0].replace(" — ", " alle ")}.`);
    }
    if (weatherAgendaAdvice.length > 0) {
      speechParts.push(`Consiglio meteo per l'agenda: ${weatherAgendaAdvice[0]}.`);
    }
    if (urgentEmails.length > 0) {
      speechParts.push(`Segnalo ${urgentEmailsCount} email urgente in posta: ${urgentEmails[0].subject}.`);
    }
    if (openTasks.length > 0) {
      speechParts.push(`Restano ${openTasks.length} attività aperte da completare.`);
    }

    const snap: MorningBriefingSnapshotNode = {
      date: todayIso,
      generated_at: now.toISOString(),
      greeting,
      weather_summary: weatherSummary,
      events_count: eventsSummary.length,
      events_summary: eventsSummary,
      tasks_count: openTasks.length,
      tasks_summary: tasksSummary,
      unread_emails_count: unreadEmailsCount,
      urgent_emails_count: urgentEmailsCount,
      urgent_emails: urgentEmails,
      weather_agenda_advice: weatherAgendaAdvice,
      spoken_script: speechParts.join(" "),
      notes_count: notesCount,
      highlights,
      chat_prompt:
        "Preparami un briefing sintetico e operativo per organizzare la giornata di oggi tra meteo, impegni in calendario, email urgenti e attività aperte.",
    };
    briefing = snap;
    setMetaValueNode(META_PROACTIVE_BRIEFING, JSON.stringify(snap));

    if (forceBriefing || autoDue) {
      const alertId = `briefing:${todayIso}`;
      const bAlert: ProactiveAlertNode = {
        id: alertId,
        kind: "morning_briefing",
        severity: "info",
        title: `Briefing del giorno · ${now.toLocaleDateString("it-IT", { day: "2-digit", month: "2-digit" })}`,
        body: highlights.slice(0, 3).join(" · "),
        created_at: now.toISOString(),
        action_prompt: snap.chat_prompt,
        dismissed: false,
      };
      const existingIdx = storedAlerts.findIndex((a) => a.id === alertId);
      if (existingIdx >= 0) {
        if (forceBriefing) {
          storedAlerts[existingIdx] = bAlert;
          newAlerts.push(bAlert);
        }
      } else {
        newAlerts.push(bAlert);
        storedAlerts.unshift(bAlert);
      }
    }
  }

  if (!quietNow && prefs.enabled) {
    // 2 & 3. Meteo + Eventi in calendario
    const adverseWords = ["piogg", "temporal", "rovesc", "pioviggin", "neve", "grandin", "burrasc"];
    let hasRain = false;
    let rainDetail = "";
    if (resolvedWeather) {
      const f0 = resolvedWeather.forecast?.[0];
      const chance = f0?.rain_chance ?? 0;
      const dLow = (resolvedWeather.desc || "").toLowerCase();
      const fLow = (f0?.desc || "").toLowerCase();
      if (adverseWords.some((w) => dLow.includes(w) || fLow.includes(w)) || chance >= 50) {
        hasRain = true;
        rainDetail = chance > 0 ? `${resolvedWeather.desc} (probabilità ${chance}%)` : resolvedWeather.desc;
      }
    }

    for (const ev of events) {
      if (ev.all_day || !ev.start) continue;
      const evDate = new Date(ev.start);
      if (Number.isNaN(evDate.getTime())) continue;
      const mins = Math.floor((evDate.getTime() - now.getTime()) / 60_000);
      if (mins < -10 || mins > 720) continue;

      const hhmm = evDate.toLocaleTimeString("it-IT", { hour: "2-digit", minute: "2-digit" });
      const evKey = (ev.id || `${ev.summary}-${hhmm}`).trim();
      const placeSuffix = ev.location ? ` a ${ev.location}` : "";

      if (prefs.calendar_weather_alerts && hasRain) {
        pushUnique({
          id: `cal_weather:${todayIso}:${evKey}`,
          kind: "calendar_weather",
          severity: "warning",
          title: `Meteo prima di "${ev.summary}" (${hhmm})`,
          body: `Previsto ${rainDetail} prima dell'impegno delle ${hhmm}${placeSuffix}: valuta ombrello o partenza anticipata.`,
          created_at: now.toISOString(),
          action_prompt: `Tra quanto inizia "${ev.summary}" delle ${hhmm}${placeSuffix} e come mi conviene organizzarmi considerando il meteo (${rainDetail})?`,
          dismissed: false,
        });
      }

      if (mins >= 1 && mins <= prefs.calendar_lead_minutes) {
        pushUnique({
          id: `cal_upcoming:${todayIso}:${evKey}`,
          kind: "calendar_upcoming",
          severity: "info",
          title: `Tra ${mins} min: ${ev.summary}`,
          body: `Appuntamento previsto alle ${hhmm}${placeSuffix}.`,
          created_at: now.toISOString(),
          action_prompt: `Riassumimi cosa mi serve per l'impegno "${ev.summary}" alle ${hhmm}${placeSuffix}.`,
          dismissed: false,
        });
      }
    }

    // 4. Attività in scadenza oggi
    const dueToday = tasks.filter((t) => !t.completed && String(t.due || "").startsWith(todayIso));
    if (dueToday.length > 0) {
      pushUnique({
        id: `task_due:${todayIso}:${dueToday.length}`,
        kind: "task_due",
        severity: "info",
        title: `${dueToday.length} attività in scadenza oggi`,
        body: dueToday.slice(0, 3).map((t) => t.title).join(", "),
        created_at: now.toISOString(),
        action_prompt: "Elenca le mie attività in scadenza oggi e suggerisci da quale iniziare.",
        dismissed: false,
      });
    }

    // 5. Batteria scarica
    if (
      prefs.battery_alerts &&
      typeof stats.battery_percent === "number" &&
      stats.battery_plugged === false &&
      stats.battery_percent <= 18
    ) {
      const slot = Math.floor(nowHour / 2);
      pushUnique({
        id: `battery_low:${todayIso}:${slot}`,
        kind: "battery_low",
        severity: "warning",
        title: `Batteria al ${Math.round(stats.battery_percent)}%`,
        body: "Dispositivo non collegato alla corrente: collega il caricabatterie appena possibile.",
        created_at: now.toISOString(),
        action_prompt: "Mostrami lo stato attuale di batteria e risorse del dispositivo.",
        dismissed: false,
      });
    }

    // 6. Email urgenti non lette o da mittenti prioritari
    if (prefs.urgent_email_alerts) {
      const urgentList = classifyUrgentEmailsNode(emails, prefs.priority_senders);
      if (urgentList.length > 0) {
        const top = urgentList[0];
        pushUnique({
          id: `urgent_email:${todayIso}:${urgentList.length}`,
          kind: "urgent_email",
          severity: "warning",
          title: urgentList.length === 1 ? `Email urgente: ${top.subject}` : `${urgentList.length} email urgenti in arrivo`,
          body: urgentList.slice(0, 2).map((u) => `${u.subject} — ${u.from} (${u.reason})`).join("; "),
          created_at: now.toISOString(),
          action_prompt: "Riassumimi le email urgenti ricevute oggi e preparami una bozza di risposta per la più importante.",
          dismissed: false,
        });
      }
    }
  }

  if (storedAlerts.length > 40) storedAlerts.length = 40;
  setMetaValueNode(META_PROACTIVE_ALERTS, JSON.stringify(storedAlerts));
  setMetaValueNode(META_PROACTIVE_LAST_EVAL, now.toISOString());

  return {
    state: ottieniStatoProattivo(),
    new_alerts: newAlerts,
  };
}

// ============================================================================
// 16. Controllo Multimediale, Sistema Avanzato, Screenshot & File Locali (Fase 7)
// ============================================================================

const META_ALLOWED_FILE_DIRS = "local_files_allowed_dirs_json";
const MAX_SCREENSHOTS_KEPT_NODE = 20;
const MAX_PREVIEW_BYTES_NODE = 2_600_000;

function isSensitiveLocalFileNode(name: string): boolean {
  const low = String(name || "").trim().toLowerCase();
  if (!low) return true;
  if (
    [
      ".env",
      "vault.enc",
      "atlas.db",
      "atlas.db-wal",
      "atlas.db-shm",
      ".atlas_device.key",
      "id_rsa",
      "id_ed25519",
      "keystore.properties",
    ].includes(low)
  ) {
    return true;
  }
  return (
    low.endsWith(".jks") ||
    low.endsWith(".keystore") ||
    low.endsWith(".pfx") ||
    low.endsWith(".p12") ||
    low.startsWith(".env.")
  );
}

function isReadableTextExtNode(ext: string): boolean {
  return [
    "txt", "md", "markdown", "json", "csv", "tsv", "log", "xml", "yaml", "yml",
    "ini", "toml", "cfg", "conf", "html", "htm", "css", "js", "mjs", "ts",
    "tsx", "jsx", "py", "rs", "java", "kt", "kts", "sql", "sh", "bat", "ps1",
    "c", "cpp", "h", "hpp", "go",
  ].includes(ext.trim().toLowerCase());
}

function sanitizeDirsListNode(dirs: string[]): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const raw of dirs) {
    const clean = String(raw || "").trim();
    if (!clean) continue;
    try {
      const real = fs.realpathSync(clean);
      if (!fs.statSync(real).isDirectory()) continue;
      const key = process.platform === "win32" ? real.toLowerCase() : real;
      if (!seen.has(key)) {
        seen.add(key);
        out.push(real);
      }
    } catch { }
  }
  return out;
}

function defaultAllowedDirsNode(): string[] {
  const home = os.homedir();
  const candidates = ["Desktop", "Documents", "Documenti", "Downloads", "Scaricati"].map((d) =>
    path.join(home, d),
  );
  const dirs = sanitizeDirsListNode(candidates);
  return dirs.length > 0 ? dirs : sanitizeDirsListNode([home]);
}

function ottieniCartelleFileAutorizzateNode(): string[] {
  const raw = getMetaValueNode(META_ALLOWED_FILE_DIRS);
  if (raw) {
    try {
      const parsed = JSON.parse(raw);
      if (Array.isArray(parsed)) {
        const clean = sanitizeDirsListNode(parsed.map(String));
        if (clean.length > 0 || parsed.length === 0) return clean;
      }
    } catch { }
  }
  return defaultAllowedDirsNode();
}

export function salvaCartelleFileAutorizzate(dirs: string[]): string[] {
  const clean = sanitizeDirsListNode(Array.isArray(dirs) ? dirs : []);
  setMetaValueNode(META_ALLOWED_FILE_DIRS, JSON.stringify(clean));
  return clean;
}

function validatePathInAllowedDirsNode(rawPath: string, allowedDirs: string[]): string {
  if (allowedDirs.length === 0) {
    throw new Error("Nessuna cartella locale autorizzata configurata.");
  }
  let realTarget: string;
  try {
    realTarget = fs.realpathSync(rawPath.trim());
  } catch {
    throw new Error(`Percorso non trovato o inaccessibile: ${rawPath}`);
  }
  const parts = realTarget.split(path.sep).map((p) => p.toLowerCase());
  if (parts.includes(".ssh") || parts.includes(".gnupg") || isSensitiveLocalFileNode(path.basename(realTarget))) {
    throw new Error("Accesso negato: questo file è protetto per sicurezza.");
  }
  for (const dir of allowedDirs) {
    try {
      const realDir = fs.realpathSync(dir);
      const cmpTarget = process.platform === "win32" ? realTarget.toLowerCase() : realTarget;
      const cmpDir = process.platform === "win32" ? realDir.toLowerCase() : realDir;
      if (cmpTarget === cmpDir || cmpTarget.startsWith(cmpDir + path.sep)) {
        return realTarget;
      }
    } catch { }
  }
  throw new Error(`Accesso negato: '${rawPath}' non è contenuto nelle cartelle autorizzate.`);
}

function runHiddenPowerShellNode(script: string): { ok: boolean; stdout: string; stderr: string } {
  const res = spawnSync(
    "powershell",
    ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script],
    { encoding: "utf-8", windowsHide: true, timeout: 15_000 },
  );
  return {
    ok: res.status === 0,
    stdout: String(res.stdout || ""),
    stderr: String(res.stderr || ""),
  };
}

function getBrightnessNode(): number | null {
  if (process.platform === "win32") {
    const r = runHiddenPowerShellNode(
      "(Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightness -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty CurrentBrightness)",
    );
    if (!r.ok) return null;
    const n = Number(r.stdout.trim());
    return Number.isFinite(n) ? Math.max(0, Math.min(100, Math.round(n))) : null;
  }
  if (process.platform === "linux") {
    const res = spawnSync("brightnessctl", ["-m"], { encoding: "utf-8", timeout: 3000 });
    if (res.status !== 0) return null;
    for (const part of String(res.stdout || "").split(",")) {
      if (part.trim().endsWith("%")) {
        const n = Number(part.trim().slice(0, -1));
        if (Number.isFinite(n)) return Math.max(0, Math.min(100, Math.round(n)));
      }
    }
  }
  return null;
}

export function ottieniStatoControlliDispositivo() {
  const isDesktop = ["win32", "linux", "darwin"].includes(process.platform);
  return {
    capabilities: {
      media: isDesktop,
      brightness: isDesktop,
      power: isDesktop,
      screenshot: isDesktop,
      files: true,
    },
    brightness_percent: getBrightnessNode(),
    allowed_dirs: ottieniCartelleFileAutorizzateNode(),
    screenshots_dir: path.join(DATA_DIR, "screenshots"),
    platform: process.platform === "win32" ? "windows" : process.platform,
  };
}

export function eseguiControlloMedia(action: string, value?: number | null) {
  const norm = String(action || "").trim().toLowerCase();
  if (process.platform === "win32") {
    const vkHeader =
      "Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public class AtlasMediaKey { [DllImport(\"user32.dll\")] public static extern void keybd_event(byte bVk, byte bScan, uint dwFlags, UIntPtr dwExtraInfo); public static void Tap(byte vk) { keybd_event(vk, 0, 0, UIntPtr.Zero); keybd_event(vk, 0, 2, UIntPtr.Zero); } }'; ";
    let script = "";
    let msg = "";
    const valNum = Math.max(0, Math.min(100, Math.round(Number(value ?? 4))));
    if (norm === "volume_up") {
      const taps = Math.max(1, Math.floor(Math.max(1, Math.min(50, valNum)) / 2));
      script = `${vkHeader} for ($i=0; $i -lt ${taps}; $i++) { [AtlasMediaKey]::Tap(0xAF) }`;
      msg = "Volume aumentato.";
    } else if (norm === "volume_down") {
      const taps = Math.max(1, Math.floor(Math.max(1, Math.min(50, valNum)) / 2));
      script = `${vkHeader} for ($i=0; $i -lt ${taps}; $i++) { [AtlasMediaKey]::Tap(0xAE) }`;
      msg = "Volume ridotto.";
    } else if (norm === "volume_mute") {
      script = `${vkHeader} [AtlasMediaKey]::Tap(0xAD)`;
      msg = "Audio silenziato / ripristinato.";
    } else if (norm === "volume_set") {
      const target = Math.max(0, Math.min(100, Math.round(Number(value ?? 40))));
      const upTaps = Math.floor(target / 2);
      script = `${vkHeader} for ($i=0; $i -lt 52; $i++) { [AtlasMediaKey]::Tap(0xAE) }; for ($j=0; $j -lt ${upTaps}; $j++) { [AtlasMediaKey]::Tap(0xAF) }`;
      msg = `Volume impostato a circa ${target}%.`;
    } else if (norm === "play_pause") {
      script = `${vkHeader} [AtlasMediaKey]::Tap(0xB3)`;
      msg = "Comando Play / Pausa inviato.";
    } else if (norm === "next_track") {
      script = `${vkHeader} [AtlasMediaKey]::Tap(0xB0)`;
      msg = "Passato alla traccia successiva.";
    } else if (norm === "prev_track") {
      script = `${vkHeader} [AtlasMediaKey]::Tap(0xB1)`;
      msg = "Tornato alla traccia precedente.";
    } else if (norm === "stop") {
      script = `${vkHeader} [AtlasMediaKey]::Tap(0xB2)`;
      msg = "Riproduzione multimediale arrestata.";
    } else {
      throw new Error(`Azione multimediale non riconosciuta: ${action}`);
    }
    const r = runHiddenPowerShellNode(script);
    if (!r.ok) throw new Error(`Errore comando multimediale: ${r.stderr}`);
    return { ok: true, action: norm, message: msg };
  }
  if (process.platform === "linux") {
    const map: Record<string, [string, string[], string]> = {
      volume_up: ["pactl", ["set-sink-volume", "@DEFAULT_SINK@", "+5%"], "Volume aumentato."],
      volume_down: ["pactl", ["set-sink-volume", "@DEFAULT_SINK@", "-5%"], "Volume ridotto."],
      volume_mute: ["pactl", ["set-sink-mute", "@DEFAULT_SINK@", "toggle"], "Audio silenziato / ripristinato."],
      volume_set: [
        "pactl",
        ["set-sink-volume", "@DEFAULT_SINK@", `${Math.max(0, Math.min(100, Math.round(Number(value ?? 40))))}%`],
        `Volume impostato al ${Math.max(0, Math.min(100, Math.round(Number(value ?? 40))))}%.`,
      ],
      play_pause: ["playerctl", ["play-pause"], "Play / Pausa inviato."],
      next_track: ["playerctl", ["next"], "Traccia successiva."],
      prev_track: ["playerctl", ["previous"], "Traccia precedente."],
      stop: ["playerctl", ["stop"], "Riproduzione arrestata."],
    };
    const item = map[norm];
    if (!item) throw new Error(`Azione multimediale non riconosciuta: ${action}`);
    execFileSync(item[0], item[1], { timeout: 3000 });
    return { ok: true, action: norm, message: item[2] };
  }
  return { ok: false, action: norm, message: "Controllo multimediale OS disponibile su PC Desktop." };
}

export function impostaLuminositaSchermo(percent: number) {
  const level = Math.max(10, Math.min(100, Math.round(Number(percent) || 70)));
  if (process.platform === "win32") {
    const r = runHiddenPowerShellNode(
      `$m = Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightnessMethods -ErrorAction SilentlyContinue | Select-Object -First 1; if ($null -eq $m) { exit 2 }; $m.WmiSetBrightness(1, ${level}) | Out-Null`,
    );
    if (!r.ok) {
      return {
        ok: false,
        action: "brightness",
        message: "Luminosità OS non regolabile su questo monitor (WMI/DDC non esposto).",
        brightness_percent: getBrightnessNode(),
      };
    }
    return {
      ok: true,
      action: "brightness",
      message: `Luminosità schermo impostata al ${level}%.`,
      brightness_percent: level,
    };
  }
  if (process.platform === "linux") {
    execFileSync("brightnessctl", ["set", `${level}%`], { timeout: 3000 });
    return {
      ok: true,
      action: "brightness",
      message: `Luminosità schermo impostata al ${level}%.`,
      brightness_percent: level,
    };
  }
  return { ok: false, action: "brightness", message: "Regolazione luminosità disponibile su PC Desktop." };
}

export function eseguiAzioneAlimentazione(action: string) {
  const norm = String(action || "").trim().toLowerCase();
  if (process.platform === "win32") {
    if (norm === "lock") {
      execFileSync("rundll32.exe", ["user32.dll,LockWorkStation"], { timeout: 4000 });
      return { ok: true, action: norm, message: "Schermo Windows bloccato." };
    }
    if (norm === "sleep") {
      execFileSync("rundll32.exe", ["powrprof.dll,SetSuspendState", "0,1,0"], { timeout: 4000 });
      return { ok: true, action: norm, message: "Sospensione del PC avviata." };
    }
    throw new Error(`Azione alimentazione non supportata: ${action}`);
  }
  if (process.platform === "linux") {
    if (norm === "lock") {
      execFileSync("loginctl", ["lock-session"], { timeout: 4000 });
      return { ok: true, action: norm, message: "Sessione bloccata." };
    }
    if (norm === "sleep") {
      execFileSync("systemctl", ["suspend"], { timeout: 4000 });
      return { ok: true, action: norm, message: "Sospensione avviata." };
    }
  }
  return { ok: false, action: norm, message: "Blocco e sospensione OS disponibili solo su Desktop." };
}

async function analizzaImmagineAiNode(base64Data: string, mimeType: string, prompt: string): Promise<string> {
  const promptText = prompt.trim() || "Descrivi in italiano in modo chiaro e sintetico cosa mostra questa immagine.";
  const gKey = ottieniGeminiApiKey();
  const oaKey = ottieniOpenAiApiKey();
  const anKey = ottieniAnthropicApiKey();

  if (chiaveValida(gKey)) {
    const [prov, mod] = await ottieniModelloAiAttivo();
    const model = prov === "gemini" && mod ? mod : "gemini-flash-latest";
    const url = `https://generativelanguage.googleapis.com/v1beta/models/${encodeURIComponent(model)}:generateContent?key=${encodeURIComponent(gKey)}`;
    const resp = await fetch(url, {
      method: "POST",
      headers: { "Content-Type": "application/json", "User-Agent": "aistudio-build" },
      body: JSON.stringify({
        contents: [
          {
            role: "user",
            parts: [{ text: promptText }, { inlineData: { mimeType, data: base64Data } }],
          },
        ],
      }),
    });
    if (resp.ok) {
      const data = (await resp.json()) as {
        candidates?: Array<{ content?: { parts?: Array<{ text?: string; thought?: boolean }> } }>;
      };
      const out = (data.candidates?.[0]?.content?.parts || [])
        .filter((p) => !p.thought && typeof p.text === "string")
        .map((p) => p.text)
        .join("")
        .trim();
      if (out) return out;
    }
  }

  if (chiaveValida(oaKey)) {
    const resp = await fetch("https://api.openai.com/v1/chat/completions", {
      method: "POST",
      headers: { "Content-Type": "application/json", Authorization: `Bearer ${oaKey}` },
      body: JSON.stringify({
        model: "gpt-4o-mini",
        messages: [
          {
            role: "user",
            content: [
              { type: "text", text: promptText },
              { type: "image_url", image_url: { url: `data:${mimeType};base64,${base64Data}` } },
            ],
          },
        ],
      }),
    });
    if (resp.ok) {
      const data = (await resp.json()) as { choices?: Array<{ message?: { content?: string } }> };
      const out = String(data.choices?.[0]?.message?.content || "").trim();
      if (out) return out;
    }
  }

  if (chiaveValida(anKey)) {
    const resp = await fetch("https://api.anthropic.com/v1/messages", {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        "x-api-key": anKey,
        "anthropic-version": "2023-06-01",
      },
      body: JSON.stringify({
        model: "claude-3-5-sonnet-latest",
        max_tokens: 1024,
        messages: [
          {
            role: "user",
            content: [
              { type: "image", source: { type: "base64", media_type: mimeType, data: base64Data } },
              { type: "text", text: promptText },
            ],
          },
        ],
      }),
    });
    if (resp.ok) {
      const data = (await resp.json()) as { content?: Array<{ text?: string }> };
      const out = String(data.content?.[0]?.text || "").trim();
      if (out) return out;
    }
  }

  throw new Error("Nessun provider AI con supporto Vision disponibile.");
}

async function riassumiTestoBreveNode(name: string, content: string): Promise<string> {
  const prompt = `Riassumi in italiano in 3-6 punti sintetici il contenuto del file locale '${name}':\n\n${content.slice(0, 6000)}`;
  const out = await chiamaAi(
    "Sei ATLAS: riassumi file locali in italiano in modo preciso, diretto e senza inventare dati.",
    [{ role: "user", parts: [{ text: prompt }] }],
  );
  if (!out.trim()) throw new Error("Riassunto vuoto");
  return out.trim();
}

export async function catturaScreenshot(analyze = false, prompt?: string) {
  const shotsDir = path.join(DATA_DIR, "screenshots");
  fs.mkdirSync(shotsDir, { recursive: true });
  const now = new Date();
  const stamp =
    `${now.getFullYear()}${String(now.getMonth() + 1).padStart(2, "0")}${String(now.getDate()).padStart(2, "0")}-` +
    `${String(now.getHours()).padStart(2, "0")}${String(now.getMinutes()).padStart(2, "0")}${String(now.getSeconds()).padStart(2, "0")}`;
  const filename = `atlas-shot-${stamp}.png`;
  const targetPath = path.join(shotsDir, filename);

  if (process.platform === "win32") {
    const escaped = targetPath.replace(/'/g, "''");
    const r = runHiddenPowerShellNode(
      `Add-Type -AssemblyName System.Windows.Forms,System.Drawing; ` +
        `$b = [System.Windows.Forms.SystemInformation]::VirtualScreen; ` +
        `if ($b.Width -le 0 -or $b.Height -le 0) { $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds }; ` +
        `$bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height; ` +
        `$g = [System.Drawing.Graphics]::FromImage($bmp); ` +
        `$g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $bmp.Size); ` +
        `$bmp.Save('${escaped}', [System.Drawing.Imaging.ImageFormat]::Png); ` +
        `$g.Dispose(); $bmp.Dispose()`,
    );
    if (!r.ok || !fs.existsSync(targetPath)) {
      throw new Error(`Cattura screenshot Windows fallita: ${r.stderr}`);
    }
  } else if (process.platform === "linux") {
    let captured = false;
    for (const [bin, args] of [
      ["grim", [targetPath]],
      ["gnome-screenshot", ["-f", targetPath]],
      ["scrot", [targetPath]],
      ["import", ["-window", "root", targetPath]],
    ] as Array<[string, string[]]>) {
      const r = spawnSync(bin, args, { timeout: 6000 });
      if (r.status === 0 && fs.existsSync(targetPath)) {
        captured = true;
        break;
      }
    }
    if (!captured) throw new Error("Nessun tool screenshot disponibile (grim, gnome-screenshot, scrot, import).");
  } else if (process.platform === "darwin") {
    execFileSync("screencapture", ["-x", targetPath], { timeout: 6000 });
  } else {
    throw new Error("Cattura screenshot diretta supportata su PC Desktop.");
  }

  try {
    const allPng = fs.readdirSync(shotsDir).filter((f) => f.endsWith(".png")).sort().reverse();
    for (const old of allPng.slice(MAX_SCREENSHOTS_KEPT_NODE)) {
      try { fs.unlinkSync(path.join(shotsDir, old)); } catch { }
    }
  } catch { }

  const buf = fs.readFileSync(targetPath);
  const sizeKb = Math.round((buf.length / 1024) * 10) / 10;
  const b64 = buf.length <= MAX_PREVIEW_BYTES_NODE ? buf.toString("base64") : null;
  let analysis: string | null = null;
  if (analyze && b64) {
    try {
      analysis = await analizzaImmagineAiNode(
        b64,
        "image/png",
        prompt || "Analizza questo screenshot e descrivi sinteticamente cosa mostra.",
      );
    } catch (err) {
      analysis = `Analisi visiva non disponibile: ${err instanceof Error ? err.message : String(err)}`;
    }
  }

  return {
    ok: true,
    path: targetPath,
    filename,
    size_kb: sizeKb,
    data_url_preview: b64 ? `data:image/png;base64,${b64}` : null,
    analysis,
    message: `Screenshot salvato (${sizeKb.toFixed(1)} KB).`,
  };
}

export function cercaFileLocali(query: string, limit = 40) {
  const allowedDirs = ottieniCartelleFileAutorizzateNode();
  const qLow = String(query || "").trim().toLowerCase();
  const maxItems = Math.max(1, Math.min(100, Math.round(Number(limit) || 40)));
  const out: Array<{
    path: string;
    name: string;
    ext: string;
    size_bytes: number;
    modified_at: string;
    parent_dir: string;
    readable_text: boolean;
  }> = [];

  const scan = (dir: string, parentLabel: string, depth: number) => {
    if (depth > 4 || out.length >= maxItems) return;
    let entries: fs.Dirent[] = [];
    try {
      entries = fs.readdirSync(dir, { withFileTypes: true });
    } catch {
      return;
    }
    for (const ent of entries) {
      if (out.length >= maxItems) break;
      const full = path.join(dir, ent.name);
      const low = ent.name.toLowerCase();
      if (ent.isDirectory()) {
        if (
          !low.startsWith(".") &&
          !["node_modules", "target", "dist", "dists", "build", "venv", ".git", "__pycache__"].includes(low)
        ) {
          scan(full, parentLabel, depth + 1);
        }
        continue;
      }
      if (!ent.isFile() || isSensitiveLocalFileNode(ent.name)) continue;
      if (qLow && !low.includes(qLow)) continue;
      try {
        const st = fs.statSync(full);
        const ext = path.extname(ent.name).replace(/^\./, "").toLowerCase();
        const mod = st.mtime;
        const modStr = `${mod.getFullYear()}-${String(mod.getMonth() + 1).padStart(2, "0")}-${String(mod.getDate()).padStart(2, "0")} ${String(mod.getHours()).padStart(2, "0")}:${String(mod.getMinutes()).padStart(2, "0")}`;
        out.push({
          path: full,
          name: ent.name,
          ext,
          size_bytes: st.size,
          modified_at: modStr,
          parent_dir: parentLabel,
          readable_text: isReadableTextExtNode(ext),
        });
      } catch { }
    }
  };

  for (const dir of allowedDirs) {
    scan(dir, dir, 0);
    if (out.length >= maxItems) break;
  }

  out.sort((a, b) => b.modified_at.localeCompare(a.modified_at) || a.name.localeCompare(b.name));
  return {
    query: String(query || "").trim(),
    total: out.length,
    files: out.slice(0, maxItems),
    allowed_dirs: allowedDirs,
  };
}

export function leggiFileLocale(rawPath: string, maxChars = 12_000) {
  const allowed = ottieniCartelleFileAutorizzateNode();
  const realTarget = validatePathInAllowedDirsNode(rawPath, allowed);
  const st = fs.statSync(realTarget);
  if (!st.isFile()) throw new Error("Il percorso indicato non è un file regolare.");
  if (st.size > 2_000_000) throw new Error("File troppo grande per la lettura rapida (limite 2 MB).");

  const name = path.basename(realTarget);
  const ext = path.extname(name).replace(/^\./, "").toLowerCase();
  const rawBuf = fs.readFileSync(realTarget);
  if (!isReadableTextExtNode(ext) && rawBuf.subarray(0, 512).includes(0)) {
    throw new Error(`Formato binario non leggibile direttamente come testo (${name}).`);
  }
  const limit = Math.max(500, Math.min(40_000, Math.round(Number(maxChars) || 12_000)));
  const fullText = rawBuf.toString("utf-8");
  const truncated = fullText.length > limit;
  return {
    ok: true,
    path: realTarget,
    name,
    size_bytes: st.size,
    truncated,
    content: truncated ? fullText.slice(0, limit) : fullText,
    message: truncated ? `Letti i primi ${limit} caratteri.` : "File letto completamente.",
  };
}

function parsePendingDeviceActionNode(tipo: string, arg: string): PendingActionNode | null {
  const norm = tipo.trim().toUpperCase();
  const id = crypto.randomUUID();
  if (norm === "SISTEMA_BLOCCA") {
    return {
      id,
      kind: "system_lock",
      title: "Conferma blocco schermo",
      summary: "Bloccare la sessione corrente del computer.",
      payload: { action: "lock" },
    };
  }
  if (norm === "SISTEMA_SOSPENDI") {
    return {
      id,
      kind: "system_sleep",
      title: "Conferma sospensione PC",
      summary: "Mettere il computer in stato di sospensione.",
      payload: { action: "sleep" },
    };
  }
  if (norm === "FILE_RINOMINA") {
    try {
      const p = JSON.parse(arg);
      if (p?.path && p?.new_name) {
        return {
          id,
          kind: "file_rename",
          title: "Conferma rinomina file locale",
          summary: `Rinominare '${String(p.path)}' in '${String(p.new_name)}'.`,
          payload: { path: String(p.path).trim(), new_name: String(p.new_name).trim() },
        };
      }
    } catch { }
  }
  if (norm === "FILE_SPOSTA") {
    try {
      const p = JSON.parse(arg);
      if (p?.path && p?.destination_dir) {
        return {
          id,
          kind: "file_move",
          title: "Conferma spostamento file locale",
          summary: `Spostare '${String(p.path)}' in '${String(p.destination_dir)}'.`,
          payload: { path: String(p.path).trim(), destination_dir: String(p.destination_dir).trim() },
        };
      }
    } catch { }
  }
  return null;
}

export function eseguiAzioneDispositivoConfermata(action: PendingActionNode): WorkspaceActionResultNode {
  const p = action?.payload || {};
  if (action.kind === "system_lock") {
    const r = eseguiAzioneAlimentazione("lock");
    return { ok: r.ok, kind: action.kind, message: r.message };
  }
  if (action.kind === "system_sleep") {
    const r = eseguiAzioneAlimentazione("sleep");
    return { ok: r.ok, kind: action.kind, message: r.message };
  }
  if (action.kind === "file_rename") {
    const srcRaw = String(p.path || "").trim();
    const newName = String(p.new_name || "").trim();
    if (!srcRaw || !newName || newName.includes("/") || newName.includes("\\") || newName.includes("..") || isSensitiveLocalFileNode(newName)) {
      throw new Error("Nome file di destinazione non valido per la rinomina.");
    }
    const allowed = ottieniCartelleFileAutorizzateNode();
    const realSrc = validatePathInAllowedDirsNode(srcRaw, allowed);
    const dest = path.join(path.dirname(realSrc), newName);
    if (fs.existsSync(dest)) throw new Error(`Esiste già un file chiamato '${newName}'.`);
    fs.renameSync(realSrc, dest);
    return { ok: true, kind: action.kind, message: `File rinominato in '${newName}'.`, item_id: dest };
  }
  if (action.kind === "file_move") {
    const srcRaw = String(p.path || "").trim();
    const destDirRaw = String(p.destination_dir || "").trim();
    const allowed = ottieniCartelleFileAutorizzateNode();
    const realSrc = validatePathInAllowedDirsNode(srcRaw, allowed);
    const realDestDir = validatePathInAllowedDirsNode(destDirRaw, allowed);
    if (!fs.statSync(realDestDir).isDirectory()) throw new Error("La destinazione indicata non è una cartella.");
    const dest = path.join(realDestDir, path.basename(realSrc));
    if (fs.existsSync(dest)) throw new Error("Nella cartella di destinazione esiste già un file con lo stesso nome.");
    fs.renameSync(realSrc, dest);
    return { ok: true, kind: action.kind, message: `File spostato in '${dest}'.`, item_id: dest };
  }
  throw new Error(`Azione dispositivo non supportata: ${action.kind}`);
}

// ============================================================================
// 17. Documenti Cloud al Volo (Google Drive & OneDrive — Fase 8)
// ============================================================================

export interface CloudDocumentItemNode {
  id: string;
  provider: "google" | "microsoft";
  name: string;
  mime_type: string;
  size_bytes: number;
  modified_at: string;
  web_url: string;
  is_google_workspace: boolean;
}

function extractTextFromWordXmlNode(xml: string): string {
  const withBreaks = xml
    .replace(/<\/w:p>/g, "\n")
    .replace(/<w:br\s*\/?>/g, "\n")
    .replace(/<w:tab\s*\/?>/g, "\t")
    .replace(/<[^>]+>/g, "");
  return withBreaks
    .replace(/&amp;/g, "&")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, "\"")
    .replace(/&apos;/g, "'")
    .split(/\r?\n/)
    .map((l) => l.trimEnd())
    .filter((l) => l.trim().length > 0)
    .join("\n");
}

function extractDocxTextFromBufferNode(buf: Buffer): string | null {
  try {
    let eocdOffset = -1;
    const minOff = Math.max(0, buf.length - 65_557);
    for (let i = buf.length - 22; i >= minOff; i -= 1) {
      if (buf.readUInt32LE(i) === 0x06054b50) {
        eocdOffset = i;
        break;
      }
    }
    if (eocdOffset < 0) return null;
    const cdSize = buf.readUInt32LE(eocdOffset + 12);
    const cdOffset = buf.readUInt32LE(eocdOffset + 16);
    let ptr = cdOffset;
    const cdEnd = Math.min(buf.length, cdOffset + cdSize);

    while (ptr + 46 <= cdEnd) {
      if (buf.readUInt32LE(ptr) !== 0x02014b50) break;
      const compression = buf.readUInt16LE(ptr + 10);
      const compSize = buf.readUInt32LE(ptr + 20);
      const nameLen = buf.readUInt16LE(ptr + 28);
      const extraLen = buf.readUInt16LE(ptr + 30);
      const commentLen = buf.readUInt16LE(ptr + 32);
      const localHeaderOffset = buf.readUInt32LE(ptr + 42);
      const entryName = buf.toString("utf-8", ptr + 46, ptr + 46 + nameLen);
      ptr += 46 + nameLen + extraLen + commentLen;

      if (entryName !== "word/document.xml") continue;
      if (localHeaderOffset + 30 > buf.length || buf.readUInt32LE(localHeaderOffset) !== 0x04034b50) {
        return null;
      }
      const lNameLen = buf.readUInt16LE(localHeaderOffset + 26);
      const lExtraLen = buf.readUInt16LE(localHeaderOffset + 28);
      const dataStart = localHeaderOffset + 30 + lNameLen + lExtraLen;
      const compressed = buf.subarray(dataStart, Math.min(buf.length, dataStart + compSize));
      const xmlBuf = compression === 0 ? compressed : compression === 8 ? zlib.inflateRawSync(compressed) : null;
      if (!xmlBuf) return null;
      const txt = extractTextFromWordXmlNode(xmlBuf.toString("utf-8"));
      return txt.trim() ? txt : null;
    }
  } catch { }
  return null;
}

function extractPdfTextLossyNode(buf: Buffer): string {
  const raw = buf.toString("latin1");
  const chunks: string[] = [];
  for (let i = 0; i < raw.length && chunks.length < 800; i += 1) {
    if (raw[i] !== "(") continue;
    let cur = "";
    let esc = false;
    let j = i + 1;
    for (; j < raw.length && cur.length < 300; j += 1) {
      const ch = raw[j];
      if (esc) {
        if (ch === "n") cur += "\n";
        else if (ch === "t") cur += " ";
        else if (ch !== "r") cur += ch;
        esc = false;
        continue;
      }
      if (ch === "\\") {
        esc = true;
        continue;
      }
      if (ch === ")") break;
      cur += ch;
    }
    i = j;
    const trimmed = cur.trim();
    if (trimmed.length >= 3 && /^[\x20-\x7E\u00C0-\u017F\s]+$/.test(trimmed)) {
      chunks.push(trimmed);
    }
  }
  const joined = chunks.join(" ");
  const alphaCount = (joined.match(/[A-Za-z\u00C0-\u017F]/g) || []).length;
  return alphaCount < 20 ? "" : joined;
}

export async function cercaDocumentiCloud(query = "", providerFilter?: string, limit = 20) {
  const status = ottieniStatoCloudSync();
  const cleanQ = String(query || "").trim();
  const filter = String(providerFilter || "all").trim().toLowerCase();
  const maxPerProv = Math.max(1, Math.min(50, Math.round(Number(limit) || 20)));
  const wantGoogle = status.connected && (!filter || filter === "all" || filter === "google");
  const wantMs = status.microsoft_connected && (!filter || filter === "all" || filter === "microsoft");

  const documents: CloudDocumentItemNode[] = [];
  let googleError: string | null = null;
  let msError: string | null = null;

  if (wantGoogle) {
    try {
      const token = await exchangeGoogleRefreshTokenNode(loadVaultSecretsNode());
      let qDrive = "trashed = false and mimeType != 'application/vnd.google-apps.folder'";
      if (cleanQ) {
        const esc = cleanQ.replace(/\\/g, "\\\\").replace(/'/g, "\\'");
        qDrive += ` and name contains '${esc}'`;
      }
      const url = `${GOOGLE_DRIVE_FILES_URL}?q=${encodeURIComponent(qDrive)}&pageSize=${maxPerProv}&orderBy=modifiedTime%20desc&fields=files(id,name,mimeType,size,modifiedTime,webViewLink)`;
      const resp = await fetch(url, { headers: { Authorization: `Bearer ${token}` } });
      const data = (await resp.json()) as {
        files?: Array<{ id?: string; name?: string; mimeType?: string; size?: string | number; modifiedTime?: string; webViewLink?: string }>;
        error?: { message?: string };
      };
      if (!resp.ok) throw new Error(data?.error?.message || `HTTP ${resp.status}`);
      for (const f of data.files || []) {
        if (!f.id || !f.name) continue;
        const mime = String(f.mimeType || "");
        documents.push({
          id: String(f.id),
          provider: "google",
          name: String(f.name),
          mime_type: mime,
          size_bytes: Number(f.size || 0) || 0,
          modified_at: String(f.modifiedTime || ""),
          web_url: String(f.webViewLink || ""),
          is_google_workspace: mime.startsWith("application/vnd.google-apps."),
        });
      }
    } catch (err) {
      googleError = err instanceof Error ? err.message : String(err);
    }
  }

  if (wantMs) {
    try {
      const msToken = await getMicrosoftAccessTokenNode();
      const url = cleanQ
        ? `${MS_GRAPH_BASE}/me/drive/root/search(q='${encodeURIComponent(cleanQ.replace(/'/g, "''"))}')?$top=${maxPerProv}&$select=id,name,size,lastModifiedDateTime,webUrl,file,folder`
        : `${MS_GRAPH_BASE}/me/drive/recent?$top=${maxPerProv}&$select=id,name,size,lastModifiedDateTime,webUrl,file,folder`;
      const resp = await fetch(url, { headers: { Authorization: `Bearer ${msToken}` } });
      const data = (await resp.json()) as {
        value?: Array<{ id?: string; name?: string; size?: number; lastModifiedDateTime?: string; webUrl?: string; file?: { mimeType?: string }; folder?: unknown }>;
        error?: { message?: string };
      };
      if (!resp.ok) throw new Error(data?.error?.message || `HTTP ${resp.status}`);
      for (const f of data.value || []) {
        if (f.folder || !f.id || !f.name) continue;
        documents.push({
          id: String(f.id),
          provider: "microsoft",
          name: String(f.name),
          mime_type: String(f.file?.mimeType || "application/octet-stream"),
          size_bytes: Number(f.size || 0) || 0,
          modified_at: String(f.lastModifiedDateTime || ""),
          web_url: String(f.webUrl || ""),
          is_google_workspace: false,
        });
      }
    } catch (err) {
      msError = err instanceof Error ? err.message : String(err);
    }
  }

  documents.sort((a, b) => b.modified_at.localeCompare(a.modified_at));
  const finalDocs = documents.slice(0, Math.max(1, Math.min(60, maxPerProv)));
  return {
    query: cleanQ,
    total: finalDocs.length,
    documents: finalDocs,
    google_error: googleError,
    microsoft_error: msError,
  };
}

export async function leggiDocumentoCloud(
  provider: string,
  fileId: string,
  nameHint = "",
  mimeHint = "",
  summarize = false,
) {
  const normProv = String(provider || "").trim().toLowerCase() === "microsoft" ? "microsoft" : "google";
  const cleanId = String(fileId || "").trim();
  if (!cleanId) throw new Error("ID documento mancante.");

  let docName = String(nameHint || "").trim();
  let docMime = String(mimeHint || "").trim();
  let webUrl = "";
  let buf: Buffer;
  const maxBytes = 4_500_000;
  const maxChars = 14_000;

  if (normProv === "microsoft") {
    const msToken = await getMicrosoftAccessTokenNode();
    const metaResp = await fetch(
      `${MS_GRAPH_BASE}/me/drive/items/${encodeURIComponent(cleanId)}?$select=id,name,size,webUrl,file`,
      { headers: { Authorization: `Bearer ${msToken}` } },
    );
    if (metaResp.ok) {
      const m = (await metaResp.json()) as { name?: string; size?: number; webUrl?: string; file?: { mimeType?: string } };
      if (m.name) docName = m.name;
      if (m.file?.mimeType) docMime = m.file.mimeType;
      if (m.webUrl) webUrl = m.webUrl;
      if (Number(m.size || 0) > maxBytes) throw new Error("Documento troppo grande (limite 4,5 MB).");
    }
    const dlResp = await fetch(`${MS_GRAPH_BASE}/me/drive/items/${encodeURIComponent(cleanId)}/content`, {
      headers: { Authorization: `Bearer ${msToken}` },
    });
    if (!dlResp.ok) throw new Error(`Impossibile scaricare il documento OneDrive (HTTP ${dlResp.status}).`);
    buf = Buffer.from(await dlResp.arrayBuffer());
  } else {
    const token = await exchangeGoogleRefreshTokenNode(loadVaultSecretsNode());
    const metaResp = await fetch(
      `${GOOGLE_DRIVE_FILES_URL}/${encodeURIComponent(cleanId)}?fields=id,name,mimeType,size,webViewLink`,
      { headers: { Authorization: `Bearer ${token}` } },
    );
    if (metaResp.ok) {
      const m = (await metaResp.json()) as { name?: string; mimeType?: string; size?: string | number; webViewLink?: string };
      if (m.name) docName = m.name;
      if (m.mimeType) docMime = m.mimeType;
      if (m.webViewLink) webUrl = m.webViewLink;
      if (Number(m.size || 0) > maxBytes) throw new Error("Documento Google Drive troppo grande (limite 4,5 MB).");
    }
    let dlUrl = `${GOOGLE_DRIVE_FILES_URL}/${encodeURIComponent(cleanId)}?alt=media`;
    if (docMime === "application/vnd.google-apps.document" || docMime === "application/vnd.google-apps.presentation") {
      dlUrl = `${GOOGLE_DRIVE_FILES_URL}/${encodeURIComponent(cleanId)}/export?mimeType=text%2Fplain`;
    } else if (docMime === "application/vnd.google-apps.spreadsheet") {
      dlUrl = `${GOOGLE_DRIVE_FILES_URL}/${encodeURIComponent(cleanId)}/export?mimeType=text%2Fcsv`;
    }
    const dlResp = await fetch(dlUrl, { headers: { Authorization: `Bearer ${token}` } });
    if (!dlResp.ok) throw new Error(`Impossibile scaricare il file Google Drive (HTTP ${dlResp.status}).`);
    buf = Buffer.from(await dlResp.arrayBuffer());
  }

  if (buf.length > maxBytes) throw new Error("Documento superiore al limite di 4,5 MB.");
  const lowName = docName.toLowerCase();
  const lowMime = docMime.toLowerCase();
  const isDocx = lowName.endsWith(".docx") || lowMime.includes("wordprocessingml");
  const isPdf = lowName.endsWith(".pdf") || lowMime === "application/pdf";

  let extracted = "";
  let binaryPdfB64: string | null = null;
  if (isDocx) {
    extracted = extractDocxTextFromBufferNode(buf) || "Impossibile estrarre il testo da questo file .docx.";
  } else if (isPdf) {
    const lossy = extractPdfTextLossyNode(buf);
    if (lossy.length >= 40) extracted = lossy;
    else {
      binaryPdfB64 = buf.toString("base64");
      extracted = "[Documento PDF: testo compresso o basato su immagini. Premi 'Riassumi AI' per analizzarlo.]";
    }
  } else if (buf.subarray(0, 512).includes(0)) {
    throw new Error(`Formato binario non testuale (${docName}, ${docMime}). Apri il file nel cloud.`);
  } else {
    extracted = buf.toString("utf-8");
  }

  const truncated = extracted.length > maxChars;
  const content = truncated ? extracted.slice(0, maxChars) : extracted;
  let summary: string | null = null;

  if (summarize) {
    try {
      if (binaryPdfB64) {
        summary = await analizzaImmagineAiNode(
          binaryPdfB64,
          "application/pdf",
          `Riassumi in italiano in 4-7 punti chiari i contenuti principali del documento '${docName}'.`,
        );
      } else if (content.trim()) {
        summary = await riassumiTestoBreveNode(docName, content);
      }
    } catch (err) {
      summary = `Riassunto AI non disponibile: ${err instanceof Error ? err.message : String(err)}`;
    }
  }

  return {
    ok: true,
    provider: normProv,
    id: cleanId,
    name: docName,
    mime_type: docMime,
    web_url: webUrl,
    truncated,
    content,
    summary,
    message: truncated ? `Estratti i primi ${maxChars} caratteri dal documento cloud.` : "Documento cloud letto correttamente.",
  };
}

// ============================================================================
// 18. Domotica & Smart Home (Home Assistant + Connettori LAN Diretti — Fase 9)
// ============================================================================

export interface SmartHomeDeviceNode {
  id: string;
  name: string;
  kind: string;
  protocol: string;
  room: string;
  state: string;
  online: boolean;
  controllable: boolean;
  is_critical: boolean;
  brightness?: number | null;
  temperature?: number | null;
  target_temperature?: number | null;
  power_watts?: number | null;
  endpoint_url?: string | null;
  entity_id?: string | null;
  webhook_on_url?: string | null;
  webhook_off_url?: string | null;
  unit?: string | null;
  updated_at: string;
}

export interface SmartHomeSceneStepNode {
  device_id: string;
  command: string;
  value?: unknown;
}

export interface SmartHomeSceneNode {
  id: string;
  name: string;
  description: string;
  steps: SmartHomeSceneStepNode[];
  updated_at: string;
}

export interface SmartHomeConfigNode {
  enabled: boolean;
  ha_url: string;
  ha_token_saved: boolean;
  hue_bridge_ip: string;
  hue_key_saved: boolean;
  require_confirm_critical: boolean;
  auto_refresh_sec: number;
}

export interface SmartHomeConfigPatchNode {
  enabled?: boolean;
  ha_url?: string;
  ha_token?: string;
  hue_bridge_ip?: string;
  hue_api_key?: string;
  require_confirm_critical?: boolean;
  auto_refresh_sec?: number;
}

export interface SmartHomeStateNode {
  config: SmartHomeConfigNode;
  devices: SmartHomeDeviceNode[];
  scenes: SmartHomeSceneNode[];
  rooms: string[];
  ha_connected: boolean;
  ha_error: string | null;
  last_sync: string | null;
}

export interface SmartHomeCommandResultNode {
  ok: boolean;
  message: string;
  device?: SmartHomeDeviceNode | null;
  executed_steps: number;
}

interface SmartHomeStoredConfigNode {
  enabled: boolean;
  ha_url: string;
  hue_bridge_ip: string;
  require_confirm_critical: boolean;
  auto_refresh_sec: number;
}

function getDefaultSmartHomeStoredNode(): SmartHomeStoredConfigNode {
  return {
    enabled: false,
    ha_url: "",
    hue_bridge_ip: "",
    require_confirm_critical: true,
    auto_refresh_sec: 15,
  };
}

function normalizeRefreshSecNode(sec: unknown, fallback = 15): number {
  if (typeof sec !== "number" || Number.isNaN(sec)) return fallback;
  const rounded = Math.round(sec);
  if (rounded <= 0) return 0;
  return Math.min(3600, Math.max(5, rounded));
}

function loadSmartHomeMetaNode(): {
  cfg: SmartHomeStoredConfigNode;
  devices: SmartHomeDeviceNode[];
  scenes: SmartHomeSceneNode[];
} {
  const mem = caricaMemoria() as unknown as Record<string, unknown>;
  const rawCfg = (mem.smarthome_config as Partial<SmartHomeStoredConfigNode>) || {};
  const def = getDefaultSmartHomeStoredNode();
  return {
    cfg: {
      enabled: rawCfg.enabled ?? def.enabled,
      ha_url: String(rawCfg.ha_url || "").trim().replace(/\/+$/, ""),
      hue_bridge_ip: normalizeSmartHomeHostNode(String(rawCfg.hue_bridge_ip || "")),
      require_confirm_critical: rawCfg.require_confirm_critical ?? def.require_confirm_critical,
      auto_refresh_sec:
        rawCfg.auto_refresh_sec === undefined
          ? def.auto_refresh_sec
          : normalizeRefreshSecNode(rawCfg.auto_refresh_sec, def.auto_refresh_sec),
    },
    devices: Array.isArray(mem.smarthome_devices) ? (mem.smarthome_devices as SmartHomeDeviceNode[]) : [],
    scenes: Array.isArray(mem.smarthome_scenes) ? (mem.smarthome_scenes as SmartHomeSceneNode[]) : [],
  };
}

function saveSmartHomeMetaNode(patch: {
  cfg?: SmartHomeStoredConfigNode;
  devices?: SmartHomeDeviceNode[];
  scenes?: SmartHomeSceneNode[];
}): void {
  const mem = caricaMemoria() as unknown as Record<string, unknown>;
  if (patch.cfg) mem.smarthome_config = patch.cfg;
  if (patch.devices) mem.smarthome_devices = patch.devices;
  if (patch.scenes) mem.smarthome_scenes = patch.scenes;
  salvaMemoria(mem as unknown as MemoriaAtlas);
}

function normalizeSmartHomeHostNode(raw: string): string {
  const trimmed = raw.trim().replace(/\/+$/, "");
  if (!trimmed) return "";
  return trimmed.startsWith("http://") || trimmed.startsWith("https://") ? trimmed : `http://${trimmed}`;
}

function slugifySmartHomeNode(text: string): string {
  return text
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "_")
    .replace(/^_+|_+$/g, "");
}

function normalizeDeviceKindNode(raw: string): string {
  const k = raw.trim().toLowerCase();
  if (k === "luce") return "light";
  if (k === "interruttore") return "switch";
  if (k === "presa") return "plug";
  if (k === "termostato" || k === "clima") return "climate";
  if (k === "tapparella") return "cover";
  if (k === "ventilatore") return "fan";
  if (k === "serratura") return "lock";
  if (k === "allarme") return "alarm";
  if (k === "sensore") return "sensor";
  if (k === "scena") return "scene";
  if (["light", "switch", "plug", "climate", "cover", "fan", "lock", "alarm", "sensor", "scene", "media"].includes(k)) {
    return k;
  }
  return "switch";
}

function normalizeSmartHomeCommandNode(raw: string): string {
  const c = raw.trim().toLowerCase();
  if (["on", "accendi", "turn_on"].includes(c)) return "turn_on";
  if (["off", "spegni", "turn_off"].includes(c)) return "turn_off";
  if (["toggle", "inverti", "commuta"].includes(c)) return "toggle";
  if (["brightness", "set_brightness", "luminosita"].includes(c)) return "set_brightness";
  if (["temp", "set_temperature", "temperatura"].includes(c)) return "set_temperature";
  if (["open", "apri"].includes(c)) return "open";
  if (["close", "chiudi"].includes(c)) return "close";
  if (["lock", "blocca"].includes(c)) return "lock";
  if (["unlock", "sblocca"].includes(c)) return "unlock";
  if (["arm", "arma"].includes(c)) return "arm";
  if (["disarm", "disarma"].includes(c)) return "disarm";
  return c;
}

function isCriticalSmartHomeCommandNode(device: SmartHomeDeviceNode, cmd: string): boolean {
  return (
    device.is_critical ||
    device.kind === "lock" ||
    device.kind === "alarm" ||
    ["unlock", "disarm", "arm"].includes(cmd)
  );
}

function findSmartHomeDeviceNode(devices: SmartHomeDeviceNode[], query: string): SmartHomeDeviceNode | null {
  const q = query.trim().toLowerCase();
  if (!q) return null;
  return (
    devices.find(
      (d) =>
        d.id.toLowerCase() === q ||
        String(d.entity_id || "").toLowerCase() === q ||
        d.name.toLowerCase() === q,
    ) ||
    devices.find((d) => d.name.toLowerCase().includes(q)) ||
    null
  );
}

function parseHomeAssistantStatesNode(raw: unknown): SmartHomeDeviceNode[] {
  if (!Array.isArray(raw)) return [];
  const out: SmartHomeDeviceNode[] = [];
  for (const item of raw as Array<Record<string, unknown>>) {
    const entityId = String(item.entity_id || "").trim();
    if (!entityId) continue;
    const domain = entityId.split(".")[0] || "";
    const domainMap: Record<string, string> = {
      light: "light",
      switch: "switch",
      input_boolean: "switch",
      climate: "climate",
      cover: "cover",
      fan: "fan",
      lock: "lock",
      alarm_control_panel: "alarm",
      sensor: "sensor",
      binary_sensor: "sensor",
      media_player: "media",
      scene: "scene",
      script: "scene",
    };
    const kind = domainMap[domain];
    if (!kind) continue;

    const attrs = (item.attributes as Record<string, unknown>) || {};
    const stateRaw = String(item.state || "unknown").trim();
    const online = stateRaw !== "unavailable" && stateRaw !== "unknown";
    const name = String(attrs.friendly_name || "").trim() || entityId;
    const room = String(attrs.area_name || attrs.room || "").trim() || "Home Assistant";
    const brightness =
      typeof attrs.brightness === "number"
        ? Math.min(100, Math.max(0, Math.round((attrs.brightness / 255) * 100)))
        : null;
    const dc = String(attrs.device_class || "");
    const temperature =
      typeof attrs.current_temperature === "number"
        ? attrs.current_temperature
        : dc === "temperature" && !Number.isNaN(Number(stateRaw))
          ? Number(stateRaw)
          : null;
    const targetTemp = typeof attrs.temperature === "number" ? attrs.temperature : null;
    const powerW =
      typeof attrs.current_power_w === "number"
        ? attrs.current_power_w
        : typeof attrs.power === "number"
          ? attrs.power
          : null;
    const isCritical =
      kind === "lock" || kind === "alarm" || ["lock", "garage_door", "door"].includes(dc);

    out.push({
      id: `ha:${entityId}`,
      name,
      kind,
      protocol: "home_assistant",
      room,
      state: stateRaw,
      online,
      controllable: kind !== "sensor",
      is_critical: isCritical,
      brightness,
      temperature,
      target_temperature: targetTemp,
      power_watts: powerW,
      endpoint_url: null,
      entity_id: entityId,
      webhook_on_url: null,
      webhook_off_url: null,
      unit: attrs.unit_of_measurement ? String(attrs.unit_of_measurement) : null,
      updated_at: String(item.last_updated || new Date().toISOString()),
    });
  }
  return out;
}

function applyOptimisticSmartHomeStateNode(
  device: SmartHomeDeviceNode,
  command: string,
  value?: unknown,
): SmartHomeDeviceNode {
  const next: SmartHomeDeviceNode = { ...device, updated_at: new Date().toISOString() };
  const num = typeof value === "number" ? value : Number(value);
  if (command === "turn_on") next.state = "on";
  else if (command === "turn_off") next.state = "off";
  else if (command === "toggle") next.state = next.state === "on" ? "off" : "on";
  else if (command === "open") next.state = "open";
  else if (command === "close") next.state = "closed";
  else if (command === "lock") next.state = "locked";
  else if (command === "unlock") next.state = "unlocked";
  else if (command === "arm") next.state = "armed_away";
  else if (command === "disarm") next.state = "disarmed";
  else if (command === "set_brightness" && !Number.isNaN(num)) {
    const pct = Math.min(100, Math.max(0, Math.round(num)));
    next.brightness = pct;
    next.state = pct === 0 ? "off" : "on";
  } else if (command === "set_temperature" && !Number.isNaN(num)) {
    next.target_temperature = Math.round(num * 10) / 10;
    next.state = "heat";
  }
  return next;
}

/** Restituisce la configurazione pubblica domotica (senza esporre i token cifrati nel Vault). */
export function ottieniConfigSmartHome(): SmartHomeConfigNode {
  const { cfg } = loadSmartHomeMetaNode();
  const vault = loadVaultSecretsNode();
  return {
    enabled: cfg.enabled,
    ha_url: cfg.ha_url,
    ha_token_saved: Boolean(vault.home_assistant_token?.trim()),
    hue_bridge_ip: cfg.hue_bridge_ip,
    hue_key_saved: Boolean(vault.hue_api_key?.trim()),
    require_confirm_critical: cfg.require_confirm_critical,
    auto_refresh_sec: cfg.auto_refresh_sec,
  };
}

/** Aggiorna preferenze domotica e salva eventuali segreti Home Assistant / Hue nel Vault AES-GCM. */
export function aggiornaConfigSmartHome(patch: SmartHomeConfigPatchNode): SmartHomeConfigNode {
  const { cfg } = loadSmartHomeMetaNode();
  if (typeof patch.enabled === "boolean") cfg.enabled = patch.enabled;
  if (typeof patch.ha_url === "string") cfg.ha_url = patch.ha_url.trim().replace(/\/+$/, "");
  if (typeof patch.hue_bridge_ip === "string") cfg.hue_bridge_ip = normalizeSmartHomeHostNode(patch.hue_bridge_ip);
  if (typeof patch.require_confirm_critical === "boolean") cfg.require_confirm_critical = patch.require_confirm_critical;
  if (typeof patch.auto_refresh_sec === "number") {
    cfg.auto_refresh_sec = normalizeRefreshSecNode(patch.auto_refresh_sec, 15);
  }

  if (typeof patch.ha_token === "string" || typeof patch.hue_api_key === "string") {
    const vault = loadVaultSecretsNode();
    if (typeof patch.ha_token === "string") vault.home_assistant_token = patch.ha_token.trim();
    if (typeof patch.hue_api_key === "string") vault.hue_api_key = patch.hue_api_key.trim();
    writeVaultFileNode(vault);
  }

  saveSmartHomeMetaNode({ cfg });
  return ottieniConfigSmartHome();
}

/** Salva o aggiorna un dispositivo domotico locale. */
export function salvaDispositivoSmartHome(raw: Partial<SmartHomeDeviceNode>): SmartHomeDeviceNode {
  const name = String(raw.name || "").trim();
  if (!name) throw new Error("Inserisci un nome valido per il dispositivo.");
  const { devices } = loadSmartHomeMetaNode();
  const protocol = String(raw.protocol || "webhook").trim().toLowerCase();
  const kind = normalizeDeviceKindNode(String(raw.kind || "switch"));
  const entityId = String(raw.entity_id || "").trim() || null;
  const id =
    String(raw.id || "").trim() ||
    (protocol === "home_assistant" && entityId ? `ha:${entityId}` : `${protocol}:${slugifySmartHomeNode(name)}`);

  const item: SmartHomeDeviceNode = {
    id,
    name,
    kind,
    protocol,
    room: String(raw.room || "").trim() || "Casa",
    state: String(raw.state || "off").trim() || "off",
    online: true,
    controllable: kind !== "sensor",
    is_critical: Boolean(raw.is_critical) || kind === "lock" || kind === "alarm",
    brightness: raw.brightness ?? null,
    temperature: raw.temperature ?? null,
    target_temperature: raw.target_temperature ?? null,
    power_watts: raw.power_watts ?? null,
    endpoint_url: String(raw.endpoint_url || "").trim() || null,
    entity_id: entityId,
    webhook_on_url: String(raw.webhook_on_url || "").trim() || null,
    webhook_off_url: String(raw.webhook_off_url || "").trim() || null,
    unit: String(raw.unit || "").trim() || null,
    updated_at: new Date().toISOString(),
  };

  const idx = devices.findIndex((d) => d.id === id);
  if (idx >= 0) devices[idx] = item;
  else devices.push(item);
  saveSmartHomeMetaNode({ devices });
  return item;
}

/** Rimuove un dispositivo domotico locale dall'archivio. */
export function rimuoviDispositivoSmartHome(deviceId: string): boolean {
  const { devices } = loadSmartHomeMetaNode();
  const filtered = devices.filter((d) => d.id !== deviceId.trim());
  if (filtered.length !== devices.length) {
    saveSmartHomeMetaNode({ devices: filtered });
    return true;
  }
  return false;
}

/** Salva o aggiorna una scena/routine domotica multi-step. */
export function salvaScenaSmartHome(raw: Partial<SmartHomeSceneNode>): SmartHomeSceneNode {
  const name = String(raw.name || "").trim();
  if (!name) throw new Error("Inserisci un nome per la scena domotica.");
  const { scenes } = loadSmartHomeMetaNode();
  const id = String(raw.id || "").trim() || `scene:${slugifySmartHomeNode(name)}`;
  const steps = Array.isArray(raw.steps)
    ? raw.steps.filter((s) => String(s.device_id || "").trim() && String(s.command || "").trim())
    : [];
  const item: SmartHomeSceneNode = {
    id,
    name,
    description: String(raw.description || "").trim(),
    steps,
    updated_at: new Date().toISOString(),
  };
  const idx = scenes.findIndex((s) => s.id === id);
  if (idx >= 0) scenes[idx] = item;
  else scenes.push(item);
  saveSmartHomeMetaNode({ scenes });
  return item;
}

/** Rimuove una scena domotica salvata. */
export function rimuoviScenaSmartHome(sceneId: string): boolean {
  const { scenes } = loadSmartHomeMetaNode();
  const filtered = scenes.filter((s) => s.id !== sceneId.trim());
  if (filtered.length !== scenes.length) {
    saveSmartHomeMetaNode({ scenes: filtered });
    return true;
  }
  return false;
}

/** Recupera stato completo domotica (Home Assistant + Hue Bridge + dispositivi locali + scene). */
export async function ottieniStatoSmartHome(): Promise<SmartHomeStateNode> {
  const config = ottieniConfigSmartHome();
  const vault = loadVaultSecretsNode();
  const { devices: custom, scenes } = loadSmartHomeMetaNode();
  const devices: SmartHomeDeviceNode[] = [...custom];
  let haConnected = false;
  let haError: string | null = null;

  if (config.enabled && config.ha_url && vault.home_assistant_token?.trim()) {
    try {
      const resp = await fetch(`${config.ha_url}/api/states`, {
        headers: { Authorization: `Bearer ${vault.home_assistant_token.trim()}` },
        signal: AbortSignal.timeout(6_000),
      });
      if (!resp.ok) {
        haError = `Home Assistant HTTP ${resp.status}`;
      } else {
        const haDevices = parseHomeAssistantStatesNode(await resp.json());
        haConnected = true;
        for (const ha of haDevices) {
          const ex = devices.find((d) => d.id === ha.id);
          if (ex) {
            ex.state = ha.state;
            ex.online = ha.online;
            ex.brightness = ha.brightness;
            ex.temperature = ha.temperature;
            ex.target_temperature = ha.target_temperature;
            ex.power_watts = ha.power_watts;
            ex.updated_at = ha.updated_at;
          } else {
            devices.push(ha);
          }
        }
      }
    } catch (err) {
      haError = err instanceof Error ? err.message : String(err);
    }
  }

  if (config.enabled && config.hue_bridge_ip && vault.hue_api_key?.trim()) {
    try {
      const resp = await fetch(`${config.hue_bridge_ip}/api/${vault.hue_api_key.trim()}/lights`, {
        signal: AbortSignal.timeout(4_000),
      });
      if (resp.ok) {
        const map = (await resp.json()) as Record<string, Record<string, unknown>>;
        for (const [lightNum, entry] of Object.entries(map || {})) {
          const st = (entry.state as Record<string, unknown>) || {};
          const bri = typeof st.bri === "number" ? Math.round((st.bri / 254) * 100) : null;
          const id = `hue:${lightNum}`;
          const ex = devices.find((d) => d.id === id);
          if (ex) {
            ex.state = st.on ? "on" : "off";
            ex.online = st.reachable !== false;
            ex.brightness = bri;
            ex.updated_at = new Date().toISOString();
          } else {
            devices.push({
              id,
              name: String(entry.name || "Luce Hue"),
              kind: "light",
              protocol: "hue",
              room: "Philips Hue",
              state: st.on ? "on" : "off",
              online: st.reachable !== false,
              controllable: true,
              is_critical: false,
              brightness: bri,
              endpoint_url: config.hue_bridge_ip,
              entity_id: lightNum,
              updated_at: new Date().toISOString(),
            });
          }
        }
      }
    } catch { }
  }

  devices.sort((a, b) => a.room.localeCompare(b.room) || a.name.localeCompare(b.name));
  const rooms = Array.from(new Set(devices.map((d) => d.room.trim()).filter(Boolean))).sort();

  return {
    config,
    devices,
    scenes,
    rooms,
    ha_connected: haConnected,
    ha_error: haError,
    last_sync: new Date().toISOString(),
  };
}

/** Costruisce il blocco testuale sintetico della casa da iniettare nel prompt AI. */
export function costruisciBloccoPromptSmartHome(state: SmartHomeStateNode): string {
  if (!state.config.enabled && state.devices.length === 0 && state.scenes.length === 0) return "";
  const lines: string[] = ["DOMOTICA & CASA SMART (stato attuale):"];
  if (state.devices.length > 0) {
    for (const dev of state.devices.slice(0, 24)) {
      const parts = [`stato=${dev.state}`];
      if (typeof dev.brightness === "number") parts.push(`lum=${dev.brightness}%`);
      if (typeof dev.temperature === "number") parts.push(`temp=${dev.temperature.toFixed(1)}°C`);
      if (typeof dev.target_temperature === "number") parts.push(`target=${dev.target_temperature.toFixed(1)}°C`);
      if (dev.is_critical) parts.push("critico");
      lines.push(`- [${dev.kind}] ${dev.name} (${dev.protocol}, stanza: ${dev.room}, id: ${dev.id}): ${parts.join(", ")}`);
    }
  } else {
    lines.push("- Nessun dispositivo configurato al momento.");
  }
  if (state.scenes.length > 0) {
    lines.push(`Scene disponibili: ${state.scenes.slice(0, 12).map((s) => `${s.name} (id:${s.id})`).join(", ")}`);
  }
  return lines.join("\n");
}

function parsePendingSmartHomeActionNode(payloadRaw: string): PendingActionNode | null {
  let parsed: Record<string, unknown>;
  try {
    parsed = JSON.parse(payloadRaw.trim()) as Record<string, unknown>;
  } catch {
    return null;
  }
  const deviceRef = String(parsed.device_id || parsed.id || parsed.name || "").trim();
  const cmd = normalizeSmartHomeCommandNode(String(parsed.command || parsed.action || ""));
  if (!deviceRef || !cmd) return null;

  const { cfg, devices } = loadSmartHomeMetaNode();
  if (!cfg.require_confirm_critical) return null;

  const matched = findSmartHomeDeviceNode(devices, deviceRef);
  const low = deviceRef.toLowerCase();
  const isCrit = matched
    ? isCriticalSmartHomeCommandNode(matched, cmd)
    : low.includes("lock.") || low.includes("alarm") || low.includes("serratura") || low.includes("allarme") || ["unlock", "disarm", "arm"].includes(cmd);

  if (!isCrit) return null;
  const displayName = matched ? matched.name : deviceRef;
  const devId = matched ? matched.id : deviceRef;
  return {
    id: `smarthome-${Date.now()}`,
    kind: "smarthome_command",
    title: `Conferma azione critica domotica: ${displayName}`,
    summary: `Comando '${cmd}' su '${displayName}' (${devId}).`,
    payload: { device_id: devId, command: cmd, value: parsed.value ?? null },
  };
}

/** Esegue un comando domotico su Home Assistant o connettore LAN locale. */
export async function eseguiComandoSmartHome(
  deviceId: string,
  command: string,
  value?: unknown,
  confirmed = false,
): Promise<SmartHomeCommandResultNode> {
  const st = await ottieniStatoSmartHome();
  const device = findSmartHomeDeviceNode(st.devices, deviceId);
  if (!device) throw new Error(`Dispositivo domotico non trovato: '${deviceId}'.`);

  const normCmd = normalizeSmartHomeCommandNode(command);
  if (st.config.require_confirm_critical && isCriticalSmartHomeCommandNode(device, normCmd) && !confirmed) {
    throw new Error(`Azione critica su '${device.name}' ('${normCmd}'): richiede conferma esplicita.`);
  }

  const vault = loadVaultSecretsNode();
  const num = typeof value === "number" ? value : Number(value);

  if (device.protocol === "home_assistant") {
    const haToken = vault.home_assistant_token?.trim() || "";
    if (!st.config.ha_url || !haToken) {
      throw new Error("Configura URL e Long-Lived Token di Home Assistant nel pannello Casa.");
    }
    const entityId = device.entity_id || device.id.replace(/^ha:/, "");
    const domain = entityId.split(".")[0] || "homeassistant";
    let svcDomain = "homeassistant";
    let svcName = "toggle";
    const body: Record<string, unknown> = { entity_id: entityId };
    if (normCmd === "turn_on") svcName = "turn_on";
    else if (normCmd === "turn_off") svcName = "turn_off";
    else if (normCmd === "open") {
      svcDomain = "cover";
      svcName = "open_cover";
    } else if (normCmd === "close") {
      svcDomain = "cover";
      svcName = "close_cover";
    } else if (normCmd === "lock") {
      svcDomain = "lock";
      svcName = "lock";
    } else if (normCmd === "unlock") {
      svcDomain = "lock";
      svcName = "unlock";
    } else if (normCmd === "arm") {
      svcDomain = "alarm_control_panel";
      svcName = "alarm_arm_away";
    } else if (normCmd === "disarm") {
      svcDomain = "alarm_control_panel";
      svcName = "alarm_disarm";
    } else if (normCmd === "set_brightness") {
      const pct = Number.isNaN(num) ? 100 : Math.min(100, Math.max(0, Math.round(num)));
      svcDomain = "light";
      svcName = pct === 0 ? "turn_off" : "turn_on";
      if (pct > 0) body.brightness_pct = pct;
    } else if (normCmd === "set_temperature") {
      svcDomain = "climate";
      svcName = "set_temperature";
      body.temperature = Number.isNaN(num) ? 21 : Math.min(32, Math.max(10, num));
    } else if (domain === "lock") {
      svcDomain = "lock";
      svcName = "lock";
    }

    const resp = await fetch(`${st.config.ha_url}/api/services/${svcDomain}/${svcName}`, {
      method: "POST",
      headers: { Authorization: `Bearer ${haToken}`, "Content-Type": "application/json" },
      body: JSON.stringify(body),
      signal: AbortSignal.timeout(6_000),
    });
    if (!resp.ok) throw new Error(`Home Assistant ha rifiutato il comando (HTTP ${resp.status}).`);
  } else if (device.protocol === "shelly") {
    const base = String(device.endpoint_url || "").trim().replace(/\/+$/, "");
    if (!base) throw new Error("Dispositivo Shelly privo di endpoint URL.");
    const turnOn = normCmd === "toggle" ? device.state !== "on" : !["turn_off", "off", "close"].includes(normCmd);
    let ok = false;
    try {
      const r2 = await fetch(`${base}/rpc/Switch.Set`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ id: 0, on: turnOn }),
        signal: AbortSignal.timeout(5_000),
      });
      ok = r2.ok;
    } catch { }
    if (!ok) {
      const r1 = await fetch(`${base}/relay/0?turn=${turnOn ? "on" : "off"}`, { signal: AbortSignal.timeout(5_000) });
      ok = r1.ok;
    }
    if (!ok) throw new Error("Il dispositivo Shelly non ha risposto positivamente.");
  } else if (device.protocol === "hue") {
    const base = normalizeSmartHomeHostNode(device.endpoint_url || st.config.hue_bridge_ip);
    const key = vault.hue_api_key?.trim() || "";
    if (!base || !key) throw new Error("Configura IP Bridge Hue e API Key Hue nelle impostazioni Domotica.");
    const lightId = String(device.entity_id || "1").replace(/^hue:/, "");
    const payload: Record<string, unknown> = {};
    if (normCmd === "turn_off") payload.on = false;
    else if (normCmd === "toggle") payload.on = device.state !== "on";
    else if (normCmd === "set_brightness") {
      const pct = Number.isNaN(num) ? 100 : Math.min(100, Math.max(0, num));
      payload.on = pct > 0;
      if (pct > 0) payload.bri = Math.max(1, Math.round((pct / 100) * 254));
    } else payload.on = true;
    const resp = await fetch(`${base}/api/${key}/lights/${lightId}/state`, {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
      signal: AbortSignal.timeout(5_000),
    });
    if (!resp.ok) throw new Error(`Philips Hue Bridge HTTP ${resp.status}.`);
  } else if (device.protocol === "wled") {
    const base = String(device.endpoint_url || "").trim().replace(/\/+$/, "");
    if (!base) throw new Error("URL WLED mancante.");
    const body: Record<string, unknown> = {};
    if (normCmd === "turn_off") body.on = false;
    else if (normCmd === "toggle") body.on = device.state !== "on";
    else if (normCmd === "set_brightness") {
      const pct = Number.isNaN(num) ? 80 : Math.min(100, Math.max(0, num));
      body.on = pct > 0;
      body.bri = Math.round((pct / 100) * 255);
    } else body.on = true;
    const resp = await fetch(`${base}/json/state`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
      signal: AbortSignal.timeout(5_000),
    });
    if (!resp.ok) throw new Error(`WLED HTTP ${resp.status}.`);
  } else if (device.protocol === "tasmota") {
    const base = String(device.endpoint_url || "").trim().replace(/\/+$/, "");
    if (!base) throw new Error("URL Tasmota mancante.");
    let cmnd = "Power%20Toggle";
    if (normCmd === "turn_on") cmnd = "Power%20On";
    else if (normCmd === "turn_off") cmnd = "Power%20Off";
    else if (normCmd === "set_brightness") {
      const pct = Number.isNaN(num) ? 100 : Math.min(100, Math.max(0, Math.round(num)));
      cmnd = `Dimmer%20${pct}`;
    }
    const resp = await fetch(`${base}/cm?cmnd=${cmnd}`, { signal: AbortSignal.timeout(5_000) });
    if (!resp.ok) throw new Error(`Tasmota HTTP ${resp.status}.`);
  } else {
    const turnOn = normCmd === "toggle" ? device.state !== "on" : ["turn_on", "on", "open", "unlock", "arm"].includes(normCmd);
    const targetUrl = (turnOn ? device.webhook_on_url : device.webhook_off_url) || device.endpoint_url || "";
    if (!targetUrl.trim()) throw new Error("URL Webhook non configurato.");
    const resp = await fetch(targetUrl.trim(), {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ device_id: device.id, name: device.name, command: normCmd, value }),
      signal: AbortSignal.timeout(6_000),
    });
    if (!resp.ok) throw new Error(`Webhook HTTP ${resp.status}.`);
  }

  const updated = applyOptimisticSmartHomeStateNode(device, normCmd, value);
  const { devices } = loadSmartHomeMetaNode();
  const idx = devices.findIndex((d) => d.id === updated.id);
  if (idx >= 0) {
    devices[idx] = updated;
    saveSmartHomeMetaNode({ devices });
  }

  return {
    ok: true,
    message: `${updated.name}: comando '${normCmd}' eseguito (${updated.state}).`,
    device: updated,
    executed_steps: 1,
  };
}

/** Esegue in sequenza i passi di una scena domotica salvata. */
export async function eseguiScenaSmartHome(
  sceneIdOrName: string,
  confirmed = false,
): Promise<SmartHomeCommandResultNode> {
  const { scenes } = loadSmartHomeMetaNode();
  const q = sceneIdOrName.trim().toLowerCase();
  const scene = scenes.find((s) => s.id.toLowerCase() === q || s.name.toLowerCase() === q);
  if (!scene) throw new Error(`Scena domotica non trovata: '${sceneIdOrName}'.`);

  let executed = 0;
  const errors: string[] = [];
  for (const step of scene.steps) {
    try {
      await eseguiComandoSmartHome(step.device_id, step.command, step.value, confirmed);
      executed += 1;
    } catch (err) {
      errors.push(`${step.device_id}: ${err instanceof Error ? err.message : String(err)}`);
    }
  }
  if (executed === 0 && errors.length > 0) {
    throw new Error(`Scena '${scene.name}' non eseguita: ${errors.join("; ")}`);
  }
  const suffix = errors.length > 0 ? ` (avvisi: ${errors.join("; ")})` : "";
  return {
    ok: true,
    message: `Scena '${scene.name}' completata (${executed}/${scene.steps.length} passaggi)${suffix}.`,
    device: null,
    executed_steps: executed,
  };
}

async function eseguiAzioneSmartHomeConfermata(action: PendingActionNode): Promise<WorkspaceActionResultNode> {
  const p = action.payload || {};
  const res = await eseguiComandoSmartHome(
    String(p.device_id || ""),
    String(p.command || ""),
    p.value,
    true,
  );
  return {
    ok: res.ok,
    kind: action.kind,
    message: res.message,
    item_id: res.device?.id,
  };
}
