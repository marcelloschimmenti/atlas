/**
 * ATLAS HUD Modal — Configurazione Chiavi API Cloud & AI Locale (Ollama / SLM)
 *
 * Ruolo del file:
 *   Fornisce il pannello unificato di configurazione dei motori AI supportati
 *   da ATLAS: provider cloud tramite chiavi API (Google Gemini `AIza`/`AQ`,
 *   Groq, OpenAI, Anthropic) e runtime AI locale 100% offline (Ollama,
 *   LM Studio, nodi Ollama in LAN via ATLAS Mesh/mDNS e modelli SLM on-device).
 *
 * Architettura e flusso dati:
 *   - All'apertura carica le impostazioni correnti con `getTransport().getSettings(false)`
 *     (che restituisce i segreti decifrati solo per questa vista locale) e
 *     avvia in parallelo la diagnosi `getLocalAiGuide()` + `detectNativeOsSlmStatus()`.
 *   - Valida in tempo reale il formato di ogni chiave API tramite `API_KEY_VALIDATORS`
 *     e `validateApiKeyValue`, aggiornando la casella di stato (`empty`/`valid`/`invalid`).
 *   - Permette la verifica puntuale dell'endpoint locale (`probeLocalAi`), la
 *     scansione mDNS dei nodi Ollama/Mesh in Wi-Fi e azioni desktop guidate
 *     (installa/avvia Ollama, pull modello chat ed embedding, download/rimozione SLM).
 *   - Al salvataggio invia chiavi e impostazioni locali tramite `saveSettings`,
 *     notifica `onSaved(imp)` per sincronizzare il selettore modelli dell'HUD e
 *     chiude la modale dopo un breve feedback visivo di conferma.
 *
 * Vincoli di sicurezza:
 *   - Gli input delle chiavi usano `type="password"` con toggle esplicito e
 *     `autoComplete="new-password"` per evitare il salvataggio involontario nei
 *     password manager o il suggerimento di credenziali non pertinenti.
 *   - Le chiavi API vengono persistite esclusivamente nel Vault cifrato locale
 *     (AES-256-GCM) gestito dal backend, mai in file `.env` o `localStorage`.
 *   - La scansione LAN/Mesh è confinata alla rete locale e protetta con PIN lato Rust.
 */

import { useCallback, useEffect, useState, type FormEvent } from "react";
import { API_KEY_VALIDATORS, validateApiKeyValue } from "../../core/constants";
import { detectNativeOsSlmStatus, type NativeSlmDeviceInfo } from "../../core/onDeviceSlm";
import { getTransport } from "../../core/transport";
import type {
  ApiKeyFieldId,
  ImpostazioniComplete,
  KeyValidationState,
  LocalAiGuide,
  LocalAiProbeResult,
  MeshLanDiscoveryCandidate,
  OpenRouterStatus,
} from "../../core/types";
import { DraggableModal } from "../components/DraggableModal";
import { ExtraAiKeysCard, SearxngConfigCard } from "../components/ExtraIntegrationCards";
import { IconKey } from "../icons";

// ============================================================================
// 1. Tipi Props & Icone Validazione
// ============================================================================

/**
 * Proprietà accettate dal componente `ApiKeysModal`.
 *
 * @property isOpen - Controlla apertura/chiusura e ricaricamento dello stato.
 * @property initialMessage - Eventuale avviso iniziale (es. errore mancata chiave
 *   proveniente da una chiamata AI) mostrato subito in evidenza rossa.
 * @property onClose - Callback invocata per chiudere la modale.
 * @property onSaved - Callback eseguita dopo il salvataggio riuscito per
 *   ricaricare impostazioni e catalogo modelli nell'HUD principale.
 */
export interface ApiKeysModalProps {
  isOpen: boolean;
  initialMessage?: string;
  onClose: () => void;
  onSaved: (imp: ImpostazioniComplete) => Promise<void> | void;
}

/**
 * Icona SVG a casella che riflette visivamente lo stato di validazione di un
 * campo chiave API o dell'endpoint AI locale.
 *
 * @param state - Stato corrente: `"empty"` (casella vuota), `"valid"` (spunta)
 *   oppure `"invalid"` (croce di errore).
 */
function KeyStatusBox({ state }: { state: KeyValidationState }) {
  if (state === "valid") {
    return (
      <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
        <rect x="3" y="3" width="18" height="18" rx="3.5" />
        <path d="m8.5 12.5 2.5 2.5 4.8-5.5" />
      </svg>
    );
  }
  if (state === "invalid") {
    return (
      <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
        <rect x="3" y="3" width="18" height="18" rx="3.5" />
        <path d="m9 9 6 6" />
        <path d="m15 9-6 6" />
      </svg>
    );
  }
  return (
    <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
      <rect x="3" y="3" width="18" height="18" rx="3.5" />
    </svg>
  );
}

