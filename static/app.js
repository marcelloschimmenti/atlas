/**
 * ATLAS HUD - Client Frontend Principale
 *
 * Gestisce l'intera interfaccia web di ATLAS:
 * - Streaming SSE della chat e rendering sicuro dei messaggi
 * - Sintesi vocale (Gemini TTS / Android Bridge / Web Speech API) e input vocale
 * - Telemetria hardware in tempo reale, meteo con geolocalizzazione e previsioni
 * - Memoria a lungo termine, personalizzazione estetica HUD e controllo server
 */

// ============================================================================
// 1. Riferimenti DOM Principali
// ============================================================================

const chatCard = document.getElementById("chat-card");
const chatMessages = document.getElementById("chat-messages");
const chatForm = document.getElementById("chat-form");
const chatInput = document.getElementById("chat-input");
const btnSendChat = document.getElementById("btn-send-chat");
const orbWrapper = document.getElementById("orb-wrapper");
const orbStatus = document.getElementById("orb-status");
const orbStatusText = document.getElementById("orb-status-text");
const onlineStatus = document.getElementById("online-status");
const onlineStatusText = document.getElementById("online-status-text");
const notifMenuWrap = document.getElementById("notif-menu-wrap");
const btnNotifications = document.getElementById("btn-notifications");
const notifBadge = document.getElementById("notif-badge");
const notifDropdown = document.getElementById("notif-dropdown");
const btnClearNotifications = document.getElementById("btn-clear-notifications");
const notifList = document.getElementById("notif-list");
const btnMicInline = document.getElementById("btn-mic-inline");
const btnClearChatWidget = document.getElementById("btn-clear-chat-widget");
const btnNewChat = document.getElementById("btn-new-chat");
const btnSavedChats = document.getElementById("btn-saved-chats");
const chatsModal = document.getElementById("chats-modal");
const btnCloseChats = document.getElementById("btn-close-chats");
const savedChatsList = document.getElementById("saved-chats-list");
const btnAddMemory = document.getElementById("btn-add-memory");
const widgetsMenuWrap = document.getElementById("widgets-menu-wrap");
const btnWidgetsMenu = document.getElementById("btn-widgets-menu");
const widgetsMenuDropdown = document.getElementById("widgets-menu-dropdown");
const btnOpenSystem = document.getElementById("btn-open-system");
const btnOpenWeather = document.getElementById("btn-open-weather");
const systemModal = document.getElementById("system-modal");
const btnCloseSystem = document.getElementById("btn-close-system");
const weatherModal = document.getElementById("weather-modal");
const btnCloseWeather = document.getElementById("btn-close-weather");
const weatherMini = document.getElementById("weather-mini");
const btnOpenVoices = document.getElementById("btn-open-voices");
const btnCloseVoices = document.getElementById("btn-close-voices");
const voiceModal = document.getElementById("voice-modal");
const voiceList = document.getElementById("voice-list");
const btnOpenThemes = document.getElementById("btn-open-themes");
const btnCloseThemes = document.getElementById("btn-close-themes");
const btnCancelThemes = document.getElementById("btn-cancel-themes");
const btnSaveThemes = document.getElementById("btn-save-themes");
const themeModal = document.getElementById("theme-modal");
const modeGrid = document.getElementById("mode-grid");
const layoutGrid = document.getElementById("layout-grid");
const colorGrid = document.getElementById("color-grid");
const fontGrid = document.getElementById("font-grid");
const btnOpenSettings = document.getElementById("btn-open-settings");
const btnCloseSettings = document.getElementById("btn-close-settings");
const btnCancelSettings = document.getElementById("btn-cancel-settings");
const btnSaveSettings = document.getElementById("btn-save-settings");
const settingsModal = document.getElementById("settings-modal");
const settingsForm = document.getElementById("settings-form");
const settingsStatus = document.getElementById("settings-status");
const cfgApiKey = document.getElementById("cfg-api-key");
const cfgGroqKey = document.getElementById("cfg-groq-key");
const cfgOpenAiKey = document.getElementById("cfg-openai-key");
const cfgAnthropicKey = document.getElementById("cfg-anthropic-key");
const cfgModel = document.getElementById("cfg-model");
const modelPicker = document.getElementById("model-picker");
const modelPickerTrigger = document.getElementById("model-picker-trigger");
const modelPickerLabel = document.getElementById("model-picker-label");
const modelPickerMenu = document.getElementById("model-picker-menu");
const btnThinkingMode = document.getElementById("btn-thinking-mode");
const hintApiKey = document.getElementById("hint-api-key");
const hintGroqKey = document.getElementById("hint-groq-key");
const hintOpenAiKey = document.getElementById("hint-openai-key");
const hintAnthropicKey = document.getElementById("hint-anthropic-key");
const statusIcoGemini = document.getElementById("status-ico-gemini");
const statusIcoGroq = document.getElementById("status-ico-groq");
const statusIcoOpenAi = document.getElementById("status-ico-openai");
const statusIcoAnthropic = document.getElementById("status-ico-anthropic");
const btnRestart = document.getElementById("btn-restart");
const btnShutdown = document.getElementById("btn-shutdown");
const shutdownModal = document.getElementById("shutdown-modal");
const btnCloseShutdown = document.getElementById("btn-close-shutdown");
const btnCancelShutdown = document.getElementById("btn-cancel-shutdown");
const btnConfirmShutdown = document.getElementById("btn-confirm-shutdown");
const topMenuWrap = document.getElementById("top-menu-wrap");
const btnTopMenu = document.getElementById("btn-top-menu");
const topMenuDropdown = document.getElementById("top-menu-dropdown");

// ============================================================================
// 2. Menu Superiore, Thinking Mode & Stato Nucleo Olografico
// ============================================================================

/** Chiude il menu a tendina degli elementi da visualizzare. */
function closeWidgetsMenu() {
  if (!widgetsMenuDropdown || !btnWidgetsMenu) return;
  widgetsMenuDropdown.classList.add("hidden");
  btnWidgetsMenu.setAttribute("aria-expanded", "false");
}

/** Chiude il menu a tendina della barra superiore e i relativi sottomenu. */
function closeTopMenu() {
  if (!topMenuDropdown || !btnTopMenu) return;
  topMenuDropdown.classList.add("hidden");
  btnTopMenu.setAttribute("aria-expanded", "false");
}

if (btnWidgetsMenu && widgetsMenuDropdown) {
  btnWidgetsMenu.addEventListener("click", (e) => {
    e.stopPropagation();
    if (typeof closeModelMenu === "function") closeModelMenu();
    if (typeof closeNotifMenu === "function") closeNotifMenu();
    closeTopMenu();
    const isHidden = widgetsMenuDropdown.classList.toggle("hidden");
    btnWidgetsMenu.setAttribute("aria-expanded", String(!isHidden));
  });

  widgetsMenuDropdown.querySelectorAll(".top-menu-item").forEach((item) => {
    item.addEventListener("click", () => closeWidgetsMenu());
  });

  document.addEventListener("click", (e) => {
    if (widgetsMenuWrap && !widgetsMenuWrap.contains(e.target)) {
      closeWidgetsMenu();
    }
  });

  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") closeWidgetsMenu();
  });
}

if (btnTopMenu && topMenuDropdown) {
  btnTopMenu.addEventListener("click", (e) => {
    e.stopPropagation();
    if (typeof closeModelMenu === "function") closeModelMenu();
    if (typeof closeNotifMenu === "function") closeNotifMenu();
    closeWidgetsMenu();
    const isHidden = topMenuDropdown.classList.toggle("hidden");
    btnTopMenu.setAttribute("aria-expanded", String(!isHidden));
  });

  topMenuDropdown.querySelectorAll(".top-menu-item").forEach((item) => {
    item.addEventListener("click", () => closeTopMenu());
  });

  document.addEventListener("click", (e) => {
    if (topMenuWrap && !topMenuWrap.contains(e.target)) {
      closeTopMenu();
    }
  });

  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") closeTopMenu();
  });
}

let currentAudio = null;
let userNameRequired = false;
let fastThinkingMode = true;
let aiControlsEnabled = false;

/**
 * Abilita o blocca selettore modelli, livello di ragionamento e widget chat
 * in base alla presenza di almeno una chiave API salvata.
 * @param {boolean} enabled True se esiste almeno una chiave API configurata.
 */
function setAiControlsEnabled(enabled) {
  const wasEnabled = aiControlsEnabled;
  aiControlsEnabled = Boolean(enabled);

  if (modelPicker) {
    modelPicker.classList.toggle("is-disabled", !aiControlsEnabled);
  }
  if (!aiControlsEnabled) {
    if (typeof closeModelMenu === "function") closeModelMenu();
    if (modelPickerMenu) modelPickerMenu.innerHTML = "";
    if (cfgModel) {
      cfgModel.innerHTML = "";
      cfgModel.disabled = true;
      cfgModel.title = "Inserisci almeno una chiave API per selezionare un modello";
    }
    if (modelPickerLabel) modelPickerLabel.textContent = "";
    if (modelPickerTrigger) {
      modelPickerTrigger.disabled = true;
      modelPickerTrigger.title = "Inserisci almeno una chiave API per selezionare un modello";
    }
  }

  if (btnThinkingMode) {
    btnThinkingMode.disabled = !aiControlsEnabled;
  }

  if (chatCard) {
    chatCard.classList.toggle("chat-disabled", !aiControlsEnabled);
  }
  [btnNewChat, btnSavedChats, btnClearChatWidget, chatInput, btnMicInline, btnSendChat].forEach((el) => {
    if (el) el.disabled = !aiControlsEnabled;
  });

  if (!aiControlsEnabled) {
    if (chatMessages) chatMessages.innerHTML = "";
    if (chatInput) {
      chatInput.value = "";
      chatInput.placeholder = "";
    }
  } else {
    if (chatInput) {
      chatInput.placeholder = "Scrivi o chiedi qualcosa ad ATLAS...";
    }
    if (!wasEnabled || (chatMessages && chatMessages.childElementCount === 0)) {
      if (typeof loadMemory === "function") loadMemory(true);
    }
  }
}

function updateThinkingModeUI() {
  if (!btnThinkingMode) return;
  const icoBolt = `<svg class="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><polygon points="13 2 3 14 12 14 11 22 21 10 12 10 13 2"/></svg>`;
  const icoBrain = `<svg class="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3"/><path d="M12 2v3"/><path d="M12 19v3"/><path d="m4.93 4.93 2.12 2.12"/><path d="m16.95 16.95 2.12 2.12"/><path d="M2 12h3"/><path d="M19 12h3"/><path d="m4.93 19.07 2.12-2.12"/><path d="m16.95 7.05 2.12-2.12"/></svg>`;
  btnThinkingMode.innerHTML = `${fastThinkingMode ? icoBolt : icoBrain}<span class="btn-label">${fastThinkingMode ? "Rapido" : "Profondo"}</span>`;
  btnThinkingMode.title = fastThinkingMode
    ? "Modalità Gemini: Rapida (clicca per Ragionamento profondo)"
    : "Modalità Gemini: Ragionamento profondo (clicca per Rapida)";
  btnThinkingMode.classList.toggle("deep", !fastThinkingMode);
}

if (btnThinkingMode) {
  btnThinkingMode.addEventListener("click", async () => {
    if (!aiControlsEnabled) return;
    fastThinkingMode = !fastThinkingMode;
    updateThinkingModeUI();
    try {
      await fetch("/api/settings", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ ragionamento_rapido: fastThinkingMode }),
      });
    } catch { }
  });
}

const MSG_CHIAVI_API_OFFLINE = "Chiavi API mancanti o non valide: inserire o verificare le chiavi API salvate nel sistema";
let currentOrbState = "idle";
let isAiOnline = false;
let offlineNotifDismissed = false;
let offlineSinceTs = Date.now();
let offlineSinceOra = new Date().toTimeString().slice(0, 8);
let serverNotifications = [];
let clientNotifications = [];
let clientNotifSeq = 0;
let systemHealthLevel = "error";

/**
 * Aggiorna l'indicatore laterale sinistro (`Online` verde / `Offline` rosso)
 * in base alla presenza di almeno una chiave API valida e funzionante,
 * riallineando subito l'indicatore salute e le notifiche.
 * @param {boolean} isOnline True se almeno un provider AI ha risposto positivamente.
 */
function updateOnlineIndicator(isOnline) {
  const nextOnline = Boolean(isOnline);
  if (!nextOnline && isAiOnline) {
    offlineNotifDismissed = false;
    offlineSinceTs = Date.now();
    offlineSinceOra = new Date(offlineSinceTs).toTimeString().slice(0, 8);
  } else if (nextOnline) {
    offlineNotifDismissed = false;
  }
  isAiOnline = nextOnline;

  if (onlineStatus) {
    const label = nextOnline ? "Online" : "Offline";
    onlineStatus.classList.toggle("online", nextOnline);
    onlineStatus.classList.toggle("offline", !nextOnline);
    if (onlineStatusText) onlineStatusText.textContent = label;
    onlineStatus.title = label;
    onlineStatus.setAttribute("aria-label", `Stato API: ${label}`);
  }

  renderNotifications();
}

/**
 * Applica colore e testo di salute globale sull'indicatore laterale destro:
 * `Pronto!` (ciano), `Attenzione!` (arancione per warning) o `Errore` (rosso per errori).
 */
function applySystemHealthIndicator() {
  if (!orbStatus) return;
  orbStatus.classList.remove("health-ok", "health-warning", "health-error");
  let healthLabel = "Pronto!";
  if (systemHealthLevel === "error") {
    orbStatus.classList.add("health-error");
    healthLabel = "Errore";
  } else if (systemHealthLevel === "warning") {
    orbStatus.classList.add("health-warning");
    healthLabel = "Attenzione!";
  } else {
    orbStatus.classList.add("health-ok");
  }

  if (currentOrbState === "idle") {
    if (orbStatusText) orbStatusText.textContent = healthLabel;
    orbStatus.title = healthLabel;
    orbStatus.setAttribute("aria-label", healthLabel);
  }
}

/**
 * Registra un avviso o errore intercettato lato browser nel feed notifiche decrescente.
 * @param {"warning"|"error"} livello Gravità dell'evento.
 * @param {string} sorgente Modulo o origine dell'evento.
 * @param {string} messaggio Testo descrittivo.
 */
function addClientNotification(livello, sorgente, messaggio) {
  const testo = String(messaggio || "").replace(/\s+/g, " ").trim().slice(0, 360);
  if (!testo) return;
  const now = Date.now();
  const ora = new Date(now).toTimeString().slice(0, 8);
  const src = String(sorgente || "Client").trim() || "Client";

  const idxDup = clientNotifications.findIndex(
    (n) => n.livello === livello && n.sorgente === src && n.messaggio === testo && now - n.timestamp < 5000
  );
  if (idxDup !== -1) {
    const existing = clientNotifications.splice(idxDup, 1)[0];
    existing.timestamp = now;
    existing.ora = ora;
    clientNotifications.unshift(existing);
    renderNotifications();
    return;
  }

  clientNotifSeq += 1;
  clientNotifications.unshift({
    id: clientNotifSeq,
    livello,
    sorgente: src,
    messaggio: testo,
    timestamp: now,
    ora,
  });
  if (clientNotifications.length > 50) clientNotifications = clientNotifications.slice(0, 50);
  renderNotifications();
}

