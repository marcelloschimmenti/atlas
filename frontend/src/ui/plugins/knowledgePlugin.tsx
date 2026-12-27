/**
 * ATLAS HUD Frontend — Plugin Hub Conoscenza & Messaggistica (`knowledgePlugin.tsx`)
 *
 * Ruolo del modulo:
 *   Implementa la modale multifunzione "Hub Conoscenza" registrata in `PluginRegistry`
 *   come plugin di tipo `modal` (`id: "knowledge"`, `order: 27`, visibile nel menu Widget).
 *
 * Architettura e tab esposti:
 *   1. `semantic` ("Memoria Semantica"): ricerca trasversale tra appunti, cronologia chat,
 *      verbali di riunioni, file locali autorizzati ed email Workspace recenti, con sintesi
 *      opzionale tramite LLM e fallback locale.
 *   2. `rag` ("RAG Documenti"): gestione dell'indice documentale locale (indicizzazione
 *      incrementale o completa, ricerca per frammenti/vettori, svuotamento indice e toggle
 *      `rag_auto_inject` per l'iniezione automatica del contesto in chat).
 *   3. `meetings` ("Riunioni & Note Vocali"): acquisizione trascrizione tramite dettatura
 *      vocale Web Speech API o input manuale, analisi/sintesi con estrazione decisioni e
 *      punti d'azione (con fallback offline), export azioni verso Appunti o Task Workspace
 *      ed esportazione del verbale in PDF (`exportMeetingPdfReport`).
 *   4. `messaging` ("Telegram & WhatsApp"): configurazione canali gratuiti (Telegram Bot API
 *      e link rapidi `wa.me`), rubrica contatti, sincronizzazione inbox Telegram e invio
 *      rapido protetto da conferma esplicita.
 *
 * Sicurezza, I/O e fallback:
 *   - Tutte le operazioni di backend passano attraverso l'astrazione `getTransport()`
 *     (Tauri IPC su app nativa o Web Bridge HTTP).
 *   - Il token Telegram Bot non viene mai mantenuto in chiaro nel frontend dopo il salvataggio:
 *     viene inviato una sola volta al backend per la cifratura nel Vault AES-256-GCM e l'input
 *     viene azzerato immediatamente.
 *   - L'invio di messaggi applica un flusso a due stadi (`confirmed = false` -> preview/conferma
 *     -> `confirmed = true`) quando `require_confirm_send` è attivo.
 *   - La dettatura vocale usa Web Speech API (`it-IT`) e degrada graziosamente a input testuale
 *     quando il runtime/webview non supporta `SpeechRecognition`.
 *
 * Dipendenze principali:
 *   `useAtlasPluginData`, `getTransport`, `exportMeetingPdfReport`, `DraggableModal`,
 *   icone HUD locali e tipi condivisi in `core/types.ts`.
 */

import { useCallback, useEffect, useRef, useState } from "react";
import { useAtlasPluginData } from "../../core/atlasContext";
import { transcribeWithLocalWhisper } from "../../core/localVoice";
import type { AtlasPluginDefinition, PluginRenderProps } from "../../core/pluginRegistry";
import { getTransport } from "../../core/transport";
import type {
  MeetingRecord,
  MessagingState,
  RagIndexResult,
  RagIndexStatus,
  RagSearchResult,
  SemanticQueryResult,
  SendMessageResult,
} from "../../core/types";
import { exportMeetingPdfReport } from "../../core/reportExport";
import { DraggableModal } from "../components/DraggableModal";
import { ObsidianVaultCard, PaperlessDocsCard } from "../components/ExtraIntegrationCards";
import { IconDatabase, IconMessageSquare, IconMic, IconNotes, IconRefresh, IconSparkles } from "../icons";

// ============================================================================
// 1. Tipi Interni, Costanti di Visualizzazione & Helper Puri
// ============================================================================

/**
 * Identificatore dei quattro pannelli (tab) selezionabili nell'Hub Conoscenza.
 * Determina quale sezione della modale viene montata e quali controlli risultano attivi.
 */
type KnowledgeTab = "semantic" | "rag" | "meetings" | "messaging";

/**
 * Interfaccia strutturale minima per l'istanza Web Speech API (`SpeechRecognition`
 * o `webkitSpeechRecognition`), dichiarata localmente per evitare dipendenze da
 * definizioni globali non sempre presenti su tutti i target TypeScript/WebView.
 */
interface SpeechRecLike {
  /** Se `true`, mantiene l'ascolto continuo finché non viene chiamato `stop()`. */
  continuous: boolean;
  /** Se `true`, emette risultati parziali oltre a quelli definitivi. */
  interimResults: boolean;
  /** Codice lingua BCP-47 usato dal motore di riconoscimento (impostato su `"it-IT"`). */
  lang: string;
  /** Callback invocata all'arrivo di nuovi segmenti vocali trascritti. */
  onresult: ((evt: { resultIndex?: number; results?: ArrayLike<{ isFinal?: boolean; 0?: { transcript?: string } }> }) => void) | null;
  /** Callback invocata in caso di errore microfono, permessi negati o disconnessione. */
  onerror: (() => void) | null;
  /** Callback invocata al termine naturale o forzato della sessione di dettatura. */
  onend: (() => void) | null;
  /** Avvia l'acquisizione vocale dal microfono di sistema. */
  start(): void;
  /** Arresta la sessione di riconoscimento in corso. */
  stop(): void;
}

/**
 * Mappa di traduzione dai codici sorgente restituiti dalla memoria semantica
 * alle etichette leggibili mostrate nei badge dei risultati.
 */
const SOURCE_LABELS: Record<string, string> = {
  note: "Appunto",
  chat: "Chat",
  local_file: "File Locale",
  rag_doc: "Documento RAG",
  email: "Email",
  meeting: "Riunione",
};

/**
 * Formatta una durata espressa in secondi interi nel formato cronometro `MM:SS`.
 *
 * @param sec - Durata in secondi (tipicamente dal contatore di dettatura o da `MeetingRecord.duration_sec`).
 * @returns Stringa formattata con zero-padding a due cifre per minuti e secondi.
 */
/**
 * Estrae il messaggio di errore leggibile sia da `Error` standard sia dalle
 * stringhe grezze restituite da Tauri 2 IPC (dove `err instanceof Error` è `false`).
 */
function extractErrMsg(err: unknown, fallback: string): string {
  if (typeof err === "string" && err.trim()) return err.trim();
  if (err instanceof Error && err.message.trim()) return err.message.trim();
  if (err && typeof err === "object" && "message" in err) {
    const m = (err as { message?: unknown }).message;
    if (typeof m === "string" && m.trim()) return m.trim();
  }
  return fallback;
}

