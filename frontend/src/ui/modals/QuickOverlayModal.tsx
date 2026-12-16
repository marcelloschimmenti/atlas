/**
 * ATLAS HUD Modal - Overlay Rapido Spotlight (`Ctrl+K` / Scorciatoia Globale / Tile Android)
 *
 * Offre un pannello di richiamo istantaneo per inviare comandi testuali o vocali,
 * avviare applicazioni rilevate sul dispositivo o aprire in 1 clic Briefing,
 * Meteo, Agenda e Diagnostica senza navigare tra menu.
 */

import { useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { loadRecentCommands } from "../../core/streamingTts";
import { getTransport } from "../../core/transport";
import type { InstalledApp, LaunchAppResponse, ProactiveAlert } from "../../core/types";
import { IconMic, IconSparkles } from "../icons";

// ============================================================================
// 1. Tipi & Scorciatoie Rapide Predefinite
// ============================================================================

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

const QUICK_PROMPTS = [
  { label: "Briefing oggi", prompt: "Dammi un briefing completo della giornata tra meteo, impegni e attività." },
  { label: "Meteo ora", prompt: "Che tempo fa oggi nella mia località?" },
  { label: "Agenda & Attività", prompt: "Mostrami gli impegni in calendario e le attività aperte di oggi." },
  { label: "Stato sistema", prompt: "Mostrami lo stato attuale del dispositivo e delle risorse." },
];

// ============================================================================
// 2. Componente QuickOverlayModal
// ============================================================================

/** Pannello rapido Spotlight richiamabile via scorciatoia globale, `Ctrl+K`, Tray o Tile Android. */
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
  const [query, setQuery] = useState("");
  const [listening, setListening] = useState(false);
  const [feedback, setFeedback] = useState("");
  const [clipboardSnippet, setClipboardSnippet] = useState("");
  const [recentCommands, setRecentCommands] = useState<string[]>([]);
  const inputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    if (!isOpen) return;
    setFeedback("");
    setRecentCommands(loadRecentCommands());
    let active = true;
    void getTransport()
      .readClipboard()
      .then((res) => {
        if (!active) return;
        const txt = (res?.text || "").trim();
        setClipboardSnippet(txt.length >= 6 ? txt.slice(0, 260) : "");
      })
      .catch(() => {
        if (active) setClipboardSnippet("");
      });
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

  const matchingApps = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q || installedApps.length === 0) return [];
    return installedApps
      .filter((a) => a.name.toLowerCase().includes(q) || a.id.toLowerCase().includes(q))
      .slice(0, 4);
  }, [query, installedApps]);

  if (!isOpen) return null;

  const submitPrompt = (text: string) => {
    const clean = text.trim();
    if (!clean || !aiControlsEnabled || isStreaming) return;
    setQuery("");
    onClose();
    onSendPrompt(clean);
  };

  const handleSubmit = (e: FormEvent) => {
    e.preventDefault();
    submitPrompt(query);
  };

  const handleVoice = () => {
    if (!aiControlsEnabled) return;
    const win = window as unknown as {
      AtlasAndroid?: { startVoiceRecognition?: () => boolean };
      __atlasAndroidVoiceResult?: (text: string) => void;
      __atlasAndroidVoiceError?: (msg?: string) => void;
      SpeechRecognition?: new () => any;
      webkitSpeechRecognition?: new () => any;
    };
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

        {clipboardSnippet && (
          <div className="quick-overlay-context">
            <span className="storage-section-title">SUGGERIMENTI DA CLIPBOARD</span>
            <div className="quick-overlay-clip-preview">
              {clipboardSnippet}
              {clipboardSnippet.length >= 260 ? "…" : ""}
            </div>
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

        {recentCommands.length > 0 && (
          <div className="quick-overlay-context">
            <span className="storage-section-title">ULTIMI COMANDI</span>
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
