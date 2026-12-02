/**
 * ATLAS HUD - Runtime Standalone Mobile (Android / iOS Capacitor)
 *
 * Intercetta le chiamate `fetch("/api/...")` dell'interfaccia HUD quando
 * `window.ATLAS_STANDALONE` e attivo, implementando localmente:
 * - Persistenza memoria e impostazioni in `localStorage`
 * - Chiamate dirette ai provider AI (Gemini, Groq, OpenAI, Anthropic) + SSE streaming
 * - Meteo Open-Meteo / geocoding Nominatim e bridge nativi Android (`AtlasNative`)
 */
(function () {
  if (!window.ATLAS_STANDALONE) return;

  // ==========================================================================
  // 1. Costanti & Persistenza Memoria Locale
  // ==========================================================================

  const STORAGE_KEY = "atlas_standalone_v1";
  const DEFAULT_GEMINI_MODEL = "gemini-flash-latest";
  const DEFAULT_CITTA_METEO = "Palermo";
  const NON_CHAT_KW = ["tts", "image", "transcribe", "lyria", "robotics", "computer-use", "nano-banana", "deep-research", "antigravity", "omni", "gemma"];
  const DEPRECATED_PREFIXES = ["gemini-1.", "gemini-2.0-", "gemini-2.5-", "gemini-pro-latest", "gemini-3.1-pro", "gemini-4-argon", "gemini-4-carbon", "gemini-4-neon"];

  const PROVIDER_LABELS = {
    gemini: "Google Gemini",
    groq: "Groq (Gratuito)",
    openai: "ChatGPT (OpenAI)",
    anthropic: "Claude (Anthropic)",
  };

  const CLAUDE_FALLBACK = [
    { id: "claude-sonnet-5-5", label: "Claude Sonnet 5.5" },
    { id: "claude-haiku-5-5", label: "Claude Haiku 5.5" },
    { id: "claude-opus-5-5", label: "Claude Opus 5.5" },
    { id: "claude-fable-5-2", label: "Claude Fable 5.2" },
  ];

  const GEMINI_FALLBACK = [
    { id: "gemini-flash-latest", label: "Gemini Flash Latest" },
    { id: "gemini-flash-lite-latest", label: "Gemini Flash-Lite Latest" },
    { id: "gemini-4-hydrogen", label: "Gemini 4 Hydrogen" },
    { id: "gemini-3.8-flash", label: "Gemini 3.8 Flash" },
    { id: "gemini-3.7-flash", label: "Gemini 3.7 Flash" },
    { id: "gemini-3.6-flash", label: "Gemini 3.6 Flash" },
    { id: "gemini-3.5-flash", label: "Gemini 3.5 Flash" },
    { id: "gemini-3.5-flash-lite", label: "Gemini 3.5 Flash Lite" },
    { id: "gemini-3.1-flash-lite", label: "Gemini 3.1 Flash Lite" },
    { id: "gemini-3-flash-preview", label: "Gemini 3 Flash Preview" },
  ];

  const START_TS = Date.now();
  const realFetch = window.fetch.bind(window);
  const MSG_CHIAVI_API_OFFLINE = "Chiavi API mancanti o non valide: inserire o verificare le chiavi API salvate nel sistema";
  let lastAiOnline = false;
  let aiOnlineChecked = false;
  let offlineNotifDismissed = false;
  let offlineSinceTs = Date.now();
  let offlineSinceOra = new Date().toTimeString().slice(0, 8);
  let standaloneNotifSeq = 0;
  let standaloneNotifs = [];

  function pushStandaloneNotif(livello, sorgente, messaggio) {
    const testo = String(messaggio || "").trim().slice(0, 360);
    if (!testo) return;
    standaloneNotifSeq += 1;
    standaloneNotifs.unshift({
      id: standaloneNotifSeq,
      livello,
      sorgente: sorgente || "Mobile",
      messaggio: testo,
      timestamp: Date.now(),
      ora: new Date().toTimeString().slice(0, 8),
    });
    if (standaloneNotifs.length > 100) standaloneNotifs = standaloneNotifs.slice(0, 100);
  }

  function jsonResp(data, status = 200) {
    return new Response(JSON.stringify(data), {
      status,
      headers: { "Content-Type": "application/json" },
    });
  }

  function loadMem() {
    const def = {
      fatti: [],
      conversazione: [],
      chat_salvate: [],
      chat_attiva_id: null,
      impostazioni: {
        voce: "sistema",
        voce_attiva: true,
        ragionamento_rapido: true,
        modo_tema: "scuro",
        layout: "classic",
        colore: "holo-cyan",
        font: "holo-hud",
        ai_provider: "gemini",
        ai_model: "",
        gemini_api_key: "",
        gemini_model: "",
        groq_api_key: "",
        openai_api_key: "",
        anthropic_api_key: "",
        nome_utente: "",
        meteo: { modo: "auto", citta: "", lat: null, lon: null, nome: "" },
      },
    };
    try {
      const raw = localStorage.getItem(STORAGE_KEY);
      if (!raw) return def;
      const parsed = JSON.parse(raw);
      return {
        ...def,
        ...parsed,
        impostazioni: { ...def.impostazioni, ...(parsed.impostazioni || {}) },
      };
    } catch {
      return def;
    }
  }

  function saveMem(mem) {
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(mem));
    } catch { }
  }

  function validKey(v) {
    const s = String(v || "").trim();
    return Boolean(s && !s.startsWith("INCOLLA_QUI"));
  }

  function isValidGeminiId(id) {
    const low = String(id || "").toLowerCase().trim();
    if (!low.startsWith("gemini-")) return false;
    if (NON_CHAT_KW.some((k) => low.includes(k))) return false;
    if (DEPRECATED_PREFIXES.some((p) => low.startsWith(p))) return false;
    return true;
  }

  function buildSettingsResponse(mem) {
    const imp = { ...mem.impostazioni };
    const nome = String(imp.nome_utente || "").trim();
    const prov = String(imp.ai_provider || "gemini").trim() || "gemini";
    const mod = String(imp.ai_model || imp.gemini_model || DEFAULT_GEMINI_MODEL).trim();
    imp.resolved = {
      nome_utente: nome,
      nome_sistema: "",
      nome_richiesto: !nome,
      ai_provider: prov,
      ai_model: mod,
      ai_uid: `${prov}::${mod}`,
      gemini_model: prov === "gemini" ? mod : DEFAULT_GEMINI_MODEL,
      citta_default: (imp.meteo && imp.meteo.modo === "manuale" && (imp.meteo.nome || imp.meteo.citta)) || DEFAULT_CITTA_METEO,
      meteo_valido: true,
      has_api_key: [
        imp.gemini_api_key,
        imp.groq_api_key,
        imp.openai_api_key,
        imp.anthropic_api_key,
      ].some(validKey),
      ai_online: lastAiOnline,
      providers: {
        gemini: validKey(imp.gemini_api_key),
        groq: validKey(imp.groq_api_key),
        openai: validKey(imp.openai_api_key),
        anthropic: validKey(imp.anthropic_api_key),
      },
    };
    return imp;
  }

  let _modelsCache = { ts: 0, sig: "", data: null };

  async function fetchWithTimeout(url, options = {}, timeoutMs = 22000) {
    const ctrl = new AbortController();
    const timer = setTimeout(() => ctrl.abort(), timeoutMs);
    try {
      return await realFetch(url, { ...options, signal: ctrl.signal });
    } catch (err) {
      if (err && err.name === "AbortError") {
        throw new Error("Timeout connessione");
      }
      throw err;
    } finally {
      clearTimeout(timer);
    }
  }

  // ==========================================================================
  // 2. HTTP Helper & Catalogo Modelli Provider AI
  // ==========================================================================

  /** Restituisce la lista unificata dei modelli AI disponibili per le chiavi configurate. */
  async function fetchModels(bodyObj = {}, forceRefresh = false) {
    const mem = loadMem();
    const imp = mem.impostazioni;
    const gKey = ("gemini_api_key" in bodyObj ? bodyObj.gemini_api_key : imp.gemini_api_key) || "";
    const grKey = ("groq_api_key" in bodyObj ? bodyObj.groq_api_key : imp.groq_api_key) || "";
    const oaKey = ("openai_api_key" in bodyObj ? bodyObj.openai_api_key : imp.openai_api_key) || "";
    const anKey = ("anthropic_api_key" in bodyObj ? bodyObj.anthropic_api_key : imp.anthropic_api_key) || "";

    const sig = `${gKey}|${grKey}|${oaKey}|${anKey}`;
    const now = Date.now();
    if (!forceRefresh && _modelsCache.data && _modelsCache.sig === sig && (now - _modelsCache.ts) < 180000) {
      return _modelsCache.data;
    }

    const hasAnyKey = [gKey, grKey, oaKey, anKey].some(validKey);
    if (!hasAnyKey) {
      if (!aiOnlineChecked || lastAiOnline) {
        offlineNotifDismissed = false;
        offlineSinceTs = Date.now();
        offlineSinceOra = new Date().toTimeString().slice(0, 8);
      }
      aiOnlineChecked = true;
      lastAiOnline = false;
      const resEmpty = { models: [], source: "none", has_api_key: false, ai_online: false };
      _modelsCache = { ts: now, sig, data: resEmpty };
      return resEmpty;
    }

    const models = [];
    const tasks = [];
    let hasWorkingProvider = false;

    if (validKey(gKey)) {
      tasks.push((async () => {
        const gemModels = [];
        try {
          const r = await fetchWithTimeout(
            `https://generativelanguage.googleapis.com/v1beta/models?key=${encodeURIComponent(gKey.trim())}&pageSize=100`,
            {},
            8000
          );
          if (r.ok) {
            hasWorkingProvider = true;
            const d = await r.json();
            (d.models || []).forEach((m) => {
              if (!(m.supportedGenerationMethods || []).includes("generateContent")) return;
              const id = String(m.name || "").replace(/^models\//, "").trim();
              if (!isValidGeminiId(id)) return;
              gemModels.push({ uid: `gemini::${id}`, provider: "gemini", provider_label: PROVIDER_LABELS.gemini, id, label: m.displayName || id });
            });
          } else {
            pushStandaloneNotif("error", PROVIDER_LABELS.gemini, `HTTP ${r.status}`);
          }
        } catch (err) {
          pushStandaloneNotif("error", PROVIDER_LABELS.gemini, err?.message || "Errore rete Gemini");
        }
        if (!gemModels.length) {
          GEMINI_FALLBACK.forEach((m) => gemModels.push({ uid: `gemini::${m.id}`, provider: "gemini", provider_label: PROVIDER_LABELS.gemini, ...m }));
        }
        return gemModels;
      })());
    }

    if (validKey(grKey)) {
      tasks.push((async () => {
        const list = [];
        try {
          const r = await fetchWithTimeout("https://api.groq.com/openai/v1/models", { headers: { Authorization: `Bearer ${grKey.trim()}` } }, 8000);
          if (r.ok) {
            hasWorkingProvider = true;
            const d = await r.json();
            (d.data || []).forEach((m) => {
              const id = (m.id || "").trim();
              if (!id || /whisper|tts|guard|playai|safeguard|compound|qwen3\.6|llama3-/i.test(id)) return;
              list.push({ uid: `groq::${id}`, provider: "groq", provider_label: PROVIDER_LABELS.groq, id, label: id });
            });
          } else {
            pushStandaloneNotif("error", PROVIDER_LABELS.groq, `HTTP ${r.status}`);
          }
        } catch (err) {
          pushStandaloneNotif("error", PROVIDER_LABELS.groq, err?.message || "Errore rete Groq");
        }
        return list;
      })());
    }

    if (validKey(oaKey)) {
      tasks.push((async () => {
        const list = [];
        try {
          const r = await fetchWithTimeout("https://api.openai.com/v1/models", { headers: { Authorization: `Bearer ${oaKey.trim()}` } }, 8000);
          if (r.ok) {
            hasWorkingProvider = true;
            const d = await r.json();
            (d.data || []).forEach((m) => {
              const id = (m.id || "").trim();
              const low = id.toLowerCase();
              if (!id || /audio|realtime|transcribe|tts|image|dall-e|whisper|embedding|moderation|sora|search-api|codex/.test(low)) return;
              if (/^(gpt-3\.5|gpt-4-|gpt-4o|gpt-4\.1|o1|o3-mini|o4-mini)/.test(low)) return;
              if (!/^(gpt-|o3|chatgpt-)/.test(low)) return;
              list.push({ uid: `openai::${id}`, provider: "openai", provider_label: PROVIDER_LABELS.openai, id, label: id });
            });
          } else {
            pushStandaloneNotif("error", PROVIDER_LABELS.openai, `HTTP ${r.status}`);
          }
        } catch (err) {
          pushStandaloneNotif("error", PROVIDER_LABELS.openai, err?.message || "Errore rete OpenAI");
        }
        return list;
      })());
    }

    const chunks = await Promise.all(tasks);
    chunks.forEach((c) => models.push(...c));

    if (validKey(anKey)) {
      CLAUDE_FALLBACK.forEach((m) => models.push({ uid: `anthropic::${m.id}`, provider: "anthropic", provider_label: PROVIDER_LABELS.anthropic, ...m }));
      hasWorkingProvider = true;
    }

    if (!hasWorkingProvider && (!aiOnlineChecked || lastAiOnline)) {
      offlineNotifDismissed = false;
      offlineSinceTs = Date.now();
      offlineSinceOra = new Date().toTimeString().slice(0, 8);
    } else if (hasWorkingProvider) {
      offlineNotifDismissed = false;
    }
    aiOnlineChecked = true;
    lastAiOnline = hasWorkingProvider;
    const source = models.length > 0 ? "api" : "fallback";
    if (!models.length) {
      GEMINI_FALLBACK.forEach((m) => models.push({ uid: `gemini::${m.id}`, provider: "gemini", provider_label: PROVIDER_LABELS.gemini, ...m }));
    }
    const res = { models, source, has_api_key: true, ai_online: lastAiOnline };
    _modelsCache = { ts: now, sig, data: res };
    return res;
  }

  const _noThinkingBudgetModels = new Set();

  // ==========================================================================
  // 3. Invocazione Provider AI (Sincrona & Streaming SSE)
  // ==========================================================================

  /** Invia una richiesta non-streaming al provider AI selezionato. */
  async function callProvider(provider, model, imp, sysPrompt, contents) {
    if (provider === "gemini") {
      if (!validKey(imp.gemini_api_key)) throw new Error("Chiave Gemini mancante");
      const url = `https://generativelanguage.googleapis.com/v1beta/models/${encodeURIComponent(model)}:generateContent?key=${encodeURIComponent(imp.gemini_api_key.trim())}`;
      const fastMode = imp.ragionamento_rapido !== false && !_noThinkingBudgetModels.has(model);
      const payload = { system_instruction: { parts: [{ text: sysPrompt }] }, contents };
      if (fastMode) {
        payload.generationConfig = { thinkingConfig: { thinkingBudget: 0 } };
      }
      let r = await fetchWithTimeout(url, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(payload),
      }, 22000);
      let d = await r.json();
      if (!r.ok && fastMode && r.status === 400) {
        _noThinkingBudgetModels.add(model);
        delete payload.generationConfig;
        r = await fetchWithTimeout(url, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(payload),
        }, 22000);
        d = await r.json();
      }
      if (!r.ok) throw new Error((d.error && d.error.message) || r.statusText);
      return d.candidates[0].content.parts[0].text.trim();
    }

    const messages = [{ role: "system", content: sysPrompt }];
    contents.forEach((c) => {
      const txt = (c.parts || []).map((p) => p.text || "").join("\n");
      if (txt) messages.push({ role: c.role === "model" ? "assistant" : "user", content: txt });
    });

    if (provider === "anthropic") {
      if (!validKey(imp.anthropic_api_key)) throw new Error("Chiave Anthropic mancante");
      const r = await fetchWithTimeout("https://api.anthropic.com/v1/messages", {
        method: "POST",
        headers: {
          "x-api-key": imp.anthropic_api_key.trim(),
          "anthropic-version": "2023-06-01",
          "anthropic-dangerous-direct-browser-access": "true",
          "Content-Type": "application/json",
        },
        body: JSON.stringify({
          model,
          max_tokens: 2048,
          system: sysPrompt,
          messages: messages.slice(1),
        }),
      }, 22000);
      const d = await r.json();
      if (!r.ok) throw new Error((d.error && d.error.message) || r.statusText);
      return (d.content || []).filter((b) => b.type === "text").map((b) => b.text).join("").trim();
    }

    const endpoints = {
      groq: ["https://api.groq.com/openai/v1/chat/completions", imp.groq_api_key],
      openai: ["https://api.openai.com/v1/chat/completions", imp.openai_api_key],
    };
    const [url, key] = endpoints[provider] || [];
    if (!url || !validKey(key)) throw new Error(`Chiave mancante per ${provider}`);
    const r = await fetchWithTimeout(url, {
      method: "POST",
      headers: { "Content-Type": "application/json", Authorization: `Bearer ${key.trim()}` },
      body: JSON.stringify({ model, messages }),
    }, 22000);
    const d = await r.json();
    if (!r.ok) throw new Error((d.error && d.error.message) || r.statusText);
    return d.choices[0].message.content.trim();
  }

  async function readSseLines(resp, onDataLine) {
    const reader = resp.body.getReader();
    const decoder = new TextDecoder();
    let buf = "";
    while (true) {
      const { value, done } = await reader.read();
      if (done) break;
      buf += decoder.decode(value, { stream: true });
      const lines = buf.split(/\r?\n/);
      buf = lines.pop() || "";
      for (const line of lines) {
        if (!line.startsWith("data:")) continue;
        const dataStr = line.slice(5).trim();
        if (!dataStr || dataStr === "[DONE]") continue;
        onDataLine(dataStr);
      }
    }
    if (buf.startsWith("data:")) {
      const dataStr = buf.slice(5).trim();
      if (dataStr && dataStr !== "[DONE]") onDataLine(dataStr);
    }
  }

  /** Esegue lo streaming SSE della risposta dal provider AI notificando ogni chunk. */
  async function streamProvider(provider, model, imp, sysPrompt, contents, onChunk) {
    if (provider === "gemini") {
      if (!validKey(imp.gemini_api_key)) throw new Error("Chiave Gemini mancante");
      const url = `https://generativelanguage.googleapis.com/v1beta/models/${encodeURIComponent(model)}:streamGenerateContent?alt=sse&key=${encodeURIComponent(imp.gemini_api_key.trim())}`;
      const fastMode = imp.ragionamento_rapido !== false && !_noThinkingBudgetModels.has(model);
      const payload = { system_instruction: { parts: [{ text: sysPrompt }] }, contents };
      if (fastMode) {
        payload.generationConfig = { thinkingConfig: { thinkingBudget: 0 } };
      }
      let r = await fetchWithTimeout(url, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(payload),
      }, 28000);
      if (!r.ok && fastMode && r.status === 400) {
        _noThinkingBudgetModels.add(model);
        delete payload.generationConfig;
        r = await fetchWithTimeout(url, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(payload),
        }, 28000);
      }
      if (!r.ok) {
        const d = await r.json().catch(() => ({}));
        throw new Error((d.error && d.error.message) || r.statusText);
      }
      if (!r.body || typeof r.body.getReader !== "function") {
        const full = await callProvider(provider, model, imp, sysPrompt, contents);
        onChunk(full);
        return full;
      }
      let full = "";
      await readSseLines(r, (dataStr) => {
        try {
          const obj = JSON.parse(dataStr);
          const parts = (obj.candidates && obj.candidates[0] && obj.candidates[0].content && obj.candidates[0].content.parts) || [];
          parts.forEach((p) => {
            if (p.text) {
              full += p.text;
              onChunk(p.text);
            }
          });
        } catch { }
      });
      return full.trim();
    }

    const messages = [{ role: "system", content: sysPrompt }];
    contents.forEach((c) => {
      const txt = (c.parts || []).map((p) => p.text || "").join("\n");
      if (txt) messages.push({ role: c.role === "model" ? "assistant" : "user", content: txt });
    });

    if (provider === "anthropic") {
      if (!validKey(imp.anthropic_api_key)) throw new Error("Chiave Anthropic mancante");
      const r = await fetchWithTimeout("https://api.anthropic.com/v1/messages", {
        method: "POST",
        headers: {
          "x-api-key": imp.anthropic_api_key.trim(),
          "anthropic-version": "2023-06-01",
          "anthropic-dangerous-direct-browser-access": "true",
          "Content-Type": "application/json",
        },
        body: JSON.stringify({
          model,
          max_tokens: 2048,
          system: sysPrompt,
          messages: messages.slice(1),
          stream: true,
        }),
      }, 28000);
      if (!r.ok) {
        const d = await r.json().catch(() => ({}));
        throw new Error((d.error && d.error.message) || r.statusText);
      }
      if (!r.body || typeof r.body.getReader !== "function") {
        const full = await callProvider(provider, model, imp, sysPrompt, contents);
        onChunk(full);
        return full;
      }
      let full = "";
      await readSseLines(r, (dataStr) => {
        try {
          const obj = JSON.parse(dataStr);
          if (obj.type === "content_block_delta" && obj.delta && obj.delta.text) {
            full += obj.delta.text;
            onChunk(obj.delta.text);
          }
        } catch { }
      });
      return full.trim();
    }

    const endpoints = {
      groq: ["https://api.groq.com/openai/v1/chat/completions", imp.groq_api_key],
      openai: ["https://api.openai.com/v1/chat/completions", imp.openai_api_key],
    };
    const [url, key] = endpoints[provider] || [];
    if (!url || !validKey(key)) throw new Error(`Chiave mancante per ${provider}`);
    const r = await fetchWithTimeout(url, {
      method: "POST",
      headers: { "Content-Type": "application/json", Authorization: `Bearer ${key.trim()}` },
      body: JSON.stringify({ model, messages, stream: true }),
    }, 28000);
    if (!r.ok) {
      const d = await r.json().catch(() => ({}));
      throw new Error((d.error && d.error.message) || r.statusText);
    }
    if (!r.body || typeof r.body.getReader !== "function") {
      const full = await callProvider(provider, model, imp, sysPrompt, contents);
      onChunk(full);
      return full;
    }
    let full = "";
    await readSseLines(r, (dataStr) => {
      try {
        const obj = JSON.parse(dataStr);
        const delta = obj.choices && obj.choices[0] && obj.choices[0].delta && obj.choices[0].delta.content;
        if (delta) {
          full += delta;
          onChunk(delta);
        }
      } catch { }
    });
    return full.trim();
  }

  // ==========================================================================
  // 4. Gestione Chat & Estrazione Azioni
  // ==========================================================================

  function formatWeatherContext(wx) {
    if (!wx || !wx.ok || !(wx.gps || wx.manual)) {
      return "Località GPS non disponibile al momento.";
    }
    const origine = wx.gps ? "GPS" : "impostazione manuale";
    const lines = [
      `Località attuale (${origine}): ${wx.citta || "Località attuale"}.`,
      `Meteo attuale: ${wx.temp_c ?? "--"}°C (percepita ${wx.feels_like_c ?? "--"}°C), ${wx.desc || "--"}, umidità ${wx.humidity ?? "--"}%, vento ${wx.wind_kmph ?? "--"} km/h.`,
    ];
    if (Array.isArray(wx.forecast) && wx.forecast.length) {
      const prev = wx.forecast.slice(0, 3).map((d) =>
        `${d.date || ""}: ${d.desc || "--"} (${d.min_c ?? "--"}°/${d.max_c ?? "--"}°C, pioggia ${d.rain_chance ?? 0}%, vento ${d.wind_kmph ?? "--"} km/h)`
      );
      lines.push(`Previsioni prossimi giorni: ${prev.join("; ")}`);
    }
    return lines.join("\n");
  }

  /** Gestisce una richiesta chat completa (`POST /api/chat`) con fallback tra modelli. */
  async function handleChat(msg, weatherContext = null) {
    const mem = loadMem();
    const imp = mem.impostazioni;
    const prov = imp.ai_provider || "gemini";
    const mod = imp.ai_model || imp.gemini_model || DEFAULT_GEMINI_MODEL;

    const hasAny = [
      imp.gemini_api_key,
      imp.groq_api_key,
      imp.openai_api_key,
      imp.anthropic_api_key,
    ].some(validKey);
    if (!hasAny) {
      return {
        risposta: "Non risulta configurata nessuna API Key. Apri il menu ☰ → 🔑 Chiavi e inserisci una chiave gratuita (es. Gemini o Groq).",
        fonti: [],
        azione: null,
      };
    }

    const ora = new Date().toLocaleString("it-IT");
    const fatti = mem.fatti.length ? mem.fatti.map((f) => `- ${f.testo}`).join("\n") : "Nessuna annotazione.";
    const nome = String(imp.nome_utente || "").trim();
    const istrNome = nome
      ? `L'utente si chiama '${nome}'. Conosci il suo nome, ma NON pronunciarlo né scriverlo mai nelle risposte, a meno che non te lo chieda esplicitamente.`
      : "Non conosci ancora il nome dell'utente. Se si presenta o dice come chiamarlo, aggiungi alla fine: [AZIONE:IMPOSTA_NOME:NomeUtente]";

    const meteoCtx = formatWeatherContext(weatherContext);
    const sysPrompt = `Sei ATLAS, un assistente personale digitale elegante, chiaro e preciso in stile italiano naturale (2-4 frasi, senza markdown pesante come ** o #). ${istrNome} Data e ora attuali: ${ora}.\nPOSIZIONE E METEO LOCALE:\n${meteoCtx}\nSe l'utente chiede che tempo fa o le previsioni senza specificare una località: usa i dati in POSIZIONE E METEO LOCALE se disponibili, altrimenti chiedi gentilmente di quale località desidera le previsioni.\nANNOTAZIONI:\n${fatti}\nSe l'utente chiede di ricordare qualcosa, aggiungi alla fine: [AZIONE:MEMORIZZA:fatto sintetico]`;

    const contents = mem.conversazione.slice(-14).map((m) => ({
      role: m.role === "user" ? "user" : "model",
      parts: [{ text: m.text }],
    }));
    contents.push({ role: "user", parts: [{ text: msg }] });

    try {
      const attempts = [[prov, mod]];
      if (prov === "gemini") {
        GEMINI_FALLBACK.forEach((fb) => {
          if (fb.id !== mod) attempts.push(["gemini", fb.id]);
        });
      }
      let reply = null;
      let lastErr = null;
      for (const [p, m] of attempts) {
        try {
          reply = await callProvider(p, m, imp, sysPrompt, contents);
          break;
        } catch (err) {
          lastErr = err;
        }
      }
      if (reply === null) {
        const cached = await fetchModels();
        const alt = (cached.models || []).find((x) => x.provider !== prov);
        if (alt) {
          reply = await callProvider(alt.provider, alt.id, imp, sysPrompt, contents);
        } else {
          throw lastErr || new Error("Nessun provider disponibile");
        }
      }
      const actMatch = reply.match(/\[AZIONE:([^\]]+)\]/);
      reply = reply.replace(/\[AZIONE:[^\]]+\]/g, "").trim();
      if (actMatch) {
        const parts = actMatch[1].split(":");
        const kind = (parts[0] || "").trim().toUpperCase();
        const arg = parts.slice(1).join(":").trim();
        if (kind === "MEMORIZZA" && arg) {
          mem.fatti.push({ id: Date.now(), data: ora, testo: arg });
        } else if (kind === "IMPOSTA_NOME" && arg) {
          mem.impostazioni.nome_utente = arg;
        }
      }
      const timeStr = new Date().toTimeString().slice(0, 5);
      mem.conversazione.push({ role: "user", text: msg, time: timeStr });
      mem.conversazione.push({ role: "model", text: reply, time: timeStr });
      mem.conversazione = mem.conversazione.slice(-60);
      saveMem(mem);
      return { risposta: reply, fonti: [], azione: actMatch ? actMatch[1] : null, nome_utente: mem.impostazioni.nome_utente || "" };
    } catch (e) {
      return { risposta: `Mi dispiace, si è verificato un errore: ${e.message}`, fonti: [], azione: null };
    }
  }

  function safeVisibleLenMobile(buf) {
    const idx = buf.lastIndexOf("[");
    if (idx !== -1 && !buf.slice(idx).includes("]")) {
      const tail = buf.slice(idx).toUpperCase();
      if ("[AZIONE:".startsWith(tail) || tail.startsWith("[AZIONE:")) return idx;
    }
    return buf.length;
  }

  /** Restituisce uno stream SSE (`POST /api/chat/stream`) compatibile con l'HUD desktop. */
  function handleChatStream(msg, weatherContext = null) {
    const encoder = new TextEncoder();
    const stream = new ReadableStream({
      async start(controller) {
        const sendEvt = (obj) => {
          controller.enqueue(encoder.encode(`data: ${JSON.stringify(obj)}\n\n`));
        };
        const mem = loadMem();
        const imp = mem.impostazioni;
        const prov = imp.ai_provider || "gemini";
        const mod = imp.ai_model || imp.gemini_model || DEFAULT_GEMINI_MODEL;

        const hasAny = [imp.gemini_api_key, imp.groq_api_key, imp.openai_api_key, imp.anthropic_api_key].some(validKey);
        if (!hasAny) {
          sendEvt({
            type: "done",
            risposta: "Non risulta configurata nessuna API Key. Apri il menu ☰ → 🔑 Chiavi e inserisci una chiave gratuita (es. Gemini o Groq).",
            fonti: [],
            azione: null,
          });
          controller.close();
          return;
        }

        const ora = new Date().toLocaleString("it-IT");
        const fatti = mem.fatti.length ? mem.fatti.map((f) => `- ${f.testo}`).join("\n") : "Nessuna annotazione.";
        const nome = String(imp.nome_utente || "").trim();
        const istrNome = nome
          ? `L'utente si chiama '${nome}'. Conosci il suo nome, ma NON pronunciarlo né scriverlo mai nelle risposte, a meno che non te lo chieda esplicitamente.`
          : "Non conosci ancora il nome dell'utente. Se si presenta o dice come chiamarlo, aggiungi alla fine: [AZIONE:IMPOSTA_NOME:NomeUtente]";
        const meteoCtx = formatWeatherContext(weatherContext);
        const sysPrompt = `Sei ATLAS, un assistente personale digitale elegante, chiaro e preciso in stile italiano naturale (2-4 frasi, senza markdown pesante come ** o #). ${istrNome} Data e ora attuali: ${ora}.\nPOSIZIONE E METEO LOCALE:\n${meteoCtx}\nSe l'utente chiede che tempo fa o le previsioni senza specificare una località: usa i dati in POSIZIONE E METEO LOCALE se disponibili, altrimenti chiedi gentilmente di quale località desidera le previsioni.\nANNOTAZIONI:\n${fatti}\nSe l'utente chiede di ricordare qualcosa, aggiungi alla fine: [AZIONE:MEMORIZZA:fatto sintetico]`;
        const contents = mem.conversazione.slice(-14).map((m) => ({
          role: m.role === "user" ? "user" : "model",
          parts: [{ text: m.text }],
        }));
        contents.push({ role: "user", parts: [{ text: msg }] });

        try {
          const attempts = [[prov, mod]];
          if (prov === "gemini") {
            GEMINI_FALLBACK.forEach((fb) => {
              if (fb.id !== mod) attempts.push(["gemini", fb.id]);
            });
          }
          let reply = null;
          let lastErr = null;
          let rawBuf = "";
          let emittedLen = 0;

          const tryAttempt = async (p, m) => {
            rawBuf = "";
            emittedLen = 0;
            return await streamProvider(p, m, imp, sysPrompt, contents, (chunk) => {
              rawBuf += chunk;
              const cleanNow = rawBuf.replace(/\[AZIONE:[^\]]*\]/g, "");
              const safeEnd = safeVisibleLenMobile(cleanNow);
              if (safeEnd > emittedLen) {
                const delta = cleanNow.slice(emittedLen, safeEnd);
                emittedLen = safeEnd;
                if (delta) sendEvt({ type: "delta", text: delta });
              }
            });
          };

          for (const [p, m] of attempts) {
            try {
              reply = await tryAttempt(p, m);
              break;
            } catch (err) {
              lastErr = err;
              if (emittedLen > 0) throw err;
            }
          }
          if (reply === null) {
            const cached = await fetchModels();
            const alt = (cached.models || []).find((x) => x.provider !== prov);
            if (alt) {
              reply = await tryAttempt(alt.provider, alt.id);
            } else {
              throw lastErr || new Error("Nessun provider disponibile");
            }
          }

          const actMatch = reply.match(/\[AZIONE:([^\]]+)\]/);
          reply = reply.replace(/\[AZIONE:[^\]]+\]/g, "").trim();
          if (actMatch) {
            const parts = actMatch[1].split(":");
            const kind = (parts[0] || "").trim().toUpperCase();
            const arg = parts.slice(1).join(":").trim();
            if (kind === "MEMORIZZA" && arg) {
              mem.fatti.push({ id: Date.now(), data: ora, testo: arg });
            } else if (kind === "IMPOSTA_NOME" && arg) {
              mem.impostazioni.nome_utente = arg;
            }
          }
          const timeStr = new Date().toTimeString().slice(0, 5);
          mem.conversazione.push({ role: "user", text: msg, time: timeStr });
          mem.conversazione.push({ role: "model", text: reply, time: timeStr });
          mem.conversazione = mem.conversazione.slice(-60);
          saveMem(mem);
          sendEvt({
            type: "done",
            risposta: reply,
            fonti: [],
            azione: actMatch ? actMatch[1] : null,
            nome_utente: mem.impostazioni.nome_utente || "",
          });
        } catch (e) {
          sendEvt({
            type: "done",
            risposta: `Mi dispiace, si è verificato un errore: ${e.message}`,
            fonti: [],
            azione: null,
          });
        }
        controller.close();
      },
    });
    return new Response(stream, {
      status: 200,
      headers: { "Content-Type": "text/event-stream", "Cache-Control": "no-cache" },
    });
  }

  // ==========================================================================
  // 5. Meteo Open-Meteo & Reverse Geocoding
  // ==========================================================================

  /** Converte il codice meteo WMO in descrizione italiana e codice icona WWO. */
  function wmoToInfo(code) {
    const c = Number(code);
    if (c === 0) return { desc: "Sereno", wwo: "113" };
    if (c === 1 || c === 2) return { desc: "Parzialmente nuvoloso", wwo: "116" };
    if (c === 3) return { desc: "Nuvoloso", wwo: "122" };
    if (c === 45 || c === 48) return { desc: "Nebbia", wwo: "248" };
    if ((c >= 51 && c <= 67) || (c >= 80 && c <= 82)) return { desc: "Pioggia", wwo: "296" };
    if ((c >= 71 && c <= 77) || c === 85 || c === 86) return { desc: "Neve", wwo: "332" };
    if (c >= 95) return { desc: "Temporale", wwo: "200" };
    return { desc: "Variabile", wwo: "116" };
  }

  async function reverseGeocode(lat, lon) {
    try {
      const r = await realFetch(
        `https://nominatim.openstreetmap.org/reverse?format=jsonv2&lat=${encodeURIComponent(lat)}&lon=${encodeURIComponent(lon)}&accept-language=it`
      );
      if (r.ok) {
        const d = await r.json();
        const addr = d.address || {};
        const city = addr.village || addr.hamlet || addr.suburb || addr.town || addr.city || addr.municipality || addr.county || "";
        if (city) return city;
      }
    } catch { }
    try {
      const r = await realFetch(
        `https://api.bigdatacloud.net/data/reverse-geocode-client?latitude=${encodeURIComponent(lat)}&longitude=${encodeURIComponent(lon)}&localityLanguage=it`
      );
      if (r.ok) {
        const d = await r.json();
        const city = d.locality || d.city || d.principalSubdivision || "";
        if (city) return city;
      }
    } catch { }
    return "";
  }

  /** Recupera meteo corrente e previsioni (Open-Meteo) per coordinate o nome citta. */
  async function handleWeather(urlObj) {
    let lat = urlObj.searchParams.get("lat");
    let lon = urlObj.searchParams.get("lon");
    let nome = urlObj.searchParams.get("nome") || "";
    const citta = urlObj.searchParams.get("citta") || "";

    if (!lat || !lon) {
      const q = citta || DEFAULT_CITTA_METEO;
      try {
        const gr = await realFetch(`https://geocoding-api.open-meteo.com/v1/search?name=${encodeURIComponent(q)}&count=1&language=it&format=json`);
        const gd = await gr.json();
        if (gd.results && gd.results[0]) {
          lat = gd.results[0].latitude;
          lon = gd.results[0].longitude;
          nome = nome || gd.results[0].name;
        }
      } catch { }
    }
    if (!lat || !lon) {
      lat = 38.1157;
      lon = 13.3615;
      nome = nome || DEFAULT_CITTA_METEO;
    }

    if (!nome) {
      nome = await reverseGeocode(lat, lon);
    }

    try {
      const wr = await realFetch(
        `https://api.open-meteo.com/v1/forecast?latitude=${lat}&longitude=${lon}&current=temperature_2m,apparent_temperature,relative_humidity_2m,wind_speed_10m,weather_code&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,wind_speed_10m_max&timezone=auto&forecast_days=4`
      );
      const wd = await wr.json();
      const cur = wd.current || {};
      const info = wmoToInfo(cur.weather_code);
      const daily = wd.daily || {};
      const forecast = (daily.time || []).slice(0, 3).map((d, i) => ({
        date: d,
        min_c: Math.round(daily.temperature_2m_min[i]),
        max_c: Math.round(daily.temperature_2m_max[i]),
        rain_chance: daily.precipitation_probability_max ? Math.round(daily.precipitation_probability_max[i] || 0) : 0,
        wind_kmph: daily.wind_speed_10m_max ? Math.round(daily.wind_speed_10m_max[i] || 0) : "--",
        desc: wmoToInfo(daily.weather_code[i]).desc,
        weather_code: wmoToInfo(daily.weather_code[i]).wwo,
      }));
      return {
        citta: nome || "Posizione GPS",
        temp_c: Math.round(cur.temperature_2m ?? 0),
        feels_like_c: Math.round(cur.apparent_temperature ?? cur.temperature_2m ?? 0),
        humidity: Math.round(cur.relative_humidity_2m ?? 0),
        wind_kmph: Math.round(cur.wind_speed_10m ?? 0),
        desc: info.desc,
        weather_code: info.wwo,
        gps: Boolean(urlObj.searchParams.get("lat")) && !urlObj.searchParams.get("nome"),
        forecast,
        ok: true,
      };
    } catch {
      return { citta: nome || DEFAULT_CITTA_METEO, temp_c: "--", feels_like_c: "--", humidity: "--", wind_kmph: "--", desc: "Non disponibile", forecast: [], ok: false };
    }
  }

  // ==========================================================================
  // 6. Sintesi Vocale Standalone & Router API Locale (`window.fetch`)
  // ==========================================================================

  /** Riproduce la voce usando il bridge nativo `AtlasNative` su Android o Web Speech API. */
  window.ATLAS_SPEAK_STANDALONE = function (text, onStart, onEnd) {
    if (!text) {
      if (onEnd) onEnd();
      return;
    }
    if (window.AtlasNative && typeof window.AtlasNative.speak === "function") {
      try {
        let finished = false;
        const finish = () => {
          if (finished) return;
          finished = true;
          if (onEnd) onEnd();
        };
        window.__atlasTtsEvent = (evt) => {
          if (evt === "start" && onStart) onStart();
          if (evt === "done") finish();
        };
        if (onStart) onStart();
        const ok = window.AtlasNative.speak(String(text));
        if (!ok) finish();
        return;
      } catch { }
    }
    if (!("speechSynthesis" in window)) {
      if (onEnd) onEnd();
      return;
    }
    try {
      window.speechSynthesis.cancel();
      const u = new SpeechSynthesisUtterance(text);
      u.lang = "it-IT";
      u.onstart = () => { if (onStart) onStart(); };
      u.onend = () => { if (onEnd) onEnd(); };
      u.onerror = () => { if (onEnd) onEnd(); };
      window.speechSynthesis.speak(u);
    } catch {
      if (onEnd) onEnd();
    }
  };

  /** Intercetta le route `/api/*` e le gestisce localmente senza backend Node.js. */
  window.fetch = async function (input, init = {}) {
    const rawUrl = typeof input === "string" ? input : (input && input.url) || "";
    if (!rawUrl.startsWith("/api/")) {
      return realFetch(input, init);
    }
    const urlObj = new URL(rawUrl, location.origin);
    const path = urlObj.pathname;
    const method = (init.method || "GET").toUpperCase();
    let body = {};
    if (init.body && typeof init.body === "string") {
      try { body = JSON.parse(init.body); } catch { }
    }

    if (path === "/api/settings") {
      const mem = loadMem();
      if (method === "POST") {
        Object.assign(mem.impostazioni, body);
        if (body.ai_model !== undefined && mem.impostazioni.ai_provider === "gemini") {
          mem.impostazioni.gemini_model = mem.impostazioni.ai_model;
        }
        if ("gemini_api_key" in body || "groq_api_key" in body || "openai_api_key" in body || "anthropic_api_key" in body) {
          _modelsCache = { ts: 0, sig: "", data: null };
          aiOnlineChecked = false;
          offlineNotifDismissed = false;
        }
        saveMem(mem);
      }
      return jsonResp(buildSettingsResponse(mem));
    }

    if (path === "/api/ai/models" || path === "/api/gemini/models") {
      const force = Boolean(body.force_refresh) || urlObj.searchParams.get("refresh") === "1";
      return jsonResp(await fetchModels(body, force));
    }

    if (path === "/api/chat") {
      return jsonResp(await handleChat(body.message || "", body.weather_context || null));
    }

    if (path === "/api/chat/stream") {
      return handleChatStream(body.message || "", body.weather_context || null);
    }

    if (path === "/api/chat/clear") {
      const mem = loadMem();
      mem.conversazione = [];
      saveMem(mem);
      return jsonResp({ ok: true });
    }

    if (path === "/api/chat/truncate") {
      const mem = loadMem();
      const n = Math.max(0, Number(body.keep_count || 0));
      mem.conversazione = (mem.conversazione || []).slice(0, n);
      saveMem(mem);
      return jsonResp({ ok: true, count: mem.conversazione.length });
    }

    if (path === "/api/chat/fork") {
      const mem = loadMem();
      const conv = mem.conversazione || [];
      if (conv.length > 0) {
        const firstUser = conv.find((m) => m.role === "user");
        const salvata = {
          id: String(Date.now()),
          titolo: firstUser ? firstUser.text.slice(0, 40) : "Chat salvata",
          data: new Date().toLocaleString("it-IT"),
          messaggi: [...conv],
        };
        mem.chat_salvate.unshift(salvata);
        mem.chat_salvate = mem.chat_salvate.slice(0, 30);
      }
      const n = Math.max(0, Number(body.keep_count || 0));
      mem.conversazione = conv.slice(0, n);
      mem.chat_attiva_id = null;
      saveMem(mem);
      return jsonResp({ ok: true, messaggi: mem.conversazione });
    }

    if (path === "/api/chats") {
      const mem = loadMem();
      return jsonResp({ chats: mem.chat_salvate || [] });
    }

    if (path === "/api/chats/new") {
      const mem = loadMem();
      let salvata = null;
      if (mem.conversazione.length > 0) {
        const firstUser = mem.conversazione.find((m) => m.role === "user");
        salvata = {
          id: String(Date.now()),
          titolo: firstUser ? firstUser.text.slice(0, 40) : "Chat salvata",
          data: new Date().toLocaleString("it-IT"),
          messaggi: mem.conversazione,
        };
        mem.chat_salvate.unshift(salvata);
        mem.chat_salvate = mem.chat_salvate.slice(0, 30);
      }
      mem.conversazione = [];
      saveMem(mem);
      return jsonResp({ ok: true, salvata });
    }

    if (path.startsWith("/api/chats/") && path.endsWith("/open")) {
      const id = decodeURIComponent(path.split("/")[3]);
      const mem = loadMem();
      const chat = (mem.chat_salvate || []).find((c) => c.id === id);
      if (!chat) return jsonResp({ errore: "Non trovata" }, 404);
      mem.conversazione = chat.messaggi || [];
      saveMem(mem);
      return jsonResp({ ok: true, chat });
    }

    if (path.startsWith("/api/chats/") && method === "DELETE") {
      const id = decodeURIComponent(path.split("/")[3]);
      const mem = loadMem();
      mem.chat_salvate = (mem.chat_salvate || []).filter((c) => c.id !== id);
      saveMem(mem);
      return jsonResp({ eliminata: true });
    }

    if (path === "/api/memory") {
      const mem = loadMem();
      if (method === "POST") {
        const item = { id: Date.now(), data: new Date().toLocaleDateString("it-IT"), testo: body.testo || "" };
        mem.fatti.push(item);
        saveMem(mem);
        return jsonResp(item, 201);
      }
      return jsonResp(mem);
    }

    if (path.startsWith("/api/memory/") && method === "DELETE") {
      const id = Number(path.split("/")[3]);
      const mem = loadMem();
      mem.fatti = mem.fatti.filter((f) => f.id !== id);
      saveMem(mem);
      return jsonResp({ eliminato: true });
    }

    if (path === "/api/weather") {
      return jsonResp(await handleWeather(urlObj));
    }

    if (path === "/api/weather/suggest") {
      const q = (urlObj.searchParams.get("q") || "").trim();
      if (q.length < 2) return jsonResp([]);
      try {
        const r = await realFetch(`https://geocoding-api.open-meteo.com/v1/search?name=${encodeURIComponent(q)}&count=6&language=it&format=json`);
        const d = await r.json();
        return jsonResp((d.results || []).map((x) => ({ name: x.name, admin1: x.admin1 || "", country: x.country || "", lat: x.latitude, lon: x.longitude })));
      } catch {
        return jsonResp([]);
      }
    }

    if (path === "/api/status") {
      let nativeStats = null;
      try {
        if (window.AtlasNative && typeof window.AtlasNative.getSystemStats === "function") {
          nativeStats = JSON.parse(window.AtlasNative.getSystemStats() || "{}");
        }
      } catch { }

      let batt = nativeStats && nativeStats.battery_percent !== undefined ? nativeStats.battery_percent : null;
      let plugged = nativeStats && nativeStats.battery_plugged !== undefined ? Boolean(nativeStats.battery_plugged) : false;
      if (batt === null) {
        try {
          if (navigator.getBattery) {
            const b = await navigator.getBattery();
            batt = Math.round(b.level * 100);
            plugged = b.charging;
          }
        } catch { }
      }
      return jsonResp({
        cpu: nativeStats && nativeStats.cpu !== undefined ? nativeStats.cpu : 0,
        cpu_mode: nativeStats && nativeStats.cpu_mode ? nativeStats.cpu_mode : "system",
        ram_percent: nativeStats && nativeStats.ram_percent !== undefined ? nativeStats.ram_percent : 0,
        ram_used_gb: nativeStats && nativeStats.ram_used_gb !== undefined ? nativeStats.ram_used_gb : (navigator.deviceMemory || 0),
        ram_total_gb: nativeStats && nativeStats.ram_total_gb !== undefined ? nativeStats.ram_total_gb : (navigator.deviceMemory || 0),
        disk_used_gb: nativeStats && nativeStats.disk_used_gb !== undefined ? nativeStats.disk_used_gb : 0,
        disk_total_gb: nativeStats && nativeStats.disk_total_gb !== undefined ? nativeStats.disk_total_gb : 0,
        battery_percent: batt,
        battery_plugged: plugged,
        uptime_seconds: Math.floor((Date.now() - START_TS) / 1000),
      });
    }

    if (path === "/api/voices") {
      return jsonResp({
        voices: [{ id: "sistema", label: "Voce di sistema Android (Locale)" }],
        current: "sistema",
      });
    }

    if (path === "/api/voices/select") {
      return jsonResp({ ok: true, current: "sistema" });
    }

    if (path === "/api/notifications") {
      const mem = loadMem();
      const imp = mem.impostazioni || {};
      const hasAnyKey = [imp.gemini_api_key, imp.groq_api_key, imp.openai_api_key, imp.anthropic_api_key].some(validKey);
      const apiKeysOffline = !hasAnyKey || (aiOnlineChecked && !lastAiOnline);
      const items = [...standaloneNotifs];
      if (apiKeysOffline && !offlineNotifDismissed) {
        items.push({
          id: 0,
          livello: "error",
          sorgente: "Chiavi API",
          messaggio: MSG_CHIAVI_API_OFFLINE,
          timestamp: offlineSinceTs,
          ora: offlineSinceOra,
        });
        items.sort((a, b) => (b.timestamp - a.timestamp) || (b.id - a.id));
      }

      let err = 0;
      let warn = 0;
      items.forEach((n) => {
        if (n.livello === "error") err += 1;
        else if (n.livello === "warning") warn += 1;
      });
      return jsonResp({
        items,
        counts: { error: err, warning: warn, total: err + warn },
        level: err > 0 || apiKeysOffline ? "error" : warn > 0 ? "warning" : "ok",
      });
    }

    if (path === "/api/notifications/clear") {
      standaloneNotifs = [];
      offlineNotifDismissed = true;
      const mem = loadMem();
      const imp = mem.impostazioni || {};
      const hasAnyKey = [imp.gemini_api_key, imp.groq_api_key, imp.openai_api_key, imp.anthropic_api_key].some(validKey);
      const apiKeysOffline = !hasAnyKey || (aiOnlineChecked && !lastAiOnline);
      return jsonResp({
        ok: true,
        items: [],
        counts: { error: 0, warning: 0, total: 0 },
        level: apiKeysOffline ? "error" : "ok",
      });
    }

    if (path === "/api/shutdown" || path === "/api/restart") {
      return jsonResp({ ok: true });
    }

    return jsonResp({ errore: "Endpoint non supportato offline" }, 404);
  };
})();