/** Aggiorna elenco decrescente notifiche, badge campanella e colore dell'indicatore salute. */
function renderNotifications() {
  const merged = [...serverNotifications, ...clientNotifications];
  if (!isAiOnline && !offlineNotifDismissed && !merged.some((n) => n.messaggio === MSG_CHIAVI_API_OFFLINE)) {
    merged.push({
      id: 0,
      livello: "error",
      sorgente: "Chiavi API",
      messaggio: MSG_CHIAVI_API_OFFLINE,
      timestamp: offlineSinceTs,
      ora: offlineSinceOra,
    });
  }
  merged.sort((a, b) => (b.timestamp - a.timestamp) || (b.id - a.id));

  let errorCount = 0;
  let warningCount = 0;
  merged.forEach((n) => {
    if (n.livello === "error") errorCount += 1;
    else if (n.livello === "warning") warningCount += 1;
  });

  systemHealthLevel = (errorCount > 0 || !isAiOnline) ? "error" : (warningCount > 0 ? "warning" : "ok");
  applySystemHealthIndicator();

  const total = errorCount + warningCount;
  if (notifBadge) {
    notifBadge.textContent = total > 99 ? "99+" : String(total);
    notifBadge.classList.toggle("hidden", total === 0);
    notifBadge.classList.toggle("err", errorCount > 0);
    notifBadge.classList.toggle("warn", errorCount === 0 && warningCount > 0);
  }
  if (btnNotifications) {
    btnNotifications.classList.toggle("has-error", errorCount > 0);
    btnNotifications.classList.toggle("has-warning", errorCount === 0 && warningCount > 0);
  }

  if (!notifList) return;
  notifList.innerHTML = "";
  if (!merged.length) {
    const emptyLi = document.createElement("li");
    emptyLi.className = "notif-empty";
    emptyLi.textContent = "Nessun errore o avviso nei log.";
    notifList.appendChild(emptyLi);
    return;
  }

  merged.forEach((item) => {
    const li = document.createElement("li");
    li.className = `notif-item ${item.livello === "error" ? "error" : "warning"}`;

    const meta = document.createElement("div");
    meta.className = "notif-meta";

    const metaLeft = document.createElement("span");
    metaLeft.className = "notif-meta-left";

    const tag = document.createElement("span");
    tag.className = "notif-level-tag";
    tag.textContent = item.livello === "error" ? "ERRORE" : "AVVISO";

    const src = document.createElement("span");
    src.className = "notif-source";
    src.textContent = item.sorgente || "Sistema";

    metaLeft.appendChild(tag);
    metaLeft.appendChild(src);

    const timeEl = document.createElement("span");
    timeEl.textContent = item.ora || "";

    meta.appendChild(metaLeft);
    meta.appendChild(timeEl);

    const msgEl = document.createElement("div");
    msgEl.className = "notif-msg";
    msgEl.textContent = item.messaggio || "";

    li.appendChild(meta);
    li.appendChild(msgEl);
    notifList.appendChild(li);
  });
}

/** Recupera dal server le notifiche di log più recenti senza bloccare la UI in caso di errore rete. */
async function fetchServerNotifications() {
  try {
    const r = await fetch("/api/notifications", { cache: "no-store" });
    if (!r.ok) return;
    const data = await r.json();
    serverNotifications = Array.isArray(data.items) ? data.items : [];
    renderNotifications();
  } catch { }
}

/** Chiude il menu a tendina delle notifiche. */
function closeNotifMenu() {
  if (!notifDropdown || !btnNotifications) return;
  notifDropdown.classList.add("hidden");
  btnNotifications.setAttribute("aria-expanded", "false");
}

/** Apre il menu notifiche chiudendo gli altri dropdown e aggiornando i log dal server. */
function openNotifMenu() {
  if (!notifDropdown || !btnNotifications) return;
  if (typeof closeTopMenu === "function") closeTopMenu();
  if (typeof closeWidgetsMenu === "function") closeWidgetsMenu();
  if (typeof closeModelMenu === "function") closeModelMenu();
  notifDropdown.classList.remove("hidden");
  btnNotifications.setAttribute("aria-expanded", "true");
  fetchServerNotifications();
}

if (btnNotifications && notifDropdown) {
  btnNotifications.addEventListener("click", (e) => {
    e.stopPropagation();
    if (notifDropdown.classList.contains("hidden")) {
      openNotifMenu();
    } else {
      closeNotifMenu();
    }
  });

  document.addEventListener("click", (e) => {
    if (notifMenuWrap && !notifMenuWrap.contains(e.target)) {
      closeNotifMenu();
    }
  });

  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") closeNotifMenu();
  });
}

if (btnClearNotifications) {
  btnClearNotifications.addEventListener("click", async (e) => {
    e.stopPropagation();
    offlineNotifDismissed = true;
    clientNotifications = [];
    serverNotifications = [];
    renderNotifications();
    try {
      await fetch("/api/notifications/clear", { method: "POST" });
    } catch { }
  });
}

// Intercetta console.warn, console.error ed errori non gestiti nel browser
(function installClientLogInterceptor() {
  const origWarn = console.warn.bind(console);
  const origError = console.error.bind(console);
  let insideHook = false;

  const formatArgs = (args) => args.map((a) => {
    if (a instanceof Error) return a.message || a.name;
    if (typeof a === "string") return a;
    try { return JSON.stringify(a); } catch { return String(a); }
  }).join(" ");

  console.warn = (...args) => {
    if (!insideHook) {
      insideHook = true;
      try { addClientNotification("warning", "Browser", formatArgs(args)); } finally { insideHook = false; }
    }
    origWarn(...args);
  };

  console.error = (...args) => {
    if (!insideHook) {
      insideHook = true;
      try { addClientNotification("error", "Browser", formatArgs(args)); } finally { insideHook = false; }
    }
    origError(...args);
  };

  window.addEventListener("error", (ev) => {
    addClientNotification("error", "Frontend", ev?.message || "Errore JavaScript non gestito");
  });

  window.addEventListener("unhandledrejection", (ev) => {
    const r = ev && ev.reason;
    const msg = r instanceof Error ? r.message : String(r || "Promise non gestita");
    addClientNotification("error", "Frontend", msg);
  });
})();

/**
 * Aggiorna lo stato visivo del nucleo olografico e il testo dell'indicatore laterale.
 * Durante stati attivi (`active`/`thinking`) mostra l'attività corrente; in `idle` ripristina
 * automaticamente lo stato di salute dei log (`Pronto!`, `Attenzione!`, `Errore`).
 */
function setOrbState(state, label) {
  currentOrbState = state;
  orbWrapper.classList.remove("active", "thinking");
  if (state === "active") orbWrapper.classList.add("active");
  if (state === "thinking") orbWrapper.classList.add("thinking", "active");

  if (state === "idle") {
    if (label && /errore|non riuscito/i.test(label)) {
      addClientNotification("error", "Sistema", label);
    }
    if (orbStatus) orbStatus.classList.remove("auto-expanded");
    applySystemHealthIndicator();
    return;
  }

  if (orbStatusText) orbStatusText.textContent = label;
  if (orbStatus) {
    orbStatus.title = label;
    orbStatus.setAttribute("aria-label", label);
    orbStatus.classList.add("auto-expanded");
  }
}

/** Gestisce l'espansione/chiusura manuale al click/tap sugli indicatori laterali di ATLAS. */
const orbIndicators = [onlineStatus, orbStatus].filter(Boolean);
if (orbIndicators.length) {
  orbIndicators.forEach((ind) => {
    ind.addEventListener("click", (e) => {
      e.stopPropagation();
      const willExpand = !ind.classList.contains("expanded");
      orbIndicators.forEach((other) => {
        other.classList.remove("expanded");
        other.setAttribute("aria-expanded", "false");
      });
      if (willExpand) {
        ind.classList.add("expanded");
        ind.setAttribute("aria-expanded", "true");
      }
    });
  });

  document.addEventListener("click", (e) => {
    if (!e.target.closest(".orb-indicator")) {
      orbIndicators.forEach((ind) => {
        ind.classList.remove("expanded");
        ind.setAttribute("aria-expanded", "false");
      });
    }
  });

  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") {
      orbIndicators.forEach((ind) => {
        ind.classList.remove("expanded");
        ind.setAttribute("aria-expanded", "false");
      });
    }
  });
}

const MSG_ICONS = {
  copy: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="9" y="9" width="13" height="13" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/></svg>`,
  check: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><polyline points="20 6 9 17 4 12"/></svg>`,
  edit: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 20h9"/><path d="M16.5 3.5a2.12 2.12 0 1 1 3 3L7 19l-4 1 1-4Z"/></svg>`,
  thumbUp: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M7 10v12"/><path d="M15 5.88 14 10h5.83a2 2 0 0 1 1.92 2.56l-2.33 8A2 2 0 0 1 17.5 22H4a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2h2.76a2 2 0 0 0 1.79-1.11L12 2a3.13 3.13 0 0 1 3 3.88Z"/></svg>`,
  thumbDown: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M17 14V2"/><path d="M9 18.12 10 14H4.17a2 2 0 0 1-1.92-2.56l2.33-8A2 2 0 0 1 6.5 2H20a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-2.76a2 2 0 0 0-1.79 1.11L12 22a3.13 3.13 0 0 1-3-3.88Z"/></svg>`,
  refresh: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12a9 9 0 1 1-2.64-6.36"/><polyline points="21 3 21 9 15 9"/></svg>`,
  more: `<svg viewBox="0 0 24 24" fill="currentColor"><circle cx="5" cy="12" r="1.8"/><circle cx="12" cy="12" r="1.8"/><circle cx="19" cy="12" r="1.8"/></svg>`,
  branch: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="6" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="9" r="3"/><path d="M6 9v6"/><path d="M9 18c4.5 0 6-2 9-6"/></svg>`,
  speaker: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"/><path d="M15.54 8.46a5 5 0 0 1 0 7.07"/><path d="M19.07 4.93a10 10 0 0 1 0 14.14"/></svg>`,
  note: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8Z"/><polyline points="14 2 14 8 20 8"/><line x1="8" y1="13" x2="16" y2="13"/><line x1="8" y1="17" x2="13" y2="17"/></svg>`,
  mail: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="4" width="20" height="16" rx="2"/><path d="m22 7-8.97 5.7a1.94 1.94 0 0 1-2.06 0L2 7"/></svg>`,
  link: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71"/><path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71"/></svg>`,
  download: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" y1="15" x2="12" y2="3"/></svg>`,
  pdf: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><polyline points="6 9 6 2 18 2 18 9"/><path d="M6 18H4a2 2 0 0 1-2-2v-5a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v5a2 2 0 0 1-2 2h-2"/><rect x="6" y="14" width="12" height="8"/></svg>`,
};

// ============================================================================
// 3. Rendering Messaggi Chat, Markdown & Azioni Messaggio
// ============================================================================

function closeAllMsgMenus() {
  document.querySelectorAll(".msg-more-menu").forEach((m) => m.classList.add("hidden"));
}

document.addEventListener("click", (e) => {
  if (!e.target.closest(".msg-more-wrap")) {
    closeAllMsgMenus();
  }
});

async function copyTextToClipboard(text, btnEl = null) {
  let ok = false;
  try {
    if (navigator.clipboard && window.isSecureContext) {
      await navigator.clipboard.writeText(text);
      ok = true;
    }
  } catch { }
  if (!ok) {
    try {
      const ta = document.createElement("textarea");
      ta.value = text;
      ta.style.position = "fixed";
      ta.style.opacity = "0";
      document.body.appendChild(ta);
      ta.select();
      ok = document.execCommand("copy");
      document.body.removeChild(ta);
    } catch { }
  }
  if (btnEl && ok) {
    const prev = btnEl.innerHTML;
    btnEl.innerHTML = MSG_ICONS.check;
    btnEl.classList.add("copied");
    setTimeout(() => {
      btnEl.innerHTML = prev;
      btnEl.classList.remove("copied");
    }, 1400);
  }
  return ok;
}

function downloadMessageMarkdown(text, fonti = []) {
  let md = `# Risposta ATLAS\n\n${text}\n`;
  if (fonti && fonti.length) {
    md += `\n## Fonti\n` + fonti.map((f) => `- [${f.title || f.url}](${f.url})`).join("\n") + "\n";
  }
  const blob = new Blob([md], { type: "text/markdown;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = `atlas-risposta-${new Date().toISOString().slice(0, 10)}.md`;
  document.body.appendChild(a);
  a.click();
  document.body.removeChild(a);
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

function exportMessagePdf(text, fonti = []) {
  const esc = (s) => String(s || "").replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c]));
  const srcHtml = (fonti && fonti.length)
    ? `<h3>Fonti</h3><ul>${fonti.map((f) => `<li><a href="${esc(f.url)}">${esc(f.title || f.url)}</a></li>`).join("")}</ul>`
    : "";
  const w = window.open("", "_blank", "width=780,height=640");
  if (!w) {
    window.print();
    return;
  }
  w.document.write(`<!doctype html><html><head><meta charset="utf-8"><title>ATLAS - Risposta</title>
    <style>body{font-family:Segoe UI,Arial,sans-serif;padding:32px;color:#0f172a;line-height:1.55;}
    h1{font-size:1.2rem;color:#0284c7;border-bottom:1px solid #cbd5e1;padding-bottom:8px;}
    pre{white-space:pre-wrap;font-family:inherit;font-size:1rem;margin-top:16px;}
    ul{font-size:0.9rem;color:#334155;}</style></head><body>
    <h1>ATLAS — Risposta esportata</h1><pre>${esc(text)}</pre>${srcHtml}</body></html>`);
  w.document.close();
  w.focus();
  setTimeout(() => { w.print(); }, 250);
}

function getConversationKeepCount(targetEl, includeTarget = false) {
  const all = Array.from(chatMessages.querySelectorAll(".msg:not(.msg-system)"));
  const idx = all.indexOf(targetEl);
  if (idx === -1) return 0;
  return includeTarget ? idx + 1 : idx;
}

function removeMessagesFrom(startEl) {
  const all = Array.from(chatMessages.children);
  const idx = all.indexOf(startEl);
  if (idx === -1) return;
  for (let i = all.length - 1; i >= idx; i--) {
    all[i].remove();
  }
}

