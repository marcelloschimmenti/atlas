/**
 * ATLAS HUD Plugin — Studio Produttività (Fase 11)
 *
 * Ruolo del file:
 *   Registra nello slot `modal` del `PluginRegistry` il pannello modulare
 *   "Studio", che riunisce tre strumenti locali/integrati a zero costi esterni:
 *   1) Visione Fotocamera & Schermo: acquisizione webcam live (via WebRTC
 *      `getUserMedia` + snapshot canvas ridimensionato), upload immagine con
 *      limite dimensionale di 6 MB, cattura dello schermo corrente via backend,
 *      modalità OCR / Debug Errori / Tabelle, lettura TTS e salvataggio opzionale
 *      negli appunti.
 *   2) Clipboard Intelligente: lettura sicura della clipboard OS tramite
 *      trasporto nativo con fallback sulla Web Clipboard API, seguita da
 *      trasformazioni AI rapide (riassunto, traduzioni, correzione, estrazione
 *      task, spiegazione codice) o prompt personalizzato.
 *   3) Snippet & Template Riutilizzabili: CRUD completo persistito in SQLite,
 *      ricerca per titolo/categoria/keyword trigger (`/slug`), sostituzione
 *      immediata segnaposto (`{{oggetto}}`, `{{note}}`, `{{data}}`, `{{ora}}`)
 *      e rifinitura AI facoltativa.
 *
 * Architettura e flusso dati:
 *   - Comunica con il backend tramite `getTransport()` (`analyzeImage`,
 *     `analyzeScreenContext`, `readClipboard`, `processClipboard`,
 *     `listSnippets`, `upsertSnippet`, `deleteSnippet`, `generateSnippet`).
 *   - Notifica eventuali nuovi appunti creati dalla Vision o dalla Clipboard
 *     emettendo l'evento DOM `atlas:memory-updated` affinché altri pannelli si
 *     riallineino automaticamente.
 *   - Si integra con chat e TTS tramite `useAtlasPluginData()`.
 *
 * Vincoli di sicurezza e fallback:
 *   - Le tracce della webcam vengono sempre rilasciate alla chiusura della
 *     modale e allo smontaggio del componente per non lasciare accesa la camera.
 *   - La copia negli appunti gestisce sia contesti sicuri HTTPS/Tauri sia il
 *     ripiego classico via `<textarea>` nascosta.
 */

import { useCallback, useEffect, useRef, useState, type ChangeEvent } from "react";
import { useAtlasPluginData } from "../../core/atlasContext";
import type { AtlasPluginDefinition, PluginRenderProps } from "../../core/pluginRegistry";
import { getTransport } from "../../core/transport";
import type {
  ClipboardActionKind,
  SnippetTemplate,
  VisionAnalysisMode,
} from "../../core/types";
import { DraggableModal } from "../components/DraggableModal";
import { IconCamera, IconCheck, IconClipboard, IconCopy, IconRefresh, IconSpeaker, IconSparkles } from "../icons";

// ============================================================================
// 1. Tipi Interni, Costanti UI & Helper Puri
// ============================================================================

/** Identificatori delle tre schede interne dello Studio Produttività. */
type StudioTab = "vision" | "clipboard" | "snippets";

/** Modalità di analisi visiva selezionabili per webcam, file caricati e cattura schermo. */
const VISION_MODES: Array<{ id: VisionAnalysisMode; label: string; hint: string }> = [
  { id: "general", label: "Generale", hint: "Descrive oggetti, documenti o scene" },
  { id: "ocr", label: "Estrai Testo (OCR)", hint: "Trascrive tutto il testo leggibile" },
  { id: "error_debug", label: "Debug Errori / Log", hint: "Individua bug, stack trace e soluzioni" },
  { id: "table_extract", label: "Tabelle & Dati", hint: "Converte tabelle in Markdown ordinato" },
];

/** Trasformazioni rapide disponibili per il contenuto letto dalla clipboard. */
const CLIPBOARD_ACTIONS: Array<{ id: ClipboardActionKind; label: string }> = [
  { id: "summarize", label: "Riassumi" },
  { id: "translate_it", label: "Traduci IT" },
  { id: "translate_en", label: "Translate EN" },
  { id: "fix_grammar", label: "Correggi" },
  { id: "extract_actions", label: "Estrai Task" },
  { id: "explain_code", label: "Spiega Codice" },
  { id: "save_note", label: "Salva Appunto" },
];

/**
 * Copia in sicurezza del testo negli appunti di sistema.
 * Prova prima la moderna Async Clipboard API (disponibile solo in contesti sicuri)
 * e, se assente o rifiutata, ripiega su una `<textarea>` temporanea fuori vista
 * con `document.execCommand("copy")`.
 *
 * @param text Stringa da copiare.
 * @returns `true` se almeno una strategia ha avuto successo, `false` altrimenti.
 */
