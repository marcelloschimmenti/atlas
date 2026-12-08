/**
 * Server HTTP/REST e SSE principale di ATLAS (Node.js 22+ / Express / TypeScript).
 *
 * Espone l'interfaccia HUD statica, gli asset PWA e le API per chat AI,
 * memoria persistente, meteo, diagnostica di sistema, voci TTS e gestione
 * del ciclo di vita del server (riavvio e spegnimento).
 */

import { spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import express from "express";
import type { Request, Response, NextFunction } from "express";
import * as brain from "./src/brain.ts";

// Attiva subito l'intercettazione di console.warn / console.error e eccezioni server
brain.installaIntercettoreLog();

// ============================================================================
// 1. Configurazione & Middleware
// ============================================================================

const app = express();
const PORT = 3000;
const HOST = "0.0.0.0";

const STATIC_DIR = path.join(brain.BASE_DIR, "static");
const TEMPLATE_PATH = path.join(brain.BASE_DIR, "templates", "index.html");
const DIST_TEMPLATE_PATH = path.join(STATIC_DIR, "dist", "index.html");

app.use(express.json({ limit: "2mb" }));

// Disabilita la cache su "/", "/static/*" e "/api/*" per riflettere sempre i dati live
app.use((req: Request, res: Response, next: NextFunction) => {
  if (req.path === "/" || req.path.startsWith("/static/") || req.path.startsWith("/api/")) {
    res.setHeader("Cache-Control", "no-store, no-cache, must-revalidate, max-age=0");
    res.setHeader("Pragma", "no-cache");
  }
  next();
});

app.use("/static", express.static(STATIC_DIR, { maxAge: 0, etag: false }));

// ============================================================================
// 2. Rendering Interfaccia & PWA
// ============================================================================

/** Esegue l'escape dei caratteri HTML speciali prima dell'inserimento nel template. */
function escapeHtml(value: string): string {
  return value
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

/** Calcola la versione cache-busting degli asset statici usando l'mtime più recente. */
function getAssetVersion(): number {
  try {
    const cssStat = fs.statSync(path.join(STATIC_DIR, "style.css"));
    const jsStat = fs.statSync(path.join(STATIC_DIR, "app.js"));
    let latest = Math.max(cssStat.mtimeMs, jsStat.mtimeMs);
    if (fs.existsSync(DIST_TEMPLATE_PATH)) {
      latest = Math.max(latest, fs.statSync(DIST_TEMPLATE_PATH).mtimeMs);
    }
    return Math.floor(latest / 1000);
  } catch {
    return Math.floor(Date.now() / 1000);
  }
}

app.get("/", (_req: Request, res: Response) => {
  try {
    const templateFile = fs.existsSync(DIST_TEMPLATE_PATH) ? DIST_TEMPLATE_PATH : TEMPLATE_PATH;
    const rawHtml = fs.readFileSync(templateFile, "utf-8");
    const nomeUtente = brain.ottieniNomeUtente() || "Signore";
    const assetV = String(getAssetVersion());
    const safeJsonNome = JSON.stringify(nomeUtente).replace(/</g, "\\u003c");

    const rendered = rawHtml
      .replace(/\{\{\s*asset_v\s*\}\}/g, assetV)
      .replace(/\{\{\s*nome_utente\s*\|\s*tojson\s*\}\}/g, safeJsonNome)
      .replace(/\{\{\s*nome_utente\s*\}\}/g, escapeHtml(nomeUtente));

    res.setHeader("Content-Type", "text/html; charset=utf-8");
    res.send(rendered);
  } catch (err) {
    res.status(500).send("Impossibile caricare l'interfaccia ATLAS.");
  }
});

app.get("/manifest.json", (_req: Request, res: Response) => {
  res.type("application/manifest+json");
  res.sendFile(path.join(STATIC_DIR, "manifest.json"));
});

app.get("/sw.js", (_req: Request, res: Response) => {
  res.setHeader("Service-Worker-Allowed", "/");
  res.type("application/javascript");
  res.sendFile(path.join(STATIC_DIR, "sw.js"));
});

// ============================================================================
// 3. Endpoint Diagnostica & Meteo
// ============================================================================

app.get("/api/status", (_req: Request, res: Response) => {
  res.json(brain.ottieniStatoPc());
});

app.get("/api/device", (req: Request, res: Response) => {
  const refresh = req.query.refresh === "1" || req.query.refresh === "true";
  res.json(brain.ottieniProfiloDispositivo(refresh));
});

app.post("/api/device/context", (req: Request, res: Response) => {
  const profile = brain.aggiornaContestoDispositivo(req.body || {});
  res.json(profile);
});

app.post("/api/apps/launch", (req: Request, res: Response) => {
  const query = String(req.body?.query ?? "").trim();
  res.json(brain.avviaApp(query));
});

app.get("/api/device/controls", (_req: Request, res: Response) => {
  res.json(brain.ottieniStatoControlliDispositivo());
});

app.post("/api/device/media", (req: Request, res: Response) => {
  try {
    const action = String(req.body?.action ?? "").trim();
    const value = typeof req.body?.value === "number" ? req.body.value : undefined;
    res.json(brain.eseguiControlloMedia(action, value));
  } catch (err) {
    res.status(400).json({ errore: err instanceof Error ? err.message : String(err) });
  }
});

app.post("/api/device/brightness", (req: Request, res: Response) => {
  try {
    const level = Number(req.body?.level ?? 70);
    res.json(brain.impostaLuminositaSchermo(level));
  } catch (err) {
    res.status(400).json({ errore: err instanceof Error ? err.message : String(err) });
  }
});

app.post("/api/device/power", (req: Request, res: Response) => {
  try {
    const action = String(req.body?.action ?? "").trim();
    res.json(brain.eseguiAzioneAlimentazione(action));
  } catch (err) {
    res.status(400).json({ errore: err instanceof Error ? err.message : String(err) });
  }
});

app.post("/api/device/screenshot", async (req: Request, res: Response) => {
  try {
    const analyze = Boolean(req.body?.analyze);
    const prompt = typeof req.body?.prompt === "string" ? req.body.prompt : undefined;
    res.json(await brain.catturaScreenshot(analyze, prompt));
  } catch (err) {
    res.status(500).json({ errore: err instanceof Error ? err.message : String(err) });
  }
});

app.post("/api/files/dirs", (req: Request, res: Response) => {
  const dirs = Array.isArray(req.body?.dirs) ? req.body.dirs.map(String) : [];
  res.json(brain.salvaCartelleFileAutorizzate(dirs));
});

app.get("/api/files/search", (req: Request, res: Response) => {
  const query = typeof req.query.q === "string" ? req.query.q : "";
  const limit = Number(req.query.limit ?? 40) || 40;
  res.json(brain.cercaFileLocali(query, limit));
});

app.post("/api/files/read", (req: Request, res: Response) => {
  try {
    const filePath = String(req.body?.path ?? "").trim();
    const maxChars = typeof req.body?.max_chars === "number" ? req.body.max_chars : undefined;
    res.json(brain.leggiFileLocale(filePath, maxChars));
  } catch (err) {
    res.status(400).json({ errore: err instanceof Error ? err.message : String(err) });
  }
});

app.get("/api/weather", async (req: Request, res: Response) => {
  const citta = typeof req.query.citta === "string" ? req.query.citta : null;
  const lat = typeof req.query.lat === "string" ? req.query.lat : null;
  const lon = typeof req.query.lon === "string" ? req.query.lon : null;
  const nome = typeof req.query.nome === "string" ? req.query.nome : null;
  const data = await brain.ottieniMeteoDettagliato({ citta, lat, lon, nomeLabel: nome });
  res.json(data);
});

app.get("/api/weather/suggest", async (req: Request, res: Response) => {
  const q = typeof req.query.q === "string" ? req.query.q : "";
  const suggestions = await brain.suggerisciLocalita(q);
  res.json(suggestions);
});

// ============================================================================
// 4. Endpoint Memoria & Chat
// ============================================================================

app.get("/api/memory", (_req: Request, res: Response) => {
  res.json(brain.caricaMemoria());
});

app.post("/api/memory", (req: Request, res: Response) => {
  const testo = String(req.body?.testo ?? "").trim();
  if (!testo) {
    res.status(400).json({ errore: "Testo vuoto" });
    return;
  }
  const voce = brain.aggiungiFatto(testo);
  res.status(201).json(voce);
});

app.delete("/api/memory/:fattoId", (req: Request, res: Response) => {
  const fattoId = Number(req.params.fattoId);
  if (Number.isNaN(fattoId)) {
    res.status(400).json({ eliminato: false });
    return;
  }
  const ok = brain.eliminaFatto(fattoId);
  res.json({ eliminato: ok });
});

app.get("/api/storage/status", (_req: Request, res: Response) => {
  res.json(brain.ottieniStatoStorage());
});

app.get("/api/memory/search", (req: Request, res: Response) => {
  const q = typeof req.query.q === "string" ? req.query.q : "";
  const limit = Number(req.query.limit ?? 20) || 20;
  res.json(brain.cercaInMemoria(q, limit));
});

app.post("/api/backup/export", (req: Request, res: Response) => {
  try {
    const passphrase = typeof req.body?.passphrase === "string" ? req.body.passphrase : null;
    const includeKeys = Boolean(req.body?.include_keys);
    res.json(brain.esportaBackupAtlas(passphrase, includeKeys));
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    res.status(400).json({ errore: msg });
  }
});

app.post("/api/backup/import", (req: Request, res: Response) => {
  try {
    const content = String(req.body?.content ?? "");
    const passphrase = typeof req.body?.passphrase === "string" ? req.body.passphrase : null;
    const mode = typeof req.body?.mode === "string" ? req.body.mode : "merge";
    const result = brain.importaBackupAtlas(content, passphrase, mode);
    if (result.keys_imported > 0) {
      brain.resetCaches();
    }
    res.json(result);
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    res.status(400).json({ errore: msg });
  }
});

app.get("/api/cloud/status", (_req: Request, res: Response) => {
  res.json(brain.ottieniStatoCloudSync());
});

const handleCloudConfig = (req: Request, res: Response) => {
  try {
    const provider = typeof req.body?.provider === "string" ? req.body.provider : "google";
    const clientId = String(req.body?.client_id ?? "");
    const clientSecret =
      typeof req.body?.client_secret === "string" ? req.body.client_secret : null;
    res.json(brain.configuraCloudOAuth(provider, clientId, clientSecret));
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    res.status(400).json({ errore: msg });
  }
};
app.post("/api/cloud/config", handleCloudConfig);
app.post("/api/cloud/oauth/config", handleCloudConfig);

const handleCloudAuthStart = async (req: Request, res: Response) => {
  try {
    const provider = typeof req.body?.provider === "string" ? req.body.provider : "google";
    const flow = typeof req.body?.flow === "string" ? req.body.flow : "pkce";
    res.json(await brain.avviaCloudOAuth(provider, flow));
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    res.status(400).json({ errore: msg });
  }
};
app.post("/api/cloud/auth/start", handleCloudAuthStart);
app.post("/api/cloud/oauth/start", handleCloudAuthStart);

const handleCloudAuthCancel = (_req: Request, res: Response) => {
  res.json({ ok: brain.annullaGoogleOAuth() });
};
app.post("/api/cloud/auth/cancel", handleCloudAuthCancel);
app.post("/api/cloud/oauth/cancel", handleCloudAuthCancel);

const handleCloudDisconnect = (req: Request, res: Response) => {
  try {
    const provider = typeof req.body?.provider === "string" ? req.body.provider : "google";
    res.json(brain.disconnettiCloud(provider));
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    res.status(400).json({ errore: msg });
  }
};
app.post("/api/cloud/disconnect", handleCloudDisconnect);
app.post("/api/cloud/oauth/disconnect", handleCloudDisconnect);

app.post("/api/cloud/passphrase", (req: Request, res: Response) => {
  try {
    const passphrase = typeof req.body?.passphrase === "string" ? req.body.passphrase : null;
    const includeKeys = Boolean(req.body?.include_keys);
    res.json(brain.salvaPassphraseCloud(passphrase, includeKeys));
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    res.status(400).json({ errore: msg });
  }
});

app.post("/api/cloud/sync", async (req: Request, res: Response) => {
  try {
    const provider = typeof req.body?.provider === "string" ? req.body.provider : "google";
    const action = typeof req.body?.action === "string" ? req.body.action : "sync";
    const passphrase = typeof req.body?.passphrase === "string" ? req.body.passphrase : null;
    const includeKeys = Boolean(req.body?.include_keys);
    res.json(await brain.sincronizzaCloud(provider, action, passphrase, includeKeys));
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    res.status(400).json({ errore: msg });
  }
});

app.get("/api/continuity/state", (_req: Request, res: Response) => {
  res.json(brain.ottieniStatoContinuita());
});

app.post("/api/continuity/config", (req: Request, res: Response) => {
  try {
    const enabled = Boolean(req.body?.enabled);
    const provider = typeof req.body?.provider === "string" ? req.body.provider : null;
    const options: brain.AutoSyncOptionsNode = {};
    if (typeof req.body?.interval_minutes === "number") {
      options.interval_minutes = req.body.interval_minutes;
    }
    if (typeof req.body?.pause_on_low_battery === "boolean") {
      options.pause_on_low_battery = req.body.pause_on_low_battery;
    }
    if (typeof req.body?.allow_background === "boolean") {
      options.allow_background = req.body.allow_background;
    }
    if ("daily_backup_hour" in (req.body || {})) {
      options.daily_backup_hour =
        typeof req.body.daily_backup_hour === "number" ? req.body.daily_backup_hour : -1;
    }
    res.json(brain.configuraAutoSync(enabled, provider, options));
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    res.status(400).json({ errore: msg });
  }
});

app.post("/api/continuity/sync", async (req: Request, res: Response) => {
  try {
    const reason = typeof req.body?.reason === "string" ? req.body.reason : "check";
    const result = await brain.eseguiAutoSync(reason);
    if (result.keys_imported > 0) {
      brain.resetCaches();
    }
    res.json(result);
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    res.status(400).json({ errore: msg });
  }
});

app.post("/api/continuity/handoff/accept", async (_req: Request, res: Response) => {
  try {
    res.json(await brain.accettaHandoffSessione());
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    res.status(400).json({ errore: msg });
  }
});

app.post("/api/continuity/handoff/dismiss", (_req: Request, res: Response) => {
  res.json(brain.ignoraHandoffSessione());
});

app.get("/api/workspace/overview", async (_req: Request, res: Response) => {
  try {
    res.json(await brain.ottieniPanoramicaWorkspace());
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    res.status(400).json({ errore: msg });
  }
});

app.post("/api/workspace/action", async (req: Request, res: Response) => {
  try {
    res.json(await brain.eseguiAzioneWorkspace(req.body));
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    res.status(400).json({ errore: msg });
  }
});

app.get("/api/workspace/documents", async (req: Request, res: Response) => {
  try {
    const query = typeof req.query.q === "string" ? req.query.q : "";
    const provider = typeof req.query.provider === "string" ? req.query.provider : undefined;
    const limit = Number(req.query.limit ?? 20) || 20;
    res.json(await brain.cercaDocumentiCloud(query, provider, limit));
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    res.status(400).json({ errore: msg });
  }
});

app.post("/api/workspace/documents/read", async (req: Request, res: Response) => {
  try {
    const provider = String(req.body?.provider ?? "google");
    const fileId = String(req.body?.file_id ?? "").trim();
    const name = String(req.body?.name ?? "");
    const mimeType = String(req.body?.mime_type ?? "");
    const summarize = Boolean(req.body?.summarize);
    res.json(await brain.leggiDocumentoCloud(provider, fileId, name, mimeType, summarize));
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    res.status(400).json({ errore: msg });
  }
});

app.get("/api/smarthome/state", async (_req: Request, res: Response) => {
  try {
    res.json(await brain.ottieniStatoSmartHome());
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    res.status(500).json({ errore: msg });
  }
});

app.post("/api/smarthome/config", (req: Request, res: Response) => {
  try {
    res.json(brain.aggiornaConfigSmartHome(req.body || {}));
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    res.status(400).json({ errore: msg });
  }
});

app.post("/api/smarthome/devices", (req: Request, res: Response) => {
  try {
    res.json(brain.salvaDispositivoSmartHome(req.body || {}));
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    res.status(400).json({ errore: msg });
  }
});

app.delete("/api/smarthome/devices/:id", (req: Request, res: Response) => {
  try {
    res.json({ ok: brain.rimuoviDispositivoSmartHome(String(req.params.id || "")) });
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    res.status(400).json({ errore: msg });
  }
});

app.post("/api/smarthome/scenes", (req: Request, res: Response) => {
  try {
    res.json(brain.salvaScenaSmartHome(req.body || {}));
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    res.status(400).json({ errore: msg });
  }
});

app.delete("/api/smarthome/scenes/:id", (req: Request, res: Response) => {
  try {
    res.json({ ok: brain.rimuoviScenaSmartHome(String(req.params.id || "")) });
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    res.status(400).json({ errore: msg });
  }
});

app.post("/api/smarthome/command", async (req: Request, res: Response) => {
  try {
    const deviceId = String(req.body?.device_id ?? "").trim();
    const command = String(req.body?.command ?? "").trim();
    const value = req.body?.value;
    const confirmed = Boolean(req.body?.confirmed);
    res.json(await brain.eseguiComandoSmartHome(deviceId, command, value, confirmed));
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    res.status(400).json({ errore: msg });
  }
});

app.post("/api/smarthome/scene/run", async (req: Request, res: Response) => {
  try {
    const sceneId = String(req.body?.scene_id ?? "").trim();
    const confirmed = Boolean(req.body?.confirmed);
    res.json(await brain.eseguiScenaSmartHome(sceneId, confirmed));
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    res.status(400).json({ errore: msg });
  }
});

app.post("/api/chat", async (req: Request, res: Response) => {
  const messaggio = String(req.body?.message ?? "").trim();
  if (!messaggio) {
    res.status(400).json({ errore: "Messaggio vuoto" });
    return;
  }
  try {
    const risultato = await brain.ragionaERispondi(messaggio, req.body?.weather_context ?? null);
    res.json(risultato);
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    brain.registraNotifica("error", "API Chat", msg);
    res.status(500).json({ errore: msg });
  }
});

app.post("/api/chat/stream", async (req: Request, res: Response) => {
  const messaggio = String(req.body?.message ?? "").trim();
  if (!messaggio) {
    res.status(400).json({ errore: "Messaggio vuoto" });
    return;
  }
  const weatherCtx = req.body?.weather_context ?? null;

  res.setHeader("Content-Type", "text/event-stream; charset=utf-8");
  res.setHeader("Cache-Control", "no-cache");
  res.setHeader("Connection", "keep-alive");
  res.setHeader("X-Accel-Buffering", "no");
  res.flushHeaders?.();

  try {
    for await (const evt of brain.ragionaERispondiStream(messaggio, weatherCtx)) {
      res.write(`data: ${JSON.stringify(evt)}\n\n`);
    }
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    brain.registraNotifica("error", "API Stream", msg);
    res.write(
      `data: ${JSON.stringify({
        type: "done",
        risposta: `Mi dispiace, si è verificato un errore nei sistemi: ${msg}`,
        fonti: [],
        azione: null,
        nome_utente: brain.ottieniNomeUtente(),
      })}\n\n`,
    );
  } finally {
    res.end();
  }
});

app.post("/api/chat/clear", (_req: Request, res: Response) => {
  brain.cancellaConversazione();
  res.json({ ok: true });
});

app.post("/api/chat/truncate", (req: Request, res: Response) => {
  const keepCount = Number(req.body?.keep_count ?? 0) || 0;
  const msgs = brain.troncaConversazione(keepCount);
  res.json({ ok: true, count: msgs.length });
});

app.post("/api/chat/fork", async (req: Request, res: Response) => {
  const keepCount = Number(req.body?.keep_count ?? 0) || 0;
  const msgs = await brain.biforcaChat(keepCount);
  res.json({ ok: true, messaggi: msgs });
});

app.get("/api/chats", (_req: Request, res: Response) => {
  res.json(brain.ottieniChatSalvate());
});

app.post("/api/chats/new", async (_req: Request, res: Response) => {
  const salvata = await brain.salvaENuovaChat();
  res.json({ ok: true, salvata });
});

app.post("/api/chats/:chatId/open", async (req: Request, res: Response) => {
  const chatId = String(req.params.chatId || "");
  const chat = await brain.apriChatSalvata(chatId);
  if (!chat) {
    res.status(404).json({ errore: "Chat non trovata" });
    return;
  }
  res.json({ ok: true, chat });
});

app.delete("/api/chats/:chatId", (req: Request, res: Response) => {
  const chatId = String(req.params.chatId || "");
  const ok = brain.eliminaChatSalvata(chatId);
  res.json({ eliminata: ok });
});

// ============================================================================
// 5. Endpoint Impostazioni & Modelli AI
// ============================================================================

app.get("/api/settings", async (req: Request, res: Response) => {
  const forceRefresh = req.query.force_refresh === "1" || req.query.force_refresh === "true";
  res.json(await brain.ottieniImpostazioniComplete(forceRefresh));
});

app.post("/api/settings", async (req: Request, res: Response) => {
  const dati = req.body && typeof req.body === "object" ? req.body : {};
  const isKeySave =
    "gemini_api_key" in dati ||
    "groq_api_key" in dati ||
    "openai_api_key" in dati ||
    "anthropic_api_key" in dati;
  brain.aggiornaImpostazioni(dati);
  res.json(await brain.ottieniImpostazioniComplete(isKeySave));
});

const handleAiModels = async (req: Request, res: Response) => {
  const forceRefresh = req.method === "POST" ? Boolean(req.body?.force_refresh) : false;
  res.json(await brain.ottieniTuttiModelliAi(forceRefresh));
};

app.get("/api/ai/models", handleAiModels);
app.post("/api/ai/models", handleAiModels);
app.get("/api/gemini/models", handleAiModels);
app.post("/api/gemini/models", handleAiModels);

// ============================================================================
// 6. Endpoint Voci & TTS
// ============================================================================

app.get("/api/voices", (_req: Request, res: Response) => {
  res.json({
    voices: brain.ottieniVociDisponibili(),
    current: brain.ottieniVoceCorrente(),
  });
});

app.post("/api/voices/select", (req: Request, res: Response) => {
  const voce = String(req.body?.voice ?? "").trim();
  if (!voce) {
    res.status(400).json({ errore: "Voce non valida" });
    return;
  }
  const current = brain.impostaVoceCorrente(voce);
  res.json({ ok: true, current });
});

app.post("/api/tts", async (req: Request, res: Response) => {
  const testo = String(req.body?.text ?? "").trim();
  const voce = typeof req.body?.voice === "string" && req.body.voice.trim() ? req.body.voice.trim() : null;
  if (!testo) {
    res.status(400).json({ errore: "Testo vuoto" });
    return;
  }
  try {
    const { audio, mimetype } = await brain.generaAudio(testo, voce);
    res.setHeader("Content-Type", mimetype);
    res.send(audio);
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    brain.registraNotifica("error", "Gemini TTS", msg);
    res.status(500).json({ errore: msg });
  }
});

app.post("/api/tts/local", (_req: Request, res: Response) => {
  res.json({ ok: true });
});

app.get("/api/notifications", (_req: Request, res: Response) => {
  res.json(brain.ottieniNotificheSistema());
});

app.post("/api/notifications/clear", (_req: Request, res: Response) => {
  res.json({ ok: true, ...brain.pulisciNotificheSistema() });
});

app.get("/api/proactive/state", (_req: Request, res: Response) => {
  res.json(brain.ottieniStatoProattivo());
});

app.post("/api/proactive/prefs", (req: Request, res: Response) => {
  const body = req.body && typeof req.body === "object" ? req.body : {};
  res.json(brain.salvaPreferenzeProattive(body));
});

app.post("/api/proactive/evaluate", async (req: Request, res: Response) => {
  try {
    const forceBriefing = Boolean(req.body?.force_briefing);
    const weatherCtx = req.body?.weather_context ?? null;
    res.json(await brain.valutaMotoreProattivo(forceBriefing, weatherCtx));
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    res.status(500).json({ errore: msg });
  }
});

app.post("/api/proactive/dismiss", (req: Request, res: Response) => {
  const alertId = String(req.body?.alert_id ?? "").trim();
  res.json(brain.chiudiAlertProattivo(alertId));
});

app.post("/api/proactive/habits/reset", (_req: Request, res: Response) => {
  res.json(brain.azzeraAbitudiniProattive());
});

app.use((err: unknown, _req: Request, res: Response, _next: NextFunction) => {
  const msg = err instanceof Error ? err.message : String(err);
  brain.registraNotifica("error", "Express", msg);
  if (!res.headersSent) {
    res.status(500).json({ errore: msg });
  }
});

// ============================================================================
// 7. Ciclo di Vita Server (Restart/Shutdown) & Avvio
// ============================================================================

const RESTART_EXIT_CODE = 75;
let isStopping = false;
let server: ReturnType<typeof app.listen>;

/**
 * Chiude in modo ordinato il server HTTP e le connessioni attive.
 * Con `respawnIfUnmanaged = true` e assenza del launcher (`ATLAS_MANAGED_RESTART !== "1"`),
 * riavvia un nuovo processo Node staccato prima di terminare.
 */
function gracefulExit(code: number, respawnIfUnmanaged = false): void {
  if (isStopping) return;
  isStopping = true;

  let finished = false;
  const finish = () => {
    if (finished) return;
    finished = true;
    if (respawnIfUnmanaged && process.env.ATLAS_MANAGED_RESTART !== "1") {
      const child = spawn(process.execPath, process.argv.slice(1), {
        cwd: process.cwd(),
        env: process.env,
        detached: true,
        stdio: "inherit",
      });
      child.unref();
      process.exit(0);
    }
    process.exit(code);
  };

  setTimeout(() => {
    const fallback = setTimeout(() => finish(), 1500);
    fallback.unref();
    if (server) {
      server.close(() => finish());
      server.closeAllConnections?.();
    } else {
      finish();
    }
  }, 150);
}

app.post("/api/restart", (_req: Request, res: Response) => {
  brain.resetCaches();
  res.json({ ok: true });
  gracefulExit(RESTART_EXIT_CODE, true);
});

app.post("/api/shutdown", (_req: Request, res: Response) => {
  res.json({ ok: true });
  gracefulExit(0, false);
});

server = app.listen(PORT, HOST, () => {
  console.log(`ATLAS HUD active on http://localhost:${PORT}`);
  brain.salvaENuovaChat().catch((err) => {
    console.error("Error archiving previous chat on startup:", err);
  });
  brain.ottieniTuttiModelliAi(true).catch((err) => {
    console.error("Error syncing AI models on startup:", err);
  });
});