// ============================================================================
// 2. Componente ApiKeysModal
// ============================================================================

/**
 * Renderizza la modale di gestione e validazione delle chiavi API cloud e dei
 * motori AI locali (Ollama, LM Studio, Mesh LAN mDNS e SLM on-device).
 *
 * Effetti collaterali:
 *   - Legge le impostazioni salvate e lo stato del runtime locale all'apertura.
 *   - Può avviare probe di rete locali, scansioni mDNS, installazione/avvio di
 *     Ollama e download/rimozione di modelli GGUF/embedding tramite IPC.
 *   - Scrive le nuove chiavi/impostazioni tramite `saveSettings`.
 */
export function ApiKeysModal({ isOpen, initialMessage = "", onClose, onSaved }: ApiKeysModalProps) {
  // Valori attualmente digitati nei campi chiave API cloud
  const [values, setValues] = useState<Record<ApiKeyFieldId, string>>({
    gemini_api_key: "",
    groq_api_key: "",
    openai_api_key: "",
    anthropic_api_key: "",
  });
  // Snapshot dell'ultimo stato persistito, usato per distinguere chiave già
  // salvata da chiave appena digitata ma non ancora confermata
  const [savedValues, setSavedValues] = useState<Record<ApiKeyFieldId, string>>({
    gemini_api_key: "",
    groq_api_key: "",
    openai_api_key: "",
    anthropic_api_key: "",
  });
  // Visibilità in chiaro (toggle occhio) per ciascun campo chiave
  const [visible, setVisible] = useState<Record<ApiKeyFieldId, boolean>>({
    gemini_api_key: false,
    groq_api_key: false,
    openai_api_key: false,
    anthropic_api_key: false,
  });
  // Configurazione provider AI locale (Ollama / LM Studio)
  const [localEnabled, setLocalEnabled] = useState(false);
  const [localUrl, setLocalUrl] = useState("http://localhost:11434");
  // Esito dell'ultimo probe HTTP verso l'endpoint locale / scansione mDNS
  const [probeBusy, setProbeBusy] = useState(false);
  const [probeResult, setProbeResult] = useState<LocalAiProbeResult | null>(null);
  // Guida multipiattaforma RAM-aware (modello consigliato, stato Ollama, Mesh, SLM)
  const [aiGuide, setAiGuide] = useState<LocalAiGuide | null>(null);
  // Stato nativo di eventuali SLM integrati nell'OS (es. mobile / Apple / Android)
  const [nativeSlmInfo, setNativeSlmInfo] = useState<NativeSlmDeviceInfo | null>(null);
  // Chiave identificativa dell'operazione Ollama/SLM in corso (es. "install", "pull")
  const [localOpBusy, setLocalOpBusy] = useState<string | null>(null);
  const [localOpFeedback, setLocalOpFeedback] = useState("");
  const [localOpError, setLocalOpError] = useState(false);
  // Candidati Ollama/Mesh scoperti sulla rete Wi-Fi tramite mDNS
  const [lanOllamaCandidates, setLanOllamaCandidates] = useState<MeshLanDiscoveryCandidate[]>([]);
  // Banner di stato globale del form (salvataggio/errori)
  const [statusMsg, setStatusMsg] = useState("");
  const [statusKind, setStatusKind] = useState<"none" | "info" | "ok" | "err">("none");
  const [saving, setSaving] = useState(false);
  // Stato dedicato all'accesso semplificato OpenRouter OAuth PKCE (Fase 42, v7.8.0+):
  // - `orAuthUrl`: conserva l'URL di autorizzazione corrente per mostrare il link manuale di fallback;
  // - `orAction`: distingue quale pulsante è occupato ("start" | "finish" | "disconnect") così da
  //   mostrare la sola etichetta coerente ("Apertura..." vs "Verifica...");
  // - `orMsg`/`orMsgKind`: espongono stato ed errori direttamente dentro la card (visibili senza scroll).
  const [orStatus, setOrStatus] = useState<OpenRouterStatus>({ connected: false, key_masked: "" });
  const [orCode, setOrCode] = useState("");
  const [orAuthUrl, setOrAuthUrl] = useState("");
  const [orAction, setOrAction] = useState<"" | "start" | "finish" | "disconnect">("");
  const [orMsg, setOrMsg] = useState("");
  const [orMsgKind, setOrMsgKind] = useState<"none" | "info" | "ok" | "err">("none");
  const [manualKeysOpen, setManualKeysOpen] = useState(false);
  const orBusy = orAction !== "";

  /**
   * Aggiorna in parallelo la diagnosi del runtime AI locale (backend) e lo
   * stato di eventuale SLM nativo del sistema operativo. Fallimenti non bloccanti
   * vengono assorbiti per non impedire la configurazione delle chiavi cloud.
   */
  const refreshLocalGuide = useCallback(async () => {
    try {
      const [guide, nativeSlm] = await Promise.all([
        getTransport().getLocalAiGuide(),
        detectNativeOsSlmStatus(),
      ]);
      setAiGuide(guide);
      setNativeSlmInfo(nativeSlm);
    } catch (err) {
      console.debug("[ATLAS ApiKeysModal] Diagnostica AI locale non disponibile:", err);
    }
  }, []);

  // All'apertura ripristina lo stato di visibilità (tutti i segreti mascherati),
  // pulisce i feedback transitori, aggiorna la guida AI locale e carica le
  // impostazioni dal backend. Il flag `active` previene setState su modale chiusa.
  useEffect(() => {
    if (!isOpen) return;
    setVisible({
      gemini_api_key: false,
      groq_api_key: false,
      openai_api_key: false,
      anthropic_api_key: false,
    });
    setProbeResult(null);
    setLocalOpFeedback("");
    setLocalOpError(false);
    setOrMsg("");
    setOrMsgKind("none");
    void refreshLocalGuide();
    if (initialMessage) {
      setStatusMsg(initialMessage);
      setStatusKind("err");
    } else {
      setStatusMsg("");
      setStatusKind("none");
    }

    let active = true;
    getTransport()
      .getSettings(false)
      .then((imp) => {
        if (!active) return;
        const next: Record<ApiKeyFieldId, string> = {
          gemini_api_key: (imp.gemini_api_key || "").trim(),
          groq_api_key: (imp.groq_api_key || "").trim(),
          openai_api_key: (imp.openai_api_key || "").trim(),
          anthropic_api_key: (imp.anthropic_api_key || "").trim(),
        };
        setValues(next);
        setSavedValues(next);
        // Apre automaticamente la sezione chiavi manuali se l'utente ne usa già almeno una.
        if (Object.values(next).some((v) => v.length > 0)) {
          setManualKeysOpen(true);
        }
        setLocalEnabled(Boolean(imp.local_ai_enabled));
        setLocalUrl((imp.local_ai_url || "http://localhost:11434").trim());
      })
      .catch(() => {
        if (active && !initialMessage) {
          setStatusMsg("Impossibile caricare le chiavi salvate dal server.");
          setStatusKind("err");
        }
      });
    getTransport()
      .openRouterStatus()
      .then((st) => {
        if (active) setOrStatus(st);
      })
      .catch(() => {});

    return () => {
      active = false;
    };
  }, [isOpen, initialMessage, refreshLocalGuide]);

  // Calcolo derivato della validazione sintattica di tutte le chiavi cloud
  const states = API_KEY_VALIDATORS.map((meta) => ({
    meta,
    state: validateApiKeyValue(meta, values[meta.key] || ""),
  }));
  const hasAnyFilled = states.some((s) => s.state !== "empty");
  const hasAnyInvalid = states.some((s) => s.state === "invalid");
  // Accetta esclusivamente endpoint HTTP/HTTPS validi per evitare schemi impropri
  const localUrlValid = /^https?:\/\/.+/.test(localUrl.trim());
  // Permette di salvare anche senza chiavi/URL locale se esiste almeno un nodo Mesh attivo
  const hasMeshModels = Boolean(aiGuide?.mesh_nodes.some((n) => n.ok && n.models.length > 0));
  const canSave = (hasAnyFilled || (localEnabled && localUrlValid) || hasMeshModels) && !hasAnyInvalid && !saving;

  /**
   * Esegue un test di raggiungibilità dell'endpoint AI locale (Ollama o
   * LM Studio), elencando i modelli chat ed embedding RAG rilevati.
   */
  const handleProbeLocalAi = async () => {
    setProbeBusy(true);
    try {
      const res = await getTransport().probeLocalAi(localUrl.trim() || null);
      setProbeResult(res);
      await refreshLocalGuide();
    } catch (err) {
      setProbeResult({
        ok: false,
        endpoint: localUrl.trim() || "http://localhost:11434",
        backend_kind: "error",
        models: [],
        embedding_models: [],
        message: err instanceof Error ? err.message : "Errore verifica runtime AI locale.",
      });
    } finally {
      setProbeBusy(false);
    }
  };

  /**
   * Wrapper uniforme per eseguire azioni asincrone su Ollama o modelli SLM
   * (installazione, avvio server, pull modelli chat/embedding, rimozione).
   *
   * @param opKey - Identificativo univoco dell'operazione (es. `"install"`, `"start"`, `"pull"`).
   * @param fn - Azione IPC asincrona che restituisce `{ ok, message }`.
   */
  const runLocalAction = async (
    opKey: string,
    fn: () => Promise<{ ok: boolean; message: string }>,
  ) => {
    setLocalOpBusy(opKey);
    setLocalOpFeedback("");
    setLocalOpError(false);
    try {
      const res = await fn();
      setLocalOpFeedback(res.message);
      setLocalOpError(!res.ok);
      // Dopo un avvio o pull riuscito abilita automaticamente il flag AI locale
      // così che l'utente non debba ricordare di spuntarlo manualmente.
      if (res.ok && (opKey === "start" || opKey === "pull")) {
        setLocalEnabled(true);
      }
      await refreshLocalGuide();
    } catch (err) {
      setLocalOpFeedback(err instanceof Error ? err.message : "Operazione Ollama non riuscita.");
      setLocalOpError(true);
    } finally {
      setLocalOpBusy(null);
    }
  };

  /**
   * Gestisce il salvataggio atomico di chiavi API cloud e impostazioni locali.
   * Normalizza gli spazi accidentali (`trim`), applica l'URL di default Ollama
   * se vuoto e richiama `onSaved` per aggiornare subito il catalogo modelli.
   */
  const handleSubmit = async (e: FormEvent) => {
    e.preventDefault();
    if (!canSave) return;
    setSaving(true);
    setStatusMsg("Salvataggio chiavi / AI locale e aggiornamento modelli in corso...");
    setStatusKind("info");
    try {
      const keyValues = {
        gemini_api_key: values.gemini_api_key.trim(),
        groq_api_key: values.groq_api_key.trim(),
        openai_api_key: values.openai_api_key.trim(),
        anthropic_api_key: values.anthropic_api_key.trim(),
      };
      const payload = {
        ...keyValues,
        local_ai_enabled: localEnabled,
        local_ai_url: localUrl.trim() || "http://localhost:11434",
      };
      const imp = await getTransport().saveSettings(payload);
      setSavedValues(keyValues);
      await onSaved(imp);
      setStatusMsg("✓ Provider e modelli aggiornati");
      setStatusKind("ok");
      // Breve ritardo per consentire la lettura della conferma prima di chiudere
      setTimeout(() => onClose(), 550);
    } catch {
      setStatusMsg("Errore durante il salvataggio della configurazione AI.");
      setStatusKind("err");
    } finally {
      setSaving(false);
    }
  };

  // Link diretti alle console gratuite/ufficiali per la modalità manuale avanzata.
  const portalUrls: Record<ApiKeyFieldId, string> = {
    gemini_api_key: "https://aistudio.google.com/apikey",
    groq_api_key: "https://console.groq.com/keys",
    openai_api_key: "https://platform.openai.com/api-keys",
    anthropic_api_key: "https://console.anthropic.com/settings/keys",
  };

  /**
   * Apre un URL esterno tramite la catena nativa del trasporto attivo:
   * su Desktop usa il comando Tauri `open_external_url` (Win32 `ShellExecuteW` su Windows,
   * evitando il blocco di `window.open` imposto da WebView2 dopo una chiamata asincrona);
   * su Android delega all'Intent di sistema; sul browser puro usa `window.open`.
   */
  const openExternal = async (url: string) => {
    const tr = getTransport();
    if (tr.openExternalUrl) {
      await tr.openExternalUrl(url);
      return;
    }
    const ab = (window as unknown as { AtlasAndroid?: { openExternalUrl?: (u: string) => boolean } }).AtlasAndroid;
    if (ab?.openExternalUrl) {
      ab.openExternalUrl(url);
    } else {
      window.open(url, "_blank", "noopener,noreferrer");
    }
  };

  /**
   * Mostra un messaggio di stato sia dentro la card `#openrouter-oauth-card` (visibile
   * immediatamente sopra la piega) sia nel banner riepilogativo in fondo alla modale.
   */
  const setOpenRouterFeedback = (msg: string, kind: "info" | "ok" | "err") => {
    setOrMsg(msg);
    setOrMsgKind(kind);
    setStatusMsg(msg);
    setStatusKind(kind);
  };

  /** Avvia il login OAuth 2.0 PKCE S256 su OpenRouter (1 clic, gratuito, zero Client Secret). */
  const handleStartOpenRouter = async () => {
    setOrAction("start");
    try {
      const start = await getTransport().openRouterStartOAuth("http://127.0.0.1:47821/");
      setOrAuthUrl(start.auth_url);
      await openExternal(start.auth_url);
      setOpenRouterFeedback(
        "Accedi nel browser a OpenRouter (anche con Google), autorizza e incolla qui sotto l'URL di ritorno o il codice.",
        "info",
      );
    } catch (err) {
      setOpenRouterFeedback(err instanceof Error ? err.message : String(err), "err");
    } finally {
      setOrAction("");
    }
  };

  /** Completa lo scambio OAuth PKCE OpenRouter salvando la chiave cifrata nel Vault. */
  const handleFinishOpenRouter = async () => {
    if (!orCode.trim()) {
      setOpenRouterFeedback("Incolla prima l'URL di ritorno o il codice '?code=...' di OpenRouter.", "err");
      return;
    }
    setOrAction("finish");
    setOpenRouterFeedback("Scambio codice OAuth con OpenRouter in corso...", "info");
    try {
      const st = await getTransport().openRouterFinishOAuth(orCode.trim());
      setOrStatus(st);
      setOrCode("");
      setOrAuthUrl("");
      const imp = await getTransport().getSettings(false);
      await onSaved(imp);
      setOpenRouterFeedback(`✓ OpenRouter collegato (${st.key_masked}): modelli gratuiti :free disponibili!`, "ok");
    } catch (err) {
      setOpenRouterFeedback(err instanceof Error ? err.message : String(err), "err");
    } finally {
      setOrAction("");
    }
  };

  /** Disconnette OpenRouter rimuovendo la chiave dal Vault locale. */
  const handleDisconnectOpenRouter = async () => {
    setOrAction("disconnect");
    try {
      const st = await getTransport().openRouterDisconnect();
      setOrStatus(st);
      const imp = await getTransport().getSettings(false);
      await onSaved(imp);
      setOpenRouterFeedback("OpenRouter disconnesso dal Vault locale.", "info");
    } catch (err) {
      setOpenRouterFeedback(err instanceof Error ? err.message : String(err), "err");
    } finally {
      setOrAction("");
    }
  };

  /** Incolla dagli appunti di sistema (con fallback Android) direttamente nel campo chiave. */
  const handlePasteKey = async (keyId: ApiKeyFieldId) => {
    try {
      const ab = (window as unknown as { AtlasAndroid?: { readClipboard?: () => string } }).AtlasAndroid;
      const text = ab?.readClipboard ? ab.readClipboard() : await navigator.clipboard.readText();
      if (text?.trim()) {
        setValues((prev) => ({ ...prev, [keyId]: text.trim() }));
        setStatusMsg("Chiave incollata dagli appunti: premi Salva per confermare.");
        setStatusKind("info");
      }
    } catch {
      setStatusMsg("Consenti accesso agli appunti o incolla manualmente nel campo.");
      setStatusKind("err");
    }
  };

  return (
    <DraggableModal
      id="settings-modal"
      isOpen={isOpen}
      onClose={onClose}
      title={
        <span className="card-title-ico">
          <IconKey />
          ACCESSO AI &amp; CHIAVI ATLAS
        </span>
      }
    >
      <form className="settings-form" id="settings-form" autoComplete="off" onSubmit={handleSubmit}>
        <small className="settings-hint" style={{ marginBottom: 4 }}>
          Basta collegare <strong>1 solo servizio</strong> qui sotto (OpenRouter gratuito, AI locale oppure una chiave API manuale).
        </small>

        {/* Card 1 (Fase 42, v7.8.0): Accesso 1-clic OpenRouter OAuth PKCE S256 (modelli gratuiti :free) */}
        <div className="settings-field local-ai-card" id="openrouter-oauth-card">
          <label>
            <span className="key-label-main">
              <span className={`key-status-ico ${orStatus.connected ? "valid" : "empty"}`} aria-hidden="true">
                <KeyStatusBox state={orStatus.connected ? "valid" : "empty"} />
              </span>
              <span>OpenRouter (Accedi in 1 clic)</span>
            </span>
            <span className="key-badge optional">Consigliata · Gratis</span>
          </label>
          <small className="settings-hint">
            Accedi col browser (anche con Google) senza copiare chiavi API: sblocca decine di modelli gratuiti (<code>:free</code>) e multi-provider nel Vault locale.
          </small>
          {orStatus.connected ? (
            <div className="smarthome-rename-actions" style={{ marginTop: 6 }}>
              <span className="onboarding-pill is-ok">Connesso ({orStatus.key_masked})</span>
              <button
                type="button"
                className="small-btn"
                disabled={orBusy}
                onClick={() => void handleDisconnectOpenRouter()}
              >
                Disconnetti
              </button>
            </div>
          ) : (
            <div className="smarthome-form-row" style={{ marginTop: 6 }}>
              <button
                type="button"
                className="small-btn primary-mini"
                disabled={orBusy}
                onClick={() => void handleStartOpenRouter()}
              >
                {orAction === "start" ? "Apertura..." : "Accedi con OpenRouter ↗"}
              </button>
              <input
                type="text"
                className="storage-input"
                placeholder="Incolla URL ritorno / codice"
                value={orCode}
                onChange={(e) => setOrCode(e.target.value)}
                spellCheck={false}
              />
              <button
                type="button"
                className="small-btn"
                disabled={orBusy || !orCode.trim()}
                onClick={() => void handleFinishOpenRouter()}
              >
                {orAction === "finish" ? "Verifica..." : "Completa Accesso"}
              </button>
            </div>
          )}
          {/* Link manuale di fallback: utile se il browser di sistema non è configurato o blocca l'apertura automatica */}
          {!orStatus.connected && orAuthUrl && (
            <small className="settings-hint">
              Se il browser non si apre automaticamente, apri questo link:{" "}
              <a
                href={orAuthUrl}
                target="_blank"
                rel="noopener noreferrer"
                onClick={(e) => {
                  e.preventDefault();
                  void openExternal(orAuthUrl);
                }}
              >
                openrouter.ai/auth ↗
              </a>
            </small>
          )}
          {/* Banner feedback inline dentro la card: evita che errori/esiti restino fuori schermo in fondo al form */}
          {orMsgKind !== "none" && orMsg && (
            <div
              className={`settings-status${orMsgKind === "ok" ? " ok" : orMsgKind === "err" ? " err" : ""}`}
              style={{ marginTop: 6 }}
              aria-live="polite"
            >
              {orMsg}
            </div>
          )}
        </div>

        {/* Sezione richiudibile chiavi API manuali (utenti esperti) */}
        <div className="settings-field">
          <button
            type="button"
            className="small-btn"
            aria-expanded={manualKeysOpen}
            onClick={() => setManualKeysOpen((v) => !v)}
          >
            {manualKeysOpen ? "▾" : "▸"} Chiavi API Manuali (utenti esperti · Gemini, Groq, OpenAI, Anthropic)
          </button>
        </div>

        {/* Elenco dinamico dei campi chiavi API cloud con validazione live */}
        {manualKeysOpen && states.map(({ meta, state }) => {
          const val = values[meta.key] || "";
          const trimmed = val.trim();
          const isVis = visible[meta.key];
          // Distingue il testo guida tra formato errato, chiave già salvata su
          // disco/Vault e nuova chiave sintatticamente valida in bozza.
          let hintText = meta.defaultHint;
          if (state === "invalid") {
            hintText = meta.invalidHint;
          } else if (state === "valid") {
            hintText = trimmed === savedValues[meta.key] ? "✓ Configurata e salvata" : "✓ Formato chiave valido";
          }

          return (
            <div className="settings-field" key={meta.key}>
              <label htmlFor={`input-${meta.key}`}>
                <span className="key-label-main">
                  <span className={`key-status-ico ${state}`} aria-hidden="true">
                    <KeyStatusBox state={state} />
                  </span>
                  <span>{meta.label}</span>
                </span>
                <span className={`key-badge ${meta.required ? "required" : "optional"}`}>{meta.badgeText}</span>
              </label>

              <div className="settings-input-row">
                <input
                  id={`input-${meta.key}`}
                  type={isVis ? "text" : "password"}
                  className={state === "valid" ? "key-valid" : state === "invalid" ? "key-invalid" : ""}
                  placeholder={meta.placeholder}
                  value={val}
                  onChange={(e) => setValues((prev) => ({ ...prev, [meta.key]: e.target.value }))}
                  autoComplete="new-password"
                  spellCheck={false}
                />
                <button
                  type="button"
                  className="small-btn key-toggle-btn"
                  title="Incolla chiave dagli appunti"
                  onClick={() => void handlePasteKey(meta.key)}
                >
                  Incolla
                </button>
                <button
                  type="button"
                  className="small-btn key-toggle-btn"
                  title={`Apri portale ufficiale ${meta.label}`}
                  onClick={() => openExternal(portalUrls[meta.key])}
                >
                  ↗
                </button>
                <button
                  type="button"
                  className={`small-btn key-toggle-btn${isVis ? " active" : ""}`}
                  title="Mostra o nascondi chiave"
                  aria-label={`Mostra o nascondi chiave ${meta.label}`}
                  onClick={() => setVisible((prev) => ({ ...prev, [meta.key]: !prev[meta.key] }))}
                >
                  <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                    <path d="M2 12s3-7 10-7 10 7 10 7-3 7-10 7-10-7-10-7Z" />
                    <circle cx="12" cy="12" r="3" />
                  </svg>
                </button>
              </div>
              <small className={`settings-hint${state === "invalid" ? " err" : ""}`}>{hintText}</small>
            </div>
          );
        })}

        {manualKeysOpen && <ExtraAiKeysCard />}

        {/* Card dedicata al provider AI locale (Ollama / LM Studio / Mesh mDNS / SLM) */}
        <div className="settings-field local-ai-card">
          <label htmlFor="input-local-ai-url">
            <span className="key-label-main">
              <span className={`key-status-ico ${localEnabled && localUrlValid ? "valid" : "empty"}`} aria-hidden="true">
                <KeyStatusBox state={localEnabled && localUrlValid ? "valid" : "empty"} />
              </span>
              <span>AI Locale (Ollama / LM Studio)</span>
            </span>
            <span className="key-badge optional">Offline 100%</span>
          </label>

          <label className="studio-check-label local-ai-toggle">
            <input
              type="checkbox"
              checked={localEnabled}
              onChange={(e) => setLocalEnabled(e.target.checked)}
            />
            <span>Abilita provider AI locale senza chiavi cloud</span>
          </label>

          <div className="settings-input-row">
            <input
              id="input-local-ai-url"
              type="url"
              className={localEnabled ? (localUrlValid ? "key-valid" : "key-invalid") : ""}
              placeholder="http://localhost:11434 oppure http://127.0.0.1:1234"
              value={localUrl}
              onChange={(e) => setLocalUrl(e.target.value)}
              spellCheck={false}
            />
            <button
              type="button"
              className="small-btn key-toggle-btn"
              disabled={probeBusy || !localUrlValid}
              onClick={() => void handleProbeLocalAi()}
            >
              {probeBusy ? "Verifica..." : "Verifica Connessione"}
            </button>
            <button
              type="button"
              className="small-btn key-toggle-btn"
              disabled={probeBusy}
              onClick={async () => {
                // Scansione mDNS sulla Wi-Fi locale: filtra solo nodi compatibili
                // Ollama LAN o peer ATLAS Mesh che espongono modelli AI.
                setProbeBusy(true);
                setLocalOpError(false);
                try {
                  const found = await getTransport().discoverMeshLanCandidates();
                  const ollamaOnly = found.filter((c) => c.kind === "ollama_lan" || c.kind === "atlas_mesh");
                  setLanOllamaCandidates(ollamaOnly);
                  setLocalOpFeedback(
                    ollamaOnly.length > 0
                      ? `Individuati ${ollamaOnly.length} nodi AI in rete Wi-Fi.`
                      : "Nessun nodo Ollama/Mesh rilevato via mDNS sulla Wi-Fi corrente.",
                  );
                } catch (err) {
                  setLocalOpError(true);
                  setLocalOpFeedback(err instanceof Error ? err.message : "Errore scansione Wi-Fi mDNS.");
                } finally {
                  setProbeBusy(false);
                }
              }}
            >
              Cerca Wi-Fi (mDNS)
            </button>
          </div>
          {/* Lista candidati scoperti in LAN: un clic popola l'URL e attiva il locale */}
          {lanOllamaCandidates.length > 0 && (
            <div className="mesh-mdns-list">
              {lanOllamaCandidates.map((cand) => (
                <div key={`${cand.kind}-${cand.endpoint_url}`} className="device-app-row">
                  <div className="device-app-info">
                    <span className="device-app-name">{cand.name}</span>
                    <span className="device-app-cat">{cand.endpoint_url}</span>
                  </div>
                  <button
                    type="button"
                    className="small-btn primary-mini"
                    onClick={() => {
                      setLocalEnabled(true);
                      setLocalUrl(cand.endpoint_url);
                    }}
                  >
                    Usa URL
                  </button>
                </div>
              ))}
            </div>
          )}
          <small className={`settings-hint${localEnabled && !localUrlValid ? " err" : ""}`}>
            Compatibile con Ollama (`11434`) e LM Studio (`1234/v1`). Usato anche come fallback offline automatico.
          </small>

          {probeResult && (
            <div className={`settings-status ${probeResult.ok ? "ok" : "err"}`}>
              <div>{probeResult.message}</div>
              {probeResult.models.length > 0 && (
                <div className="local-ai-probe-meta">
                  Modelli chat: {probeResult.models.map((m) => m.id).slice(0, 5).join(", ")}
                </div>
              )}
              {probeResult.embedding_models.length > 0 && (
                <div className="local-ai-probe-meta">
                  Embedding RAG: {probeResult.embedding_models.join(", ")}
                </div>
              )}
            </div>
          )}

          {/* Guida intelligente RAM-aware per Ollama desktop, nodi Mesh e SLM on-device */}
          {aiGuide && (
            <div className="local-ai-guide-box">
              <div className="local-ai-guide-head">
                <strong>Gestione Multipiattaforma Ollama & SLM</strong>
                <span className="local-ai-ram-pill">
                  {`${aiGuide.ram_total_gb.toFixed(1)} GB RAM · ${aiGuide.ram_tier_label}`}
                </span>
              </div>

              <div className="local-ai-probe-meta">
                Consigliato per questo dispositivo:{" "}
                <strong>{aiGuide.recommended_label}</strong> (<code>{aiGuide.recommended_model}</code> +{" "}
                <code>{aiGuide.recommended_embed_model}</code>). {aiGuide.recommendation_notes}
              </div>

              {/* Controlli diretti disponibili solo su desktop (installazione, avvio e pull modelli) */}
              {aiGuide.is_desktop && (
                <div className="local-ai-actions-row">
                  {!aiGuide.ollama_binary_installed && (
                    <button
                      type="button"
                      className="small-btn"
                      disabled={localOpBusy !== null}
                      onClick={() => void runLocalAction("install", () => getTransport().installLocalOllama())}
                    >
                      {localOpBusy === "install" ? "Installazione..." : "Installa Ollama"}
                    </button>
                  )}
                  {aiGuide.ollama_binary_installed && !aiGuide.server_running && (
                    <button
                      type="button"
                      className="small-btn"
                      disabled={localOpBusy !== null}
                      onClick={() => void runLocalAction("start", () => getTransport().startLocalOllama())}
                    >
                      {localOpBusy === "start" ? "Avvio..." : "Avvia Ollama"}
                    </button>
                  )}
                  {aiGuide.server_running && (
                    <button
                      type="button"
                      className="small-btn"
                      disabled={localOpBusy !== null}
                      onClick={() =>
                        void runLocalAction("pull", () =>
                          getTransport().pullLocalOllamaModel(aiGuide.recommended_model),
                        )
                      }
                    >
                      {localOpBusy === "pull"
                        ? `Download ${aiGuide.recommended_model}...`
                        : `Scarica ${aiGuide.recommended_model}`}
                    </button>
                  )}
                  {aiGuide.server_running &&
                    !aiGuide.installed_embedding_models.some((e) =>
                      e.startsWith(aiGuide.recommended_embed_model),
                    ) && (
                      <button
                        type="button"
                        className="small-btn"
                        disabled={localOpBusy !== null}
                        onClick={() =>
                          void runLocalAction("pull-emb", () =>
                            getTransport().pullLocalOllamaModel(aiGuide.recommended_embed_model),
                          )
                        }
                      >
                        {localOpBusy === "pull-emb"
                          ? "Download..."
                          : `Scarica ${aiGuide.recommended_embed_model}`}
                      </button>
                    )}
                </div>
              )}

              {aiGuide.mesh_nodes.length > 0 && (
                <div className="local-ai-subblock">
                  <div className="local-ai-subblock-title">Nodi Ollama ATLAS Mesh (LAN protetta con PIN)</div>
                  {aiGuide.mesh_nodes.map((node) => (
                    <div key={node.peer_id} className="local-ai-probe-meta">
                      <strong>{node.peer_name}</strong>: {node.ok ? `${node.models.length} modelli disponibili` : node.message}
                    </div>
                  ))}
                </div>
              )}

              {/* Sezione SLM 100% on-device: privilegia il backend nativo OS se supportato */}
              <div className="local-ai-subblock">
                <div className="local-ai-subblock-title">
                  SLM 100% On-Device Offline ({nativeSlmInfo?.supported ? nativeSlmInfo.backend : aiGuide.slm_status.backend})
                </div>
                <div className="local-ai-probe-meta">{aiGuide.slm_status.status_message}</div>
                {aiGuide.slm_status.eligible_for_slm && aiGuide.slm_status.catalog.length > 0 && (
                  <div className="local-ai-slm-list">
                    {aiGuide.slm_status.catalog.map((item) => (
                      <div key={item.id} className="local-ai-slm-row">
                        <div>
                          <strong>{item.name}</strong>
                          <small>{` · ~${item.size_mb} MB`}</small>
                        </div>
                        {item.downloaded ? (
                          <button
                            type="button"
                            className="small-btn"
                            disabled={localOpBusy !== null}
                            onClick={() =>
                              void runLocalAction(`del-${item.id}`, () =>
                                getTransport().deleteOnDeviceSlmModel(item.id),
                              )
                            }
                          >
                            Rimuovi
                          </button>
                        ) : (
                          <button
                            type="button"
                            className="small-btn"
                            disabled={localOpBusy !== null}
                            onClick={() =>
                              void runLocalAction(`dl-${item.id}`, () =>
                                getTransport().downloadOnDeviceSlmModel(item.id),
                              )
                            }
                          >
                            {localOpBusy === `dl-${item.id}` ? "Scarico..." : "Scarica Q4_K_M"}
                          </button>
                        )}
                      </div>
                    ))}
                  </div>
                )}
              </div>

              {localOpFeedback && (
                <div className={`settings-status ${localOpError ? "err" : "ok"}`}>
                  {localOpFeedback}
                </div>
              )}
            </div>
          )}
        </div>

        <SearxngConfigCard />

        {statusKind !== "none" && statusMsg && (
          <div
            className={`settings-status${statusKind === "ok" ? " ok" : statusKind === "err" ? " err" : ""}`}
            id="settings-status"
            aria-live="polite"
          >
            {statusMsg}
          </div>
        )}

        <div className="customizer-footer settings-footer">
          <button type="button" className="ctrl-btn" id="btn-cancel-settings" onClick={onClose}>
            Annulla
          </button>
          <button type="submit" className="ctrl-btn primary" id="btn-save-settings" disabled={!canSave}>
            ✓ Salva
          </button>
        </div>
      </form>
    </DraggableModal>
  );
}