async function editAndResendUserMessage(msgDiv, bodyEl, oldText) {
  if (msgDiv.querySelector(".msg-edit-box")) return;
  const editBox = document.createElement("div");
  editBox.className = "msg-edit-box";
  const ta = document.createElement("textarea");
  ta.value = oldText;
  ta.rows = Math.min(6, Math.max(2, Math.ceil(oldText.length / 42)));
  const actions = document.createElement("div");
  actions.className = "msg-edit-actions";
  const btnCancel = document.createElement("button");
  btnCancel.type = "button";
  btnCancel.className = "small-btn";
  btnCancel.textContent = "Annulla";
  const btnSave = document.createElement("button");
  btnSave.type = "button";
  btnSave.className = "small-btn primary-mini";
  btnSave.textContent = "✓ Invia";

  actions.appendChild(btnCancel);
  actions.appendChild(btnSave);
  editBox.appendChild(ta);
  editBox.appendChild(actions);

  bodyEl.classList.add("hidden");
  msgDiv.insertBefore(editBox, bodyEl.nextSibling);
  ta.focus();

  btnCancel.onclick = () => {
    editBox.remove();
    bodyEl.classList.remove("hidden");
  };

  btnSave.onclick = async () => {
    const newText = ta.value.trim();
    if (!newText) return;
    const keepCount = getConversationKeepCount(msgDiv, false);
    removeMessagesFrom(msgDiv);
    try {
      await fetch("/api/chat/truncate", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ keep_count: keepCount }),
      });
    } catch { }
    await sendMessage(newText);
  };
}

async function regenerateFromAtlasMessage(atlasDiv) {
  let prev = atlasDiv.previousElementSibling;
  while (prev && !prev.classList.contains("user")) {
    prev = prev.previousElementSibling;
  }
  if (!prev) return;
  const promptText = prev.dataset.rawText || "";
  if (!promptText) return;
  const keepCount = getConversationKeepCount(prev, false);
  removeMessagesFrom(prev);
  try {
    await fetch("/api/chat/truncate", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ keep_count: keepCount }),
    });
  } catch { }
  await sendMessage(promptText);
}

async function forkNewChatFromMessage(atlasDiv) {
  const keepCount = getConversationKeepCount(atlasDiv, true);
  try {
    const r = await fetch("/api/chat/fork", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ keep_count: keepCount }),
    });
    const d = await r.json();
    const msgs = d.messaggi || [];
    chatMessages.innerHTML = "";
    msgs.forEach((m) => appendMessage(m.role, m.text, m.time));
    appendMessage("atlas", "Nuova chat creata da questo punto. Puoi continuare la conversazione qui.", null, [], { isSystem: true });
  } catch { }
}

/**
 * Aggiunge un messaggio utente o ATLAS al pannello chat con azioni contestuali
 * (copia, download Markdown, esportazione PDF, modifica, rigenerazione e fork).
 */
function appendMessage(role, text, timeStr = null, fonti = [], opts = {}) {
  const div = document.createElement("div");
  const isUser = role === "user";
  const isSystem = Boolean(opts.isSystem);
  div.className = `msg ${isUser ? "user" : "atlas"}${isSystem ? " msg-system" : ""}`;
  div.dataset.rawText = text;
  const ora = timeStr || new Date().toLocaleTimeString("it-IT", { hour: "2-digit", minute: "2-digit" });

  const p = document.createElement("div");
  p.className = "msg-body";
  p.textContent = text;
  div.appendChild(p);

  let srcBox = null;
  if (fonti && fonti.length > 0) {
    srcBox = document.createElement("div");
    srcBox.className = "msg-sources";
    srcBox.innerHTML = "<strong>Fonti web:</strong>";
    fonti.forEach((f) => {
      const a = document.createElement("a");
      a.href = f.url;
      a.target = "_blank";
      a.rel = "noopener noreferrer";
      a.textContent = `🔗 ${f.title}`;
      srcBox.appendChild(a);
    });
    div.appendChild(srcBox);
  }

  const footer = document.createElement("div");
  footer.className = "msg-footer";

  const timeEl = document.createElement("span");
  timeEl.className = "msg-time";
  timeEl.textContent = ora;
  footer.appendChild(timeEl);

  if (!isSystem) {
    const actionsBar = document.createElement("div");
    actionsBar.className = "msg-actions";

    if (isUser) {
      const btnCopy = document.createElement("button");
      btnCopy.type = "button";
      btnCopy.className = "msg-act-btn";
      btnCopy.title = "Copia prompt";
      btnCopy.innerHTML = `${MSG_ICONS.copy}<span class="msg-act-label">Copia</span>`;
      btnCopy.onclick = () => copyTextToClipboard(div.dataset.rawText, btnCopy);

      const btnEdit = document.createElement("button");
      btnEdit.type = "button";
      btnEdit.className = "msg-act-btn";
      btnEdit.title = "Modifica e reinvia prompt";
      btnEdit.innerHTML = `${MSG_ICONS.edit}<span class="msg-act-label">Modifica</span>`;
      btnEdit.onclick = () => editAndResendUserMessage(div, p, div.dataset.rawText);

      actionsBar.appendChild(btnCopy);
      actionsBar.appendChild(btnEdit);
    } else {
      const btnUp = document.createElement("button");
      btnUp.type = "button";
      btnUp.className = "msg-act-btn";
      btnUp.title = "Risposta utile";
      btnUp.innerHTML = MSG_ICONS.thumbUp;

      const btnDown = document.createElement("button");
      btnDown.type = "button";
      btnDown.className = "msg-act-btn";
      btnDown.title = "Risposta migliorabile";
      btnDown.innerHTML = MSG_ICONS.thumbDown;

      btnUp.onclick = () => {
        btnUp.classList.toggle("active");
        btnDown.classList.remove("active");
      };
      btnDown.onclick = () => {
        btnDown.classList.toggle("active");
        btnUp.classList.remove("active");
      };

      const btnRegen = document.createElement("button");
      btnRegen.type = "button";
      btnRegen.className = "msg-act-btn";
      btnRegen.title = "Rigenera risposta";
      btnRegen.innerHTML = `${MSG_ICONS.refresh}<span class="msg-act-label">Rigenera</span>`;
      btnRegen.onclick = () => regenerateFromAtlasMessage(div);

      const btnCopy = document.createElement("button");
      btnCopy.type = "button";
      btnCopy.className = "msg-act-btn";
      btnCopy.title = "Copia negli appunti";
      btnCopy.innerHTML = `${MSG_ICONS.copy}<span class="msg-act-label">Copia</span>`;
      btnCopy.onclick = () => copyTextToClipboard(div.dataset.rawText, btnCopy);

      const moreWrap = document.createElement("div");
      moreWrap.className = "msg-more-wrap";

      const btnMore = document.createElement("button");
      btnMore.type = "button";
      btnMore.className = "msg-act-btn";
      btnMore.title = "Altre azioni";
      btnMore.innerHTML = MSG_ICONS.more;

      const menu = document.createElement("div");
      menu.className = "msg-more-menu hidden";

      const addItem = (iconSvg, label, handler) => {
        const item = document.createElement("button");
        item.type = "button";
        item.className = "msg-more-item";
        item.innerHTML = `<span class="msg-more-ico">${iconSvg}</span><span>${label}</span>`;
        item.onclick = async (e) => {
          e.stopPropagation();
          closeAllMsgMenus();
          await handler();
        };
        menu.appendChild(item);
      };

      addItem(MSG_ICONS.branch, "Crea una nuova chat da qui", () => forkNewChatFromMessage(div));
      addItem(MSG_ICONS.speaker, "Ascolta", () => speakText(div.dataset.rawText));
      addItem(MSG_ICONS.note, "Salva in Annotazioni", async () => {
        try {
          await fetch("/api/memory", {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({ testo: div.dataset.rawText.slice(0, 280) }),
          });
          loadMemory();
        } catch { }
      });
      addItem(MSG_ICONS.mail, "Condividi / Bozza Email", async () => {
        if (navigator.share) {
          try {
            await navigator.share({ title: "Risposta ATLAS", text: div.dataset.rawText });
            return;
          } catch { }
        }
        const subject = encodeURIComponent("Risposta da ATLAS");
        const body = encodeURIComponent(div.dataset.rawText);
        window.location.href = `mailto:?subject=${subject}&body=${body}`;
      });
      if (srcBox) {
        addItem(MSG_ICONS.link, "Visualizza fonti", () => {
          srcBox.classList.toggle("hidden");
          srcBox.scrollIntoView({ behavior: "smooth", block: "nearest" });
        });
      }
      addItem(MSG_ICONS.download, "Scarica (.md)", () => downloadMessageMarkdown(div.dataset.rawText, fonti));
      addItem(MSG_ICONS.pdf, "Converti in PDF", () => exportMessagePdf(div.dataset.rawText, fonti));

      btnMore.onclick = (e) => {
        e.stopPropagation();
        const wasHidden = menu.classList.contains("hidden");
        closeAllMsgMenus();
        if (wasHidden) menu.classList.remove("hidden");
      };

      moreWrap.appendChild(btnMore);
      moreWrap.appendChild(menu);

      actionsBar.appendChild(btnUp);
      actionsBar.appendChild(btnDown);
      actionsBar.appendChild(btnRegen);
      actionsBar.appendChild(btnCopy);
      actionsBar.appendChild(moreWrap);
    }

    footer.appendChild(actionsBar);
  }

  div.appendChild(footer);
  chatMessages.appendChild(div);
  chatMessages.scrollTop = chatMessages.scrollHeight;
}

// ============================================================================
// 4. Sintesi Vocale TTS (Gemini TTS, Android Bridge & Fallback Browser)
// ============================================================================

function speakWithBrowserFallback(text) {
  if (!("speechSynthesis" in window)) {
    setOrbState("idle", "Sistema operativo");
    return;
  }
  try {
    window.speechSynthesis.cancel();
    const utter = new SpeechSynthesisUtterance(text);
    utter.lang = "it-IT";
    utter.onend = () => setOrbState("idle", "Sistema operativo");
    utter.onerror = () => setOrbState("idle", "Sistema operativo");
    window.speechSynthesis.speak(utter);
  } catch {
    setOrbState("idle", "Sistema operativo");
  }
}

/** Riproduce vocalmente la risposta tramite Gemini TTS o bridge standalone/Android. */
async function speakText(text, voiceId = null) {
  if (!text) return;
  if (typeof window.ATLAS_SPEAK_STANDALONE === "function") {
    window.ATLAS_SPEAK_STANDALONE(
      text,
      () => setOrbState("active", "ATLAS sta parlando..."),
      () => setOrbState("idle", "Sistema operativo")
    );
    return;
  }
  let blob = null;
  let url = null;
  try {
    if (currentAudio) {
      currentAudio.pause();
      currentAudio = null;
    }
    setOrbState("active", "ATLAS sta parlando...");
    const payload = voiceId ? { text, voice: voiceId } : { text };
    const resp = await fetch("/api/tts", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    });
    if (!resp.ok) {
      speakWithBrowserFallback(text);
      return;
    }
    blob = await resp.blob();
    url = URL.createObjectURL(blob);
    currentAudio = new Audio(url);
    currentAudio.preload = "auto";
    currentAudio.onended = () => {
      URL.revokeObjectURL(url);
      setOrbState("idle", "Sistema operativo");
    };

    // Attende che il buffer audio sia pronto per evitare rallentamenti sulle prime parole
    await new Promise((resolve) => {
      currentAudio.addEventListener("canplaythrough", resolve, { once: true });
      setTimeout(resolve, 400);
    });

    await currentAudio.play();
  } catch (err) {
    speakWithBrowserFallback(text);
  }
}

// ============================================================================
// 5. Invio Messaggi & Streaming Risposte SSE
// ============================================================================

/** Invia il messaggio utente a `/api/chat/stream` aggiornando l'interfaccia in streaming. */
async function sendMessage(text) {
  if (!aiControlsEnabled) return;
  const msg = text.trim();
  if (!msg) return;

  appendMessage("user", msg);
  chatInput.value = "";
  setOrbState("thinking", "Ragionamento in corso...");

  const payload = JSON.stringify({
    message: msg,
    weather_context: latestWeatherData && latestWeatherData.ok ? latestWeatherData : null,
  });

  let streamDiv = null;
  let streamBody = null;
  const ensureStreamBubble = () => {
    if (streamDiv) return;
    streamDiv = document.createElement("div");
    streamDiv.className = "msg atlas";
    streamBody = document.createElement("div");
    streamBody.className = "msg-body";
    streamDiv.appendChild(streamBody);
    chatMessages.appendChild(streamDiv);
  };

  try {
    const resp = await fetch("/api/chat/stream", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: payload,
    });

    if (resp.ok && resp.body && typeof resp.body.getReader === "function") {
      const reader = resp.body.getReader();
      const decoder = new TextDecoder();
      let sseBuf = "";
      let doneData = null;

      const processLine = (line) => {
        if (!line.startsWith("data:")) return;
        const raw = line.slice(5).trim();
        if (!raw) return;
        let evt = null;
        try { evt = JSON.parse(raw); } catch { return; }
        if (evt.type === "status" && evt.text) {
          setOrbState("thinking", evt.text);
        } else if (evt.type === "delta" && evt.text) {
          ensureStreamBubble();
          streamBody.textContent += evt.text;
          chatMessages.scrollTop = chatMessages.scrollHeight;
        } else if (evt.type === "done") {
          doneData = evt;
        }
      };

      while (true) {
        const { value, done } = await reader.read();
        if (done) break;
        sseBuf += decoder.decode(value, { stream: true });
        const lines = sseBuf.split(/\r?\n/);
        sseBuf = lines.pop() || "";
        lines.forEach(processLine);
      }
      if (sseBuf.trim()) processLine(sseBuf.trim());

      if (streamDiv) streamDiv.remove();
      const data = doneData || {};
      if (data.nome_utente) {
        window.NOME_UTENTE = data.nome_utente;
        userNameRequired = false;
      }
      const reply = data.risposta || (streamBody && streamBody.textContent) || "Nessuna risposta ricevuta.";
      appendMessage("atlas", reply, null, data.fonti || []);
      loadMemory();
      setOrbState("idle", window.NOME_UTENTE ? `Sistema operativo — Pronto, ${window.NOME_UTENTE}` : "Sistema operativo");
      return;
    }

    // Fallback al endpoint sincrono classico
    const fallbackResp = await fetch("/api/chat", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: payload,
    });
    const data = await fallbackResp.json();
    if (data.nome_utente) {
      window.NOME_UTENTE = data.nome_utente;
      userNameRequired = false;
    }
    const reply = data.risposta || "Nessuna risposta ricevuta.";
    appendMessage("atlas", reply, null, data.fonti || []);
    loadMemory();
    setOrbState("idle", window.NOME_UTENTE ? `Sistema operativo — Pronto, ${window.NOME_UTENTE}` : "Sistema operativo");
  } catch (err) {
    if (streamDiv) streamDiv.remove();
    appendMessage("atlas", "Errore di connessione con il server di ATLAS.");
    setOrbState("idle", "Errore di connessione");
  }
}

chatForm.addEventListener("submit", (e) => {
  e.preventDefault();
  if (!aiControlsEnabled) return;
  sendMessage(chatInput.value);
});

// ============================================================================
// 6. Gestione Conversazioni Salvate & Cronologia
// ============================================================================

