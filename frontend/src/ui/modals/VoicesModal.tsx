/**
 * ATLAS HUD Modal — Selezione Voci TTS, Wake Word & Voce 100% Offline
 *
 * Ruolo del file:
 *   Centralizza tutte le impostazioni vocali di ATLAS in un'unica modale:
 *     1. Elenco voci TTS disponibili (Gemini TTS / voci di sistema) con
 *        ascolto di anteprima, stop e salvataggio della voce attiva;
 *     2. Configurazione della Wake Word continua ("Hey ATLAS") basata su
 *        Web Speech API con pausa automatica durante la sintesi vocale;
 *     3. Configurazione e diagnostica dei motori vocali 100% offline:
 *        Whisper STT (locale/HTTP), Kokoro HTTP (:8880) e Piper CLI (`.onnx`).
 *
 * Architettura e flusso dati:
 *   - All'apertura carica in parallelo le voci (`getTransport().getVoices()`) e,
 *     se supportato dal trasporto corrente, lo stato dei motori vocali locali
 *     (`getLocalVoiceStatus()`), sincronizzando la bozza `lvDraft`.
 *   - Le preferenze Wake Word vengono salvate immediatamente in `localStorage`
 *     tramite `saveWakeWordConfig`.
 *   - La configurazione Whisper/Kokoro/Piper è gestita tramite stato di bozza
 *     locale (`lvDraft`) e persistita esplicitamente sul backend con
 *     `saveLocalVoiceConfig`.
 *   - Quando la prop esterna `isSpeaking` torna `false`, resetta `testingId` per
 *     ripristinare l'etichetta dei pulsanti "Prova" / "Ferma".
 *
 * Vincoli di piattaforma:
 *   - Su WebView sprovviste di Web Speech API viene mostrato un avviso non
 *     bloccante per la Wake Word.
 *   - La verifica e il salvataggio offline sono protetti da controlli opzionali
 *     sui metodi del trasporto per garantire compatibilità multipiattaforma.
 */

import { useEffect, useState } from "react";
import { getTransport } from "../../core/transport";
import type { LocalVoiceConfig, LocalVoiceStatus, VoiceItem } from "../../core/types";
import {
  isWakeWordSupported,
  loadWakeWordConfig,
  saveWakeWordConfig,
  type WakeWordConfig,
} from "../../core/voiceWakeWord";
import { DraggableModal } from "../components/DraggableModal";
import { IconMic } from "../icons";

// ============================================================================
// 1. Tipi Props VoicesModal
// ============================================================================

/**
 * Proprietà accettate dal componente `VoicesModal`.
 *
 * @property isOpen - Controlla visibilità della modale e refresh dei dati.
 * @property onClose - Callback invocata per chiudere la modale.
 * @property onPreviewVoice - Avvia la riproduzione di prova per la voce `voiceId`.
 * @property onStopVoice - Interrompe opzionalmente la sintesi vocale in corso.
 * @property ttsNotice - Eventuale notifica di esito o avviso proveniente dal
 *   pipeline TTS (es. fallback attivato o errore quota Gemini TTS).
 * @property isSpeaking - Indica se il sistema sta attualmente riproducendo audio.
 */
export interface VoicesModalProps {
  isOpen: boolean;
  onClose: () => void;
  onPreviewVoice: (voiceId: string) => void;
  onStopVoice?: () => void;
  ttsNotice?: { kind: "ok" | "warn"; text: string } | null;
  isSpeaking?: boolean;
}

// ============================================================================
// 2. Componente VoicesModal
// ============================================================================

/**
 * Renderizza la modale di gestione voci TTS, attivazione vocale continua
 * (Wake Word) e motori vocali 100% offline (Whisper STT, Kokoro HTTP, Piper CLI).
 *
 * Effetti collaterali:
 *   - Esegue chiamate IPC verso il trasporto (`getVoices`, `selectVoice`,
 *     `getLocalVoiceStatus`, `saveLocalVoiceConfig`).
 *   - Persiste le impostazioni Wake Word tramite `saveWakeWordConfig`.
 *   - Invoca `onPreviewVoice` / `onStopVoice` per pilotare il player audio padre.
 */