async function copyToClipboardSafe(text: string): Promise<boolean> {
  if (!text) return false;
  // Su Android nativo usa prima ClipboardManager per evitare blocchi WebView.
  try {
    const bridge = (window as unknown as { AtlasAndroid?: { writeClipboard?: (t: string) => boolean } }).AtlasAndroid;
    if (bridge?.writeClipboard && bridge.writeClipboard(text)) {
      return true;
    }
  } catch {
    // Prosegue con Web Clipboard API / fallback textarea
  }
  try {
    if (navigator.clipboard && window.isSecureContext) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // Fallback textarea sotto
  }
  try {
    // Strategia legacy per WebView o origin non HTTPS dove navigator.clipboard è bloccato.
    const ta = document.createElement("textarea");
    ta.value = text;
    ta.style.position = "fixed";
    ta.style.opacity = "0";
    document.body.appendChild(ta);
    ta.select();
    document.execCommand("copy");
    document.body.removeChild(ta);
    return true;
  } catch {
    return false;
  }
}

/**
 * Emette un evento globale sulla `window` per avvisare i pannelli collegati
 * (es. Appunti/Memoria) che una nuova voce è stata salvata dal flusso Studio.
 */
function notifyMemoryUpdated(): void {
  window.dispatchEvent(new CustomEvent("atlas:memory-updated"));
}

// ============================================================================
// 2. Componente Modale Studio (Visione / Clipboard / Snippet)
// ============================================================================

/**
 * Componente modale multi-scheda per Visione, Clipboard Intelligente e Snippet.
 *
 * @param props Proprietà standard fornite dal `PluginRegistry`.
 * @param props.isOpen Controlla la visibilità del pannello.
 * @param props.onClose Callback per chiudere la modale (ferma indirettamente la webcam).
 * @returns Elemento React contenente la `DraggableModal` di Studio.
 *
 * Effetti collaterali:
 *   - Accesso hardware alla webcam (`MediaStream`) con cleanup garantito.
 *   - Chiamate IPC/HTTP verso il trasporto ATLAS per analisi AI e CRUD SQLite.
 *   - Emissione evento `atlas:memory-updated` quando un risultato viene salvato come appunto.
 */