async function clearCurrentChat() {
  if (!aiControlsEnabled) return;
  try {
    const resp = await fetch("/api/chat/clear", { method: "POST" });
    if (!resp.ok) throw new Error("Errore HTTP");
    chatMessages.innerHTML = "";
    appendMessage("atlas", "Cronologia conversazione azzerata. La memoria a lungo termine è intatta.", null, [], { isSystem: true });
  } catch {
    appendMessage("atlas", "Impossibile azzerare la chat in questo momento.", null, [], { isSystem: true });
  }
}

if (btnClearChatWidget) {
  btnClearChatWidget.addEventListener("click", clearCurrentChat);
}

async function startNewChat() {
  if (!aiControlsEnabled) return;
  if (btnNewChat) btnNewChat.disabled = true;
  try {
    const resp = await fetch("/api/chats/new", { method: "POST" });
    if (!resp.ok) throw new Error("Errore HTTP");
    chatMessages.innerHTML = "";
    appendMessage("atlas", "Nuova chat avviata. Come posso aiutarti?", null, [], { isSystem: true });
  } catch {
    appendMessage("atlas", "Impossibile avviare una nuova chat in questo momento.");
  } finally {
    if (btnNewChat) btnNewChat.disabled = false;
  }
}

async function openSavedChat(chatId) {
  try {
    const resp = await fetch(`/api/chats/${encodeURIComponent(chatId)}/open`, { method: "POST" });
    if (!resp.ok) throw new Error("Errore HTTP");
    const data = await resp.json();
    const messaggi = (data.chat && data.chat.messaggi) || [];
    chatMessages.innerHTML = "";
    if (messaggi.length > 0) {
      messaggi.forEach((m) => appendMessage(m.role, m.text, m.time));
    } else {
      appendMessage("atlas", "Chat caricata. Come posso aiutarti?");
    }
    chatsModal.classList.add("hidden");
  } catch {
    appendMessage("atlas", "Impossibile aprire la chat selezionata.");
  }
}

async function loadSavedChats() {
  savedChatsList.innerHTML = `<li class="memory-empty">Caricamento chat salvate...</li>`;
  try {
    const r = await fetch("/api/chats");
    const data = await r.json();
    const chats = data.chats || [];
    savedChatsList.innerHTML = "";
    if (chats.length === 0) {
      savedChatsList.innerHTML = `<li class="memory-empty">Nessuna chat salvata.</li>`;
      return;
    }
    chats.forEach((c) => {
      const li = document.createElement("li");
      const isCurrent = c.id === data.active_id;
      li.className = `voice-item saved-chat-item${isCurrent ? " active" : ""}`;

      const info = document.createElement("div");
      info.className = "saved-chat-info";

      const title = document.createElement("span");
      title.className = "saved-chat-title";
      title.textContent = c.titolo || "Conversazione";

      const meta = document.createElement("small");
      meta.className = "saved-chat-meta";
      meta.textContent = `${c.aggiornata_il || c.creata_il || ""} · ${c.count || 0} msg${isCurrent ? " · Aperta" : ""}`;

      info.appendChild(title);
      info.appendChild(meta);

      const actions = document.createElement("div");
      actions.className = "voice-actions";

      const delBtn = document.createElement("button");
      delBtn.type = "button";
      delBtn.className = "memory-del";
      delBtn.title = "Elimina chat salvata";
      delBtn.setAttribute("aria-label", "Elimina chat salvata");
      delBtn.innerHTML = `<svg class="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><polyline points="3 6 5 6 21 6"/><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6m3 0V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/></svg>`;
      delBtn.onclick = async (e) => {
        e.stopPropagation();
        await fetch(`/api/chats/${encodeURIComponent(c.id)}`, { method: "DELETE" });
        loadSavedChats();
      };

      actions.appendChild(delBtn);
      li.appendChild(info);
      li.appendChild(actions);
      li.onclick = () => openSavedChat(c.id);
      savedChatsList.appendChild(li);
    });
  } catch {
    savedChatsList.innerHTML = `<li class="memory-empty">Errore durante il caricamento delle chat salvate.</li>`;
  }
}

if (btnNewChat) {
  btnNewChat.addEventListener("click", startNewChat);
}

if (btnSavedChats) {
  btnSavedChats.addEventListener("click", () => {
    chatsModal.classList.remove("hidden");
    loadSavedChats();
  });
}

if (btnCloseChats) {
  btnCloseChats.addEventListener("click", () => chatsModal.classList.add("hidden"));
}

if (chatsModal) {
  chatsModal.addEventListener("click", (e) => {
    if (e.target === chatsModal) chatsModal.classList.add("hidden");
  });
}

// ============================================================================
// 7. Riconoscimento Vocale (Web Speech API)
// ============================================================================

// Riconoscimento vocale dal browser (PC & Smartphone supportati)
function startVoiceInput() {
  if (!aiControlsEnabled) return;
  const SpeechRecognition = window.SpeechRecognition || window.webkitSpeechRecognition;
  if (!SpeechRecognition) {
    setOrbState("idle", "Microfono non supportato su questo browser (usa la tastiera)");
    return;
  }
  const recognition = new SpeechRecognition();
  recognition.lang = "it-IT";
  recognition.interimResults = false;

  setOrbState("active", "In ascolto...");
  if (btnMicInline) btnMicInline.classList.add("listening");

  recognition.onresult = (event) => {
    const transcript = event.results[0][0].transcript;
    if (btnMicInline) btnMicInline.classList.remove("listening");
    sendMessage(transcript);
  };
  recognition.onerror = () => {
    if (btnMicInline) btnMicInline.classList.remove("listening");
    setOrbState("idle", "Microfono non disponibile (usa la tastiera)");
  };
  recognition.onend = () => {
    if (btnMicInline) btnMicInline.classList.remove("listening");
  };
  recognition.start();
}

if (btnMicInline) btnMicInline.addEventListener("click", startVoiceInput);

function updateDiagBar(id, pct) {
  const el = document.getElementById(id);
  if (!el) return;
  const val = Math.max(0, Math.min(100, Number(pct) || 0));
  el.style.width = `${val}%`;
  el.style.backgroundSize = val > 0 ? `${(10000 / val).toFixed(1)}% 100%` : "100% 100%";
}

// ============================================================================
// 8. Telemetria & Diagnostica Sistema
// ============================================================================

// Caricamento stato PC
async function loadStats() {
  try {
    const r = await fetch("/api/status");
    const s = await r.json();
    const cpuLabel = document.getElementById("cpu-label");
    if (cpuLabel) {
      if (s.cpu_mode === "freq") cpuLabel.textContent = "CPU (Freq)";
      else if (s.cpu_mode === "app") cpuLabel.textContent = "CPU (App)";
      else cpuLabel.textContent = "CPU";
    }
    document.getElementById("cpu-val").textContent = `${s.cpu}%`;
    updateDiagBar("cpu-bar", s.cpu);
    document.getElementById("ram-val").textContent = `${s.ram_percent}% (${s.ram_used_gb}/${s.ram_total_gb} GB)`;
    updateDiagBar("ram-bar", s.ram_percent);
    document.getElementById("disk-val").textContent = `${s.disk_used_gb}/${s.disk_total_gb} GB`;
    document.getElementById("batt-val").textContent =
      s.battery_percent !== null ? `${s.battery_percent}%${s.battery_plugged ? " ⚡" : ""}` : "AC";
  } catch { }
}

/** Apre la modale Diagnostica Sistema e aggiorna subito le metriche. */
function openSystemModal() {
  if (!systemModal) return;
  systemModal.classList.remove("hidden");
  loadStats();
}

/** Chiude la modale Diagnostica Sistema. */
function closeSystemModal() {
  if (systemModal) systemModal.classList.add("hidden");
}

if (btnOpenSystem) btnOpenSystem.addEventListener("click", openSystemModal);
if (btnCloseSystem) btnCloseSystem.addEventListener("click", closeSystemModal);
if (systemModal) {
  systemModal.addEventListener("click", (e) => {
    if (e.target === systemModal) closeSystemModal();
  });
}
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && systemModal && !systemModal.classList.contains("hidden")) {
    closeSystemModal();
  }
});

// ============================================================================
// 9. Meteo, GPS, Atmosfera & Previsioni
// ============================================================================

// Caricamento Meteo con ricerca full-text, GPS automatico e fallback su CITTA_DEFAULT
const weatherSearchWrapper = document.getElementById("weather-search-wrapper");
const weatherSearchForm = document.getElementById("weather-search-form");
const weatherCityInput = document.getElementById("weather-city-input");
const weatherSuggestions = document.getElementById("weather-suggestions");
const btnToggleWeatherSearch = document.getElementById("btn-toggle-weather-search");
const btnWeatherGps = document.getElementById("btn-weather-gps");
const btnWeatherRefresh = document.getElementById("btn-weather-refresh");
let suggestTimer = null;
let currentWeatherMode = "auto";
let lastWeatherParams = "";
let isRefreshingWeather = false;

function getTimePhase() {
  const now = new Date();
  const mins = now.getHours() * 60 + now.getMinutes();
  if (mins >= 330 && mins < 510) return { id: "alba", label: "Alba", isNight: false };
  if (mins >= 510 && mins < 750) return { id: "mattina", label: "Mattina", isNight: false };
  if (mins >= 750 && mins < 1050) return { id: "pomeriggio", label: "Pomeriggio", isNight: false };
  if (mins >= 1050 && mins < 1230) return { id: "sera", label: "Sera", isNight: true };
  return { id: "notte", label: "Notte", isNight: true };
}

function classifyWeatherCondition(weatherCode, desc = "") {
  const code = Number(weatherCode);
  const d = (desc || "").toLowerCase();
  if ([200, 386, 389, 392, 395].includes(code) || d.includes("temporal") || d.includes("thunder")) {
    return "storm";
  }
  if ([179, 227, 230, 323, 326, 329, 332, 335, 338, 368, 371, 374, 377].includes(code) || d.includes("neve") || d.includes("snow")) {
    return "snow";
  }
  if ([176, 263, 266, 281, 284, 293, 296, 299, 302, 305, 308, 311, 314, 317, 320, 353, 356, 359, 362, 365].includes(code) || d.includes("piogg") || d.includes("rovesc") || d.includes("rain") || d.includes("drizzle")) {
    return "rain";
  }
  if ([143, 248, 260].includes(code) || d.includes("nebbi") || d.includes("foschi") || d.includes("fog") || d.includes("mist")) {
    return "fog";
  }
  if ([119, 122].includes(code) || d.includes("nuvolos") || d.includes("copert") || d.includes("overcast")) {
    return "cloudy";
  }
  if (code === 116 || d.includes("poco nuvol") || d.includes("parzial") || d.includes("partly")) {
    return "partly-cloudy";
  }
  return "clear";
}

function getWeatherIconSvg(condition, isNight) {
  const sun = `
    <defs>
      <radialGradient id="sunG" cx="40%" cy="35%">
        <stop offset="0%" stop-color="#fef08a"/>
        <stop offset="60%" stop-color="#f59e0b"/>
        <stop offset="100%" stop-color="#d97706"/>
      </radialGradient>
      <linearGradient id="cloudG" x1="0" y1="0" x2="0" y2="1">
        <stop offset="0%" stop-color="#f8fafc"/>
        <stop offset="100%" stop-color="#94a3b8"/>
      </linearGradient>
      <linearGradient id="darkCloudG" x1="0" y1="0" x2="0" y2="1">
        <stop offset="0%" stop-color="#94a3b8"/>
        <stop offset="100%" stop-color="#475569"/>
      </linearGradient>
    </defs>`;
  const moonShape = `<path d="M36 14a16 16 0 1 0 18 22 13 13 0 0 1-18-22z" fill="#e2e8f0" stroke="#bae6fd" stroke-width="1"/>`;
  const sunDisc = `<circle cx="32" cy="32" r="13" fill="url(#sunG)"/>`;
  const sunRays = `<g stroke="#fbbf24" stroke-width="2.4" stroke-linecap="round">
    <line x1="32" y1="9" x2="32" y2="14"/><line x1="32" y1="50" x2="32" y2="55"/>
    <line x1="9" y1="32" x2="14" y2="32"/><line x1="50" y1="32" x2="55" y2="32"/>
    <line x1="16" y1="16" x2="20" y2="20"/><line x1="44" y1="44" x2="48" y2="48"/>
    <line x1="48" y1="16" x2="44" y2="20"/><line x1="20" y1="44" x2="16" y2="48"/>
  </g>`;
  const cloudShape = (fill = "url(#cloudG)") =>
    `<path d="M18 46h28a10 10 0 0 0 1-20 13 13 0 0 0-25-3 9 9 0 0 0-4 23z" fill="${fill}"/>`;

  if (condition === "clear") {
    return isNight
      ? `<svg viewBox="0 0 64 64">${sun}${moonShape}<circle cx="48" cy="16" r="1.6" fill="#fff"/><circle cx="16" cy="20" r="1.2" fill="#bae6fd"/></svg>`
      : `<svg viewBox="0 0 64 64">${sun}${sunRays}${sunDisc}</svg>`;
  }
  if (condition === "partly-cloudy") {
    const astro = isNight
      ? `<path d="M40 10a11 11 0 1 0 12 15 9 9 0 0 1-12-15z" fill="#e2e8f0"/>`
      : `<circle cx="42" cy="22" r="9.5" fill="url(#sunG)"/>`;
    return `<svg viewBox="0 0 64 64">${sun}${astro}${cloudShape()}</svg>`;
  }
  if (condition === "cloudy") {
    return `<svg viewBox="0 0 64 64">${sun}${cloudShape("url(#darkCloudG)")}<g transform="translate(4,4)">${cloudShape()}</g></svg>`;
  }
  if (condition === "rain") {
    return `<svg viewBox="0 0 64 64">${sun}${cloudShape("url(#darkCloudG)")}<g stroke="#38bdf8" stroke-width="2.5" stroke-linecap="round"><line x1="22" y1="49" x2="19" y2="57"/><line x1="32" y1="49" x2="29" y2="57"/><line x1="42" y1="49" x2="39" y2="57"/></g></svg>`;
  }
  if (condition === "storm") {
    return `<svg viewBox="0 0 64 64">${sun}${cloudShape("url(#darkCloudG)")}<polygon points="33,44 25,54 31,54 28,62 39,50 33,50" fill="#facc15"/></svg>`;
  }
  if (condition === "snow") {
    return `<svg viewBox="0 0 64 64">${sun}${cloudShape()}<g fill="#e0f2fe"><circle cx="22" cy="52" r="2.3"/><circle cx="32" cy="55" r="2.5"/><circle cx="42" cy="52" r="2.3"/></g></svg>`;
  }
  // fog
  return `<svg viewBox="0 0 64 64">${sun}${cloudShape("url(#darkCloudG)")}<g stroke="#cbd5e1" stroke-width="2.4" stroke-linecap="round"><line x1="14" y1="51" x2="50" y2="51"/><line x1="18" y1="57" x2="46" y2="57"/></g></svg>`;
}

