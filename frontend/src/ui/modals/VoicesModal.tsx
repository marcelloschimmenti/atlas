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
  });
  // Stato di busy e feedback testuale per le operazioni verifica/salvataggio offline
  const [lvBusy, setLvBusy] = useState(false);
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
   * Salva sul backend la configurazione `lvDraft` dei motori vocali offline e
   * aggiorna immediatamente lo stato diagnosticato restituito dal comando IPC.
   */
  const handleSaveLocalVoice = async () => {
    const t = getTransport();
    if (!t.saveLocalVoiceConfig) return;
    setLvBusy(true);
    try {
      const st = await t.saveLocalVoiceConfig(lvDraft);
      setLvStatus(st);
      setLvDraft(st.config);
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
          <label className="settings-field">
            <span>Endpoint Kokoro HTTP</span>
            <input
              type="text"
              value={lvDraft.kokoro_endpoint}
              placeholder="http://127.0.0.1:8880"
              onChange={(e) => setLvDraft((p) => ({ ...p, kokoro_endpoint: e.target.value }))}
            />
          </label>
          <label className="settings-field">
            <span>Modello Piper (.onnx)</span>
            <input
              type="text"
              value={lvDraft.piper_model_path}
              placeholder="Opzionale (auto da voice_models/)"
              onChange={(e) => setLvDraft((p) => ({ ...p, piper_model_path: e.target.value }))}
            />
          </label>
          <label className="settings-field">
            <span>Endpoint Whisper HTTP</span>
            <input
              type="text"
              value={lvDraft.whisper_endpoint}
              placeholder="Opzionale (es. http://127.0.0.1:8080)"
              onChange={(e) => setLvDraft((p) => ({ ...p, whisper_endpoint: e.target.value }))}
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
      </div>
      </div>
    </DraggableModal>
  );
}