export function VoicesModal({
  isOpen,
  onClose,
  onPreviewVoice,
  onStopVoice,
  ttsNotice = null,
  isSpeaking = false,
}: VoicesModalProps) {
  // Stati caricamento ed elenco voci TTS cloud/sistema
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [voices, setVoices] = useState<VoiceItem[]>([]);
  // ID della voce attualmente selezionata come predefinita
  const [current, setCurrent] = useState("");
  // ID della voce attualmente in riproduzione di prova (null se nessuna)
  const [testingId, setTestingId] = useState<string | null>(null);
  // Configurazione Wake Word inizializzata in modo lazy da storage locale
  const [wakeCfg, setWakeCfg] = useState<WakeWordConfig>(() => loadWakeWordConfig());
  const wakeSupported = isWakeWordSupported();
  // Diagnostica ricevuta dal backend sui motori Whisper / Kokoro / Piper
  const [lvStatus, setLvStatus] = useState<LocalVoiceStatus | null>(null);
  // Bozza modificabile dei parametri offline (salvata esplicitamente dall'utente)
  const [lvDraft, setLvDraft] = useState<LocalVoiceConfig>({
    whisper_enabled: false,
    whisper_endpoint: "",
    whisper_model: "base",
    local_tts_enabled: true,
    local_tts_engine: "auto",
    piper_model_path: "",
    kokoro_endpoint: "http://127.0.0.1:8880",
    kokoro_voice: "auto",
    kokoro_speed: 1.0,
  });
  // Flag opzionale per abilitare un server Kokoro HTTP esterno (automaticamente ON solo se rilevato online).
  const [kokoroHttpEnabled, setKokoroHttpEnabled] = useState(false);
  // Stato del toggle opzionale per abilitare un server Whisper HTTP esterno (vuoto = usa whisper-cli locale).
  const [whisperHttpEnabled, setWhisperHttpEnabled] = useState(false);
  // Stato di busy, download/installazione in corso e feedback testuale per le operazioni offline
  const [lvBusy, setLvBusy] = useState(false);
  const [downloadingModelId, setDownloadingModelId] = useState<string | null>(null);
  const [installingEngine, setInstallingEngine] = useState<"whisper" | "piper" | null>(null);
  const [lvMessage, setLvMessage] = useState<{ kind: "ok" | "err"; text: string } | null>(null);

  /**
   * Applica un aggiornamento parziale alla configurazione Wake Word persistendola
   * subito tramite `saveWakeWordConfig` e sincronizzando lo stato React.
   */
  const updateWakeCfg = (patch: Partial<WakeWordConfig>) => {
    setWakeCfg((prev) => saveWakeWordConfig({ ...prev, ...patch }));
  };

  /**
   * Riesegue il probe dei motori vocali locali (Whisper STT, Kokoro HTTP, Piper CLI)
   * aggiornando le pillole di stato, la bozza con la config effettiva del backend
   * e un messaggio riepilogativo.
   */
  const refreshLocalVoiceStatus = async () => {
    const t = getTransport();
    if (!t.getLocalVoiceStatus) return;
    setLvBusy(true);
    try {
      const st = await t.getLocalVoiceStatus();
      setLvStatus(st);
      setLvDraft(st.config);
      setKokoroHttpEnabled(Boolean(st.kokoro_online));
      setWhisperHttpEnabled(Boolean(st.config.whisper_endpoint?.trim()));
      setLvMessage({
        kind: st.tts_ready || st.stt_ready ? "ok" : "err",
        text:
          st.tts_ready || st.stt_ready
            ? `Pronto — STT: ${st.stt_ready ? "OK" : "assente"} · TTS: ${st.tts_ready ? st.active_tts_engine : "assente"}.`
            : st.notes[0] || "Nessun motore vocale locale rilevato.",
      });
    } catch {
      setLvMessage({ kind: "err", text: "Impossibile verificare i motori vocali locali." });
    } finally {
      setLvBusy(false);
    }
  };

  /**
   * Scarica in streaming (1 clic, HTTP HTTPS-only da Hugging Face) un modello gratuito
   * dal catalogo allowlisted (`whisper_*` / `piper_*`) dentro `voice_models/`.
   */
  const handleDownloadVoiceModel = async (modelId: string, label: string) => {
    const t = getTransport();
    if (!t.downloadLocalVoiceModel) {
      setLvMessage({ kind: "err", text: "Download modelli disponibile solo su Desktop o Web Bridge." });
      return;
    }
    setLvBusy(true);
    setDownloadingModelId(modelId);
    setLvMessage({ kind: "ok", text: `Download di "${label}" in corso... attendi il completamento.` });
    try {
      const st = await t.downloadLocalVoiceModel(modelId);
      setLvStatus(st);
      setLvDraft(st.config);
      setLvMessage({
        kind: "ok",
        text: `✓ Modello "${label}" scaricato in ${st.voice_models_dir || "voice_models/"}.`,
      });
    } catch (e) {
      setLvMessage({
        kind: "err",
        text: e instanceof Error ? e.message : `Errore download "${label}".`,
      });
    } finally {
      setDownloadingModelId(null);
      setLvBusy(false);
    }
  };

  /**
   * Scarica ed estrae l'eseguibile gratuito ufficiale (`whisper-cli` o `piper`)
   * in `<data_dir>/voice_bin/` e riesegue automaticamente il controllo motori.
   */
  const handleInstallEngine = async (engine: "whisper" | "piper") => {
    const t = getTransport();
    if (!t.installLocalVoiceEngine) {
      setLvMessage({ kind: "err", text: "Installazione automatica disponibile solo su Desktop." });
      return;
    }
    const label = engine === "whisper" ? "whisper-cli" : "piper";
    setLvBusy(true);
    setInstallingEngine(engine);
    setLvMessage({ kind: "ok", text: `Installazione di "${label}" in corso da GitHub Releases...` });
    try {
      const st = await t.installLocalVoiceEngine(engine);
      setLvStatus(st);
      setLvDraft(st.config);
      const readyNow = engine === "whisper" ? st.stt_ready : Boolean(st.piper_binary && st.piper_models.length > 0);
      setLvMessage({
        kind: readyNow ? "ok" : "err",
        text: readyNow
          ? `✓ "${label}" installato e pronto! Ora puoi usare la voce offline.`
          : st.notes[0] || `"${label}" installato: verifica che sia presente anche almeno un modello.`,
      });
    } catch (e) {
      setLvMessage({
        kind: "err",
        text: e instanceof Error ? e.message : `Errore installazione "${label}".`,
      });
    } finally {
      setInstallingEngine(null);
      setLvBusy(false);
    }
  };

  /**
   * Apre la cartella reale `voice_models/` nel file manager OS (Desktop) o copia il percorso.
   */
  const handleOpenModelsDir = async () => {
    const t = getTransport();
    if (!t.openVoiceModelsDir) return;
    try {
      const dir = await t.openVoiceModelsDir();
      setLvMessage({ kind: "ok", text: `Cartella aperta: ${dir}` });
    } catch (e) {
      setLvMessage({
        kind: "err",
        text: e instanceof Error ? e.message : "Impossibile aprire la cartella modelli.",
      });
    }
  };

  /** Copia negli appunti il percorso risolto di `voice_models/`. */
  const handleCopyModelsDir = async () => {
    const dir = lvStatus?.voice_models_dir;
    if (!dir) return;
    try {
      await navigator.clipboard.writeText(dir);
      setLvMessage({ kind: "ok", text: `✓ Percorso copiato: ${dir}` });
    } catch {
      setLvMessage({ kind: "err", text: "Copia manuale necessaria per il percorso." });
    }
  };

  /**
   * Salva sul backend la configurazione `lvDraft` dei motori vocali offline e
   * aggiorna immediatamente lo stato diagnosticato restituito dal comando IPC.
   */
  const handleSaveLocalVoice = async () => {
    const t = getTransport();
    if (!t.saveLocalVoiceConfig) return;
    setLvBusy(true);
    try {
      const payload: LocalVoiceConfig = {
        ...lvDraft,
        kokoro_endpoint: kokoroHttpEnabled ? (lvDraft.kokoro_endpoint.trim() || "http://127.0.0.1:8880") : lvDraft.kokoro_endpoint,
        whisper_endpoint: whisperHttpEnabled ? lvDraft.whisper_endpoint.trim() : "",
      };
      const st = await t.saveLocalVoiceConfig(payload);
      setLvStatus(st);
      setLvDraft(st.config);
      setKokoroHttpEnabled(Boolean(st.kokoro_online));
      setWhisperHttpEnabled(Boolean(st.config.whisper_endpoint?.trim()));
      setLvMessage({
        kind: "ok",
        text: `Configurazione salvata · TTS locale: ${st.active_tts_engine} · Whisper: ${st.stt_ready ? "pronto" : "non rilevato"}.`,
      });
    } catch (e) {
      setLvMessage({
        kind: "err",
        text: e instanceof Error ? e.message : "Errore salvataggio voce locale.",
      });
    } finally {
      setLvBusy(false);
    }
  };

  // Riallinea il pulsante "Ferma" -> "Prova" al termine della riproduzione audio
  useEffect(() => {
    if (!isSpeaking) {
      setTestingId(null);
    }
  }, [isSpeaking]);

  // All'apertura carica l'elenco voci TTS e interroga in parallelo lo stato
  // dei motori vocali locali. La guardia `active` evita setState dopo chiusura.
  useEffect(() => {
    if (!isOpen) return;
    let active = true;
    setLoading(true);
    setError("");
    getTransport()
      .getVoices()
      .then((res) => {
        if (!active) return;
        setVoices(res.voices || []);
        setCurrent(res.current || "");
      })
      .catch(() => {
        if (active) setError("Impossibile caricare le voci.");
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    const t = getTransport();
    if (t.getLocalVoiceStatus) {
      t.getLocalVoiceStatus()
        .then((st) => {
          if (!active) return;
          setLvStatus(st);
          setLvDraft(st.config);
          setKokoroHttpEnabled(Boolean(st.kokoro_online));
          setWhisperHttpEnabled(Boolean(st.config.whisper_endpoint?.trim()));
        })
        .catch(() => {});
    }
    return () => {
      active = false;
    };
  }, [isOpen]);

  /**
   * Avvia la riproduzione di anteprima per la voce indicata e la contrassegna
   * come voce attualmente in test nella riga corrispondente.
   */
  const handlePreview = (voiceId: string) => {
    setTestingId(voiceId);
    onPreviewVoice(voiceId);
  };

  /**
   * Salva la voce selezionata come voce attiva sul backend e riproduce subito
   * un'anteprima vocale di conferma.
   */
  const handleSelect = async (voiceId: string) => {
    await getTransport().selectVoice(voiceId);
    setCurrent(voiceId);
    handlePreview(voiceId);
  };

  return (
    <DraggableModal
      id="voice-modal"
      cardClassName="studio-modal-card"
      isOpen={isOpen}
      onClose={onClose}
      title={
        <span className="card-title-ico">
          <IconMic />
          SINTESI VOCALE — PROVA E SCEGLI VOCE
        </span>
      }
    >
      <div className="studio-modal-body">
      {/* Sezione 1: elenco voci TTS (Gemini / OS) con anteprima e selezione */}
      <ul className="voice-list" id="voice-list">
        {loading && <li className="memory-empty">Caricamento voci in corso...</li>}
        {!loading && error && <li className="memory-empty">{error}</li>}
        {!loading && !error && voices.length === 0 && (
          <li className="memory-empty">Nessuna voce disponibile.</li>
        )}
        {!loading &&
          !error &&
          voices.map((v) => {
            const isSel = v.id === current;
            const isTrying = testingId === v.id && isSpeaking;
            return (
              <li key={v.id} className={`voice-item${isSel ? " active" : ""}`}>
                <span>{v.label}</span>
                <div className="voice-actions">
                  <button
                    type="button"
                    className={`small-btn${isTrying ? " active" : ""}`}
                    onClick={() => (isTrying ? onStopVoice?.() : handlePreview(v.id))}
                  >
                    {isTrying ? "⏹ Ferma" : "🔊 Prova"}
                  </button>
                  <button type="button" className="small-btn" onClick={() => handleSelect(v.id)}>
                    {isSel ? "✓ Attiva" : "Scegli"}
                  </button>
                </div>
              </li>
            );
          })}
      </ul>

      {/* Notifica opzionale emessa dal motore TTS (es. fallback attivo o avviso quota) */}
      {ttsNotice && (
        <div
          className={`settings-status voices-tts-notice ${ttsNotice.kind === "warn" ? "err" : "ok"}`}
        >
          {ttsNotice.text}
        </div>
      )}

      {/* Sezione 2: ascolto continuo Wake Word ("Hey ATLAS") via Web Speech API */}
      <div className="wakeword-settings-box">
        <div className="wakeword-settings-title">ATTIVAZIONE VOCALE CONTINUA (WAKE WORD)</div>
        {!wakeSupported && (
          <div className="wakeword-hint warn">
            Web Speech API non rilevata su questa WebView: l&apos;ascolto automatico potrebbe non avviarsi.
          </div>
        )}
        <label className="wakeword-toggle-row">
          <input
            type="checkbox"
            checked={wakeCfg.enabled}
            onChange={(e) => updateWakeCfg({ enabled: e.target.checked })}
          />
          <span>Attiva ascolto continuo (&quot;Hey ATLAS&quot;, pausa automatica mentre parla)</span>
        </label>
        <div className="wakeword-fields-row">
          <label className="wakeword-field">
            <span>Parola chiave</span>
            <input
              type="text"
              className="studio-input"
              value={wakeCfg.keyword}
              placeholder="atlas"
              onChange={(e) => updateWakeCfg({ keyword: e.target.value })}
            />
          </label>
          <label className="wakeword-toggle-row">
            <input
              type="checkbox"
              checked={wakeCfg.autoSpeakReply}
              onChange={(e) => updateWakeCfg({ autoSpeakReply: e.target.checked })}
            />
            <span>Leggi automaticamente la risposta dopo comando vocale</span>
          </label>
        </div>
      </div>

      {/* Sezione 3: diagnostica e parametri Whisper STT / Kokoro HTTP / Piper CLI offline */}
      <div className="wakeword-settings-box" id="local-voice-box">
        <div className="wakeword-settings-title">
          VOCE 100% OFFLINE (WHISPER STT / PIPER &amp; KOKORO TTS)
        </div>
        {/* Pillole sintetiche dello stato effettivo rilevato sul sistema */}
        <div className="local-voice-pills">
          <span className={`local-voice-pill${lvStatus?.stt_ready ? " ok" : ""}`}>
            Whisper STT: {lvStatus?.stt_ready ? "Pronto" : "Non rilevato"}
          </span>
          <span className={`local-voice-pill${lvStatus?.kokoro_online ? " ok" : ""}`}>
            Kokoro HTTP: {lvStatus?.kokoro_online ? "Online" : "Offline"}
          </span>
          <span
            className={`local-voice-pill${lvStatus?.piper_binary && (lvStatus?.piper_models.length || 0) > 0 ? " ok" : ""}`}
          >
            Piper CLI: {lvStatus?.piper_binary ? `${lvStatus.piper_models.length} mod.` : "Assente"}
          </span>
        </div>

        <label className="wakeword-toggle-row">
          <input
            type="checkbox"
            checked={lvDraft.local_tts_enabled}
            onChange={(e) => setLvDraft((p) => ({ ...p, local_tts_enabled: e.target.checked }))}
          />
          <span>Fallback automatico TTS locale se Gemini TTS è offline o senza quota</span>
        </label>

        {/* Griglia parametri offline: priorità motore TTS, endpoint HTTP e path ONNX */}
        <div className="local-voice-grid">
          <label className="settings-field">
            <span>Motore TTS locale</span>
            <select
              value={lvDraft.local_tts_engine}
              onChange={(e) => setLvDraft((p) => ({ ...p, local_tts_engine: e.target.value }))}
            >
              <option value="auto">Automatico (Kokoro → Piper)</option>
              <option value="kokoro">Kokoro HTTP (:8880)</option>
              <option value="piper">Piper CLI (.onnx)</option>
              <option value="off">Disattivato</option>
            </select>
          </label>
          <div className="settings-field">
            <span
              style={{
                display: "flex",
                alignItems: "center",
                justifyContent: "flex-start",
                gap: 7,
              }}
            >
              <input
                id="toggle-kokoro-http-external"
                type="checkbox"
                checked={kokoroHttpEnabled}
                aria-label="Abilita URL Kokoro HTTP esterno"
                title="Attivo automaticamente se Kokoro-FastAPI è online in locale"
                style={{ width: "auto", minWidth: 0, flex: "0 0 auto", margin: 0 }}
                onChange={(e) => setKokoroHttpEnabled(e.target.checked)}
              />
              <span>URL Kokoro HTTP esterno</span>
            </span>
            <input
              id="input-kokoro-http-url"
              type="text"
              disabled={!kokoroHttpEnabled}
              value={kokoroHttpEnabled ? lvDraft.kokoro_endpoint : ""}
              placeholder={
                kokoroHttpEnabled
                  ? "http://127.0.0.1:8880"
                  : "Disattivo (Kokoro non rilevato in locale)"
              }
              onChange={(e) => setLvDraft((p) => ({ ...p, kokoro_endpoint: e.target.value }))}
            />
          </div>
          <label className="settings-field">
            <span>Modello Piper (.onnx)</span>
            <select
              id="select-piper-model"
              value={lvDraft.piper_model_path}
              onChange={(e) => setLvDraft((p) => ({ ...p, piper_model_path: e.target.value }))}
            >
              <option value="">
                {(lvStatus?.piper_models.length || 0) > 0
                  ? "Automatico (primo disponibile)"
                  : "Nessun modello .onnx scaricato"}
              </option>
              {(lvStatus?.piper_models || []).map((fullPath) => {
                // Estrae solo il nome file leggibile preservando il percorso assoluto nel value.
                const fileName = fullPath.split(/[/\\]/).pop() || fullPath;
                const label = fileName.replace(/\.onnx$/i, "");
                return (
                  <option key={fullPath} value={fullPath} title={fullPath}>
                    {label}
                  </option>
                );
              })}
              {lvDraft.piper_model_path &&
                !(lvStatus?.piper_models || []).includes(lvDraft.piper_model_path) && (
                  <option value={lvDraft.piper_model_path}>
                    Personalizzato: {lvDraft.piper_model_path.split(/[/\\]/).pop() || lvDraft.piper_model_path}
                  </option>
                )}
            </select>
          </label>
          <div className="settings-field">
            <span
              style={{
                display: "flex",
                alignItems: "center",
                justifyContent: "flex-start",
                gap: 7,
              }}
            >
              <input
                id="toggle-whisper-http-external"
                type="checkbox"
                checked={whisperHttpEnabled}
                aria-label="Abilita URL Whisper HTTP esterno"
                title="Attiva solo se usi un server Whisper su un altro PC/NAS in rete"
                style={{ width: "auto", minWidth: 0, flex: "0 0 auto", margin: 0 }}
                onChange={(e) => {
                  const checked = e.target.checked;
                  setWhisperHttpEnabled(checked);
                  if (!checked) {
                    setLvDraft((p) => ({ ...p, whisper_endpoint: "" }));
                  }
                }}
              />
              <span>URL Whisper HTTP esterno</span>
            </span>
            <input
              id="input-whisper-http-url"
              type="text"
              disabled={!whisperHttpEnabled}
              value={lvDraft.whisper_endpoint}
              placeholder={
                whisperHttpEnabled
                  ? "es. http://192.168.1.10:8080"
                  : "Disattivo (usa whisper-cli locale)"
              }
              onChange={(e) => setLvDraft((p) => ({ ...p, whisper_endpoint: e.target.value }))}
            />
          </div>
          <label className="settings-field">
            <span>Voce Kokoro</span>
            <select
              value={lvDraft.kokoro_voice || "auto"}
              onChange={(e) => setLvDraft((p) => ({ ...p, kokoro_voice: e.target.value }))}
            >
              <option value="auto">Automatica (if_sara / im_nicola)</option>
              <option value="if_sara">if_sara — IT Donna</option>
              <option value="im_nicola">im_nicola — IT Uomo</option>
              <option value="af_heart">af_heart — EN Donna</option>
              <option value="am_adam">am_adam — EN Uomo</option>
            </select>
          </label>
          <label className="settings-field">
            <span>Velocità Kokoro ({(lvDraft.kokoro_speed ?? 1.0).toFixed(2)}×)</span>
            <input
              type="number"
              min={0.5}
              max={2.0}
              step={0.05}
              value={lvDraft.kokoro_speed ?? 1.0}
              onChange={(e) => {
                const v = Number(e.target.value);
                setLvDraft((p) => ({ ...p, kokoro_speed: Number.isFinite(v) ? v : 1.0 }));
              }}
            />
          </label>
        </div>

        <label className="wakeword-toggle-row">
          <input
            type="checkbox"
            checked={lvDraft.whisper_enabled}
            onChange={(e) => setLvDraft((p) => ({ ...p, whisper_enabled: e.target.checked }))}
          />
          <span>Abilita trascrizione Whisper locale (HTTP / `whisper-cli`)</span>
        </label>

        <div className="local-voice-actions">
          <button
            type="button"
            className="small-btn"
            disabled={lvBusy}
            onClick={() => void refreshLocalVoiceStatus()}
          >
            {lvBusy ? "Verifica..." : "Verifica Motori"}
          </button>
          <button
            type="button"
            className="small-btn active"
            disabled={lvBusy}
            onClick={() => void handleSaveLocalVoice()}
          >
            Salva Voce Offline
          </button>
        </div>

        {lvMessage && (
          <div className={`settings-status ${lvMessage.kind === "err" ? "err" : "ok"}`}>
            {lvMessage.text}
          </div>
        )}

        {/* Percorso reale risolto della cartella `voice_models/` e installazione 1-clic dei binari */}
        {lvStatus?.voice_models_dir && (
          <div className="local-voice-dir-box" style={{ marginTop: 10 }}>
            <small className="settings-hint" style={{ display: "block", wordBreak: "break-all" }}>
              <strong>Cartella modelli:</strong> <code>{lvStatus.voice_models_dir}</code>
            </small>
            <div className="local-voice-actions" style={{ marginTop: 6 }}>
              {getTransport().installLocalVoiceEngine && !lvStatus.whisper_binary && (
                <button
                  type="button"
                  className="small-btn primary-mini"
                  disabled={lvBusy}
                  onClick={() => void handleInstallEngine("whisper")}
                >
                  {installingEngine === "whisper" ? "Installo whisper-cli..." : "Installa whisper-cli"}
                </button>
              )}
              {getTransport().installLocalVoiceEngine && !lvStatus.piper_binary && (
                <button
                  type="button"
                  className="small-btn primary-mini"
                  disabled={lvBusy}
                  onClick={() => void handleInstallEngine("piper")}
                >
                  {installingEngine === "piper" ? "Installo piper..." : "Installa piper"}
                </button>
              )}
              {getTransport().openVoiceModelsDir && (
                <button
                  type="button"
                  className="small-btn"
                  disabled={lvBusy}
                  onClick={() => void handleOpenModelsDir()}
                >
                  Apri cartella
                </button>
              )}
              <button
                type="button"
                className="small-btn"
                onClick={() => void handleCopyModelsDir()}
              >
                Copia percorso
              </button>
            </div>
          </div>
        )}

        {/* Catalogo gratuito 1-clic a caselle (griglia responsive 2 colonne) */}
        {lvStatus?.model_catalog && lvStatus.model_catalog.length > 0 && (
          <div id="local-voice-models-catalog" style={{ marginTop: 12 }}>
            <div className="wakeword-settings-title" style={{ marginBottom: 8 }}>
              DOWNLOAD MODELLI GRATUITI (1-CLIC DA HUGGING FACE)
            </div>
            <div className="local-voice-catalog-grid">
              {lvStatus.model_catalog.map((item) => {
                const isDl = downloadingModelId === item.id;
                return (
                  <div
                    key={item.id}
                    className={`local-voice-card${item.downloaded ? " is-downloaded" : ""}`}
                  >
                    <div className="local-voice-card-head">
                      <strong className="local-voice-card-title">{item.label}</strong>
                      <span className={`local-voice-pill${item.downloaded ? " ok" : ""}`}>
                        {item.engine === "whisper" ? "STT" : "TTS"} · {item.size_mb} MB
                      </span>
                    </div>
                    <p className="local-voice-card-desc">{item.description}</p>
                    <button
                      type="button"
                      className={`small-btn local-voice-card-btn${item.downloaded ? "" : " primary-mini"}`}
                      disabled={lvBusy}
                      onClick={() => void handleDownloadVoiceModel(item.id, item.label)}
                    >
                      {isDl ? "Download..." : item.downloaded ? "✓ Scaricato · Riscarica" : "Scarica"}
                    </button>
                  </div>
                );
              })}
            </div>
          </div>
        )}

        {/* Guida sintetica per i binari gratuiti (`whisper-cli`, `piper`) o `Kokoro-FastAPI` */}
        <details style={{ marginTop: 10 }}>
          <summary className="settings-hint" style={{ cursor: "pointer", fontWeight: 600 }}>
            Come installare i motori gratuiti (whisper-cli, piper o Kokoro)
          </summary>
          <div className="settings-hint" style={{ marginTop: 6, lineHeight: 1.5, wordBreak: "break-word" }}>
            <p style={{ margin: "0 0 6px" }}>
              1. Scarica qui sopra un modello <strong>Whisper</strong> (<code>.bin</code>) e/o <strong>Piper</strong> (<code>.onnx</code>).
            </p>
            <p style={{ margin: "0 0 6px" }}>
              2. Copia gli eseguibili gratuiti <code>whisper-cli</code> (da <code>ggml-org/whisper.cpp</code>) e/o{" "}
              <code>piper</code> (da <code>rhasspy/piper</code>) in{" "}
              <code>{lvStatus?.voice_bin_dir || "voice_bin/"}</code> (oppure nel <code>PATH</code> di sistema).
            </p>
            <p style={{ margin: 0 }}>
              3. In alternativa per TTS naturale: avvia <strong>Kokoro-FastAPI</strong> tramite lo script{" "}
              <code>integrations/kokoro/start.ps1</code> (o <code>start.sh</code>) su{" "}
              <code>http://127.0.0.1:8880</code> e clicca <em>Verifica Motori</em>.
            </p>
          </div>
        </details>
      </div>
      </div>
    </DraggableModal>
  );
}