function getWeatherMiniEmoji(condition, isNight) {
  if (condition === "clear") return isNight ? "🌙" : "☀️";
  if (condition === "partly-cloudy") return isNight ? "☁️" : "⛅";
  if (condition === "cloudy") return "☁️";
  if (condition === "rain") return "🌧️";
  if (condition === "storm") return "⛈️";
  if (condition === "snow") return "❄️";
  return "🌫️";
}

function updateWeatherAtmosphere(weatherCode, desc) {
  const iconEl = document.getElementById("weather-icon");
  const badgeEl = document.getElementById("weather-phase-badge");
  const phase = getTimePhase();
  const condition = classifyWeatherCondition(weatherCode, desc);

  badgeEl.textContent = phase.label;
  iconEl.innerHTML = getWeatherIconSvg(condition, phase.isNight);

  return getWeatherMiniEmoji(condition, phase.isNight);
}

let latestWeatherData = null;

async function fetchWeather(params = "") {
  if (params) {
    lastWeatherParams = params;
  }
  try {
    const url = params ? `/api/weather?${params}` : "/api/weather";
    const r = await fetch(url);
    const w = await r.json();
    if (params.includes("nome=") && !w.gps) {
      w.manual = true;
    }
    latestWeatherData = w;
    const labelCitta = w.gps ? `📍 ${w.citta}` : w.citta;
    const miniEmoji = updateWeatherAtmosphere(w.weather_code, w.desc);
    document.getElementById("weather-city").textContent = labelCitta;
    document.getElementById("weather-temp").textContent = `${w.temp_c}°C`;
    document.getElementById("weather-desc").textContent = w.desc;
    document.getElementById("weather-feels").textContent = `${w.feels_like_c}°C`;
    document.getElementById("weather-hum").textContent = `${w.humidity}%`;
    document.getElementById("weather-wind").textContent = `${w.wind_kmph} km/h`;
    if (weatherMini) weatherMini.textContent = `${miniEmoji} ${w.temp_c}°C ${w.citta}`;
    renderForecastList(w);
  } catch { }
}

const forecastList = document.getElementById("forecast-list");

/** Formattta l'etichetta della data per la lista previsioni. */
function formatForecastDate(dateStr, idx) {
  if (!dateStr) return `Giorno ${idx + 1}`;
  const parts = dateStr.split("-");
  if (parts.length !== 3) return dateStr;
  const d = new Date(Number(parts[0]), Number(parts[1]) - 1, Number(parts[2]));
  const ddmm = `${parts[2]}/${parts[1]}`;
  if (idx === 0) return `Oggi · ${ddmm}`;
  if (idx === 1) return `Domani · ${ddmm}`;
  const giorni = ["Dom", "Lun", "Mar", "Mer", "Gio", "Ven", "Sab"];
  return `${giorni[d.getDay()] || ""} · ${ddmm}`;
}

/** Popola la lista delle previsioni estese all'interno della modale Meteo. */
function renderForecastList(weatherData) {
  if (!forecastList) return;
  const forecast = (weatherData && weatherData.forecast) || [];
  forecastList.innerHTML = "";
  if (forecast.length === 0) {
    forecastList.innerHTML = `<li class="memory-empty">Previsioni non disponibili al momento.</li>`;
    return;
  }
  forecast.forEach((day, idx) => {
    const li = document.createElement("li");
    li.className = "voice-item forecast-item";

    const iconWrap = document.createElement("div");
    iconWrap.className = "forecast-icon";
    iconWrap.innerHTML = getWeatherIconSvg(day.weather_code, false);

    const info = document.createElement("div");
    info.className = "saved-chat-info";

    const title = document.createElement("span");
    title.className = "saved-chat-title";
    title.textContent = formatForecastDate(day.date, idx);

    const meta = document.createElement("small");
    meta.className = "saved-chat-meta";
    meta.textContent = `${day.desc || "--"} · 💧 ${day.rain_chance || 0}% · 💨 ${day.wind_kmph || "--"} km/h`;

    info.appendChild(title);
    info.appendChild(meta);

    const temps = document.createElement("div");
    temps.className = "forecast-temps";
    temps.textContent = `${day.min_c}° / ${day.max_c}°`;

    li.appendChild(iconWrap);
    li.appendChild(info);
    li.appendChild(temps);
    forecastList.appendChild(li);
  });
}

/** Apre la modale Meteo mostrando automaticamente anche le previsioni aggiornate. */
async function openWeatherModal() {
  if (!weatherModal) return;
  weatherModal.classList.remove("hidden");
  if (latestWeatherData && latestWeatherData.ok) {
    renderForecastList(latestWeatherData);
    return;
  }
  if (forecastList) {
    forecastList.innerHTML = `<li class="memory-empty">Caricamento previsioni in corso...</li>`;
  }
  await fetchWeather(lastWeatherParams);
  renderForecastList(latestWeatherData);
}

/** Chiude la modale Meteo e l'eventuale barra di ricerca città aperta. */
function closeWeatherModal() {
  if (weatherModal) weatherModal.classList.add("hidden");
  if (weatherSearchWrapper) weatherSearchWrapper.classList.add("hidden");
  if (weatherSuggestions) weatherSuggestions.classList.add("hidden");
}

if (btnOpenWeather) btnOpenWeather.addEventListener("click", openWeatherModal);
if (weatherMini) weatherMini.addEventListener("click", openWeatherModal);
if (btnCloseWeather) btnCloseWeather.addEventListener("click", closeWeatherModal);
if (weatherModal) {
  weatherModal.addEventListener("click", (e) => {
    if (e.target === weatherModal) closeWeatherModal();
  });
}
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && weatherModal && !weatherModal.classList.contains("hidden")) {
    closeWeatherModal();
  }
});

function tryNativeAndroidGpsFallback() {
  try {
    if (window.AtlasNative && typeof window.AtlasNative.getLocation === "function") {
      const loc = JSON.parse(window.AtlasNative.getLocation() || "{}");
      if (loc.lat !== undefined && loc.lon !== undefined) {
        return fetchWeather(`lat=${encodeURIComponent(Number(loc.lat).toFixed(4))}&lon=${encodeURIComponent(Number(loc.lon).toFixed(4))}`)
          .then(() => true);
      }
    }
  } catch { }
  return false;
}

function loadWeatherByGpsOrDefault(isRefresh = false) {
  if (!isRefresh) {
    // Mostra subito il meteo predefinito (o ultimo noto dal bridge nativo) e aggiorna con il GPS
    if (!tryNativeAndroidGpsFallback()) {
      fetchWeather();
    }
  }
  if ("geolocation" in navigator) {
    return new Promise((resolve) => {
      const maxAge = isRefresh ? 60000 : 300000;
      navigator.geolocation.getCurrentPosition(
        async (pos) => {
          const lat = pos.coords.latitude.toFixed(4);
          const lon = pos.coords.longitude.toFixed(4);
          await fetchWeather(`lat=${encodeURIComponent(lat)}&lon=${encodeURIComponent(lon)}`);
          resolve();
        },
        () => {
          navigator.geolocation.getCurrentPosition(
            async (pos) => {
              const lat = pos.coords.latitude.toFixed(4);
              const lon = pos.coords.longitude.toFixed(4);
              await fetchWeather(`lat=${encodeURIComponent(lat)}&lon=${encodeURIComponent(lon)}`);
              resolve();
            },
            async () => {
              const nativePromise = tryNativeAndroidGpsFallback();
              if (nativePromise) {
                await nativePromise;
              } else if (isRefresh) {
                await fetchWeather(lastWeatherParams);
              }
              resolve();
            },
            { enableHighAccuracy: false, timeout: 15000, maximumAge: isRefresh ? 60000 : 600000 }
          );
        },
        { enableHighAccuracy: true, timeout: 10000, maximumAge: maxAge }
      );
    });
  }
  const nativePromise = isRefresh ? tryNativeAndroidGpsFallback() : false;
  if (nativePromise) return nativePromise;
  return isRefresh ? fetchWeather(lastWeatherParams) : Promise.resolve();
}

async function salvaImpostazioneMeteo(meteoObj) {
  try {
    await fetch("/api/settings", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ meteo: meteoObj }),
    });
  } catch { }
}

function isValidMeteoNode(m) {
  if (!m || typeof m !== "object") return false;
  const modo = String(m.modo || "").trim().toLowerCase();
  if (modo === "auto") return true;
  if (modo === "manuale") {
    const hasCoords = m.lat !== null && m.lat !== undefined && m.lon !== null && m.lon !== undefined
      && !Number.isNaN(Number(m.lat)) && !Number.isNaN(Number(m.lon));
    const hasCity = Boolean(String(m.citta || "").trim());
    return hasCoords || hasCity;
  }
  return false;
}

function loadWeather(meteoSalvato = null) {
  if (!isValidMeteoNode(meteoSalvato)) {
    currentWeatherMode = "manual";
    fetchWeather("citta=Palermo");
    return;
  }
  if (meteoSalvato.modo === "manuale") {
    currentWeatherMode = "manual";
    if (meteoSalvato.lat !== null && meteoSalvato.lat !== undefined && meteoSalvato.lon !== null && meteoSalvato.lon !== undefined) {
      fetchWeather(
        `lat=${encodeURIComponent(meteoSalvato.lat)}&lon=${encodeURIComponent(meteoSalvato.lon)}&nome=${encodeURIComponent(meteoSalvato.nome || meteoSalvato.citta || "")}`
      );
      return;
    }
    if (meteoSalvato.citta) {
      fetchWeather(`citta=${encodeURIComponent(meteoSalvato.citta)}`);
      return;
    }
  }
  currentWeatherMode = "auto";
  loadWeatherByGpsOrDefault();
}

async function refreshCurrentWeather() {
  if (isRefreshingWeather) return;
  isRefreshingWeather = true;
  if (btnWeatherRefresh) btnWeatherRefresh.classList.add("is-refreshing");
  try {
    const isGpsActive = currentWeatherMode === "auto" || Boolean(latestWeatherData && latestWeatherData.gps);
    if (isGpsActive) {
      await loadWeatherByGpsOrDefault(true);
    } else {
      const manualParams = lastWeatherParams
        || (latestWeatherData && latestWeatherData.citta ? `citta=${encodeURIComponent(latestWeatherData.citta)}` : "citta=Palermo");
      await fetchWeather(manualParams);
    }
  } finally {
    isRefreshingWeather = false;
    if (btnWeatherRefresh) btnWeatherRefresh.classList.remove("is-refreshing");
  }
}

if (btnWeatherRefresh) {
  btnWeatherRefresh.addEventListener("click", () => {
    refreshCurrentWeather();
  });
}

// Refresh automatico meteo ogni ora
setInterval(() => {
  refreshCurrentWeather();
}, 60 * 60 * 1000);

btnToggleWeatherSearch.addEventListener("click", () => {
  weatherSearchWrapper.classList.toggle("hidden");
  weatherSuggestions.classList.add("hidden");
  if (!weatherSearchWrapper.classList.contains("hidden")) {
    weatherCityInput.focus();
  }
});

function attachCityAutocomplete(inputEl, listEl, onSelect) {
  let timer = null;
  inputEl.addEventListener("input", () => {
    clearTimeout(timer);
    const q = inputEl.value.trim();
    if (q.length < 2) {
      listEl.classList.add("hidden");
      listEl.innerHTML = "";
      return;
    }
    timer = setTimeout(async () => {
      try {
        const r = await fetch(`/api/weather/suggest?q=${encodeURIComponent(q)}`);
        const items = await r.json();
        listEl.innerHTML = "";
        if (!items.length) {
          listEl.classList.add("hidden");
          return;
        }
        items.forEach((item) => {
          const li = document.createElement("li");
          const dettagli = [item.admin1, item.country].filter(Boolean).join(", ");
          li.innerHTML = `<strong>${item.name}</strong>${dettagli ? `<small>${dettagli}</small>` : ""}`;
          li.onclick = () => {
            listEl.classList.add("hidden");
            onSelect(item);
          };
          listEl.appendChild(li);
        });
        listEl.classList.remove("hidden");
      } catch { }
    }, 280);
  });
}

attachCityAutocomplete(weatherCityInput, weatherSuggestions, (item) => {
  currentWeatherMode = "manual";
  salvaImpostazioneMeteo({
    modo: "manuale",
    citta: item.name,
    lat: item.lat,
    lon: item.lon,
    nome: item.name,
  });
  fetchWeather(
    `lat=${encodeURIComponent(item.lat)}&lon=${encodeURIComponent(item.lon)}&nome=${encodeURIComponent(item.name)}`
  );
  weatherCityInput.value = "";
  weatherSearchWrapper.classList.add("hidden");
});

weatherSearchForm.addEventListener("submit", (e) => {
  e.preventDefault();
  const city = weatherCityInput.value.trim();
  if (!city) return;
  currentWeatherMode = "manual";
  salvaImpostazioneMeteo({
    modo: "manuale",
    citta: city,
    lat: null,
    lon: null,
    nome: city,
  });
  fetchWeather(`citta=${encodeURIComponent(city)}`);
  weatherCityInput.value = "";
  weatherSuggestions.classList.add("hidden");
  weatherSearchWrapper.classList.add("hidden");
});

btnWeatherGps.addEventListener("click", () => {
  currentWeatherMode = "auto";
  salvaImpostazioneMeteo({
    modo: "auto",
    citta: "",
    lat: null,
    lon: null,
    nome: "",
  });
  weatherSuggestions.classList.add("hidden");
  weatherSearchWrapper.classList.add("hidden");
  loadWeatherByGpsOrDefault();
});

// ============================================================================
// 10. Memoria Utente & Annotazioni
// ============================================================================

// Caricamento Memoria e Cronologia
async function loadMemory(renderChat = false) {
  try {
    const r = await fetch("/api/memory");
    const data = await r.json();
    const list = document.getElementById("memory-list");
    list.innerHTML = "";

    if (!data.fatti || data.fatti.length === 0) {
      list.innerHTML = `<li class="memory-empty">Nessun dato memorizzato. Chiedi ad ATLAS "Ricorda che..."</li>`;
    } else {
      data.fatti.forEach((f) => {
        const li = document.createElement("li");
        li.className = "memory-item";
        li.innerHTML = `<span>${f.testo}</span><button class="memory-del" title="Elimina">×</button>`;
        li.querySelector(".memory-del").onclick = async () => {
          await fetch(`/api/memory/${f.id}`, { method: "DELETE" });
          loadMemory(false);
        };
        list.appendChild(li);
      });
    }

    if (renderChat) {
      if (!aiControlsEnabled) {
        chatMessages.innerHTML = "";
        return;
      }
      chatMessages.innerHTML = "";
      const saluto = userNameRequired
        ? "Ciao, sono Atlas, il tuo assistente digitale personale! Non ho ancora il piacere di conoscere il tuo nome: come posso chiamarti?"
        : "Ciao, sono Atlas, il tuo assistente digitale personale! Come posso aiutarti?";
      if (data.conversazione && data.conversazione.length > 0) {
        data.conversazione.forEach((m) => appendMessage(m.role, m.text, m.time));
      } else {
        appendMessage("atlas", saluto, null, [], { isSystem: true });
      }
    }
  } catch { }
}