function formatDuration(sec: number): string {
  const m = Math.floor(sec / 60);
  const s = sec % 60;
  return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
}

// ============================================================================
// 2. Componente Modale Hub Conoscenza
// ============================================================================

/**
 * Componente React principale del plugin "Hub Conoscenza".
 *
 * Gestisce lo stato locale dei quattro tab (`semantic`, `rag`, `meetings`, `messaging`),
 * coordina il ciclo di vita della dettatura vocale (avvio/stop/pulizia su chiusura o unmount),
 * sincronizza indice RAG, verbali e stato messaggistica tramite `getTransport()` e consente
 * di inviare estratti o sintesi direttamente alla chat principale tramite `askAtlasPrompt`.
 *
 * @param props.isOpen - Controlla visibilità della modale e triggera il refresh iniziale dei dati.
 * @param props.onClose - Callback di chiusura invocata da `DraggableModal` o dopo l'invio di un prompt in chat.
 * @returns Modale trascinabile contenente i quattro pannelli dell'Hub Conoscenza.
 */
function KnowledgeModalPlugin({ isOpen, onClose }: PluginRenderProps) {
  // Helper contestuale per precompilare/inviare un prompt nella chat principale di ATLAS.
  const { askAtlasPrompt } = useAtlasPluginData();
  const [activeTab, setActiveTab] = useState<KnowledgeTab>("semantic");

  // --- Stato Memoria Semantica (query, filtri AI/email, busy flag, risultati incrociati) ---
  const [semQuery, setSemQuery] = useState("");
  const [semIncludeEmail, setSemIncludeEmail] = useState(true);
  const [semUseAi, setSemUseAi] = useState(true);
  const [semBusy, setSemBusy] = useState(false);
  const [semResult, setSemResult] = useState<SemanticQueryResult | null>(null);

  // --- Stato RAG Documenti Locali (stato indice, query, risultati chunk, feedback operazioni) ---
  const [ragStatus, setRagStatus] = useState<RagIndexStatus | null>(null);
  const [ragQuery, setRagQuery] = useState("");
  const [ragSearch, setRagSearch] = useState<RagSearchResult | null>(null);
  const [ragIndexMsg, setRagIndexMsg] = useState("");
  const [ragBusy, setRagBusy] = useState(false);

  // --- Stato Riunioni & Note Vocali (archivio verbali, bozza corrente, dettatura Web Speech) ---
  const [meetings, setMeetings] = useState<MeetingRecord[]>([]);
  const [mtgTitle, setMtgTitle] = useState("");
  const [mtgTranscript, setMtgTranscript] = useState("");
  const [mtgUseAi, setMtgUseAi] = useState(true);
  const [mtgBusy, setMtgBusy] = useState(false);
  const [mtgStatus, setMtgStatus] = useState("");
  const [recording, setRecording] = useState(false);
  const [recordSec, setRecordSec] = useState(0);
  // Riferimenti mutabili per fermare riconoscimento e timer senza dipendere da re-render.
  const speechRef = useRef<SpeechRecLike | null>(null);
  const recTimerRef = useRef<number | null>(null);
  // Stato e riferimenti per la registrazione audio continua -> Whisper STT offline.
  const [whisperReady, setWhisperReady] = useState(false);
  const [whisperRec, setWhisperRec] = useState(false);
  const mediaRecRef = useRef<MediaRecorder | null>(null);
  const mediaChunksRef = useRef<Blob[]>([]);

  // --- Stato Messaggistica Telegram & WhatsApp (config, rubrica, compositore, conferma invio) ---
  const [msgState, setMsgState] = useState<MessagingState | null>(null);
  const [tgTokenInput, setTgTokenInput] = useState("");
  const [tgDefaultChat, setTgDefaultChat] = useState("");
  const [waPrefix, setWaPrefix] = useState("+39");
  const [requireConfirm, setRequireConfirm] = useState(true);
  const [contactName, setContactName] = useState("");
  const [contactChannel, setContactChannel] = useState<"telegram" | "whatsapp">("telegram");
  const [contactHandle, setContactHandle] = useState("");
  const [composeChannel, setComposeChannel] = useState<"telegram" | "whatsapp">("telegram");
  const [composeRecipient, setComposeRecipient] = useState("");
  const [composeText, setComposeText] = useState("");
  // Contiene la richiesta sospesa in attesa di conferma esplicita dell'utente prima dell'invio reale.
  const [pendingConfirm, setPendingConfirm] = useState<SendMessageResult | null>(null);
  const [msgBusy, setMsgBusy] = useState(false);
  const [msgStatus, setMsgStatus] = useState("");

  /**
   * Interrompe in sicurezza la dettatura vocale attiva e ripulisce il timer dei secondi.
   * Azzera `onend` prima di chiamare `stop()` per evitare loop ricorsivi sulla callback di chiusura.
   */
  const stopRecording = useCallback(() => {
    if (speechRef.current) {
      try {
        speechRef.current.onend = null;
        speechRef.current.stop();
      } catch {
        // Ignora stop già avvenuto
      }
      speechRef.current = null;
    }
    if (recTimerRef.current !== null) {
      window.clearInterval(recTimerRef.current);
      recTimerRef.current = null;
    }
    setRecording(false);
  }, []);

  /**
   * Carica l'elenco dei verbali di riunione persistiti localmente.
   * Eventuali errori di trasporto vengono silenziati per non bloccare gli altri tab.
   */
  const loadMeetings = useCallback(async () => {
    try {
      setMeetings(await getTransport().listMeetings());
    } catch {
      // Ignora su trasporto non pronto
    }
  }, []);

  /**
   * Carica stato, contatti, inbox e configurazione non segreta di Telegram/WhatsApp,
   * allineando i campi del form locale con i valori persistiti sul backend.
   */
  const loadMessaging = useCallback(async () => {
    try {
      const st = await getTransport().getMessagingState();
      setMsgState(st);
      setTgDefaultChat(st.config.telegram_default_chat_id || "");
      setWaPrefix(st.config.whatsapp_default_country_code || "+39");
      setRequireConfirm(st.config.require_confirm_send);
    } catch {
      // Ignora su trasporto non pronto
    }
  }, []);

  /**
   * Recupera le statistiche e l'elenco documenti dell'indice RAG locale
   * (conteggio documenti, chunk, vettori, modello embedding e flag `auto_inject`).
   */
  const loadRagStatus = useCallback(async () => {
    try {
      setRagStatus(await getTransport().getRagStatus());
    } catch {
      // Ignora su trasporto non pronto
    }
  }, []);

  // All'apertura ricarica i dati di tutti i pannelli; alla chiusura arresta eventuale microfono attivo.
  useEffect(() => {
    if (isOpen) {
      void loadRagStatus();
      void loadMeetings();
      void loadMessaging();
      void getTransport()
        .getLocalVoiceStatus?.()
        ?.then((st) => setWhisperReady(Boolean(st.stt_ready)))
        .catch(() => setWhisperReady(false));
    } else {
      stopRecording();
      if (mediaRecRef.current && mediaRecRef.current.state !== "inactive") {
        try {
          mediaRecRef.current.stop();
        } catch { }
      }
      setWhisperRec(false);
    }
  }, [isOpen, loadRagStatus, loadMeetings, loadMessaging, stopRecording]);

  // Pulizia garantita allo smontaggio del componente per non lasciare microfono o intervallo aperti.
  useEffect(() => () => stopRecording(), [stopRecording]);

  // --- Azioni Memoria Semantica ---
  /**
   * Esegue la ricerca semantica trasversale sulle sorgenti abilitate e aggiorna lo stato
   * con i frammenti trovati e l'eventuale risposta sintetizzata. In caso di eccezione
   * produce un oggetto `SemanticQueryResult` di errore uniforme per la UI.
   */
  const handleSemanticSearch = async () => {
    if (!semQuery.trim()) return;
    setSemBusy(true);
    try {
      const res = await getTransport().querySemanticMemory(semQuery, semIncludeEmail, semUseAi);
      setSemResult(res);
    } catch (err) {
      setSemResult({
        ok: false,
        query: semQuery,
        hits: [],
        sources_scanned: [],
        synthesized_answer: "",
        used_ai: false,
        message: err instanceof Error ? err.message : "Errore ricerca semantica.",
      });
    } finally {
      setSemBusy(false);
    }
  };

  // --- Azioni RAG Documenti ---
  /**
   * Avvia l'indicizzazione delle cartelle locali autorizzate.
   *
   * @param force - Se `false` esegue una scansione incrementale; se `true` ricalcola l'intero indice.
   */
  const handleRagIndex = async (force: boolean) => {
    setRagBusy(true);
    setRagIndexMsg(force ? "Re-indicizzazione completa in corso..." : "Indicizzazione incrementale cartelle autorizzate...");
    try {
      const res: RagIndexResult = await getTransport().indexRagDocuments(force);
      setRagIndexMsg(res.message);
      await loadRagStatus();
    } catch (err) {
      setRagIndexMsg(err instanceof Error ? err.message : "Errore indicizzazione documenti.");
    } finally {
      setRagBusy(false);
    }
  };

  /**
   * Interroga l'indice RAG locale richiedendo al massimo gli 8 frammenti più pertinenti.
   * Usa lo stato `ragStatus?.total_docs` come fallback informativo in caso di errore di trasporto.
   */
  const handleRagSearch = async () => {
    if (!ragQuery.trim()) return;
    setRagBusy(true);
    try {
      setRagSearch(await getTransport().searchRagDocuments(ragQuery, 8));
    } catch (err) {
      setRagSearch({
        ok: false,
        query: ragQuery,
        hits: [],
        total_indexed_docs: ragStatus?.total_docs ?? 0,
        used_vectors: false,
        message: err instanceof Error ? err.message : "Errore ricerca documenti RAG.",
      });
    } finally {
      setRagBusy(false);
    }
  };

  /**
   * Svuota completamente l'indice RAG locale (documenti, chunk e vettori)
   * e azzera gli eventuali risultati di ricerca ancora mostrati a schermo.
   */
  const handleRagClear = async () => {
    setRagBusy(true);
    try {
      const next = await getTransport().clearRagIndex();
      setRagStatus(next);
      setRagSearch(null);
      setRagIndexMsg("Indice RAG svuotato.");
    } catch (err) {
      setRagIndexMsg(err instanceof Error ? err.message : "Errore pulizia indice RAG.");
    } finally {
      setRagBusy(false);
    }
  };

  /**
   * Aggiorna la preferenza persistente `rag_auto_inject`, che decide se i frammenti
   * RAG pertinenti debbano essere iniettati automaticamente nel contesto delle chat AI.
   *
   * @param enabled - `true` per attivare l'iniezione automatica, `false` per solo uso manuale.
   */
  const handleRagAutoInjectToggle = async (enabled: boolean) => {
    setRagBusy(true);
    try {
      await getTransport().saveSettings({ rag_auto_inject: enabled });
      await loadRagStatus();
      setRagIndexMsg(
        enabled
          ? "Iniezione automatica dei contesti RAG attivata per la chat."
          : "Iniezione automatica disattivata (resta attivo il comando manuale).",
      );
    } catch (err) {
      setRagIndexMsg(err instanceof Error ? err.message : "Errore aggiornamento preferenza RAG.");
    } finally {
      setRagBusy(false);
    }
  };

  // --- Azioni Riunioni & Dettatura Vocale ---
  /**
   * Avvia la dettatura continua in italiano tramite Web Speech API.
   * Se il browser/WebView non espone il costruttore nativo (o prefissato `webkit`),
   * informa l'utente che può comunque incollare o scrivere manualmente la trascrizione.
   * Solo i segmenti con `isFinal === true` vengono accodati alla trascrizione per evitare duplicati.
   */
  const startRecording = () => {
    // Su Android WebView `SpeechRecognition` spesso resta silenziosa: usa il microfono
    // nativo `AtlasAndroid.startVoiceRecognition()` e accoda il testo riconosciuto.
    const winAndroid = window as unknown as {
      AtlasAndroid?: { startVoiceRecognition?: () => boolean };
      __atlasAndroidVoiceResult?: (text: string) => void;
      __atlasAndroidVoiceError?: (msg: string) => void;
    };
    if (winAndroid.AtlasAndroid?.startVoiceRecognition) {
      stopRecording();
      const prevOnResult = winAndroid.__atlasAndroidVoiceResult;
      const prevOnError = winAndroid.__atlasAndroidVoiceError;
      const restore = () => {
        winAndroid.__atlasAndroidVoiceResult = prevOnResult;
        winAndroid.__atlasAndroidVoiceError = prevOnError;
        setRecording(false);
      };
      setRecording(true);
      setMtgStatus("In ascolto dal microfono Android...");
      winAndroid.__atlasAndroidVoiceResult = (text: string) => {
        const piece = (text || "").trim();
        if (piece) {
          setMtgTranscript((prev) => (prev ? `${prev}\n${piece}` : piece));
          setMtgStatus("Testo trascritto. Premi di nuovo 'Avvia Dettatura' per continuare.");
        } else {
          setMtgStatus("Nessun testo rilevato dal microfono.");
        }
        restore();
      };
      winAndroid.__atlasAndroidVoiceError = (msg: string) => {
        setMtgStatus(msg || "Dettatura vocale interrotta.");
        restore();
      };
      try {
        winAndroid.AtlasAndroid.startVoiceRecognition();
      } catch {
        setMtgStatus("Impossibile avviare il microfono Android.");
        restore();
      }
      return;
    }

    const win = window as unknown as {
      SpeechRecognition?: new () => SpeechRecLike;
      webkitSpeechRecognition?: new () => SpeechRecLike;
    };
    const Ctor = win.SpeechRecognition || win.webkitSpeechRecognition;
    if (!Ctor) {
      setMtgStatus("Dettatura vocale Web Speech non disponibile qui: incolla o scrivi il testo.");
      return;
    }
    stopRecording();
    const rec = new Ctor();
    rec.continuous = true;
    rec.interimResults = true;
    rec.lang = "it-IT";
    rec.onresult = (evt) => {
      const results = evt.results;
      if (!results) return;
      // Scansiona solo i risultati nuovi a partire da `resultIndex` consolidando quelli definitivi.
      for (let i = evt.resultIndex ?? 0; i < results.length; i += 1) {
        const item = results[i];
        if (item?.isFinal && item[0]?.transcript) {
          const piece = item[0].transcript.trim();
          if (piece) {
            setMtgTranscript((prev) => (prev ? `${prev}\n${piece}` : piece));
          }
        }
      }
    };
    rec.onerror = () => {
      stopRecording();
      setMtgStatus("Registrazione vocale interrotta.");
    };
    rec.onend = () => {
      stopRecording();
    };
    speechRef.current = rec;
    setRecordSec(0);
    setRecording(true);
    setMtgStatus("Dettatura riunione attiva...");
    recTimerRef.current = window.setInterval(() => {
      setRecordSec((prev) => prev + 1);
    }, 1000);
    try {
      rec.start();
    } catch {
      stopRecording();
    }
  };

  /**
   * Avvia o interrompe la registrazione audio continua via `MediaRecorder` e la invia
   * a Whisper STT locale offline (`transcribeWithLocalWhisper`) al termine, consentendo
   * di trascrivere lunghi verbali senza limiti di durata della Web Speech API.
   */
  const toggleWhisperRecording = async () => {
    if (whisperRec && mediaRecRef.current) {
      try {
        mediaRecRef.current.stop();
      } catch { }
      setWhisperRec(false);
      return;
    }
    if (!navigator.mediaDevices?.getUserMedia || typeof MediaRecorder === "undefined") {
      setMtgStatus("Registrazione audio continua (MediaRecorder) non supportata qui.");
      return;
    }
    stopRecording();
    try {
      const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
      const recorder = new MediaRecorder(stream);
      mediaChunksRef.current = [];
      recorder.ondataavailable = (ev) => {
        if (ev.data && ev.data.size > 0) mediaChunksRef.current.push(ev.data);
      };
      recorder.onstop = async () => {
        stream.getTracks().forEach((t) => t.stop());
        if (recTimerRef.current !== null) {
          window.clearInterval(recTimerRef.current);
          recTimerRef.current = null;
        }
        const blob = new Blob(mediaChunksRef.current, { type: recorder.mimeType || "audio/webm" });
        mediaChunksRef.current = [];
        if (blob.size < 256) {
          setMtgStatus("Registrazione troppo breve o vuota.");
          return;
        }
        setMtgBusy(true);
        setMtgStatus("Trascrizione locale con Whisper STT offline in corso...");
        try {
          const res = await transcribeWithLocalWhisper(blob, "it");
          const piece = (res.text || "").trim();
          if (res.ok && piece) {
            setMtgTranscript((prev) => (prev ? `${prev}\n${piece}` : piece));
            setMtgStatus(`Trascrizione Whisper completata (${res.engine}).`);
          } else {
            setMtgStatus(res.error || "Whisper non ha restituito testo.");
          }
        } catch (err) {
          setMtgStatus(extractErrMsg(err, "Errore trascrizione Whisper locale."));
        } finally {
          setMtgBusy(false);
        }
      };
      mediaRecRef.current = recorder;
      setRecordSec(0);
      setWhisperRec(true);
      setMtgStatus("Registrazione continua Whisper attiva...");
      recTimerRef.current = window.setInterval(() => setRecordSec((prev) => prev + 1), 1000);
      recorder.start();
    } catch (err) {
      setWhisperRec(false);
      setMtgStatus(extractErrMsg(err, "Impossibile avviare la registrazione audio."));
    }
  };

  /**
   * Invia la trascrizione corrente al backend per generare sintesi, decisioni e action item,
   * fermando prima l'eventuale dettatura in corso. In caso di successo resetta il form
   * e ricarica l'elenco dei verbali salvati.
   */
  const handleAnalyzeMeeting = async () => {
    if (!mtgTranscript.trim()) {
      setMtgStatus("Inserisci o detta il testo della riunione.");
      return;
    }
    if (recording) stopRecording();
    setMtgBusy(true);
    setMtgStatus("Sintesi ed estrazione punti d'azione...");
    try {
      await getTransport().analyzeMeetingTranscript(
        mtgTitle || "Riunione Operativa",
        mtgTranscript,
        recordSec,
        mtgUseAi,
      );
      setMtgTitle("");
      setMtgTranscript("");
      setRecordSec(0);
      setMtgStatus("Verbale riunione salvato con successo.");
      await loadMeetings();
    } catch (err) {
      setMtgStatus(extractErrMsg(err, "Errore analisi riunione."));
    } finally {
      setMtgBusy(false);
    }
  };

  /**
   * Esporta un singolo punto d'azione di un verbale verso gli Appunti locali oppure come
   * attività nel Workspace collegato. Se viene salvato come appunto notifica l'evento
   * globale `atlas:memory-updated` così i pannelli memoria si aggiornano automaticamente.
   *
   * @param meetingId - Identificatore del verbale di origine.
   * @param actionId - Identificatore del punto d'azione da esportare.
   * @param target - Destinazione dell'esportazione (`"note"` o `"workspace_task"`).
   */
  const handleExportMeetingAction = async (
    meetingId: string,
    actionId: string,
    target: "note" | "workspace_task",
  ) => {
    setMtgBusy(true);
    try {
      const res = await getTransport().exportMeetingAction(meetingId, actionId, target);
      setMtgStatus(res.message);
      if (target === "note" && res.ok) {
        window.dispatchEvent(new CustomEvent("atlas:memory-updated"));
      }
      await loadMeetings();
    } catch (err) {
      setMtgStatus(err instanceof Error ? err.message : "Errore esportazione azione.");
    } finally {
      setMtgBusy(false);
    }
  };

  // --- Azioni Messaggistica (Telegram Bot API & WhatsApp wa.me) ---
  /**
   * Salva la configurazione messaggistica. Il token Telegram viene inviato solo se l'utente
   * ha digitato un nuovo valore (`undefined` preserva il segreto già cifrato nel Vault) e
   * l'input locale viene subito svuotato dopo il salvataggio.
   */
  const handleSaveMessagingCfg = async () => {
    setMsgBusy(true);
    try {
      const st = await getTransport().saveMessagingConfig({
        telegram_bot_token: tgTokenInput.trim() || undefined,
        telegram_default_chat_id: tgDefaultChat,
        whatsapp_default_country_code: waPrefix,
        require_confirm_send: requireConfirm,
      });
      setMsgState(st);
      setTgTokenInput("");
      setMsgStatus("Configurazione messaggistica salvata (token cifrato nel Vault).");
    } catch (err) {
      setMsgStatus(extractErrMsg(err, "Errore salvataggio configurazione."));
    } finally {
      setMsgBusy(false);
    }
  };

  /**
   * Inserisce un nuovo contatto rapido nella rubrica Telegram/WhatsApp locale.
   * Passa `id: ""` perché la generazione dell'ID univoco è demandata al backend.
   */
  const handleAddContact = async () => {
    if (!contactName.trim() || !contactHandle.trim()) return;
    setMsgBusy(true);
    try {
      await getTransport().upsertMessagingContact({
        id: "",
        name: contactName,
        channel: contactChannel,
        handle: contactHandle,
        notes: "",
      });
      setContactName("");
      setContactHandle("");
      await loadMessaging();
    } catch (err) {
      setMsgStatus(err instanceof Error ? err.message : "Errore salvataggio contatto.");
    } finally {
      setMsgBusy(false);
    }
  };

  /**
   * Richiede al backend il polling della inbox Telegram (tramite Bot API) e aggiorna
   * lo stato locale con i nuovi messaggi ricevuti.
   */
  const handleSyncTelegram = async () => {
    if (!msgState?.config.telegram_token_saved && !tgTokenInput.trim()) {
      setMsgStatus(
        "Inserisci e salva prima il Telegram Bot Token (@BotFather) per sincronizzare l'inbox.",
      );
      return;
    }
    setMsgBusy(true);
    setMsgStatus("Sincronizzazione inbox Telegram...");
    try {
      const st = await getTransport().syncTelegramInbox();
      setMsgState(st);
      setMsgStatus(`Inbox Telegram aggiornata (${st.inbox.length} messaggi).`);
    } catch (err) {
      setMsgStatus(extractErrMsg(err, "Errore sync Telegram."));
    } finally {
      setMsgBusy(false);
    }
  };

  /**
   * Prepara o invia un messaggio su Telegram o WhatsApp rispettando il guardrail di conferma.
   * - Se il backend risponde `requires_confirmation: true`, popola `pendingConfirm` mostrando
   *   l'anteprima con il pulsante "Conferma Invio Definitivo" senza trasmettere nulla.
   * - Se l'invio va a buon fine e include un `external_url` (es. link `wa.me` per WhatsApp),
   *   lo apre tramite il bridge nativo `openExternalUrl` o, in fallback, con `window.open`
   *   isolato (`noopener,noreferrer`).
   *
   * @param confirmed - `false` per il primo passaggio con possibile richiesta di conferma, `true` dopo conferma utente.
   */
  const handleSendMessage = async (confirmed: boolean) => {
    setMsgBusy(true);
    try {
      const res = await getTransport().sendQuickMessage(
        composeChannel,
        composeRecipient,
        composeText,
        confirmed,
      );
      if (res.requires_confirmation) {
        setPendingConfirm(res);
        setMsgStatus(res.message);
      } else {
        setPendingConfirm(null);
        setMsgStatus(res.message);
        if (res.ok) {
          setComposeText("");
          if (res.external_url) {
            if (getTransport().openExternalUrl) {
              await getTransport().openExternalUrl?.(res.external_url);
            } else {
              window.open(res.external_url, "_blank", "noopener,noreferrer");
            }
          }
        }
      }
    } catch (err) {
      setMsgStatus(extractErrMsg(err, "Errore invio messaggio."));
    } finally {
      setMsgBusy(false);
    }
  };

  return (
    <DraggableModal
      id="knowledge-modal"
      isOpen={isOpen}
      onClose={onClose}
      cardClassName="studio-modal-card"
      title={
        <span className="card-title-ico">
          <IconMessageSquare />
          HUB CONOSCENZA — MEMORIA SEMANTICA, RIUNIONI &amp; MESSAGGI
        </span>
      }
    >
      <div className="studio-tabs" role="tablist" aria-label="Pannelli Hub Conoscenza">
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === "semantic"}
          className={`studio-tab-btn${activeTab === "semantic" ? " active" : ""}`}
          onClick={() => setActiveTab("semantic")}
        >
          <IconSparkles />
          <span>Memoria Semantica</span>
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === "rag"}
          className={`studio-tab-btn${activeTab === "rag" ? " active" : ""}`}
          onClick={() => setActiveTab("rag")}
        >
          <IconDatabase />
          <span>RAG Documenti</span>
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === "meetings"}
          className={`studio-tab-btn${activeTab === "meetings" ? " active" : ""}`}
          onClick={() => setActiveTab("meetings")}
        >
          <IconNotes />
          <span>Riunioni &amp; Note Vocali</span>
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === "messaging"}
          className={`studio-tab-btn${activeTab === "messaging" ? " active" : ""}`}
          onClick={() => setActiveTab("messaging")}
        >
          <IconMessageSquare />
          <span>Telegram &amp; WhatsApp</span>
        </button>
      </div>

      <div className="studio-modal-body">

      {/* --- Tab 1: Memoria Semantica Trasversale --- */}
      {activeTab === "semantic" && (
        <div className="studio-pane">
          <div className="studio-inline-row">
            <input
              type="text"
              className="studio-input"
              placeholder="Fai una domanda trasversale (es. 'A che punto siamo con il progetto Apollo?')"
              value={semQuery}
              onChange={(e) => setSemQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") void handleSemanticSearch();
              }}
            />
            <button
              type="button"
              className="small-btn primary"
              disabled={semBusy}
              onClick={() => void handleSemanticSearch()}
            >
              <IconSparkles />
              <span>Cerca &amp; Incrocia</span>
            </button>
          </div>

          <div className="studio-inline-row">
            <label className="studio-check-label">
              <input
                type="checkbox"
                checked={semIncludeEmail}
                onChange={(e) => setSemIncludeEmail(e.target.checked)}
              />
              <span>Includi Email Workspace recenti</span>
            </label>
            <label className="studio-check-label">
              <input
                type="checkbox"
                checked={semUseAi}
                onChange={(e) => setSemUseAi(e.target.checked)}
              />
              <span>Genera risposta sintetizzata con AI</span>
            </label>
          </div>

          {semResult && (
            <>
              <div className="studio-status-line">
                {semResult.message}
                {semResult.sources_scanned.length > 0 &&
                  ` · Fonti: ${semResult.sources_scanned.join(" · ")}`}
              </div>

              {semResult.synthesized_answer && (
                <div className="studio-result-box">
                  <div className="studio-result-head">
                    <strong>Sintesi Trasversale {semResult.used_ai ? "(AI)" : "(Locale)"}</strong>
                    <button
                      type="button"
                      className="small-btn primary"
                      onClick={() => {
                        askAtlasPrompt(
                          `Domanda: ${semResult.query}\n\nContesto incrociato:\n${semResult.synthesized_answer}`,
                        );
                        onClose();
                      }}
                    >
                      Approfondisci in Chat
                    </button>
                  </div>
                  <pre className="studio-result-text">{semResult.synthesized_answer}</pre>
                </div>
              )}

              <div className="knowledge-hits-list">
                {semResult.hits.map((h) => (
                  <div key={`${h.source_kind}-${h.id}`} className="knowledge-hit-card">
                    <div className="routine-card-head">
                      <span className={`knowledge-src-badge src-${h.source_kind}`}>
                        {SOURCE_LABELS[h.source_kind] || h.source_kind}
                      </span>
                      <strong>{h.title}</strong>
                      <span className="routine-trigger-badge">{Math.round(h.score)}%</span>
                    </div>
                    <div className="routine-card-desc">{h.snippet}</div>
                    <div className="routine-card-meta">
                      {h.origin_detail}
                      {h.date ? ` · ${h.date}` : ""}
                    </div>
                  </div>
                ))}
              </div>
            </>
          )}
        </div>
      )}

      {/* --- Tab 2: Indice e Ricerca RAG Documenti Locali --- */}
      {activeTab === "rag" && (
        <div className="studio-pane">
          <div className="studio-editor-card">
            <div className="studio-result-head">
              <strong>
                Indice Locale: {ragStatus?.total_docs ?? 0} documenti · {ragStatus?.total_chunks ?? 0} frammenti ·{" "}
                {ragStatus?.total_vectors ?? 0} vettori
              </strong>
              <span className="routine-trigger-badge">
                {ragStatus?.embedding_model || "FTS5 + TF Locale"}
              </span>
            </div>
            <div className="routine-card-meta">
              Cartelle autorizzate:{" "}
              {ragStatus?.allowed_dirs?.length
                ? ragStatus.allowed_dirs.join(" · ")
                : "Nessuna configurata (usa Workspace / File per autorizzarle)"}
            </div>
            <div className="studio-inline-row">
              <button
                type="button"
                className="small-btn primary"
                disabled={ragBusy}
                onClick={() => void handleRagIndex(false)}
              >
                <IconRefresh />
                <span>Indicizza Cartelle</span>
              </button>
              <button
                type="button"
                className="small-btn"
                disabled={ragBusy}
                onClick={() => void handleRagIndex(true)}
              >
                <span>Re-indicizza Tutto</span>
              </button>
              <button
                type="button"
                className="small-btn"
                disabled={ragBusy || (ragStatus?.total_docs ?? 0) === 0}
                onClick={() => void handleRagClear()}
              >
                <span>Svuota Indice</span>
              </button>
            </div>
            <label className="studio-check-label">
              <input
                type="checkbox"
                checked={ragStatus?.auto_inject ?? true}
                disabled={ragBusy}
                onChange={(e) => void handleRagAutoInjectToggle(e.target.checked)}
              />
              <span>Inietta automaticamente i frammenti RAG pertinenti nelle risposte chat</span>
            </label>
          </div>

          {ragIndexMsg && <div className="studio-status-line">{ragIndexMsg}</div>}

          <div className="studio-inline-row">
            <input
              type="text"
              className="studio-input"
              placeholder="Cerca concetti, clausole o parole chiave nei PDF, DOCX, Markdown e codice..."
              value={ragQuery}
              onChange={(e) => setRagQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") void handleRagSearch();
              }}
            />
            <button
              type="button"
              className="small-btn primary"
              disabled={ragBusy || !ragQuery.trim()}
              onClick={() => void handleRagSearch()}
            >
              <IconSparkles />
              <span>Cerca RAG</span>
            </button>
          </div>

          {ragSearch && (
            <>
              <div className="studio-status-line">{ragSearch.message}</div>
              <div className="knowledge-hits-list">
                {ragSearch.hits.map((hit) => (
                  <div key={`${hit.doc_path}-${hit.chunk_index}`} className="knowledge-hit-card">
                    <div className="routine-card-head">
                      <span className="knowledge-src-badge src-rag_doc">{hit.page_label || "Chunk"}</span>
                      <strong>{hit.doc_name}</strong>
                      <span className="routine-trigger-badge">
                        {hit.match_kind} · {Math.round(hit.score * 100)}%
                      </span>
                    </div>
                    <div className="routine-card-desc">{hit.snippet}</div>
                    <div className="knowledge-action-row">
                      <span className="routine-card-meta">{hit.doc_path}</span>
                      <button
                        type="button"
                        className="small-btn"
                        onClick={() => {
                          askAtlasPrompt(
                            `Analizza questo estratto da "${hit.doc_name}" (${hit.page_label}):\n\n${hit.content}`,
                          );
                          onClose();
                        }}
                      >
                        Chiedi ad ATLAS
                      </button>
                    </div>
                  </div>
                ))}
              </div>
            </>
          )}

          {ragStatus && ragStatus.docs.length > 0 && (
            <div className="knowledge-sublist">
              <div className="studio-status-line">Documenti indicizzati ({ragStatus.docs.length})</div>
              {ragStatus.docs.slice(0, 25).map((doc) => (
                <div key={doc.path} className="knowledge-action-row">
                  <span>
                    <strong>{doc.name}</strong> ({doc.ext.toUpperCase()} · {doc.page_count} pag. · {doc.chunk_count} chunk)
                  </span>
                  <span className="routine-card-meta">{Math.max(1, Math.round(doc.size_bytes / 1024))} KB</span>
                </div>
              ))}
            </div>
          )}
        </div>
      )}

      {/* --- Tab 3: Trascrizione, Analisi Verbali Riunioni ed Export PDF/Azioni --- */}
      {activeTab === "meetings" && (
        <div className="studio-pane">
          <div className="studio-editor-card">
            <div className="studio-inline-row">
              <input
                type="text"
                className="studio-input"
                placeholder="Titolo riunione o nota vocale"
                value={mtgTitle}
                onChange={(e) => setMtgTitle(e.target.value)}
              />
              {!recording ? (
                <button type="button" className="small-btn" disabled={whisperRec} onClick={startRecording}>
                  <IconMic />
                  <span>Avvia Dettatura</span>
                </button>
              ) : (
                <button type="button" className="small-btn primary" onClick={stopRecording}>
                  <IconMic />
                  <span>Stop ({formatDuration(recordSec)})</span>
                </button>
              )}
              {whisperReady && (
                <button
                  type="button"
                  className={`small-btn${whisperRec ? " primary" : ""}`}
                  disabled={mtgBusy || recording}
                  onClick={() => void toggleWhisperRecording()}
                  title="Registra audio continuo e trascrive offline con Whisper locale"
                >
                  <IconMic />
                  <span>{whisperRec ? `Stop Whisper (${formatDuration(recordSec)})` : "Registra (Whisper)"}</span>
                </button>
              )}
            </div>
            <textarea
              className="studio-textarea"
              rows={5}
              placeholder="Detta in tempo reale oppure incolla la trascrizione di riunione / nota vocale..."
              value={mtgTranscript}
              onChange={(e) => setMtgTranscript(e.target.value)}
            />
            <div className="studio-inline-row">
              <label className="studio-check-label">
                <input
                  type="checkbox"
                  checked={mtgUseAi}
                  onChange={(e) => setMtgUseAi(e.target.checked)}
                />
                <span>Estrazione strutturata AI (con fallback offline)</span>
              </label>
              <button
                type="button"
                className="small-btn primary"
                disabled={mtgBusy}
                onClick={() => void handleAnalyzeMeeting()}
              >
                <IconSparkles />
                <span>Sintetizza &amp; Estrai Azioni</span>
              </button>
            </div>
          </div>

          {mtgStatus && <div className="studio-status-line">{mtgStatus}</div>}

          <div className="routines-list">
            {meetings.map((m) => (
              <div key={m.id} className="studio-result-box">
                <div className="studio-result-head">
                  <div>
                    <strong>{m.title}</strong>
                    <div className="routine-card-meta">
                      {m.created_at}
                      {m.duration_sec > 0 ? ` · ${formatDuration(m.duration_sec)}` : ""}
                    </div>
                  </div>
                  {/* Pulsante PDF per stampa/salvataggio locale del verbale ed eliminazione record. */}
                  <div style={{ display: "inline-flex", gap: "6px" }}>
                    <button
                      type="button"
                      className="small-btn"
                      onClick={() => exportMeetingPdfReport(m)}
                      title="Esporta o stampa il verbale in PDF"
                    >
                      PDF
                    </button>
                    <button
                      type="button"
                      className="small-btn"
                      onClick={() => void getTransport().deleteMeeting(m.id).then(setMeetings)}
                    >
                      Elimina
                    </button>
                  </div>
                </div>
                <p className="focus-report-summary">{m.summary}</p>
                {m.decisions.length > 0 && (
                  <div className="knowledge-sublist">
                    <span className="studio-media-cap">DECISIONI</span>
                    {m.decisions.map((d, idx) => (
                      <div key={idx} className="routine-card-meta">
                        • {d}
                      </div>
                    ))}
                  </div>
                )}
                {m.action_items.length > 0 && (
                  <div className="knowledge-sublist">
                    <span className="studio-media-cap">PUNTI D&apos;AZIONE</span>
                    {m.action_items.map((act) => (
                      <div key={act.id} className="knowledge-action-row">
                        <span className="routine-card-desc">
                          {act.text}
                          {act.due_hint ? ` (${act.due_hint})` : ""}
                        </span>
                        <div className="studio-result-tools">
                          <button
                            type="button"
                            className="small-btn"
                            disabled={mtgBusy || act.saved_as_note}
                            onClick={() => void handleExportMeetingAction(m.id, act.id, "note")}
                          >
                            {act.saved_as_note ? "Negli Appunti ✓" : "+ Appunti"}
                          </button>
                          <button
                            type="button"
                            className="small-btn primary"
                            disabled={mtgBusy || act.exported_to_task}
                            onClick={() =>
                              void handleExportMeetingAction(m.id, act.id, "workspace_task")
                            }
                          >
                            {act.exported_to_task ? "Task Creato ✓" : "+ Task Workspace"}
                          </button>
                        </div>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            ))}
          </div>
        </div>
      )}

      {/* --- Tab 4: Messaggistica Telegram Bot API & WhatsApp wa.me Protetta --- */}
      {activeTab === "messaging" && (
        <div className="studio-pane">
          <div className="studio-editor-card">
            <div className="studio-media-cap">CONFIGURAZIONE CANALI GRATUITI &amp; GUARDRAIL</div>
            <div className="studio-editor-grid">
              <input
                type="password"
                className="studio-input"
                placeholder={
                  msgState?.config.telegram_token_saved
                    ? "Telegram Bot Token salvato nel Vault (inserisci per sostituire)"
                    : "Telegram Bot Token (@BotFather)"
                }
                value={tgTokenInput}
                onChange={(e) => setTgTokenInput(e.target.value)}
              />
              <input
                type="text"
                className="studio-input"
                placeholder="Chat ID Telegram predefinita"
                value={tgDefaultChat}
                onChange={(e) => setTgDefaultChat(e.target.value)}
              />
              <input
                type="text"
                className="studio-input"
                placeholder="Prefisso WhatsApp (es. +39)"
                value={waPrefix}
                onChange={(e) => setWaPrefix(e.target.value)}
              />
            </div>
            <div className="studio-inline-row">
              <label className="studio-check-label">
                <input
                  type="checkbox"
                  checked={requireConfirm}
                  onChange={(e) => setRequireConfirm(e.target.checked)}
                />
                <span>Richiedi sempre conferma esplicita prima di inviare</span>
              </label>
              <button
                type="button"
                className="small-btn primary"
                disabled={msgBusy}
                onClick={() => void handleSaveMessagingCfg()}
              >
                Salva Impostazioni
              </button>
              <button
                type="button"
                className="small-btn"
                disabled={msgBusy}
                onClick={() => void handleSyncTelegram()}
              >
                <IconRefresh />
                <span>Sincronizza Inbox Telegram</span>
              </button>
            </div>
          </div>

          {msgStatus && <div className="studio-status-line">{msgStatus}</div>}

          <div className="studio-status-line" role="note">
            <strong>Telegram:</strong> invio e sincronizzazione inbox tramite Bot API gratuita.{" "}
            <strong>WhatsApp:</strong> solo invio rapido tramite link <code>wa.me</code>{" "}
            (WhatsApp non offre API gratuite per leggere o sincronizzare le chat personali).
          </div>

          <div className="studio-snippet-grid">
            <div className="studio-result-box">
              <div className="studio-media-cap">CONTATTI RAPIDI &amp; INBOX TELEGRAM</div>
              <div className="studio-inline-row">
                <select
                  className="studio-select"
                  style={{ minWidth: 120 }}
                  value={contactChannel}
                  onChange={(e) =>
                    setContactChannel(e.target.value === "whatsapp" ? "whatsapp" : "telegram")
                  }
                >
                  <option value="telegram">Telegram</option>
                  <option value="whatsapp">WhatsApp</option>
                </select>
                <input
                  type="text"
                  className="studio-input"
                  placeholder="Nome"
                  value={contactName}
                  onChange={(e) => setContactName(e.target.value)}
                />
                <input
                  type="text"
                  className="studio-input"
                  placeholder="Chat ID / Numero"
                  value={contactHandle}
                  onChange={(e) => setContactHandle(e.target.value)}
                />
                <button
                  type="button"
                  className="small-btn"
                  disabled={msgBusy}
                  onClick={() => void handleAddContact()}
                >
                  + Contatto
                </button>
              </div>

              {(msgState?.contacts || []).map((c) => (
                <div key={c.id} className="knowledge-action-row">
                  <button
                    type="button"
                    className="studio-snippet-select"
                    onClick={() => {
                      setComposeChannel(c.channel === "whatsapp" ? "whatsapp" : "telegram");
                      setComposeRecipient(c.handle);
                    }}
                  >
                    <span className="studio-snippet-title">{c.name}</span>
                    <span className="studio-snippet-meta">
                      {c.channel.toUpperCase()} · {c.handle}
                    </span>
                  </button>
                  <button
                    type="button"
                    className="small-btn"
                    onClick={() =>
                      void getTransport()
                        .deleteMessagingContact(c.id)
                        .then(() => loadMessaging())
                    }
                  >
                    ✕
                  </button>
                </div>
              ))}

              {(msgState?.inbox || []).slice(0, 8).map((item) => (
                <div key={item.id} className="notif-digest-row">
                  <div className="routine-card-head">
                    <strong>{item.sender_name}</strong>
                    <span className="routine-card-meta">{item.timestamp}</span>
                  </div>
                  <div className="routine-card-desc">{item.text}</div>
                  <button
                    type="button"
                    className="small-btn"
                    onClick={() => {
                      setComposeChannel("telegram");
                      setComposeRecipient(item.chat_id);
                      setComposeText(`Ciao ${item.sender_name.split(" ")[0]}, `);
                    }}
                  >
                    Rispondi a {item.chat_id}
                  </button>
                </div>
              ))}
            </div>

            <div className="studio-result-box">
              <div className="studio-media-cap">INVIO RISPOSTA RAPIDA (PROTETTO)</div>
              <div className="studio-modes-row">
                <button
                  type="button"
                  className={`studio-mode-pill${composeChannel === "telegram" ? " active" : ""}`}
                  onClick={() => setComposeChannel("telegram")}
                >
                  Telegram Bot
                </button>
                <button
                  type="button"
                  className={`studio-mode-pill${composeChannel === "whatsapp" ? " active" : ""}`}
                  onClick={() => setComposeChannel("whatsapp")}
                >
                  WhatsApp (wa.me)
                </button>
              </div>
              <input
                type="text"
                className="studio-input"
                placeholder={
                  composeChannel === "telegram"
                    ? "Chat ID destinatario Telegram"
                    : "Numero WhatsApp (es. 3331234567)"
                }
                value={composeRecipient}
                onChange={(e) => setComposeRecipient(e.target.value)}
              />
              <textarea
                className="studio-textarea"
                rows={4}
                placeholder="Scrivi il messaggio da inviare..."
                value={composeText}
                onChange={(e) => setComposeText(e.target.value)}
              />
              <button
                type="button"
                className="small-btn primary studio-inline-btn"
                disabled={msgBusy}
                onClick={() => void handleSendMessage(false)}
              >
                Prepara / Invia Messaggio
              </button>

              {/* Anteprima bloccante per conferma esplicita prima dell'invio definitivo. */}
              {pendingConfirm && (
                <div className="msg-action-confirm">
                  <div className="msg-action-summary">
                    Confermi l&apos;invio su <strong>{pendingConfirm.channel.toUpperCase()}</strong> a{" "}
                    <code>{pendingConfirm.recipient}</code>?
                  </div>
                  <pre className="studio-result-text">{pendingConfirm.preview_text}</pre>
                  <div className="msg-action-buttons">
                    <button
                      type="button"
                      className="small-btn primary"
                      disabled={msgBusy}
                      onClick={() => void handleSendMessage(true)}
                    >
                      Conferma Invio Definitivo
                    </button>
                    <button
                      type="button"
                      className="small-btn"
                      onClick={() => setPendingConfirm(null)}
                    >
                      Annulla
                    </button>
                  </div>
                </div>
              )}
            </div>
          </div>
        </div>
      )}
      <ObsidianVaultCard />
      <PaperlessDocsCard />
      </div>
    </DraggableModal>
  );
}

// ============================================================================
// 3. Definizione Plugin Esportata (Registrazione in `PluginRegistry`)
// ============================================================================

/**
 * Descrittore registrato in `PluginRegistry` per esporre l'Hub Conoscenza come
 * modale draggable accessibile dal menu Widget di ATLAS (posizione `order: 27`).
 */
export const knowledgePlugin: AtlasPluginDefinition = {
  id: "knowledge",
  title: "Hub Conoscenza",
  description: "Memoria semantica trasversale, verbali riunioni e messaggistica Telegram/WhatsApp.",
  slot: "modal",
  order: 27,
  showInWidgetsMenu: true,
  icon: <IconMessageSquare />,
  render: KnowledgeModalPlugin,
};