function StudioModalPlugin({ isOpen, onClose }: PluginRenderProps) {
  // Azioni globali per inviare risultati alla chat principale o leggerli con TTS.
  const { askAtlasPrompt, speakText } = useAtlasPluginData();
  // Scheda attualmente selezionata nel tablist.
  const [activeTab, setActiveTab] = useState<StudioTab>("vision");

  // --- Stato Visione Fotocamera & Schermo ---
  const [visionMode, setVisionMode] = useState<VisionAnalysisMode>("general");
  const [visionPrompt, setVisionPrompt] = useState("");
  const [visionSaveNote, setVisionSaveNote] = useState(false);
  const [visionBusy, setVisionBusy] = useState(false);
  const [visionPreviewUrl, setVisionPreviewUrl] = useState<string | null>(null);
  const [visionResult, setVisionResult] = useState("");
  const [visionStatus, setVisionStatus] = useState("");
  const [webcamActive, setWebcamActive] = useState(false);
  // Riferimenti al tag <video>, allo stream attivo (per release tracce) e all'input file nascosto.
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const mediaStreamRef = useRef<MediaStream | null>(null);
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  // --- Stato Clipboard Intelligente ---
  const [clipInput, setClipInput] = useState("");
  const [clipCustomPrompt, setClipCustomPrompt] = useState("");
  const [clipSaveNote, setClipSaveNote] = useState(false);
  const [clipBusy, setClipBusy] = useState(false);
  const [clipOutput, setClipOutput] = useState("");
  const [clipStatus, setClipStatus] = useState("");

  // --- Stato Snippet & Template ---
  const [snippets, setSnippets] = useState<SnippetTemplate[]>([]);
  const [snipFilter, setSnipFilter] = useState("");
  const [selectedSnipId, setSelectedSnipId] = useState("");
  const [snipSubject, setSnipSubject] = useState("");
  const [snipNotes, setSnipNotes] = useState("");
  const [snipUseAi, setSnipUseAi] = useState(false);
  const [snipRendered, setSnipRendered] = useState("");
  const [snipBusy, setSnipBusy] = useState(false);
  const [snipStatus, setSnipStatus] = useState("");
  const [editorOpen, setEditorOpen] = useState(false);
  const [editId, setEditId] = useState<string | null>(null);
  const [editTitle, setEditTitle] = useState("");
  const [editCategory, setEditCategory] = useState("Personale");
  const [editTrigger, setEditTrigger] = useState("");
  const [editBody, setEditBody] = useState("");
  // Tag dell'ultimo blocco copiato ("vision" | "clip" | "snip") per il feedback visivo temporaneo.
  const [copiedFlag, setCopiedFlag] = useState<string | null>(null);

  /**
   * Interrompe tutte le tracce hardware della webcam e scollega lo stream
   * dall'elemento `<video>`, liberando risorse e spegnendo il LED della camera.
   */
  const stopWebcam = useCallback(() => {
    if (mediaStreamRef.current) {
      for (const track of mediaStreamRef.current.getTracks()) {
        track.stop();
      }
      mediaStreamRef.current = null;
    }
    if (videoRef.current) {
      videoRef.current.srcObject = null;
    }
    setWebcamActive(false);
  }, []);

  /**
   * Ricarica dal database SQLite l'elenco aggiornato degli snippet e preserva
   * la selezione corrente se ancora esistente (altrimenti seleziona il primo).
   */
  const loadSnippetsList = useCallback(async () => {
    try {
      const list = await getTransport().listSnippets();
      setSnippets(list);
      if (list.length > 0) {
        setSelectedSnipId((cur) => (cur && list.some((s) => s.id === cur) ? cur : list[0].id));
      }
    } catch {
      // Ignora su trasporto non pronto
    }
  }, []);

  // Carica gli snippet all'apertura e spegne forzatamente la webcam alla chiusura.
  useEffect(() => {
    if (isOpen) {
      void loadSnippetsList();
    } else {
      stopWebcam();
    }
  }, [isOpen, loadSnippetsList, stopWebcam]);

  // Cleanup di sicurezza allo smontaggio definitivo del componente.
  useEffect(() => () => stopWebcam(), [stopWebcam]);

  // Collega lo stream video appena il tag <video> viene montato nel DOM dopo `setWebcamActive(true)`.
  useEffect(() => {
    if (!webcamActive || !videoRef.current || !mediaStreamRef.current) return;
    videoRef.current.srcObject = mediaStreamRef.current;
    void videoRef.current.play().catch(() => {});
  }, [webcamActive]);

  /**
   * Copia il testo indicato e attiva per 1,4 secondi il badge di conferma sul
   * pulsante associato al tag (`vision`, `clip` o `snip`).
   *
   * @param tag Identificativo della sezione di origine.
   * @param text Contenuto testuale da copiare.
   */
  const markCopied = (tag: string, text: string) => {
    void copyToClipboardSafe(text).then((ok) => {
      if (!ok) return;
      setCopiedFlag(tag);
      window.setTimeout(() => setCopiedFlag((c) => (c === tag ? null : c)), 1400);
    });
  };

  // --- Azioni Visione ---
  /**
   * Richiede l'accesso alla fotocamera (preferendo la camera posteriore su mobile
   * con `facingMode: "environment"`) e avvia l'anteprima live.
   * Se il runtime non espone `getUserMedia`, suggerisce le vie alternative.
   */
  const startWebcam = async () => {
    if (!navigator.mediaDevices?.getUserMedia) {
      setVisionStatus("Webcam non supportata qui: usa 'Carica Foto / File' o 'Analizza Schermo'.");
      return;
    }
    setVisionStatus("");
    try {
      const stream = await navigator.mediaDevices.getUserMedia({
        video: { facingMode: "environment", width: { ideal: 1280 }, height: { ideal: 720 } },
        audio: false,
      });
      mediaStreamRef.current = stream;
      setWebcamActive(true);
    } catch (err) {
      const msg = err instanceof Error ? err.message : "Accesso fotocamera negato.";
      setVisionStatus(`Fotocamera non disponibile: ${msg}`);
    }
  };

  /**
   * Estrae un fotogramma dal flusso `<video>`, lo ridimensiona proporzionalmente
   * entro una larghezza massima di 1280 px per contenere peso e latenza, lo codifica
   * in JPEG (qualità 0.88) e lo invia all'endpoint `analyzeImage`.
   */
  const captureAndAnalyzeWebcam = async () => {
    const video = videoRef.current;
    // Verifica che il frame abbia dimensioni reali prima di disegnare sul canvas.
    if (!video || video.videoWidth <= 0 || video.videoHeight <= 0) {
      setVisionStatus("Attendi l'avvio del flusso video prima di scattare.");
      return;
    }
    const maxW = 1280;
    const scale = video.videoWidth > maxW ? maxW / video.videoWidth : 1;
    const canvas = document.createElement("canvas");
    canvas.width = Math.round(video.videoWidth * scale);
    canvas.height = Math.round(video.videoHeight * scale);
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.drawImage(video, 0, 0, canvas.width, canvas.height);
    const dataUrl = canvas.toDataURL("image/jpeg", 0.88);
    setVisionPreviewUrl(dataUrl);

    setVisionBusy(true);
    setVisionStatus("Analisi fotogramma con AI Vision...");
    try {
      const res = await getTransport().analyzeImage(
        dataUrl,
        "image/jpeg",
        visionMode,
        visionPrompt.trim() || undefined,
        visionSaveNote,
      );
      setVisionResult(res.ok ? res.analysis : "");
      setVisionStatus(res.message);
      if (res.saved_as_note) notifyMemoryUpdated();
    } catch (err) {
      setVisionStatus(err instanceof Error ? err.message : "Errore analisi webcam.");
    } finally {
      setVisionBusy(false);
    }
  };

  /**
   * Gestisce il caricamento di un'immagine da file picker o camera mobile.
   * Azzera subito `e.target.value` per consentire di riselezionare lo stesso file,
   * impone un limite di 6 MB e legge il file in formato Data URL via `FileReader`.
   *
   * @param e Evento change dell'elemento `<input type="file">`.
   */
  const handleImageUpload = async (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    // Reset immediato per riattivare l'evento change anche sullo stesso percorso file.
    e.target.value = "";
    if (!file) return;
    if (file.size > 6 * 1024 * 1024) {
      setVisionStatus("Immagine troppo grande (limite 6 MB).");
      return;
    }
    const reader = new FileReader();
    reader.onload = async () => {
      const dataUrl = typeof reader.result === "string" ? reader.result : "";
      if (!dataUrl) return;
      setVisionPreviewUrl(dataUrl);
      setVisionBusy(true);
      setVisionStatus(`Analisi di '${file.name}' in corso...`);
      try {
        const res = await getTransport().analyzeImage(
          dataUrl,
          file.type || "image/jpeg",
          visionMode,
          visionPrompt.trim() || undefined,
          visionSaveNote,
        );
        setVisionResult(res.ok ? res.analysis : "");
        setVisionStatus(res.message);
        if (res.saved_as_note) notifyMemoryUpdated();
      } catch (err) {
        setVisionStatus(err instanceof Error ? err.message : "Errore analisi file immagine.");
      } finally {
        setVisionBusy(false);
      }
    };
    reader.readAsDataURL(file);
  };

  /**
   * Richiede al backend la cattura e l'analisi AI dello schermo corrente,
   * aggiornando anche l'anteprima se restituita come `screenshot_preview`.
   */
  const handleAnalyzeScreen = async () => {
    setVisionBusy(true);
    setVisionStatus("Cattura e analisi dello schermo corrente...");
    try {
      const res = await getTransport().analyzeScreenContext(
        visionMode,
        visionPrompt.trim() || undefined,
        visionSaveNote,
      );
      if (res.screenshot_preview) setVisionPreviewUrl(res.screenshot_preview);
      setVisionResult(res.ok ? res.analysis : "");
      setVisionStatus(res.message);
      if (res.saved_as_note) notifyMemoryUpdated();
    } catch (err) {
      setVisionStatus(err instanceof Error ? err.message : "Errore analisi schermo.");
    } finally {
      setVisionBusy(false);
    }
  };

  // --- Azioni Clipboard ---
  /**
   * Legge il contenuto testuale degli appunti di sistema con strategia a tre livelli:
   * 1) bridge nativo Android `window.AtlasAndroid.readClipboard()` (`ClipboardManager`),
   *    evitando il blocco `Read permission denied` imposto da Android WebView;
   * 2) comando nativo `getTransport().readClipboard()` (Desktop Tauri / HTTP);
   * 3) ripiego browser `navigator.clipboard.readText()` se in contesto sicuro.
   */
  const handleReadClipboard = async () => {
    setClipStatus("Lettura appunti in corso...");
    try {
      const bridge = (window as unknown as { AtlasAndroid?: { readClipboard?: () => string } }).AtlasAndroid;
      if (bridge?.readClipboard) {
        const androidText = bridge.readClipboard();
        if (androidText && androidText.trim()) {
          setClipInput(androidText);
          setClipStatus(`Letti ${androidText.length} caratteri dagli appunti Android.`);
          return;
        }
        setClipStatus("Appunti Android vuoti o contenuto non testuale.");
        return;
      }
      const res = await getTransport().readClipboard();
      if (res.ok && res.text) {
        setClipInput(res.text);
        setClipStatus(res.message);
        return;
      }
      if (navigator.clipboard?.readText && window.isSecureContext) {
        const webText = await navigator.clipboard.readText();
        if (webText.trim()) {
          setClipInput(webText);
          setClipStatus(`Letti ${webText.length} caratteri dalla clipboard.`);
          return;
        }
      }
      setClipStatus(res.message || "Nessun testo presente negli appunti.");
    } catch (err) {
      const msg =
        typeof err === "string"
          ? err
          : err instanceof Error
            ? err.message
            : "Impossibile leggere gli appunti.";
      setClipStatus(msg);
    }
  };

  /**
   * Invia il testo presente nella textarea clipboard al backend per applicare
   * la trasformazione richiesta (o un prompt personalizzato se `action === "custom"`).
   *
   * @param action Tipo di azione selezionata tra le scorciatoie o `"custom"`.
   */
  const handleProcessClipboard = async (action: ClipboardActionKind) => {
    if (!clipInput.trim()) {
      setClipStatus("Leggi la clipboard o incolla del testo nel riquadro.");
      return;
    }
    setClipBusy(true);
    setClipStatus("Elaborazione appunti...");
    try {
      const res = await getTransport().processClipboard(
        clipInput,
        action,
        clipCustomPrompt.trim() || undefined,
        clipSaveNote,
      );
      setClipOutput(res.ok ? res.output : "");
      setClipStatus(res.message);
      if (res.saved_note_id) notifyMemoryUpdated();
    } catch (err) {
      setClipStatus(err instanceof Error ? err.message : "Errore elaborazione appunti.");
    } finally {
      setClipBusy(false);
    }
  };

  // --- Azioni Snippet ---
  // Filtra localmente per titolo, categoria o keyword trigger (rimuovendo eventuale `/` iniziale).
  const filteredSnippets = snippets.filter((s) => {
    const q = snipFilter.trim().toLowerCase().replace(/^\//, "");
    if (!q) return true;
    return (
      s.title.toLowerCase().includes(q) ||
      s.category.toLowerCase().includes(q) ||
      s.trigger.toLowerCase().includes(q)
    );
  });

  /**
   * Compila il template selezionato sostituendo i segnaposto con oggetto/note e,
   * se `snipUseAi` è attivo, richiedendo una rifinitura AI al backend.
   *
   * @param overrideId ID esplicito facoltativo per generare uno snippet diverso da quello attivo.
   */
  const handleGenerateSnippet = async (overrideId?: string) => {
    const targetId = overrideId || selectedSnipId;
    if (!targetId) {
      setSnipStatus("Seleziona prima un template.");
      return;
    }
    setSnipBusy(true);
    setSnipStatus(snipUseAi ? "Compilazione e rifinitura AI..." : "Compilazione istantanea...");
    try {
      const res = await getTransport().generateSnippet(
        targetId,
        snipNotes,
        snipSubject.trim() || undefined,
        snipUseAi,
      );
      setSnipRendered(res.ok ? res.rendered : "");
      setSnipStatus(res.message);
    } catch (err) {
      setSnipStatus(err instanceof Error ? err.message : "Errore generazione snippet.");
    } finally {
      setSnipBusy(false);
    }
  };

  /**
   * Apre l'editor snippet popolandolo con i dati del template esistente oppure
   * con una bozza predefinita contenente i principali segnaposto.
   *
   * @param tpl Template da modificare, o `null` per crearne uno nuovo.
   */
  const openEditorFor = (tpl: SnippetTemplate | null) => {
    if (tpl) {
      setEditId(tpl.id);
      setEditTitle(tpl.title);
      setEditCategory(tpl.category);
      setEditTrigger(tpl.trigger);
      setEditBody(tpl.body);
    } else {
      setEditId(null);
      setEditTitle("");
      setEditCategory("Personale");
      setEditTrigger("");
      setEditBody("Oggetto: {{oggetto}}\nData: {{data}}\n\n{{note}}");
    }
    setEditorOpen(true);
  };

  /**
   * Salva (creazione o aggiornamento) lo snippet corrente in SQLite e sostituisce
   * la lista locale con lo stato aggiornato restituito dal backend.
   */
  const handleSaveSnippet = async () => {
    setSnipBusy(true);
    try {
      const next = await getTransport().upsertSnippet(
        editId,
        editTitle,
        editCategory,
        editTrigger,
        editBody,
      );
      setSnippets(next);
      setEditorOpen(false);
      setSnipStatus("Template salvato in SQLite.");
    } catch (err) {
      setSnipStatus(err instanceof Error ? err.message : "Errore salvataggio template.");
    } finally {
      setSnipBusy(false);
    }
  };

  /**
   * Rimuove definitivamente uno snippet da SQLite e aggiorna la lista locale.
   *
   * @param id Identificativo univoco dello snippet da eliminare.
   */
  const handleDeleteSnippet = async (id: string) => {
    setSnipBusy(true);
    try {
      const next = await getTransport().deleteSnippet(id);
      setSnippets(next);
      setSnipStatus("Template rimosso.");
    } catch (err) {
      setSnipStatus(err instanceof Error ? err.message : "Errore eliminazione template.");
    } finally {
      setSnipBusy(false);
    }
  };

  return (
    <DraggableModal
      id="studio-modal"
      isOpen={isOpen}
      onClose={onClose}
      cardClassName="studio-modal-card"
      title={
        <span className="card-title-ico">
          <IconSparkles />
          STUDIO PRODUTTIVITÀ — VISIONE, CLIPBOARD & SNIPPET
        </span>
      }
    >
      <div className="studio-tabs" role="tablist" aria-label="Strumenti Studio">
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === "vision"}
          className={`studio-tab-btn${activeTab === "vision" ? " active" : ""}`}
          onClick={() => setActiveTab("vision")}
        >
          <IconCamera />
          <span>Fotocamera & Schermo</span>
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === "clipboard"}
          className={`studio-tab-btn${activeTab === "clipboard" ? " active" : ""}`}
          onClick={() => setActiveTab("clipboard")}
        >
          <IconClipboard />
          <span>Appunti Rapidi</span>
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === "snippets"}
          className={`studio-tab-btn${activeTab === "snippets" ? " active" : ""}`}
          onClick={() => setActiveTab("snippets")}
        >
          <IconSparkles />
          <span>Snippet & Template</span>
        </button>
      </div>

      <div className="studio-modal-body">

      {/* Scheda 1: Visione Fotocamera live, upload immagine e cattura schermo */}
      {activeTab === "vision" && (
        <div className="studio-pane">
          <div className="studio-modes-row">
            {VISION_MODES.map((m) => (
              <button
                key={m.id}
                type="button"
                className={`studio-mode-pill${visionMode === m.id ? " active" : ""}`}
                title={m.hint}
                onClick={() => setVisionMode(m.id)}
              >
                {m.label}
              </button>
            ))}
          </div>

          <div className="studio-vision-actions">
            {!webcamActive ? (
              <button
                type="button"
                className="small-btn primary"
                disabled={visionBusy}
                onClick={() => void startWebcam()}
              >
                <IconCamera />
                <span>Attiva Fotocamera</span>
              </button>
            ) : (
              <>
                <button
                  type="button"
                  className="small-btn primary"
                  disabled={visionBusy}
                  onClick={() => void captureAndAnalyzeWebcam()}
                >
                  <IconCamera />
                  <span>Scatta & Analizza</span>
                </button>
                <button type="button" className="small-btn" onClick={stopWebcam}>
                  Chiudi Camera
                </button>
              </>
            )}

            <button
              type="button"
              className="small-btn"
              disabled={visionBusy}
              onClick={() => fileInputRef.current?.click()}
            >
              Carica Foto / File
            </button>
            <input
              ref={fileInputRef}
              type="file"
              accept="image/*"
              capture="environment"
              className="studio-hidden-input"
              onChange={(e) => void handleImageUpload(e)}
            />

            <button
              type="button"
              className="small-btn"
              disabled={visionBusy}
              onClick={() => void handleAnalyzeScreen()}
            >
              <IconSparkles />
              <span>Analizza Schermo</span>
            </button>
          </div>

          <div className="studio-inline-row">
            <input
              type="text"
              className="studio-input"
              placeholder="Domanda opzionale sull'immagine o sullo schermo (es. 'Che errore è questo?')"
              value={visionPrompt}
              onChange={(e) => setVisionPrompt(e.target.value)}
            />
            <label className="studio-check-label">
              <input
                type="checkbox"
                checked={visionSaveNote}
                onChange={(e) => setVisionSaveNote(e.target.checked)}
              />
              <span>Salva in appunti</span>
            </label>
          </div>

          {(webcamActive || visionPreviewUrl) && (
            <div className="studio-media-grid">
              {webcamActive && (
                <div className="studio-media-box">
                  <span className="studio-media-cap">ANTEPRIMA FOTOCAMERA LIVE</span>
                  <video ref={videoRef} playsInline muted className="studio-video-preview" />
                </div>
              )}
              {visionPreviewUrl && (
                <div className="studio-media-box">
                  <span className="studio-media-cap">IMMAGINE ANALIZZATA</span>
                  <img
                    src={visionPreviewUrl}
                    alt="Anteprima frame analizzato"
                    className="studio-img-preview"
                  />
                </div>
              )}
            </div>
          )}

          {visionStatus && <div className="studio-status-line">{visionStatus}</div>}

          {visionResult && (
            <div className="studio-result-box">
              <div className="studio-result-head">
                <strong>Risultato Analisi Visiva</strong>
                <div className="studio-result-tools">
                  <button
                    type="button"
                    className="small-btn"
                    onClick={() => markCopied("vision", visionResult)}
                  >
                    {copiedFlag === "vision" ? <IconCheck /> : <IconCopy />}
                    <span>{copiedFlag === "vision" ? "Copiato" : "Copia"}</span>
                  </button>
                  <button
                    type="button"
                    className="small-btn"
                    onClick={() => speakText(visionResult)}
                  >
                    <IconSpeaker />
                    <span>Ascolta</span>
                  </button>
                  <button
                    type="button"
                    className="small-btn primary"
                    onClick={() => {
                      askAtlasPrompt(
                        `Approfondisci questa analisi visiva (${visionMode}):\n${visionResult}`,
                      );
                      onClose();
                    }}
                  >
                    Invia in Chat
                  </button>
                </div>
              </div>
              <pre className="studio-result-text">{visionResult}</pre>
            </div>
          )}
        </div>
      )}

      {/* Scheda 2: Clipboard intelligente con lettura OS e trasformazioni AI */}
      {activeTab === "clipboard" && (
        <div className="studio-pane">
          <div className="studio-vision-actions">
            <button
              type="button"
              className="small-btn primary"
              disabled={clipBusy}
              onClick={() => void handleReadClipboard()}
            >
              <IconClipboard />
              <span>Leggi Clipboard OS</span>
            </button>
            <label className="studio-check-label">
              <input
                type="checkbox"
                checked={clipSaveNote}
                onChange={(e) => setClipSaveNote(e.target.checked)}
              />
              <span>Salva risultato negli appunti</span>
            </label>
          </div>

          <textarea
            className="studio-textarea"
            rows={5}
            placeholder="Premi 'Leggi Clipboard OS' oppure incolla qui testo, email, codice o log..."
            value={clipInput}
            onChange={(e) => setClipInput(e.target.value)}
          />

          <div className="studio-modes-row">
            {CLIPBOARD_ACTIONS.map((a) => (
              <button
                key={a.id}
                type="button"
                className="small-btn"
                disabled={clipBusy}
                onClick={() => void handleProcessClipboard(a.id)}
              >
                {a.label}
              </button>
            ))}
          </div>

          <div className="studio-inline-row">
            <input
              type="text"
              className="studio-input"
              placeholder="Istruzione personalizzata sugli appunti (es. 'Riscrivi in tono formale')"
              value={clipCustomPrompt}
              onChange={(e) => setClipCustomPrompt(e.target.value)}
            />
            <button
              type="button"
              className="small-btn primary"
              disabled={clipBusy || !clipCustomPrompt.trim()}
              onClick={() => void handleProcessClipboard("custom")}
            >
              <IconSparkles />
              <span>Esegui</span>
            </button>
          </div>

          {clipStatus && <div className="studio-status-line">{clipStatus}</div>}

          {clipOutput && (
            <div className="studio-result-box">
              <div className="studio-result-head">
                <strong>Risultato Clipboard</strong>
                <div className="studio-result-tools">
                  <button
                    type="button"
                    className="small-btn"
                    onClick={() => markCopied("clip", clipOutput)}
                  >
                    {copiedFlag === "clip" ? <IconCheck /> : <IconCopy />}
                    <span>{copiedFlag === "clip" ? "Copiato" : "Copia"}</span>
                  </button>
                  <button
                    type="button"
                    className="small-btn"
                    onClick={() => speakText(clipOutput)}
                  >
                    <IconSpeaker />
                    <span>Ascolta</span>
                  </button>
                  <button
                    type="button"
                    className="small-btn primary"
                    onClick={() => {
                      askAtlasPrompt(clipOutput);
                      onClose();
                    }}
                  >
                    Invia in Chat
                  </button>
                </div>
              </div>
              <pre className="studio-result-text">{clipOutput}</pre>
            </div>
          )}
        </div>
      )}

      {/* Scheda 3: Libreria Snippet & Template CRUD con segnaposto e rifinitura AI */}
      {activeTab === "snippets" && (
        <div className="studio-pane">
          <div className="studio-inline-row">
            <input
              type="text"
              className="studio-input"
              placeholder="Cerca template o keyword (/bug, /followup, /verbale)..."
              value={snipFilter}
              onChange={(e) => setSnipFilter(e.target.value)}
            />
            <button
              type="button"
              className="small-btn primary"
              onClick={() => openEditorFor(null)}
            >
              + Nuovo Template
            </button>
            <button
              type="button"
              className="small-btn"
              title="Aggiorna elenco"
              onClick={() => void loadSnippetsList()}
            >
              <IconRefresh />
            </button>
          </div>

          {editorOpen && (
            <div className="studio-editor-card">
              <div className="studio-editor-grid">
                <input
                  type="text"
                  className="studio-input"
                  placeholder="Titolo template"
                  value={editTitle}
                  onChange={(e) => setEditTitle(e.target.value)}
                />
                <input
                  type="text"
                  className="studio-input"
                  placeholder="Categoria (es. Lavoro)"
                  value={editCategory}
                  onChange={(e) => setEditCategory(e.target.value)}
                />
                <input
                  type="text"
                  className="studio-input"
                  placeholder="Keyword trigger (es. followup)"
                  value={editTrigger}
                  onChange={(e) => setEditTrigger(e.target.value)}
                />
              </div>
              <textarea
                className="studio-textarea"
                rows={4}
                placeholder="Corpo del template. Segnaposto supportati: {{oggetto}}, {{note}}, {{data}}, {{ora}}"
                value={editBody}
                onChange={(e) => setEditBody(e.target.value)}
              />
              <div className="studio-vision-actions">
                <button
                  type="button"
                  className="small-btn primary"
                  disabled={snipBusy}
                  onClick={() => void handleSaveSnippet()}
                >
                  Salva Template
                </button>
                <button type="button" className="small-btn" onClick={() => setEditorOpen(false)}>
                  Annulla
                </button>
              </div>
            </div>
          )}

          <div className="studio-snippet-grid">
            <div className="studio-snippet-list">
              {filteredSnippets.map((s) => (
                <div
                  key={s.id}
                  className={`studio-snippet-item${selectedSnipId === s.id ? " active" : ""}`}
                >
                  <button
                    type="button"
                    className="studio-snippet-select"
                    onClick={() => setSelectedSnipId(s.id)}
                  >
                    <span className="studio-snippet-title">{s.title}</span>
                    <span className="studio-snippet-meta">
                      {s.category}
                      {s.trigger ? ` · /${s.trigger}` : ""}
                    </span>
                  </button>
                  <div className="studio-snippet-item-actions">
                    <button
                      type="button"
                      className="small-btn"
                      title="Modifica template"
                      onClick={() => openEditorFor(s)}
                    >
                      Modifica
                    </button>
                    <button
                      type="button"
                      className="small-btn btn-danger"
                      title="Elimina template"
                      onClick={() => void handleDeleteSnippet(s.id)}
                    >
                      ✕
                    </button>
                  </div>
                </div>
              ))}
            </div>

            <div className="studio-snippet-composer">
              <input
                type="text"
                className="studio-input"
                placeholder="Oggetto / Titolo ({{oggetto}})"
                value={snipSubject}
                onChange={(e) => setSnipSubject(e.target.value)}
              />
              <textarea
                className="studio-textarea"
                rows={4}
                placeholder="Appunti o dettagli grezzi da inserire ({{note}})..."
                value={snipNotes}
                onChange={(e) => setSnipNotes(e.target.value)}
              />
              <div className="studio-inline-row">
                <label className="studio-check-label">
                  <input
                    type="checkbox"
                    checked={snipUseAi}
                    onChange={(e) => setSnipUseAi(e.target.checked)}
                  />
                  <span>Rifinisci e espandi con AI</span>
                </label>
                <button
                  type="button"
                  className="small-btn primary"
                  disabled={snipBusy}
                  onClick={() => void handleGenerateSnippet()}
                >
                  <IconSparkles />
                  <span>Genera Testo</span>
                </button>
              </div>

              {snipStatus && <div className="studio-status-line">{snipStatus}</div>}

              {snipRendered && (
                <div className="studio-result-box">
                  <div className="studio-result-head">
                    <strong>Output Pronto</strong>
                    <div className="studio-result-tools">
                      <button
                        type="button"
                        className="small-btn"
                        onClick={() => markCopied("snip", snipRendered)}
                      >
                        {copiedFlag === "snip" ? <IconCheck /> : <IconCopy />}
                        <span>{copiedFlag === "snip" ? "Copiato" : "Copia"}</span>
                      </button>
                      <button
                        type="button"
                        className="small-btn primary"
                        onClick={() => {
                          askAtlasPrompt(snipRendered);
                          onClose();
                        }}
                      >
                        Invia in Chat
                      </button>
                    </div>
                  </div>
                  <pre className="studio-result-text">{snipRendered}</pre>
                </div>
              )}
            </div>
          </div>
        </div>
      )}
      </div>
    </DraggableModal>
  );
}

// ============================================================================
// 3. Definizione Plugin Esportata
// ============================================================================

/**
 * Definizione del plugin "Studio" registrata nel `PluginRegistry`.
 * - `slot: "modal"`: pannello draggabile multifunzione.
 * - `order: 27`: ordinato subito dopo Attività (25) e Routine & Focus (26).
 * - `showInWidgetsMenu: true`: esposto nel menu widget dell'HUD.
 */
export const productivityPlugin: AtlasPluginDefinition = {
  id: "studio",
  title: "Studio",
  description: "Visione webcam/schermo OCR & debug, clipboard intelligente e generatore di snippet.",
  slot: "modal",
  order: 27,
  showInWidgetsMenu: true,
  icon: <IconCamera />,
  render: StudioModalPlugin,
};