btnAddMemory.addEventListener("click", async () => {
  const testo = prompt("Cosa vuoi che ATLAS ricordi per sempre?");
  if (testo && testo.trim()) {
    await fetch("/api/memory", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ testo: testo.trim() }),
    });
    loadMemory(false);
  }
});

// ============================================================================
// 11. Selezione & Anteprima Voci TTS
// ============================================================================

// Gestione Finestra Voci
async function loadVoices() {
  voiceList.innerHTML = `<li class="memory-empty">Caricamento voci in corso...</li>`;
  try {
    const r = await fetch("/api/voices");
    const data = await r.json();
    voiceList.innerHTML = "";
    data.voices.forEach((v) => {
      const li = document.createElement("li");
      const isCurrent = v.id === data.current;
      li.className = `voice-item${isCurrent ? " active" : ""}`;
      li.innerHTML = `
        <span>${v.label}</span>
        <div class="voice-actions">
          <button class="small-btn btn-preview"><svg class="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><polygon points="5 3 19 12 5 21 5 3"/></svg>Prova</button>
          <button class="small-btn btn-apply">${isCurrent ? "✓ Attiva" : "Applica"}</button>
        </div>
      `;
      li.querySelector(".btn-preview").onclick = () => {
        const frase = v.id.startsWith("en-")
          ? "Hello, I am ATLAS, your digital personal assistant."
          : "Ciao, sono Atlas, il tuo assistente digitale personale!";
        speakText(frase, v.id);
      };
      li.querySelector(".btn-apply").onclick = async () => {
        await fetch("/api/voices/select", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ voice: v.id }),
        });
        loadVoices();
      };
      voiceList.appendChild(li);
    });
  } catch {
    voiceList.innerHTML = `<li class="memory-empty">Impossibile caricare le voci.</li>`;
  }
}

btnOpenVoices.addEventListener("click", () => {
  voiceModal.classList.remove("hidden");
  loadVoices();
});

btnCloseVoices.addEventListener("click", () => {
  voiceModal.classList.add("hidden");
});

voiceModal.addEventListener("click", (e) => {
  if (e.target === voiceModal) {
    voiceModal.classList.add("hidden");
  }
});

// ============================================================================
// 12. Personalizzazione HUD (Tema, Layout, Colori & Font)
// ============================================================================

// Gestione Separata di Layout e Combinazione Colori con Anteprima Live
const LAYOUTS_HUD = [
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

const COLORI_HUD = [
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

const FONT_HUD = [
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

const MODI_TEMA_HUD = [
  { id: "chiaro", nome: "Chiaro", desc: "Interfaccia luminosa diurna", icon: "☀️" },
  { id: "scuro", nome: "Scuro", desc: "HUD notturno ad alto contrasto", icon: "🌙" },
  { id: "sistema", nome: "Sistema", desc: "Segue il tema di Windows", icon: "💻" },
];

let savedModeId = "scuro";
let savedLayoutId = "classic";
let savedColorId = "holo-cyan";
let savedFontId = "holo-hud";
let previewModeId = "scuro";
let previewLayoutId = "classic";
let previewColorId = "holo-cyan";
let previewFontId = "holo-hud";

const osLightMedia = window.matchMedia ? window.matchMedia("(prefers-color-scheme: light)") : null;

function isLightModeActive(modeId) {
  if (modeId === "chiaro") return true;
  if (modeId === "sistema") return Boolean(osLightMedia && osLightMedia.matches);
  return false;
}

function applyAppearance(layoutId, colorId, fontId = savedFontId, modeId = savedModeId) {
  document.body.classList.toggle("mode-light", isLightModeActive(modeId));
  LAYOUTS_HUD.forEach((l) => document.body.classList.remove(`layout-${l.id}`));
  COLORI_HUD.forEach((c) => document.body.classList.remove(`color-${c.id}`));
  FONT_HUD.forEach((f) => document.body.classList.remove(`font-${f.id}`));
  if (layoutId && layoutId !== "classic") {
    document.body.classList.add(`layout-${layoutId}`);
  }
  if (colorId && colorId !== "holo-cyan") {
    document.body.classList.add(`color-${colorId}`);
  }
  if (fontId && fontId !== "holo-hud") {
    document.body.classList.add(`font-${fontId}`);
  }
}

if (osLightMedia && osLightMedia.addEventListener) {
  osLightMedia.addEventListener("change", () => {
    const activeMode = themeModal.classList.contains("hidden") ? savedModeId : previewModeId;
    if (activeMode === "sistema") {
      const l = themeModal.classList.contains("hidden") ? savedLayoutId : previewLayoutId;
      const c = themeModal.classList.contains("hidden") ? savedColorId : previewColorId;
      const f = themeModal.classList.contains("hidden") ? savedFontId : previewFontId;
      applyAppearance(l, c, f, activeMode);
    }
  });
}

function renderCustomizer() {
  const activeColorObj = COLORI_HUD.find((c) => c.id === previewColorId) || COLORI_HUD[0];
  const isLight = isLightModeActive(previewModeId);
  const previewBg = isLight ? activeColorObj.lightBg : activeColorObj.bg;
  const previewAccent = isLight ? activeColorObj.lightAccent : activeColorObj.accent;
  const previewSecondary = isLight ? activeColorObj.lightSecondary : activeColorObj.secondary;
  const previewBorder = isLight ? "rgba(15, 23, 42, 0.16)" : "rgba(255, 255, 255, 0.14)";

  modeGrid.innerHTML = "";
  MODI_TEMA_HUD.forEach((m) => {
    const isSelected = m.id === previewModeId;
    const card = document.createElement("div");
    card.className = `mode-card${isSelected ? " active" : ""}`;
    card.innerHTML = `
      <span class="mode-card-icon">${m.icon}</span>
      <div class="theme-info">
        <strong>${m.nome}</strong>
        <small>${m.desc}</small>
      </div>
    `;
    card.onclick = () => {
      previewModeId = m.id;
      applyAppearance(previewLayoutId, previewColorId, previewFontId, previewModeId);
      renderCustomizer();
    };
    modeGrid.appendChild(card);
  });

  layoutGrid.innerHTML = "";
  LAYOUTS_HUD.forEach((l) => {
    const isSelected = l.id === previewLayoutId;
    const card = document.createElement("div");
    card.className = `theme-card${isSelected ? " active" : ""}`;
    const blocksHtml = l.blocks
      .map((b) =>
        b.isCore
          ? `<div style="grid-area: core; display:flex; align-items:center;"><div class="wf-core" style="color:${previewAccent};"></div></div>`
          : `<div class="wf-block" style="grid-area:${b.area}; color:${b.area === "chat" ? previewSecondary : previewAccent};">${b.label}</div>`
      )
      .join("");
    card.innerHTML = `
      <div class="theme-preview-box ${l.wfClass}" style="background: ${previewBg}; border-color: ${previewBorder};">
        ${blocksHtml}
      </div>
      <div class="theme-info">
        <strong>${l.nome}</strong>
        <small>${l.desc}</small>
      </div>
    `;
    card.onclick = () => {
      previewLayoutId = l.id;
      applyAppearance(previewLayoutId, previewColorId, previewFontId, previewModeId);
      renderCustomizer();
    };
    layoutGrid.appendChild(card);
  });

  colorGrid.innerHTML = "";
  COLORI_HUD.forEach((c) => {
    const isSelected = c.id === previewColorId;
    const swBg = isLight ? c.lightBg : c.bg;
    const swAccent = isLight ? c.lightAccent : c.accent;
    const swSecondary = isLight ? c.lightSecondary : c.secondary;
    const card = document.createElement("div");
    card.className = `color-card${isSelected ? " active" : ""}`;
    card.innerHTML = `
      <div class="color-swatches">
        <span style="background: ${swBg}; border-color: ${previewBorder};"></span>
        <span style="background: ${swAccent}; box-shadow: 0 0 8px ${swAccent};"></span>
        <span style="background: ${swSecondary};"></span>
      </div>
      <div class="theme-info">
        <strong>${c.nome}</strong>
        <small>${c.desc}</small>
      </div>
    `;
    card.onclick = () => {
      previewColorId = c.id;
      applyAppearance(previewLayoutId, previewColorId, previewFontId, previewModeId);
      renderCustomizer();
    };
    colorGrid.appendChild(card);
  });

  fontGrid.innerHTML = "";
  FONT_HUD.forEach((f) => {
    const isSelected = f.id === previewFontId;
    const card = document.createElement("div");
    card.className = `font-card${isSelected ? " active" : ""}`;
    card.innerHTML = `
      <div class="font-sample">
        <strong style="font-family: ${f.displayFont};">ATLAS 24°C</strong>
        <span style="font-family: ${f.bodyFont};">Sistema operativo pronto</span>
      </div>
      <div class="theme-info">
        <strong>${f.nome}</strong>
        <small>${f.desc}</small>
      </div>
    `;
    card.onclick = () => {
      previewFontId = f.id;
      applyAppearance(previewLayoutId, previewColorId, previewFontId, previewModeId);
      renderCustomizer();
    };
    fontGrid.appendChild(card);
  });
}

btnOpenThemes.addEventListener("click", () => {
  previewModeId = savedModeId;
  previewLayoutId = savedLayoutId;
  previewColorId = savedColorId;
  previewFontId = savedFontId;
  renderCustomizer();
  themeModal.classList.remove("hidden");
});

function cancelThemeModal() {
  applyAppearance(savedLayoutId, savedColorId, savedFontId, savedModeId);
  themeModal.classList.add("hidden");
}

btnCloseThemes.addEventListener("click", cancelThemeModal);
btnCancelThemes.addEventListener("click", cancelThemeModal);
themeModal.addEventListener("click", (e) => {
  if (e.target === themeModal) cancelThemeModal();
});

btnSaveThemes.addEventListener("click", async () => {
  savedModeId = previewModeId;
  savedLayoutId = previewLayoutId;
  savedColorId = previewColorId;
  savedFontId = previewFontId;
  applyAppearance(savedLayoutId, savedColorId, savedFontId, savedModeId);
  await fetch("/api/settings", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      modo_tema: savedModeId,
      layout: savedLayoutId,
      colore: savedColorId,
      font: savedFontId,
    }),
  });
  themeModal.classList.add("hidden");
});

// ============================================================================
// 13. Modale Chiavi API & Selezione Provider AI
// ============================================================================

/** Nasconde la modale delle chiavi API e azzera eventuali messaggi di stato. */
function closeSettingsModal() {
  if (settingsModal) settingsModal.classList.add("hidden");
  if (settingsStatus) {
    settingsStatus.textContent = "";
    settingsStatus.className = "settings-status hidden";
  }
}

const KEY_STATUS_ICONS = {
  empty: `<svg class="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="3.5"/></svg>`,
  valid: `<svg class="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="3.5"/><path d="m8.5 12.5 2.5 2.5 4.8-5.5"/></svg>`,
  invalid: `<svg class="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="3.5"/><path d="m9 9 6 6"/><path d="m15 9-6 6"/></svg>`,
};

const API_KEY_FIELDS = [
  {
    key: "gemini_api_key",
    input: cfgApiKey,
    ico: statusIcoGemini,
    hint: hintApiKey,
    pattern: /^(?:AIza[A-Za-z0-9_-]{31,60}|AQ[A-Za-z0-9_.-]{20,})$/,
    defaultHint: "Richiesta — gratuita su aistudio.google.com",
    invalidHint: "Formato non valido: attesa una chiave Google Gemini che inizia con AIza... o AQ...",
  },
  {
    key: "groq_api_key",
    input: cfgGroqKey,
    ico: statusIcoGroq,
    hint: hintGroqKey,
    pattern: /^gsk_[A-Za-z0-9_-]{20,}$/,
    defaultHint: "Opzionale — gratuita su console.groq.com",
    invalidHint: "Formato non valido: attesa una chiave Groq che inizia con gsk_...",
  },
  {
    key: "openai_api_key",
    input: cfgOpenAiKey,
    ico: statusIcoOpenAi,
    hint: hintOpenAiKey,
    pattern: /^sk-(?!ant-)[A-Za-z0-9_-]{20,}$/,
    defaultHint: "Opzionale — platform.openai.com",
    invalidHint: "Formato non valido: attesa una chiave OpenAI che inizia con sk-...",
  },
  {
    key: "anthropic_api_key",
    input: cfgAnthropicKey,
    ico: statusIcoAnthropic,
    hint: hintAnthropicKey,
    pattern: /^sk-ant-[A-Za-z0-9_-]{20,}$/,
    defaultHint: "Opzionale — console.anthropic.com",
    invalidHint: "Formato non valido: attesa una chiave Anthropic che inizia con sk-ant-...",
  },
];

let savedKeyValues = {
  gemini_api_key: "",
  groq_api_key: "",
  openai_api_key: "",
  anthropic_api_key: "",
};

/**
 * Aggiorna la cache dei valori chiave salvati lato server e sincronizza icone e pulsante Salva.
 * @param {Object} imp Oggetto impostazioni ricevuto da `/api/settings`.
 */
function updateKeyHints(imp) {
  API_KEY_FIELDS.forEach((f) => {
    savedKeyValues[f.key] = imp && typeof imp[f.key] === "string" ? imp[f.key].trim() : "";
  });
  updateSaveSettingsButtonState();
}

/**
 * Verifica la conformità del singolo campo API Key e aggiorna icona a casella, bordo e suggerimento.
 * @param {Object} cfg Configurazione del campo chiave da validare.
 * @returns {"empty"|"valid"|"invalid"} Stato di validazione corrente.
 */
function validateApiKeyField(cfg) {
  const val = cfg.input ? cfg.input.value.trim() : "";
  let state = "empty";
  if (val.length > 0) {
    state = cfg.pattern.test(val) ? "valid" : "invalid";
  }

  if (cfg.ico) {
    cfg.ico.className = `key-status-ico ${state}`;
    cfg.ico.innerHTML = KEY_STATUS_ICONS[state];
  }
  if (cfg.input) {
    cfg.input.classList.toggle("key-valid", state === "valid");
    cfg.input.classList.toggle("key-invalid", state === "invalid");
  }
  if (cfg.hint) {
    cfg.hint.classList.toggle("err", state === "invalid");
    if (state === "invalid") {
      cfg.hint.textContent = cfg.invalidHint;
    } else if (state === "valid") {
      cfg.hint.textContent = val === savedKeyValues[cfg.key]
        ? "✓ Configurata e salvata"
        : "✓ Formato chiave valido";
    } else {
      cfg.hint.textContent = cfg.defaultHint;
    }
  }
  return state;
}

/**
 * Valida tutti i campi chiave della modale e abilita `#btn-save-settings` solo se
 * almeno un campo è valorizzato e nessun campo contiene un valore non conforme.
 * @returns {boolean} True se il modulo può essere salvato.
 */
