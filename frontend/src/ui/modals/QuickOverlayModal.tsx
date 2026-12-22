/**
 * ATLAS HUD Modal — Overlay Rapido Spotlight (`Ctrl+K` / Scorciatoia Globale / Tile Android)
 *
 * Ruolo del file:
 *   Fornisce il pannello di richiamo istantaneo in stile Spotlight per inviare
 *   comandi testuali o vocali ad ATLAS, cercare e lanciare applicazioni rilevate
 *   sul dispositivo, sfruttare gli appunti presenti nella clipboard di sistema o
 *   aprire in un clic le viste Briefing, Meteo, Agenda, Studio e Attività.
 *
 * Architettura e flusso dati:
 *   - All'apertura legge in modo asincrono la clipboard tramite
 *     `getTransport().readClipboard()` (mostrando suggerimenti solo se il testo
 *     contiene almeno 6 caratteri, troncato a 260 caratteri per anteprima),
 *     carica la cronologia degli ultimi comandi (`loadRecentCommands()`), porta
 *     il focus sull'input dopo 40 ms e aggancia il listener globale `Escape`.
 *   - Filtra in tempo reale `installedApps` via `useMemo` mostrando fino a 4
 *     corrispondenze per nome o ID.
 *   - La dettatura vocale supporta in modo trasparente sia il bridge nativo
 *     Android (`window.AtlasAndroid.startVoiceRecognition`) sia la Web Speech
 *     API standard (`SpeechRecognition` / `webkitSpeechRecognition`).
 *
 * Vincoli e sicurezza:
 *   - Non persiste automaticamente il contenuto della clipboard: viene letto
 *     solo in memoria temporanea per l'anteprima e inviato all'AI soltanto su
 *     clic esplicito dell'utente.
 *   - Gli invii sono inibiti quando `aiControlsEnabled` è falso o durante uno
 *     streaming già in corso.
 */

import { useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { loadRecentCommands } from "../../core/streamingTts";
import { getTransport } from "../../core/transport";
import type { InstalledApp, LaunchAppResponse, ProactiveAlert } from "../../core/types";
import { IconMic, IconSparkles } from "../icons";

// ============================================================================
// 1. Tipi Props & Scorciatoie Rapide Predefinite
// ============================================================================

/**
 * Proprietà accettate dal componente `QuickOverlayModal`.
 *
 * @property isOpen - Controlla la visibilità dell'overlay Spotlight.
 * @property sourceLabel - Etichetta opzionale della sorgente di invocazione
 *   (es. `"Ctrl+K"`, `"Tray"`, `"Tile Android"`).
 * @property aiControlsEnabled - Abilita input testuale, microfono e azioni AI
 *   (false se nessun provider risulta ancora configurato).
 * @property isStreaming - Blocca nuovi invii mentre è attiva una risposta in streaming.
 * @property installedApps - Elenco applicazioni/utilità rilevate dal backend per
 *   la ricerca e il lancio rapido.
 * @property topAlert - Eventuale avviso proattivo prioritario da mostrare in cima.
 * @property onClose - Callback per chiudere l'overlay.
 * @property onSendPrompt - Inoltra il prompt selezionato/digitato alla chat principale.
 * @property onLaunchApp - Richiede al backend l'avvio dell'applicazione indicata.
 * @property onOpenPlugin - Apre direttamente il pannello di un plugin per ID.
 */
export interface QuickOverlayModalProps {
  isOpen: boolean;
  sourceLabel?: string;
  aiControlsEnabled: boolean;
  isStreaming: boolean;
  installedApps: InstalledApp[];
  topAlert?: ProactiveAlert | null;
  onClose: () => void;
  onSendPrompt: (prompt: string) => void;
  onLaunchApp: (query: string) => Promise<LaunchAppResponse>;
  onOpenPlugin: (pluginId: string) => void;
}

/**
 * Set di comandi rapidi predefiniti mostrati come pillole sempre accessibili
 * nella parte inferiore dell'overlay.
 */
const QUICK_PROMPTS = [
  { label: "Briefing oggi", prompt: "Dammi un briefing completo della giornata tra meteo, impegni e attività." },
  { label: "Meteo ora", prompt: "Che tempo fa oggi nella mia località?" },
  { label: "Agenda & Attività", prompt: "Mostrami gli impegni in calendario e le attività aperte di oggi." },
  { label: "Stato sistema", prompt: "Mostrami lo stato attuale del dispositivo e delle risorse." },
];

// ============================================================================
// 2. Componente QuickOverlayModal
// ============================================================================

/**
 * Pannello rapido Spotlight richiamabile via scorciatoia globale, `Ctrl+K`,
 * System Tray o Tile Android.
 *
 * Effetti collaterali:
 *   - Legge la clipboard di sistema all'apertura (solo anteprima in memoria).
 *   - Aggancia e rimuove il listener tastiera globale per il tasto `Escape`.
 *   - Può avviare la dettatura vocale nativa Android o Web Speech API.
 */
export function QuickOverlayModal({
  isOpen,
  sourceLabel = "",
  aiControlsEnabled,
  isStreaming,
  installedApps,
  topAlert,
  onClose,
  onSendPrompt,
  onLaunchApp,
  onOpenPlugin,
}: QuickOverlayModalProps) {
  // Testo digitato nella barra Spotlight (usato sia per prompt che filtro app)
  const [query, setQuery] = useState("");
  // Stato attivo della registrazione/dettatura vocale
  const [listening, setListening] = useState(false);
  // Messaggio transitorio di stato (es. avvio app o errori microfono)
  const [feedback, setFeedback] = useState("");
  // Anteprima troncata degli appunti trovati nella clipboard (vuota se < 6 char)
  const [clipboardSnippet, setClipboardSnippet] = useState("");
  // Cronologia dei comandi recenti inviati ad ATLAS
  const [recentCommands, setRecentCommands] = useState<string[]>([]);
  // Riferimento DOM per posizionare automaticamente il focus all'apertura
  const inputRef = useRef<HTMLInputElement | null>(null);

  // Ciclo di inizializzazione ad ogni apertura dell'overlay: reset feedback,
  // caricamento comandi recenti, lettura asincrona clipboard, autofocus ritardato
  // (per attendere il mount/animazione) e listener tastiera `Escape`.
  useEffect(() => {
    if (!isOpen) return;
    setFeedback("");
    setRecentCommands(loadRecentCommands());
    let active = true;
    // Su Android legge prima dalla Clipboard nativa per evitare blocchi WebView.
    const androidBridge = (window as unknown as { AtlasAndroid?: { readClipboard?: () => string } }).AtlasAndroid;
    if (androidBridge?.readClipboard) {
      try {
        const txt = (androidBridge.readClipboard() || "").trim();
        setClipboardSnippet(txt.length >= 6 ? txt.slice(0, 260) : "");
      } catch {
        setClipboardSnippet("");
      }
    } else {
      void getTransport()
        .readClipboard()
        .then((res) => {
          if (!active) return;
          const txt = (res?.text || "").trim();
          // Mostra il blocco suggerimenti solo per testi significativi (>= 6 char),
          // limitando lo snippet a 260 caratteri per mantenere compatto l'overlay.
          setClipboardSnippet(txt.length >= 6 ? txt.slice(0, 260) : "");
        })
        .catch(() => {
          if (active) setClipboardSnippet("");
        });
    }
    const timer = window.setTimeout(() => {
      inputRef.current?.focus();
    }, 40);
    const onKeyDown = (ev: KeyboardEvent) => {
      if (ev.key === "Escape") {
        ev.preventDefault();
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => {
      active = false;
      window.clearTimeout(timer);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [isOpen, onClose]);

  // Filtro case-insensitive delle app installate (max 4 risultati per mantenere
  // l'overlay compatto e immediato da navigare).
  const matchingApps = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q || installedApps.length === 0) return [];
    return installedApps
      .filter((a) => a.name.toLowerCase().includes(q) || a.id.toLowerCase().includes(q))
      .slice(0, 4);
  }, [query, installedApps]);

  if (!isOpen) return null;

  /**
   * Normalizza e invia un prompt alla chat principale chiudendo prima l'overlay.
   * Ignora l'invio se vuoto, se l'AI non è configurata o se è in corso uno stream.
   */
  const submitPrompt = (text: string) => {
    const clean = text.trim();
    if (!clean || !aiControlsEnabled || isStreaming) return;
    setQuery("");
    onClose();
    onSendPrompt(clean);
  };

  /**
   * Handler di submit del form Spotlight: instrada il testo digitato a `submitPrompt`.
   */
  const handleSubmit = (e: FormEvent) => {
    e.preventDefault();
    submitPrompt(query);
  };

  /**
   * Avvia la dettatura vocale multipiattaforma in italiano:
   *   1. Su Android usa il bridge nativo `AtlasAndroid.startVoiceRecognition()`
   *      esponendo le callback globali di esito/errore attese dalla WebView.
   *   2. Altrove ricade su `SpeechRecognition` / `webkitSpeechRecognition`.
   */
  const handleVoice = () => {
    if (!aiControlsEnabled) return;
    const win = window as unknown as {
      AtlasAndroid?: { startVoiceRecognition?: () => boolean };
      __atlasAndroidVoiceResult?: (text: string) => void;
      __atlasAndroidVoiceError?: (msg?: string) => void;
      SpeechRecognition?: new () => any;
      webkitSpeechRecognition?: new () => any;
    };
    // Ramo nativo Android WebView
    if (typeof win.AtlasAndroid?.startVoiceRecognition === "function") {
      win.__atlasAndroidVoiceResult = (txt: string) => {
        setListening(false);
        const clean = String(txt || "").trim();
        if (clean) submitPrompt(clean);
      };
      win.__atlasAndroidVoiceError = (msg?: string) => {
        setListening(false);
        setFeedback(msg || "Microfono non disponibile.");
      };
      setListening(true);
      win.AtlasAndroid.startVoiceRecognition();
      return;
    }
    // Ramo standard Web Speech API (Desktop / Browser compatibili)
    const SpeechRec = win.SpeechRecognition || win.webkitSpeechRecognition;
    if (!SpeechRec) {
      setFeedback("Dettatura vocale non supportata in questo browser.");
      return;
    }
    const rec = new SpeechRec();
    rec.lang = "it-IT";
    rec.interimResults = false;
    setListening(true);
    rec.onresult = (ev: any) => {
      setListening(false);
      const transcript = ev?.results?.[0]?.[0]?.transcript || "";
      if (transcript.trim()) submitPrompt(transcript);
    };
    rec.onerror = () => {
      setListening(false);
      setFeedback("Microfono non disponibile.");
    };
    rec.onend = () => setListening(false);
    rec.start();
  };

  /**
   * Avvia un'applicazione rilevata sul dispositivo mostrando il feedback
   * restituito dal backend e richiudendo l'overlay dopo 500 ms se riuscito.
   *
   * @param appName - Nome dell'applicazione da passare al launcher backend.
   */
  const handleAppLaunch = async (appName: string) => {
    setFeedback(`Avvio di ${appName}...`);
    try {
      const res = await onLaunchApp(appName);
      setFeedback(res.message);
      if (res.ok) {
        window.setTimeout(() => onClose(), 500);
      }
    } catch (err) {
      setFeedback(err instanceof Error ? err.message : "Errore avvio applicazione.");
    }
  };

  return (
    // Backdrop modale: un clic esterno al pannello chiude l'overlay rapido
    <div
      className="modal-backdrop quick-overlay-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label="Richiamo rapido ATLAS"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="quick-overlay-card">
        {/* Intestazione con badge sorgente (es. Ctrl+K / Tile) e scorciatoia Esc */}
        <div className="quick-overlay-head">
          <span className="quick-overlay-brand">
            <IconSparkles />
            <span>ATLAS · RICHIAMO RAPIDO</span>
          </span>
          <div className="quick-overlay-head-right">
            {sourceLabel && <span className="proactive-chip">{sourceLabel}</span>}
            <button
              type="button"
              className="small-btn"
              onClick={onClose}
              aria-label="Chiudi richiamo rapido"
            >
              Esc
            </button>
          </div>
        </div>

        {/* Barra principale comando testuale / ricerca app + microfono + invio */}
        <form className="quick-overlay-input-row" onSubmit={handleSubmit}>
          <input
            ref={inputRef}
            type="text"
            className="quick-overlay-input"
            placeholder={
              aiControlsEnabled
                ? "Chiedi ad ATLAS o cerca un'app installata..."
                : "Configura prima una chiave API in Widget → Sistema → Chiavi"
            }
            value={query}
            disabled={!aiControlsEnabled || isStreaming}
            onChange={(e) => setQuery(e.target.value)}
          />
          <button
            type="button"
            className={`small-btn${listening ? " active" : ""}`}
            title="Dettatura vocale"
            disabled={!aiControlsEnabled || isStreaming}
            onClick={handleVoice}
          >
            <IconMic />
          </button>
          <button
            type="submit"
            className="small-btn primary-mini"
            disabled={!aiControlsEnabled || isStreaming || !query.trim()}
          >
            Invia
          </button>
        </form>

        {feedback && <div className="storage-muted">{feedback}</div>}

        {/* Risultati filtrati delle app installate coerenti con la query digitata */}
        {matchingApps.length > 0 && (
          <div className="quick-overlay-apps">
            <span className="storage-section-title">APPLICAZIONI RILEVATE</span>
            {matchingApps.map((app) => (
              <div key={`${app.id}-${app.target}`} className="device-app-row">
                <div className="device-app-info">
                  <span className="device-app-name">{app.name}</span>
                  <span className="device-app-cat">{app.category === "system" ? "Sistema" : "App"}</span>
                </div>
                <button
                  type="button"
                  className="small-btn primary-mini"
                  onClick={() => void handleAppLaunch(app.name)}
                >
                  Apri
                </button>
              </div>
            ))}
          </div>
        )}

        {/* Avviso proattivo prioritario (se presente) con approfondimento in 1 clic */}
        {topAlert && (
          <div className="proactive-alert-item">
            <div className="proactive-alert-head">
              <strong>{topAlert.title}</strong>
              <button
                type="button"
                className="small-btn primary-mini"
                disabled={!aiControlsEnabled || isStreaming}
                onClick={() => submitPrompt(topAlert.action_prompt || topAlert.title)}
              >
                Approfondisci
              </button>
            </div>
            <p className="proactive-alert-body">{topAlert.body}</p>
          </div>
        )}

        {/* Azioni contestuali sugli appunti presenti nella clipboard di sistema */}
        {clipboardSnippet && (
          <div className="quick-overlay-context">
            <span className="storage-section-title">SUGGERIMENTI DA CLIPBOARD</span>
            <div className="quick-overlay-clip-preview">
              {clipboardSnippet}
              {clipboardSnippet.length >= 260 ? "…" : ""}
            </div>
            {/* Scorciatoie predefinite e link rapido al pannello Attività */}
        <div className="quick-overlay-pills">
              <button
                type="button"
                className="small-btn primary-mini"
                disabled={!aiControlsEnabled || isStreaming}
                onClick={() => submitPrompt(`Riassumi e spiega in breve questo testo:\n\n${clipboardSnippet}`)}
              >
                Riassumi appunti
              </button>
              <button
                type="button"
                className="small-btn"
                disabled={!aiControlsEnabled || isStreaming}
                onClick={() => submitPrompt(`Traduci in italiano (o in inglese se è già italiano):\n\n${clipboardSnippet}`)}
              >
                Traduci appunti
              </button>
              <button
                type="button"
                className="small-btn"
                onClick={() => {
                  onClose();
                  onOpenPlugin("studio");
                }}
              >
                Apri Studio Clipboard
              </button>
            </div>
          </div>
        )}

        {/* Comandi inviati di recente (etichetta troncata a 42 caratteri) */}
        {recentCommands.length > 0 && (
          <div className="quick-overlay-context">
            <span className="storage-section-title">ULTIMI COMANDI</span>
            {/* Scorciatoie predefinite e link rapido al pannello Attività */}
        <div className="quick-overlay-pills">
              {recentCommands.map((cmd, idx) => (
                <button
                  key={`${idx}-${cmd}`}
                  type="button"
                  className="small-btn"
                  disabled={!aiControlsEnabled || isStreaming}
                  title={cmd}
                  onClick={() => submitPrompt(cmd)}
                >
                  {cmd.length > 42 ? `${cmd.slice(0, 42)}…` : cmd}
                </button>
              ))}
            </div>
          </div>
        )}

        {/* Scorciatoie predefinite e link rapido al pannello Attività */}
        <div className="quick-overlay-pills">
          {QUICK_PROMPTS.map((qp) => (
            <button
              key={qp.label}
              type="button"
              className="small-btn"
              disabled={!aiControlsEnabled || isStreaming}
              onClick={() => submitPrompt(qp.prompt)}
            >
              {qp.label}
            </button>
          ))}
          <button
            type="button"
            className="small-btn"
            onClick={() => {
              onClose();
              onOpenPlugin("proactive");
            }}
          >
            Pannello Attività
          </button>
        </div>
      </div>
    </div>
  );
}