function updateSaveSettingsButtonState() {
  let hasAnyFilled = false;
  let hasAnyInvalid = false;

  API_KEY_FIELDS.forEach((cfg) => {
    const st = validateApiKeyField(cfg);
    if (st !== "empty") hasAnyFilled = true;
    if (st === "invalid") hasAnyInvalid = true;
  });

  const canSave = hasAnyFilled && !hasAnyInvalid;
  if (btnSaveSettings) {
    btnSaveSettings.disabled = !canSave;
  }
  return canSave;
}

/**
 * Apre la modale `#settings-modal`, ripristina i campi in modalità password e carica le chiavi salvate.
 * @param {string} infoMsg Eventuale avviso iniziale da mostrare all'utente (es. primo avvio).
 */
async function openSettingsModal(infoMsg = "") {
  if (!settingsModal) return;
  [cfgApiKey, cfgGroqKey, cfgOpenAiKey, cfgAnthropicKey].forEach((inp) => {
    if (inp) inp.type = "password";
  });
  document.querySelectorAll(".key-toggle-btn").forEach((btn) => btn.classList.remove("active"));
  updateSaveSettingsButtonState();

  if (settingsStatus) {
    if (infoMsg) {
      settingsStatus.textContent = infoMsg;
      settingsStatus.className = "settings-status err";
    } else {
      settingsStatus.textContent = "";
      settingsStatus.className = "settings-status hidden";
    }
  }

  settingsModal.classList.remove("hidden");
  try {
    const r = await fetch("/api/settings", { cache: "no-store" });
    const imp = await r.json();
    if (cfgApiKey) cfgApiKey.value = imp.gemini_api_key || "";
    if (cfgGroqKey) cfgGroqKey.value = imp.groq_api_key || "";
    if (cfgOpenAiKey) cfgOpenAiKey.value = imp.openai_api_key || "";
    if (cfgAnthropicKey) cfgAnthropicKey.value = imp.anthropic_api_key || "";
    updateKeyHints(imp);
    updateSaveSettingsButtonState();
  } catch {
    updateSaveSettingsButtonState();
    if (settingsStatus && !infoMsg) {
      settingsStatus.textContent = "Impossibile caricare le chiavi salvate dal server.";
      settingsStatus.className = "settings-status err";
    }
  }
}

const DEFAULT_AI_UID = "gemini::gemini-4-hydrogen";

/**
 * Calcola la posizione `fixed` di `#model-picker-menu` rispetto al pulsante trigger,
 * adattando automaticamente apertura verso il basso/alto e altezza massima nel viewport.
 */
function positionModelMenu() {
  if (!modelPickerTrigger || !modelPickerMenu) return;
  const rect = modelPickerTrigger.getBoundingClientRect();
  const margin = 10;
  const width = Math.min(Math.max(rect.width, 270), window.innerWidth - margin * 2);
  const spaceBelow = Math.max(0, window.innerHeight - rect.bottom - margin);
  const spaceAbove = Math.max(0, rect.top - margin);
  const openUpward = spaceBelow < 180 && spaceAbove > spaceBelow;
  const maxHeight = Math.max(120, Math.min(340, openUpward ? spaceAbove : spaceBelow));

  const left = Math.min(
    Math.max(margin, rect.left),
    Math.max(margin, window.innerWidth - width - margin)
  );

  modelPickerMenu.style.width = `${width}px`;
  modelPickerMenu.style.left = `${left}px`;
  modelPickerMenu.style.maxHeight = `${maxHeight}px`;

  if (openUpward) {
    modelPickerMenu.style.top = "auto";
    modelPickerMenu.style.bottom = `${window.innerHeight - rect.top + 6}px`;
  } else {
    modelPickerMenu.style.bottom = "auto";
    modelPickerMenu.style.top = `${rect.bottom + 6}px`;
  }
}

/**
 * Chiude il menu personalizzato dei modelli linguistici e aggiorna `aria-expanded`.
 * @param {boolean} restoreFocus Se true riporta il focus sul pulsante trigger.
 */
function closeModelMenu(restoreFocus = false) {
  if (!modelPicker || !modelPickerMenu || !modelPickerTrigger) return;
  modelPickerMenu.classList.add("hidden");
  modelPicker.classList.remove("open");
  modelPickerTrigger.setAttribute("aria-expanded", "false");
  if (restoreFocus) modelPickerTrigger.focus();
}

/**
 * Apre il menu personalizzato dei modelli linguistici chiudendo eventuali altri menu aperti.
 */
function openModelMenu() {
  if (!aiControlsEnabled || !modelPicker || !modelPickerMenu || !modelPickerTrigger) return;
  if (modelPickerTrigger.disabled || !modelPickerMenu.childElementCount) return;

  if (typeof closeTopMenu === "function") closeTopMenu();
  if (typeof closeWidgetsMenu === "function") closeWidgetsMenu();
  if (typeof closeAllMsgMenus === "function") closeAllMsgMenus();

  modelPickerMenu.classList.remove("hidden");
  modelPicker.classList.add("open");
  modelPickerTrigger.setAttribute("aria-expanded", "true");
  positionModelMenu();

  const selectedOpt = modelPickerMenu.querySelector(".model-option.selected");
  if (selectedOpt) {
    selectedOpt.scrollIntoView({ block: "nearest" });
  }
}

/**
 * Sincronizza `#cfg-model`, l'etichetta compatta del trigger e gli stati `.selected` nel listbox.
 * @param {string} uid Identificativo univoco nel formato `provider::modelId`.
 */
function syncModelPickerSelection(uid) {
  if (!cfgModel) return;
  if (uid) cfgModel.value = uid;
  const activeUid = cfgModel.value || uid || "";

  let selectedLabel = "";
  if (modelPickerMenu) {
    modelPickerMenu.querySelectorAll(".model-option").forEach((optEl) => {
      const isMatch = optEl.dataset.uid === activeUid;
      optEl.classList.toggle("selected", isMatch);
      optEl.setAttribute("aria-selected", isMatch ? "true" : "false");
      if (isMatch) {
        selectedLabel = optEl.dataset.label || "";
      }
    });
  }

  if (!selectedLabel && cfgModel.selectedOptions && cfgModel.selectedOptions[0]) {
    const optTxt = cfgModel.selectedOptions[0].textContent || "";
    selectedLabel = optTxt.replace(/\s+\([^)]*\)$/, "").trim() || optTxt;
  }

  if (modelPickerLabel && selectedLabel) {
    modelPickerLabel.textContent = selectedLabel;
  }
}

/**
 * Seleziona un modello dal dropdown custom, sincronizza la `<select>` nascosta e salva lato server.
 * @param {string} uid Identificativo univoco `provider::modelId`.
 */
function selectAiModel(uid) {
  if (!cfgModel || !uid) return;
  const changed = cfgModel.value !== uid;
  syncModelPickerSelection(uid);
  closeModelMenu(true);
  if (changed) {
    cfgModel.dispatchEvent(new Event("change"));
  }
}

/**
 * Renderizza i gruppi provider e le opzioni cliccabili dentro `#model-picker-menu`.
 * @param {Array<Object>} models Elenco modelli restituito da `/api/ai/models`.
 */
function renderModelPickerMenu(models) {
  if (!modelPickerMenu) return;
  modelPickerMenu.innerHTML = "";

  const gruppi = new Map();
  const seen = new Set();

  models.forEach((m) => {
    const uid = m.uid || `gemini::${m.id}`;
    if (seen.has(uid)) return;
    seen.add(uid);

    const prov = m.provider || "gemini";
    const provLabel = m.provider_label || prov;
    if (!gruppi.has(prov)) {
      const groupEl = document.createElement("div");
      groupEl.className = "model-group";
      groupEl.setAttribute("role", "group");
      groupEl.setAttribute("aria-label", provLabel);

      const headerEl = document.createElement("div");
      headerEl.className = "model-group-header";
      headerEl.textContent = provLabel;
      groupEl.appendChild(headerEl);

      gruppi.set(prov, groupEl);
      modelPickerMenu.appendChild(groupEl);
    }

    const displayName = m.label && m.label !== m.id ? m.label : m.id;
    const optBtn = document.createElement("button");
    optBtn.type = "button";
    optBtn.className = "model-option";
    optBtn.setAttribute("role", "option");
    optBtn.setAttribute("aria-selected", "false");
    optBtn.dataset.uid = uid;
    optBtn.dataset.label = displayName;

    const infoSpan = document.createElement("span");
    infoSpan.className = "model-option-info";

    const nameSpan = document.createElement("span");
    nameSpan.className = "model-option-name";
    nameSpan.textContent = displayName;
    infoSpan.appendChild(nameSpan);

    if (m.label && m.label !== m.id) {
      const idSpan = document.createElement("span");
      idSpan.className = "model-option-id";
      idSpan.textContent = m.id;
      infoSpan.appendChild(idSpan);
    }

    const checkSvg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    checkSvg.setAttribute("class", "model-option-check");
    checkSvg.setAttribute("viewBox", "0 0 24 24");
    checkSvg.setAttribute("fill", "none");
    checkSvg.setAttribute("stroke", "currentColor");
    checkSvg.setAttribute("stroke-width", "2.4");
    checkSvg.setAttribute("stroke-linecap", "round");
    checkSvg.setAttribute("stroke-linejoin", "round");
    checkSvg.setAttribute("aria-hidden", "true");
    const checkPath = document.createElementNS("http://www.w3.org/2000/svg", "polyline");
    checkPath.setAttribute("points", "20 6 9 17 4 12");
    checkSvg.appendChild(checkPath);

    optBtn.appendChild(infoSpan);
    optBtn.appendChild(checkSvg);
    optBtn.addEventListener("click", (e) => {
      e.stopPropagation();
      selectAiModel(uid);
    });

    gruppi.get(prov).appendChild(optBtn);
  });
}

/** Svuota completamente i controlli di selezione modello ripartendo da elenco vuoto. */
function clearAiModelsUI(titleText = "") {
  if (typeof closeModelMenu === "function") closeModelMenu();
  if (cfgModel) {
    cfgModel.innerHTML = "";
    cfgModel.disabled = true;
    if (titleText) cfgModel.title = titleText;
  }
  if (modelPickerMenu) modelPickerMenu.innerHTML = "";
  if (modelPickerLabel) modelPickerLabel.textContent = "";
  if (modelPicker) modelPicker.classList.add("is-disabled");
  if (modelPickerTrigger) {
    modelPickerTrigger.disabled = true;
    if (titleText) modelPickerTrigger.title = titleText;
  }
}

/** Carica i modelli AI disponibili dai provider configurati e popola il selettore HUD. */
async function loadAiModels(selectedUid = "", preloadedCatalog = null, forceRefresh = false) {
  if (!cfgModel) return;
  clearAiModelsUI("Sincronizzazione modelli in corso...");
  try {
    let data = preloadedCatalog && typeof preloadedCatalog === "object" ? preloadedCatalog : null;
    if (!data) {
      const payload = { force_refresh: forceRefresh };
      const r = await fetch("/api/ai/models", {
        method: "POST",
        cache: "no-store",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(payload),
      });
      data = await r.json();
    }
    const models = data.models || [];
    const hasKey = data.has_api_key !== undefined ? Boolean(data.has_api_key) : aiControlsEnabled;
    if (!hasKey) {
      setAiControlsEnabled(false);
    }

    cfgModel.innerHTML = "";
    if (!hasKey || !models.length) {
      if (modelPickerMenu) modelPickerMenu.innerHTML = "";
      if (modelPickerLabel) modelPickerLabel.textContent = "";
      if (modelPicker) modelPicker.classList.add("is-disabled");
      const emptyTitle = !hasKey
        ? "Inserisci almeno una chiave API per selezionare un modello"
        : "Nessun modello sincronizzato: verifica le chiavi API";
      cfgModel.title = emptyTitle;
      if (modelPickerTrigger) modelPickerTrigger.title = emptyTitle;
      updateOnlineIndicator(false);
      fetchServerNotifications();
      return;
    }

    if (modelPicker) modelPicker.classList.remove("is-disabled");
    const gruppi = new Map();
    const seen = new Set();
    models.forEach((m) => {
      const uid = m.uid || `gemini::${m.id}`;
      if (seen.has(uid)) return;
      seen.add(uid);
      const prov = m.provider || "gemini";
      const provLabel = m.provider_label || prov;
      if (!gruppi.has(prov)) {
        const og = document.createElement("optgroup");
        og.label = provLabel;
        gruppi.set(prov, og);
        cfgModel.appendChild(og);
      }
      const opt = document.createElement("option");
      opt.value = uid;
      opt.textContent = m.label && m.label !== m.id ? `${m.label} (${m.id})` : m.id;
      gruppi.get(prov).appendChild(opt);
    });

    renderModelPickerMenu(models);

    const normalizedSelected = selectedUid && !selectedUid.includes("::")
      ? `gemini::${selectedUid}`
      : selectedUid;

    const targetUid = normalizedSelected && seen.has(normalizedSelected)
      ? normalizedSelected
      : (seen.has(DEFAULT_AI_UID) ? DEFAULT_AI_UID : (models[0] ? (models[0].uid || `gemini::${models[0].id}`) : ""));
    syncModelPickerSelection(targetUid);

    const statusTitle = data.source === "api"
      ? `Modello AI attivo (${models.length} modelli disponibili)`
      : "Modello AI attivo (lista di fallback)";
    cfgModel.title = statusTitle;
    if (modelPickerTrigger) modelPickerTrigger.title = statusTitle;
    updateOnlineIndicator(Boolean(data.ai_online));
    fetchServerNotifications();
  } catch {
    const errTitle = "Impossibile sincronizzare l'elenco dei modelli online";
    clearAiModelsUI(errTitle);
    updateOnlineIndicator(false);
    addClientNotification("warning", "Modelli AI", "Impossibile aggiornare l'elenco dei modelli online.");
  } finally {
    const canEnable = aiControlsEnabled && cfgModel.options.length > 0;
    cfgModel.disabled = !canEnable;
    if (modelPickerTrigger) modelPickerTrigger.disabled = !canEnable;
    if (modelPicker) modelPicker.classList.toggle("is-disabled", !canEnable);
  }
}

if (btnOpenSettings && settingsModal) {
  btnOpenSettings.addEventListener("click", () => openSettingsModal());
}

// Pulsanti mostra/nascondi per ciascun campo API Key
document.querySelectorAll(".key-toggle-btn").forEach((btn) => {
  btn.addEventListener("click", () => {
    const targetId = btn.getAttribute("data-target");
    const input = targetId ? document.getElementById(targetId) : null;
    if (!input) return;
    const isPassword = input.type === "password";
    input.type = isPassword ? "text" : "password";
    btn.classList.toggle("active", isPassword);
  });
});

[cfgApiKey, cfgGroqKey, cfgOpenAiKey, cfgAnthropicKey].forEach((inp) => {
  if (inp) inp.addEventListener("input", updateSaveSettingsButtonState);
});
updateSaveSettingsButtonState();

if (settingsForm) {
  settingsForm.addEventListener("submit", async (e) => {
    e.preventDefault();
    if (!updateSaveSettingsButtonState()) {
      return;
    }
    if (btnSaveSettings) btnSaveSettings.disabled = true;
    if (settingsStatus) {
      settingsStatus.textContent = "Salvataggio chiavi e aggiornamento modelli in corso...";
      settingsStatus.className = "settings-status";
    }
    try {
      const payload = {
        gemini_api_key: cfgApiKey ? cfgApiKey.value.trim() : "",
        groq_api_key: cfgGroqKey ? cfgGroqKey.value.trim() : "",
        openai_api_key: cfgOpenAiKey ? cfgOpenAiKey.value.trim() : "",
        anthropic_api_key: cfgAnthropicKey ? cfgAnthropicKey.value.trim() : "",
      };
      const r = await fetch("/api/settings", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(payload),
      });
      if (!r.ok) throw new Error("Errore salvataggio impostazioni");
      const imp = await r.json();
      updateKeyHints(imp);

      const activeUid = (imp.resolved && imp.resolved.ai_uid)
        || (cfgModel ? cfgModel.value : "")
        || DEFAULT_AI_UID;
      offlineNotifDismissed = false;
      setAiControlsEnabled(Boolean(imp.resolved && imp.resolved.has_api_key));
      const syncedCatalog = imp.resolved && imp.resolved.models_catalog ? imp.resolved.models_catalog : null;
      await loadAiModels(activeUid, syncedCatalog, !syncedCatalog);
      await fetchServerNotifications();

      if (settingsStatus) {
        settingsStatus.textContent = "✓ Chiavi salvate e modelli aggiornati";
        settingsStatus.className = "settings-status ok";
      }
      setTimeout(() => closeSettingsModal(), 550);
    } catch {
      if (settingsStatus) {
        settingsStatus.textContent = "Errore durante il salvataggio delle chiavi.";
        settingsStatus.className = "settings-status err";
      }
    } finally {
      updateSaveSettingsButtonState();
    }
  });
}

if (modelPickerTrigger && modelPickerMenu) {
  modelPickerTrigger.addEventListener("click", (e) => {
    e.stopPropagation();
    if (modelPickerMenu.classList.contains("hidden")) {
      openModelMenu();
    } else {
      closeModelMenu();
    }
  });

  modelPickerTrigger.addEventListener("keydown", (e) => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (modelPickerMenu.classList.contains("hidden")) {
        openModelMenu();
      }
      const opts = Array.from(modelPickerMenu.querySelectorAll(".model-option"));
      const currentIdx = opts.findIndex((o) => o.classList.contains("selected"));
      const targetOpt = opts[currentIdx >= 0 ? currentIdx : 0];
      if (targetOpt) targetOpt.focus();
    } else if (e.key === "Escape") {
      closeModelMenu();
    }
  });

  modelPickerMenu.addEventListener("keydown", (e) => {
    const opts = Array.from(modelPickerMenu.querySelectorAll(".model-option"));
    if (!opts.length) return;
    const idx = opts.indexOf(document.activeElement);

    if (e.key === "Escape") {
      e.preventDefault();
      closeModelMenu(true);
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      const next = opts[(idx + 1) % opts.length];
      if (next) next.focus();
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      const prev = opts[(idx - 1 + opts.length) % opts.length];
      if (prev) prev.focus();
    } else if ((e.key === "Enter" || e.key === " ") && idx >= 0) {
      e.preventDefault();
      const uid = opts[idx].dataset.uid;
      if (uid) selectAiModel(uid);
    }
  });

  document.addEventListener("click", (e) => {
    if (modelPicker && !modelPicker.contains(e.target) && !modelPickerMenu.classList.contains("hidden")) {
      closeModelMenu();
    }
  });

  window.addEventListener("resize", () => {
    if (!modelPickerMenu.classList.contains("hidden")) positionModelMenu();
  });

  window.addEventListener("scroll", (e) => {
    if (!modelPickerMenu.classList.contains("hidden") && !modelPickerMenu.contains(e.target)) {
      positionModelMenu();
    }
  }, true);
}

if (cfgModel) {
  cfgModel.addEventListener("change", async () => {
    const raw = cfgModel.value.trim();
    syncModelPickerSelection(raw);
    const sepIdx = raw.indexOf("::");
    const provider = sepIdx !== -1 ? raw.slice(0, sepIdx) : "gemini";
    const model = sepIdx !== -1 ? raw.slice(sepIdx + 2) : raw;
    try {
      await fetch("/api/settings", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ ai_provider: provider, ai_model: model }),
      });
    } catch { }
  });
}

if (btnCloseSettings) btnCloseSettings.addEventListener("click", closeSettingsModal);
if (btnCancelSettings) btnCancelSettings.addEventListener("click", closeSettingsModal);
if (settingsModal) {
  settingsModal.addEventListener("click", (e) => {
    if (e.target === settingsModal) closeSettingsModal();
  });
}

// ============================================================================
// 14. Controllo Server (Riavvio & Spegnimento)
// ============================================================================

if (btnRestart) {
  btnRestart.addEventListener("click", async () => {
    btnRestart.disabled = true;
    btnRestart.classList.add("restarting");
    setOrbState("thinking", "Riavvio server ATLAS in corso...");
    try {
      await fetch("/api/restart", { method: "POST" });
    } catch { }
    await new Promise((res) => setTimeout(res, 1000));
    const ready = await fetchSettingsWithRetry(75, 400);
    if (ready) {
      window.location.reload();
      return;
    }
    btnRestart.disabled = false;
    btnRestart.classList.remove("restarting");
    setOrbState("idle", "Riavvio non riuscito: controlla il server.");
  });
}

function closeShutdownModal() {
  if (shutdownModal) shutdownModal.classList.add("hidden");
}

if (btnShutdown && shutdownModal) {
  btnShutdown.addEventListener("click", () => {
    shutdownModal.classList.remove("hidden");
  });
}

if (btnCloseShutdown) {
  btnCloseShutdown.addEventListener("click", closeShutdownModal);
}

if (btnCancelShutdown) {
  btnCancelShutdown.addEventListener("click", closeShutdownModal);
}

if (shutdownModal) {
  shutdownModal.addEventListener("click", (e) => {
    if (e.target === shutdownModal) closeShutdownModal();
  });
}

if (btnConfirmShutdown) {
  btnConfirmShutdown.addEventListener("click", async () => {
    closeShutdownModal();
    setOrbState("idle", "Spegnimento sistemi...");
    try {
      await fetch("/api/shutdown", { method: "POST" });
    } catch { }
    window.open("", "_self");
    window.close();
    document.body.innerHTML = `
      <div class="offline-screen">
        <div class="brand-title">ATLAS</div>
        <p style="color: var(--text-dim); font-size: 1.1rem;">Sistemi spenti correttamente. Puoi chiudere questa scheda.</p>
      </div>
    `;
  });
}

// ============================================================================
// 15. Bootstrap & Inizializzazione HUD
// ============================================================================

/** Abilita il trascinamento dalla barra del titolo per tutte le modali in vista Desktop. */
function initDraggableModals() {
  const desktopMq = window.matchMedia("(min-width: 1025px)");
  const DRAG_MARGIN = 12;
  const modalPairs = [];

  const applyModalOffset = (card, x, y) => {
    card.dataset.dragX = String(x);
    card.dataset.dragY = String(y);
    card.style.transform = x === 0 && y === 0
      ? ""
      : `translate3d(${Math.round(x)}px, ${Math.round(y)}px, 0)`;
  };

  const resetModalPosition = (card) => {
    applyModalOffset(card, 0, 0);
    card.classList.remove("is-dragging");
  };

  const computeDragBounds = (card, baseX, baseY) => {
    const rect = card.getBoundingClientRect();
    // Ricava i margini originali a offset zero per mantenere il card entro la viewport
    const left0 = rect.left - baseX;
    const right0 = rect.right - baseX;
    const top0 = rect.top - baseY;
    const bottom0 = rect.bottom - baseY;
    const minX = DRAG_MARGIN - left0;
    const maxX = window.innerWidth - DRAG_MARGIN - right0;
    const minY = DRAG_MARGIN - top0;
    const maxY = window.innerHeight - DRAG_MARGIN - bottom0;
    return {
      lowerX: Math.min(minX, maxX),
      upperX: Math.max(minX, maxX),
      lowerY: Math.min(minY, maxY),
      upperY: Math.max(minY, maxY),
    };
  };

  document.querySelectorAll(".modal-backdrop").forEach((backdrop) => {
    const card = backdrop.querySelector(".modal-card");
    const header = card ? card.querySelector(":scope > .card-header") : null;
    if (!card || !header) return;

    modalPairs.push({ backdrop, card });

    // Riporta la modale al centro quando viene chiusa
    const observer = new MutationObserver(() => {
      if (backdrop.classList.contains("hidden")) {
        resetModalPosition(card);
      }
    });
    observer.observe(backdrop, { attributes: true, attributeFilter: ["class"] });

    // Evita che il rilascio fuori dal card al termine del drag chiuda il backdrop
    backdrop.addEventListener("click", (e) => {
      if (card.dataset.suppressBackdropClick === "1") {
        delete card.dataset.suppressBackdropClick;
        e.stopImmediatePropagation();
        e.preventDefault();
      }
    }, true);

    // Doppio clic sulla barra del titolo per ricentrare rapidamente la modale
    header.addEventListener("dblclick", (e) => {
      if (!desktopMq.matches || e.target.closest("button, a, input, select, textarea")) return;
      resetModalPosition(card);
    });

    header.addEventListener("pointerdown", (e) => {
      if (!desktopMq.matches || e.button !== 0 || e.target.closest("button, a, input, select, textarea")) {
        return;
      }

      const baseX = Number(card.dataset.dragX || 0);
      const baseY = Number(card.dataset.dragY || 0);
      const startX = e.clientX;
      const startY = e.clientY;
      const bounds = computeDragBounds(card, baseX, baseY);
      let moved = false;

      card.classList.add("is-dragging");
      document.body.classList.add("modal-dragging");
      try {
        header.setPointerCapture?.(e.pointerId);
      } catch { }

      const onPointerMove = (moveEvent) => {
        const dx = moveEvent.clientX - startX;
        const dy = moveEvent.clientY - startY;
        if (Math.abs(dx) > 2 || Math.abs(dy) > 2) {
          moved = true;
        }
        const nextX = Math.min(bounds.upperX, Math.max(bounds.lowerX, baseX + dx));
        const nextY = Math.min(bounds.upperY, Math.max(bounds.lowerY, baseY + dy));
        applyModalOffset(card, nextX, nextY);
      };

      const onPointerEnd = (endEvent) => {
        window.removeEventListener("pointermove", onPointerMove);
        window.removeEventListener("pointerup", onPointerEnd);
        window.removeEventListener("pointercancel", onPointerEnd);
        try {
          header.releasePointerCapture?.(endEvent.pointerId);
        } catch { }
        card.classList.remove("is-dragging");
        document.body.classList.remove("modal-dragging");
        if (moved) {
          card.dataset.suppressBackdropClick = "1";
          setTimeout(() => {
            delete card.dataset.suppressBackdropClick;
          }, 0);
        }
      };

      window.addEventListener("pointermove", onPointerMove);
      window.addEventListener("pointerup", onPointerEnd);
      window.addEventListener("pointercancel", onPointerEnd);
    });
  });

  window.addEventListener("resize", () => {
    modalPairs.forEach(({ backdrop, card }) => {
      if (!desktopMq.matches) {
        resetModalPosition(card);
        return;
      }
      if (!backdrop.classList.contains("hidden")) {
        const curX = Number(card.dataset.dragX || 0);
        const curY = Number(card.dataset.dragY || 0);
        if (curX !== 0 || curY !== 0) {
          const bounds = computeDragBounds(card, curX, curY);
          const clampedX = Math.min(bounds.upperX, Math.max(bounds.lowerX, curX));
          const clampedY = Math.min(bounds.upperY, Math.max(bounds.lowerY, curY));
          applyModalOffset(card, clampedX, clampedY);
        }
      }
    });
  });
}

// Avvio iniziale: carica le impostazioni salvate sul server (con retry se il server sta finendo di avviarsi)
async function fetchSettingsWithRetry(retries = 5, delayMs = 400, forceRefresh = false) {
  const url = forceRefresh ? "/api/settings?force_refresh=1" : "/api/settings";
  for (let i = 0; i < retries; i++) {
    try {
      const r = await fetch(url, { cache: "no-store" });
      if (r.ok) return await r.json();
    } catch { }
    if (i < retries - 1) {
      await new Promise((res) => setTimeout(res, delayMs));
    }
  }
  return null;
}

async function initAtlas() {
  updateWeatherAtmosphere("", "");
  clearAiModelsUI("Sincronizzazione modelli in corso...");
  const imp = await fetchSettingsWithRetry(5, 400, true);
  if (imp) {
    if (imp.resolved) {
      window.NOME_UTENTE = imp.resolved.nome_utente || "";
      userNameRequired = Boolean(imp.resolved.nome_richiesto);
    }
    fastThinkingMode = imp.ragionamento_rapido !== false;
    updateThinkingModeUI();
    savedModeId = imp.modo_tema || "scuro";
    savedLayoutId = imp.layout || "classic";
    savedColorId = imp.colore || imp.tema || "holo-cyan";
    savedFontId = imp.font || "holo-hud";
    applyAppearance(savedLayoutId, savedColorId, savedFontId, savedModeId);
    loadWeather(imp.meteo || null);
    const hasAnyKey = Boolean(imp.resolved && imp.resolved.has_api_key);
    setAiControlsEnabled(hasAnyKey);
    const activeUid = (imp.resolved && imp.resolved.ai_uid)
      || (imp.ai_provider && imp.ai_model ? `${imp.ai_provider}::${imp.ai_model}` : "")
      || (imp.gemini_model ? `gemini::${imp.gemini_model}` : DEFAULT_AI_UID);
    const syncedCatalog = imp.resolved && imp.resolved.models_catalog ? imp.resolved.models_catalog : null;
    loadAiModels(activeUid, syncedCatalog, !syncedCatalog);
    updateOnlineIndicator(Boolean(imp.resolved && imp.resolved.ai_online));
    if (!hasAnyKey) {
      openSettingsModal("Configura almeno la chiave Google Gemini (o un altro provider) per iniziare.");
    }
  } else {
    setAiControlsEnabled(false);
    loadWeather();
    loadAiModels(DEFAULT_AI_UID, null, true);
    updateOnlineIndicator(false);
  }
  loadStats();
  loadMemory(true);
  fetchServerNotifications();
  setInterval(() => {
    loadStats();
    fetchServerNotifications();
  }, 4000);
  setInterval(() => loadWeather(), 600000);
}

initDraggableModals();
initAtlas();

if ("serviceWorker" in navigator && (location.protocol === "http:" || location.protocol === "https:")) {
  const isLocal = ["localhost", "127.0.0.1", "::1"].includes(location.hostname);
  if (isLocal) {
    navigator.serviceWorker.getRegistrations().then((regs) => {
      regs.forEach((reg) => reg.unregister());
    }).catch(() => {});
  } else {
    navigator.serviceWorker.register("/sw.js").catch(() => {});
  }
}
