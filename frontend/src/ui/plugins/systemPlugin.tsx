/**
 * ATLAS HUD Frontend — Plugin Diagnostica & Profilo Dispositivo (`systemPlugin.tsx`)
 *
 * Ruolo del modulo:
 *   Implementa la modale "INFO" registrata in `PluginRegistry` (`id: "system"`,
 *   `slot: "modal"`, `order: 20`, `showInWidgetsMenu: false` perché aperta dal pulsante
 *   Info dell'HUD principale).
 *
 * Componenti e funzionalità principali:
 *   1. Tachimetri SVG semicircolari (`TelemetryGauge`) per CPU, RAM, Disco e Batteria,
 *      con scala cromatica normale o invertita (batteria) e animazione lancetta.
 *   2. Profilo hardware/OS e controlli di integrazione nativa (richiamo rapido Ctrl+K,
 *      avvio automatico Desktop, scorciatoia globale, assistente digitale Android / Quick Tile).
 *   3. Controlli multimediali, luminosità schermo, cattura/analisi screenshot e azioni
 *      alimentazione (`lock`, `sleep`) protette da conferma esplicita inline.
 *   4. Web Companion HTTP/LAN con generazione/rigenerazione PIN di accesso e link rapidi.
 *   5. ATLAS Mesh — sincronizzazione P2P LAN cifrata AES-256-GCM con pairing PIN,
 *      proxy Ollama LAN protetto e auto-discovery mDNS dei peer Wi-Fi.
 *   6. Plugin Utente Esterni JSON (`<data_dir>/plugins/*.json`): creazione/rimozione
 *      dichiarativa con notifica globale `atlas:user-plugins-updated`.
 *   7. File Locali Autorizzati (gestione whitelist cartelle, ricerca debounced, anteprima
 *      testuale e riassunto in chat) e catalogo applicazioni installate con lancio rapido.
 *
 * Sicurezza, I/O e fallback:
 *   - Tutte le interazioni di sistema passano per `getTransport()`, nascondendo automaticamente
 *     le sezioni non supportate dal runtime corrente (es. Web/PWA senza Web Bridge o media).
 *   - Le azioni alimentazione (`lock`/`sleep`) richiedono conferma esplicita a due stadi.
 *   - I comandi file locali operano esclusivamente dentro le cartelle autorizzate dall'utente.
 *   - La copia negli appunti gestisce il fallback testuale esplicito se `navigator.clipboard` fallisce.
 */

import { useCallback, useEffect, useId, useMemo, useRef, useState } from "react";
import { useAtlasPluginData } from "../../core/atlasContext";
import type { AtlasPluginDefinition, PluginRenderProps } from "../../core/pluginRegistry";
import { getTransport } from "../../core/transport";
import type {
  CloudSyncStatus,
  DeviceControlState,
  LocalFileEntry,
  LocalFileReadResult,
  LocalVoiceStatus,
  MeshLanDiscoveryCandidate,
  MeshPairingInfo,
  ScreenshotResult,
  UserPluginManifest,
  WebBridgeStatus,
} from "../../core/types";
import { DraggableModal } from "../components/DraggableModal";
import { IconInfo } from "../icons";

// ============================================================================
// 1. Componente Tachimetro SVG Telemetria (CPU, RAM, Disco, Batteria)
// ============================================================================

/**
 * Proprietà accettate dal componente `TelemetryGauge`.
 */
interface TelemetryGaugeProps {
  /** Attributo DOM `id` opzionale utile per test e stili mirati. */
  id?: string;
  /** Titolo compatto del quadrante (es. `"CPU"`, `"RAM"`, `"DISCO"`, `"BATTERIA"`). */
  label: string;
  /** Valore percentuale `0..100`, oppure `null` se la metrica non è ancora disponibile. */
  percent: number | null;
  /** Valore testuale principale centrato sotto la lancetta (es. `"42%"`, `"AC"`). */
  valueText: string;
  /** Dettaglio secondario opzionale (es. core CPU, GB usati/totali, stato batteria). */
  subText?: string;
  /** Se `true`, inverte i colori semaforici (valori bassi = critico, ideale per batteria). */
  invertedScale?: boolean;
  /** Se `true`, evidenzia lo stato di carica elettrica con colore ciano e badge fulmine. */
  charging?: boolean;
}

// Geometria fissa dell'arco semicircolare SVG (centro, raggio e lunghezza arco PI*R).
const GAUGE_CX = 60;
const GAUGE_CY = 60;
const GAUGE_R = 44;
const GAUGE_ARC_LEN = Math.PI * GAUGE_R;

/**
 * Calcola il colore semantico della lancetta e del mozzo in base alla percentuale.
 *
 * @param pct - Percentuale limitata in `[0, 100]`.
 * @param invertedScale - Se `true` usa logica batteria (basso=rosso, medio=ambra, alto=verde).
 * @param charging - Se `true` forza il colore ciano indipendentemente dalla soglia.
 * @returns Colore esadecimale CSS.
 */
function gaugeToneColor(pct: number, invertedScale: boolean, charging: boolean): string {
  if (charging) return "#00e5ff";
  if (invertedScale) {
    if (pct <= 20) return "#f87171";
    if (pct <= 45) return "#fbbf24";
    return "#34d399";
  }
  if (pct >= 85) return "#f87171";
  if (pct >= 65) return "#fbbf24";
  return "#00e5ff";
}

/**
 * Quadrante a lancetta SVG semicircolare uniforme per CPU, RAM, Disco e Batteria.
 *
 * Calcola un `id` univoco per il `<linearGradient>` rimuovendo i `:` generati da `useId()`
 * così i riferimenti `url(#g-...)` restano sempre validi anche con più tachimetri montati.
 * La lancetta ruota da `-90°` (0%) a `+90°` (100%) e l'arco attivo usa `strokeDashoffset`
 * proporzionale alla lunghezza `GAUGE_ARC_LEN`.
 *
 * @param props - Metriche ed etichette del quadrante.
 * @returns Card SVG accessibile con attributi `role="img"` e `aria-label`.
 */
function TelemetryGauge({
  id,
  label,
  percent,
  valueText,
  subText,
  invertedScale = false,
  charging = false,
}: TelemetryGaugeProps) {
  const uid = useId().replace(/:/g, "");
  const hasVal = typeof percent === "number" && Number.isFinite(percent);
  const clamped = hasVal ? Math.max(0, Math.min(100, percent)) : 0;
  // Mappatura lineare: 0% -> -90°, 50% -> 0° (verticale), 100% -> +90°.
  const angleDeg = -90 + (clamped / 100) * 180;
  // Porzione nascosta dell'arco tramite tratteggio lungo esattamente l'intera semicirconferenza.
  const dashOffset = GAUGE_ARC_LEN * (1 - clamped / 100);
  const tone = hasVal ? gaugeToneColor(clamped, invertedScale, charging) : "#64748b";

  return (
    <div className="gauge-card" id={id}>
      <div className="gauge-header">
        <span className="gauge-label">{label}</span>
        {charging && <span className="gauge-charge-tag">⚡</span>}
      </div>
      <svg
        className="gauge-svg"
        viewBox="0 0 120 72"
        role="img"
        aria-label={`${label}: ${valueText}`}
      >
        <defs>
          <linearGradient id={`g-${uid}`} x1="0%" y1="0%" x2="100%" y2="0%">
            <stop offset="0%" stopColor={invertedScale ? "#f87171" : "#34d399"} />
            <stop offset="55%" stopColor="#fbbf24" />
            <stop offset="100%" stopColor={invertedScale ? "#00e5ff" : "#f87171"} />
          </linearGradient>
        </defs>

        {/* Arco sfondo */}
        <path
          className="gauge-track"
          d="M 16 60 A 44 44 0 0 1 104 60"
          fill="none"
          strokeWidth="8"
          strokeLinecap="round"
        />

        {/* Arco attivo proporzionale */}
        {hasVal && (
          <path
            className="gauge-arc"
            d="M 16 60 A 44 44 0 0 1 104 60"
            fill="none"
            stroke={`url(#g-${uid})`}
            strokeWidth="8"
            strokeLinecap="round"
            strokeDasharray={GAUGE_ARC_LEN.toFixed(2)}
            strokeDashoffset={dashOffset.toFixed(2)}
          />
        )}

        {/* Tacche scala 0 / 50 / 100 */}
        <line x1="16" y1="60" x2="21" y2="60" className="gauge-tick" />
        <line x1="60" y1="16" x2="60" y2="21" className="gauge-tick" />
        <line x1="104" y1="60" x2="99" y2="60" className="gauge-tick" />

        {/* Lancetta dinamica */}
        <g
          className="gauge-needle"
          style={{
            transform: `rotate(${angleDeg.toFixed(1)}deg)`,
            transformOrigin: `${GAUGE_CX}px ${GAUGE_CY}px`,
          }}
        >
          <line x1={GAUGE_CX} y1={GAUGE_CY} x2={GAUGE_CX} y2="22" stroke={tone} strokeWidth="2.4" strokeLinecap="round" />
        </g>
        <circle cx={GAUGE_CX} cy={GAUGE_CY} r="4.2" fill={tone} />
        <circle cx={GAUGE_CX} cy={GAUGE_CY} r="1.8" fill="#04090f" />
      </svg>
      <strong className="gauge-val">{valueText}</strong>
      {subText && <span className="gauge-sub">{subText}</span>}
    </div>
  );
}

// ============================================================================
// 2. Componente Plugin Sistema (`INFO`)
// ============================================================================

/**
 * Componente React principale del plugin "Info".
 *
 * Aggrega telemetria live, profilo hardware, integrazioni OS (Desktop/Android),
 * controlli multimediali/schermo/alimentazione, Web Companion LAN, ATLAS Mesh P2P,
 * plugin utente JSON dichiarativi, file locali autorizzati e catalogo applicazioni.
 *
 * @param props.isOpen - Apre la modale e forza il refresh di statistiche, profilo, controlli e servizi LAN.
 * @param props.onClose - Callback di chiusura invocata da `DraggableModal` o prima di aprire overlay/chat.
 * @returns Modale draggable con scroll verticale interno.
 */
function SystemModalPlugin({ isOpen, onClose }: PluginRenderProps) {
  // Dati e azioni condivisi dal contesto globale ATLAS (statistiche, profilo OS, scorciatoie native).
  const {
    stats,
    refreshStats,
    deviceProfile,
    refreshDeviceProfile,
    launchApp,
    isDesktopNative,
    autostartEnabled,
    toggleAutostart,
    hotkeyEnabled,
    hotkeyCombo,
    toggleHotkey,
    openQuickOverlay,
    askAtlasPrompt,
  } = useAtlasPluginData();
  const [appQuery, setAppQuery] = useState("");
  const [launchFeedback, setLaunchFeedback] = useState("");
  const [integrationFeedback, setIntegrationFeedback] = useState("");
  // Stato controlli OS (media, luminosità, screenshot, alimentazione) e whitelist file locali.
  const [controlState, setControlState] = useState<DeviceControlState | null>(null);
  const [controlFeedback, setControlFeedback] = useState("");
  const [brightnessDraft, setBrightnessDraft] = useState<number>(70);
  const [powerConfirm, setPowerConfirm] = useState<"lock" | "sleep" | null>(null);
  const [shotBusy, setShotBusy] = useState(false);
  const [lastShot, setLastShot] = useState<ScreenshotResult | null>(null);
  const [newDirInput, setNewDirInput] = useState("");
  const [fileQuery, setFileQuery] = useState("");
  const [fileEntries, setFileEntries] = useState<LocalFileEntry[]>([]);
  const [fileBusy, setFileBusy] = useState(false);
  const [filePreview, setFilePreview] = useState<LocalFileReadResult | null>(null);
  const [fileFeedback, setFileFeedback] = useState("");
  // Stato Web Companion HTTP/LAN con protezione PIN.
  const [bridgeStatus, setBridgeStatus] = useState<WebBridgeStatus | null>(null);
  const [bridgeBusy, setBridgeBusy] = useState(false);
  const [showBridgePin, setShowBridgePin] = useState(false);
  const [bridgeFeedback, setBridgeFeedback] = useState("");
  // Stato ATLAS Mesh (Sync P2P LAN AES-256-GCM + mDNS) & Plugin Utente Esterni JSON.
  const [meshInfo, setMeshInfo] = useState<MeshPairingInfo | null>(null);
  const [meshPeerName, setMeshPeerName] = useState("");
  const [meshPeerUrl, setMeshPeerUrl] = useState("");
  const [meshPeerPin, setMeshPeerPin] = useState("");
  const [meshBusy, setMeshBusy] = useState(false);
  const [meshFeedback, setMeshFeedback] = useState("");
  const [meshCandidates, setMeshCandidates] = useState<MeshLanDiscoveryCandidate[]>([]);
  const [userPlugins, setUserPlugins] = useState<UserPluginManifest[]>([]);
  const [upTitle, setUpTitle] = useState("");
  const [upDesc, setUpDesc] = useState("");
  const [upFieldKey, setUpFieldKey] = useState("argomento");
  const [upPromptTpl, setUpPromptTpl] = useState("Analizza in breve: {{argomento}}");
  const [upFeedback, setUpFeedback] = useState("");
  // Diagnostica unificata servizi locali/cloud (Fase 27).
  const [diagVoice, setDiagVoice] = useState<LocalVoiceStatus | null>(null);
  const [diagCloud, setDiagCloud] = useState<CloudSyncStatus | null>(null);

  // Rilevamento bridge nativo Android WebView per impostare ATLAS come assistente digitale OS.
  const androidBridge =
    typeof window !== "undefined"
      ? (window as unknown as {
          AtlasAndroid?: {
            openAssistantSettings?: () => boolean;
            getSystemIntegrationInfo?: () => string;
            hasCameraPermission?: () => boolean;
            getWearableStatus?: () => string;
            showWearableNotification?: (title: string, body: string, tag: string) => boolean;
          };
        }).AtlasAndroid
      : undefined;
  const isAndroidNative = Boolean(androidBridge?.openAssistantSettings);

  // Timer debounce della ricerca file locali per evitare chiamate IPC ad ogni singolo tasto.
  const fileSearchDebounceRef = useRef<number | null>(null);

  /**
   * Carica stato dei controlli dispositivo, elenco iniziale file locali, stato opzionale
   * del Web Bridge HTTP, informazioni ATLAS Mesh e plugin JSON esterni salvati dall'utente.
   *
   * @param q - Filtro testuale iniziale per la ricerca nei file locali.
   */
  const loadControlsAndFiles = useCallback(async (q = "") => {
    try {
      const st = await getTransport().getDeviceControlState();
      setControlState(st);
      if (typeof st.brightness_percent === "number") {
        setBrightnessDraft(st.brightness_percent);
      }
      const filesRes = await getTransport().searchLocalFiles(q, 30);
      setFileEntries(filesRes.files);
      const transport = getTransport();
      if (transport.getWebBridgeStatus) {
        const wb = await transport.getWebBridgeStatus();
        setBridgeStatus(wb);
      }
      const [mi, ups] = await Promise.all([
        transport.getMeshInfo(),
        transport.listUserPlugins(),
      ]);
      setMeshInfo(mi);
      setUserPlugins(ups);
      try {
        setDiagCloud(await transport.getCloudSyncStatus());
      } catch { }
      if (transport.getLocalVoiceStatus) {
        try {
          setDiagVoice(await transport.getLocalVoiceStatus());
        } catch { }
      }
    } catch { }
  }, []);

  // All'apertura aggiorna telemetria e resetta i feedback transitori; in cleanup cancella debounce pendenti.
  useEffect(() => {
    if (!isOpen) return;
    refreshStats();
    refreshDeviceProfile(false);
    setLaunchFeedback("");
    setIntegrationFeedback("");
    setControlFeedback("");
    setPowerConfirm(null);
    setFileFeedback("");
    setBridgeFeedback("");
    void loadControlsAndFiles("");
    return () => {
      if (fileSearchDebounceRef.current !== null) {
        window.clearTimeout(fileSearchDebounceRef.current);
      }
    };
  }, [isOpen, refreshStats, refreshDeviceProfile, loadControlsAndFiles]);

  /**
   * Invia un comando multimediale OS (play/pausa, traccia precedente/successiva, volume, muto).
   *
   * @param action - Identificatore dell'azione multimediale supportata dal backend.
   * @param value - Valore numerico opzionale (es. delta o livello volume).
   */
  const handleMedia = async (action: string, value?: number) => {
    setControlFeedback("");
    try {
      const res = await getTransport().runMediaControl(action, value);
      setControlFeedback(res.message);
    } catch (err) {
      setControlFeedback(err instanceof Error ? err.message : "Errore controllo multimediale.");
    }
  };

  /**
   * Applica la luminosità dello schermo al backend (usato al rilascio slider o click su Applica).
   *
   * @param val - Percentuale luminosità desiderata.
   */
  const handleBrightnessApply = async (val: number) => {
    setBrightnessDraft(val);
    setControlFeedback("");
    try {
      const res = await getTransport().setScreenBrightness(val);
      setControlFeedback(res.message);
    } catch (err) {
      setControlFeedback(err instanceof Error ? err.message : "Errore regolazione luminosità.");
    }
  };

  /**
   * Esegue l'azione di alimentazione confermata (`"lock"` o `"sleep"`) e chiude il banner di conferma.
   */
  const handlePowerConfirm = async () => {
    if (!powerConfirm) return;
    const action = powerConfirm;
    setPowerConfirm(null);
    setControlFeedback("");
    try {
      const res = await getTransport().runPowerAction(action);
      setControlFeedback(res.message);
    } catch (err) {
      setControlFeedback(err instanceof Error ? err.message : "Errore comando alimentazione.");
    }
  };

  /**
   * Acquisisce uno screenshot dello schermo e opzionalmente richiede l'analisi visiva AI.
   *
   * @param analyze - Se `true` inoltra l'immagine al modello vision configurato.
   */
  const handleScreenshot = async (analyze: boolean) => {
    if (shotBusy) return;
    setShotBusy(true);
    setControlFeedback(analyze ? "Acquisizione e analisi visiva..." : "Cattura screenshot...");
    try {
      const res = await getTransport().captureScreenshot(analyze);
      setLastShot(res);
      setControlFeedback(res.message);
    } catch (err) {
      setControlFeedback(err instanceof Error ? err.message : "Errore acquisizione screenshot.");
    } finally {
      setShotBusy(false);
    }
  };

  /**
   * Aggiorna la query di ricerca nei file locali applicando un debounce di 180 ms
   * per evitare scansioni filesystem ripetute durante la digitazione rapida.
   *
   * @param q - Sottostringa cercata nei nomi file delle cartelle autorizzate.
   */
  const handleSearchFiles = async (q: string) => {
    setFileQuery(q);
    if (fileSearchDebounceRef.current !== null) {
      window.clearTimeout(fileSearchDebounceRef.current);
    }
    fileSearchDebounceRef.current = window.setTimeout(async () => {
      fileSearchDebounceRef.current = null;
      setFileBusy(true);
      setFileFeedback("");
      try {
        const res = await getTransport().searchLocalFiles(q, 35);
        setFileEntries(res.files);
      } catch (err) {
        setFileFeedback(err instanceof Error ? err.message : "Errore ricerca file locali.");
      } finally {
        setFileBusy(false);
      }
    }, 180);
  };

  /**
   * Aggiunge una cartella alla whitelist autorizzata e rilancia la ricerca file aggiornata.
   */
  const handleAddAllowedDir = async () => {
    const clean = newDirInput.trim();
    if (!clean) return;
    const curr = controlState?.allowed_dirs || [];
    try {
      const updated = await getTransport().saveAllowedFileDirs([...curr, clean]);
      setControlState((prev) => (prev ? { ...prev, allowed_dirs: updated } : prev));
      setNewDirInput("");
      setFileFeedback("Cartella autorizzata salvata.");
      await handleSearchFiles(fileQuery);
    } catch (err) {
      setFileFeedback(err instanceof Error ? err.message : "Cartella non valida o inesistente.");
    }
  };

  /**
   * Rimuove una cartella dalla whitelist autorizzata e aggiorna immediatamente l'elenco file visibile.
   *
   * @param dirToRemove - Percorso esatto da rimuovere dalla whitelist.
   */
  const handleRemoveAllowedDir = async (dirToRemove: string) => {
    const next = (controlState?.allowed_dirs || []).filter((d) => d !== dirToRemove);
    try {
      const updated = await getTransport().saveAllowedFileDirs(next);
      setControlState((prev) => (prev ? { ...prev, allowed_dirs: updated } : prev));
      await handleSearchFiles(fileQuery);
    } catch (err) {
      setFileFeedback(err instanceof Error ? err.message : "Errore aggiornamento cartelle.");
    }
  };

  /**
   * Legge fino a 8000 caratteri di un file testuale autorizzato per mostrarne l'anteprima inline.
   *
   * @param entry - Voce file selezionata dalla lista.
   */
  const handlePreviewFile = async (entry: LocalFileEntry) => {
    setFileFeedback("");
    try {
      const res = await getTransport().readLocalFile(entry.path, 8000);
      setFilePreview(res);
    } catch (err) {
      setFileFeedback(err instanceof Error ? err.message : "File non leggibile.");
    }
  };

  // --- Derivazione metriche formattate per i quattro tachimetri SVG ---
  const cpuLabel =
    stats?.cpu_mode === "freq" ? "CPU (Freq)" : stats?.cpu_mode === "app" ? "CPU (App)" : "CPU";
  const cpuPct = stats ? stats.cpu : null;
  const cpuVal = stats ? `${Math.round(stats.cpu)}%` : "--%";
  const ramTotal = stats?.ram_total_gb ?? deviceProfile?.ram_total_gb ?? 0;
  const ramUsed = stats?.ram_used_gb ?? 0;
  const ramPct = stats ? stats.ram_percent : null;
  const ramVal = stats ? `${Math.round(stats.ram_percent)}%` : "--%";
  const ramSub = ramTotal > 0 ? `${ramUsed}/${ramTotal} GB` : "";
  const diskPct =
    stats && stats.disk_total_gb > 0
      ? Math.min(100, Math.max(0, (stats.disk_used_gb / stats.disk_total_gb) * 100))
      : null;
  const diskVal = diskPct !== null ? `${Math.round(diskPct)}%` : "--%";
  const diskSub = stats ? `${stats.disk_used_gb}/${stats.disk_total_gb} GB` : "";
  const battHasPct = stats !== null && stats.battery_percent !== null;
  // Su dispositivi desktop senza batteria visualizza arco pieno "AC" (alimentazione da rete).
  const battPct = battHasPct ? stats.battery_percent : stats ? 100 : null;
  const battVal = stats
    ? (battHasPct ? `${stats.battery_percent}%` : "AC")
    : "--";
  const battSub = stats
    ? (battHasPct ? (stats.battery_plugged ? "In carica" : "Batteria") : "Alimentazione rete")
    : "";

  /**
   * Copia negli appunti un URL o URI di pairing mostrando un fallback leggibile
   * qualora l'API Clipboard non sia autorizzata dal runtime.
   *
   * @param text - Testo da copiare.
   * @param label - Nome amichevole della risorsa mostrato nel feedback.
   */
  const handleCopyText = async (text: string, label: string) => {
    try {
      await navigator.clipboard.writeText(text);
      setBridgeFeedback(`${label} copiato negli appunti.`);
    } catch {
      setBridgeFeedback(`Copia manuale: ${text}`);
    }
  };

  /**
   * Attiva/disattiva il server HTTP locale del Web Companion e la sua esposizione LAN con PIN.
   *
   * @param enabled - Stato globale del bridge HTTP.
   * @param lanEnabled - Se `true` espone il servizio sulla rete Wi-Fi locale protetto da PIN.
   */
  const handleToggleWebBridge = async (enabled: boolean, lanEnabled: boolean) => {
    const fn = getTransport().configureWebBridge;
    if (!fn || !bridgeStatus || bridgeBusy) return;
    setBridgeBusy(true);
    setBridgeFeedback("");
    try {
      const next = await fn(enabled, lanEnabled, bridgeStatus.port);
      setBridgeStatus(next);
      setBridgeFeedback(
        next.last_error
          ? next.last_error
          : next.lan_enabled
            ? "Web Companion LAN attivo con protezione PIN."
            : next.running
              ? "Bridge HTTP attivo solo in locale (127.0.0.1)."
              : "Bridge HTTP disattivato.",
      );
    } catch (err) {
      setBridgeFeedback(err instanceof Error ? err.message : "Errore configurazione bridge web.");
    } finally {
      setBridgeBusy(false);
    }
  };

  /**
   * Rigenera il PIN del Web Companion invalidando immediatamente i vecchi link LAN
   * e lo rende visibile per consentire all'utente di ricondividere il nuovo codice.
   */
  const handleRegenerateBridgePin = async () => {
    const fn = getTransport().regenerateWebBridgeToken;
    if (!fn || bridgeBusy) return;
    setBridgeBusy(true);
    setBridgeFeedback("");
    try {
      const next = await fn();
      setBridgeStatus(next);
      setShowBridgePin(true);
      setBridgeFeedback("Nuovo PIN generato. I dispositivi LAN dovranno reinserirlo.");
    } catch (err) {
      setBridgeFeedback(err instanceof Error ? err.message : "Errore rigenerazione PIN.");
    } finally {
      setBridgeBusy(false);
    }
  };

  // Filtraggio memorizzato del catalogo app installate limitato a 60 righe per fluidità di rendering.
  const filteredApps = useMemo(() => {
    const all = deviceProfile?.installed_apps || [];
    const q = appQuery.trim().toLowerCase();
    if (!q) return all.slice(0, 60);
    return all
      .filter((a) => a.name.toLowerCase().includes(q) || a.id.toLowerCase().includes(q))
      .slice(0, 60);
  }, [deviceProfile, appQuery]);

  /**
   * Richiede il lancio di un'applicazione OS tramite il nome visualizzato e mostra il riscontro.
   *
   * @param targetName - Nome dell'app selezionata dal catalogo.
   */
  const handleOpenApp = async (targetName: string) => {
    setLaunchFeedback(`Avvio di ${targetName}...`);
    try {
      const res = await launchApp(targetName);
      setLaunchFeedback(res.message);
    } catch (err) {
      setLaunchFeedback(err instanceof Error ? err.message : "Errore avvio applicazione.");
    }
  };

  return (
    <DraggableModal
      id="system-modal"
      isOpen={isOpen}
      onClose={onClose}
      cardClassName="card-diag system-modal-wide"
      title={
        <span className="card-title-ico">
          <IconInfo />
          INFO
        </span>
      }
    >
      <div className="system-modal-scroll">
        {deviceProfile && (
          <div className="device-profile-card">
            <div className="device-profile-head">
              <span className="device-kind-badge">{deviceProfile.device_label}</span>
              <span className="device-os-tag">
                {deviceProfile.os_name} {deviceProfile.os_version ? `· ${deviceProfile.os_version}` : ""}
              </span>
            </div>
            <div className="device-specs-grid">
              <div className="device-spec-item">
                <small>PROCESSORE</small>
                <strong>
                  {deviceProfile.cpu_brand} ({deviceProfile.cpu_cores} core)
                </strong>
              </div>
              <div className="device-spec-item">
                <small>ARCHITETTURA / HOST</small>
                <strong>
                  {deviceProfile.arch}
                  {deviceProfile.host_name ? ` · ${deviceProfile.host_name}` : ""}
                </strong>
              </div>
            </div>
          </div>
        )}

        {/* Sezione 1: Tachimetri SVG di telemetria live (CPU, RAM, Disco, Batteria) */}
        <div className="telemetry-gauges-grid">
          <TelemetryGauge
            id="gauge-cpu"
            label={cpuLabel}
            percent={cpuPct}
            valueText={cpuVal}
            subText={deviceProfile ? `${deviceProfile.cpu_cores} core` : undefined}
          />
          <TelemetryGauge
            id="gauge-ram"
            label="RAM"
            percent={ramPct}
            valueText={ramVal}
            subText={ramSub}
          />
          <TelemetryGauge
            id="gauge-disk"
            label="DISCO"
            percent={diskPct}
            valueText={diskVal}
            subText={diskSub}
          />
          <TelemetryGauge
            id="gauge-battery"
            label="BATTERIA"
            percent={battPct}
            valueText={battVal}
            subText={battSub}
            invertedScale={battHasPct}
            charging={Boolean(stats?.battery_plugged)}
          />
        </div>

        {/* Sezione 1b: Diagnostica Unificata Servizi (Fase 27) */}
        <div className="device-profile-card">
          <div className="device-profile-head">
            <span className="storage-section-title">DIAGNOSTICA SERVIZI</span>
            <span className="proactive-chip">Stato live</span>
          </div>
          <div className="onboarding-status-row" style={{ marginTop: 6 }}>
            <span className={`onboarding-pill${diagVoice?.stt_ready ? " is-ok" : ""}`}>
              Whisper STT: {diagVoice?.stt_ready ? "Pronto" : "Opzionale"}
            </span>
            <span className={`onboarding-pill${diagVoice?.tts_ready ? " is-ok" : ""}`}>
              TTS Offline: {diagVoice?.tts_ready ? diagVoice.active_tts_engine : "Opzionale"}
            </span>
            <span className={`onboarding-pill${diagCloud?.connected ? " is-ok" : ""}`}>
              Google: {diagCloud?.connected ? (diagCloud.google_using_custom_client ? "BYO attivo" : "Connesso") : "Non collegato"}
            </span>
            <span className={`onboarding-pill${diagCloud?.microsoft_connected ? " is-ok" : ""}`}>
              Microsoft: {diagCloud?.microsoft_connected ? "Connesso" : "Non collegato"}
            </span>
            <span className={`onboarding-pill${bridgeStatus?.running ? " is-ok" : ""}`}>
              Web Bridge: {bridgeStatus?.running ? (bridgeStatus.lan_enabled ? "LAN" : "Locale") : "Spento"}
            </span>
            {isAndroidNative && androidBridge?.hasCameraPermission && (
              <span className={`onboarding-pill${androidBridge.hasCameraPermission() ? " is-ok" : ""}`}>
                Camera Android: {androidBridge.hasCameraPermission() ? "Concessa" : "Da autorizzare"}
              </span>
            )}
            {isAndroidNative && androidBridge?.getWearableStatus && (() => {
              let wearOk = false;
              let wearLabel = "Mirroring pronto";
              try {
                const ws = JSON.parse(androidBridge.getWearableStatus()) as {
                  notifications_ready?: boolean;
                  wear_os_app?: boolean;
                  amazfit_zepp?: boolean;
                  gadgetbridge?: boolean;
                  health_connect?: boolean;
                };
                wearOk = Boolean(ws.notifications_ready);
                const extras = [
                  ws.wear_os_app ? "Wear OS" : "",
                  ws.amazfit_zepp ? "Amazfit / Zepp" : "",
                  ws.gadgetbridge ? "Gadgetbridge" : "",
                  ws.health_connect ? "Health Connect" : "",
                ].filter(Boolean);
                wearLabel = extras.length > 0 ? extras.join(" · ") : ws.notifications_ready ? "Mirroring attivo" : "Notifiche OFF";
              } catch {
                // fallback silenzioso
              }
              return (
                <span className={`onboarding-pill${wearOk ? " is-ok" : ""}`}>
                  Wearable: {wearLabel}
                </span>
              );
            })()}
          </div>
          {isAndroidNative && androidBridge?.showWearableNotification && (
            <div className="proactive-actions-inline" style={{ marginTop: 8 }}>
              <button
                type="button"
                className="small-btn"
                onClick={() => {
                  const sent = androidBridge.showWearableNotification?.(
                    "ATLAS Wearable",
                    "Azioni rapide pronte al polso: Briefing, Focus e Voce.",
                    "atlas_wearable_test",
                  );
                  setIntegrationFeedback(
                    sent
                      ? "Notifica wearable inviata: controlla il tuo smartwatch o fitness band."
                      : "Concedi prima il permesso notifiche Android per inviare avvisi al polso.",
                  );
                }}
              >
                Invia Test su Smartwatch
              </button>
            </div>
          )}
        </div>

        {/* Sezione 2: Integrazione nativa OS (Desktop autostart/hotkey e Android Assistant/Tile) */}
        <div className="device-profile-card sys-integration-card">
          <div className="device-profile-head">
            <span className="storage-section-title">INTEGRAZIONE SISTEMA OS</span>
            <span className="proactive-chip">
              {isAndroidNative ? "Android Native" : isDesktopNative ? "Desktop Native" : "Web / PWA"}
            </span>
          </div>
          <div className="proactive-actions-inline">
            <button
              type="button"
              className="small-btn primary-mini"
              onClick={() => {
                onClose();
                openQuickOverlay();
              }}
            >
              Apri Richiamo Rapido (Ctrl+K)
            </button>
            {isDesktopNative && (
              <>
                <button
                  type="button"
                  className="small-btn"
                  onClick={() => void toggleAutostart()}
                >
                  Avvio automatico PC: {autostartEnabled ? "ON" : "OFF"}
                </button>
                <button
                  type="button"
                  className="small-btn"
                  onClick={() => void toggleHotkey()}
                  title={hotkeyCombo}
                >
                  Scorciatoia globale: {hotkeyEnabled ? "ON" : "OFF"}
                </button>
              </>
            )}
            {isAndroidNative && (
              <button
                type="button"
                className="small-btn"
                onClick={() => {
                  const ok = androidBridge?.openAssistantSettings?.();
                  setIntegrationFeedback(
                    ok
                      ? "Impostazioni assistente Android aperte: seleziona ATLAS come app assistente digitale."
                      : "Apri Impostazioni Android → App predefinite → App assistente digitale per selezionare ATLAS.",
                  );
                }}
              >
                Imposta come Assistente Android
              </button>
            )}
          </div>
          {isAndroidNative && (
            <div className="storage-muted">
              Quick Settings Tile disponibile: abbassa la tendina Android → Modifica riquadri → aggiungi &quot;ATLAS&quot;. Anche Android Auto include gli alert proattivi e il Briefing.
            </div>
          )}
          {integrationFeedback && <div className="storage-muted">{integrationFeedback}</div>}
        </div>

        {(controlState?.capabilities.media ||
          controlState?.capabilities.screenshot ||
          controlState?.capabilities.power) && (
          <div className="device-profile-card sys-controls-card">
            <div className="device-profile-head">
              <span className="storage-section-title">CONTROLLO MULTIMEDIALE, SCHERMO &amp; SCREENSHOT</span>
              <span className="proactive-chip">{controlState?.platform || "OS"}</span>
            </div>
            {controlState?.capabilities.media && (
              <div className="sys-controls-row">
                <button type="button" className="small-btn" onClick={() => void handleMedia("prev_track")}>
                  Prec
                </button>
                <button type="button" className="small-btn primary-mini" onClick={() => void handleMedia("play_pause")}>
                  Play / Pausa
                </button>
                <button type="button" className="small-btn" onClick={() => void handleMedia("next_track")}>
                  Succ
                </button>
                <button type="button" className="small-btn" onClick={() => void handleMedia("volume_mute")}>
                  Muto
                </button>
                <button type="button" className="small-btn" onClick={() => void handleMedia("volume_down")}>
                  Vol -
                </button>
                <button type="button" className="small-btn" onClick={() => void handleMedia("volume_up")}>
                  Vol +
                </button>
              </div>
            )}
            {controlState?.capabilities.brightness && (
              <div className="sys-brightness-row">
                <label className="proactive-select-field" style={{ flex: 1 }}>
                  <span>Luminosità schermo ({brightnessDraft}%)</span>
                  <input
                    type="range"
                    min={10}
                    max={100}
                    step={5}
                    value={brightnessDraft}
                    onChange={(e) => setBrightnessDraft(Number(e.target.value))}
                    onMouseUp={(e) => void handleBrightnessApply(Number((e.target as HTMLInputElement).value))}
                    onTouchEnd={(e) => void handleBrightnessApply(Number((e.target as HTMLInputElement).value))}
                  />
                </label>
                <button
                  type="button"
                  className="small-btn"
                  onClick={() => void handleBrightnessApply(brightnessDraft)}
                >
                  Applica
                </button>
              </div>
            )}
            <div className="sys-controls-row">
              {controlState?.capabilities.screenshot && (
                <>
                  <button
                    type="button"
                    className="small-btn"
                    disabled={shotBusy}
                    onClick={() => void handleScreenshot(false)}
                  >
                    {shotBusy ? "..." : "Cattura Screenshot"}
                  </button>
                  <button
                    type="button"
                    className="small-btn primary-mini"
                    disabled={shotBusy}
                    onClick={() => void handleScreenshot(true)}
                  >
                    {shotBusy ? "Analisi..." : "Screenshot & Analizza"}
                  </button>
                </>
              )}
              {controlState?.capabilities.power && (
                <>
                  <button
                    type="button"
                    className="small-btn"
                    onClick={() => setPowerConfirm("lock")}
                  >
                    Blocca PC
                  </button>
                  <button
                    type="button"
                    className="small-btn btn-danger"
                    onClick={() => setPowerConfirm("sleep")}
                  >
                    Sospendi PC
                  </button>
                </>
              )}
            </div>
            {powerConfirm && (
              <div className="sys-power-confirm">
                <span>
                  {powerConfirm === "lock"
                    ? "Confermi il blocco immediato dello schermo?"
                    : "Confermi la sospensione del computer?"}
                </span>
                <div className="proactive-actions-inline">
                  <button type="button" className="small-btn btn-danger" onClick={() => void handlePowerConfirm()}>
                    Conferma
                  </button>
                  <button type="button" className="small-btn" onClick={() => setPowerConfirm(null)}>
                    Annulla
                  </button>
                </div>
              </div>
            )}
            {controlFeedback && <div className="storage-muted">{controlFeedback}</div>}
            {lastShot && (
              <div className="sys-shot-preview-box">
                <div className="storage-muted">
                  Salvato: <code>{lastShot.filename}</code> ({lastShot.size_kb} KB)
                </div>
                {lastShot.data_url_preview && (
                  <img
                    src={lastShot.data_url_preview}
                    alt={lastShot.filename}
                    className="sys-shot-thumb"
                  />
                )}
                {lastShot.analysis && <div className="proactive-advice-box">{lastShot.analysis}</div>}
              </div>
            )}
          </div>
        )}

        {/* Sezione 3: Web Companion HTTP/LAN con link rapidi e PIN di accesso */}
        {bridgeStatus?.supported && (
          <div className="device-profile-card web-companion-card">
            <div className="device-profile-head">
              <span className="storage-section-title">WEB COMPANION (BROWSER &amp; LAN)</span>
              <span className={`ops-vpn-badge${bridgeStatus.running ? " active" : ""}`}>
                {bridgeStatus.running
                  ? bridgeStatus.lan_enabled
                    ? `LAN :${bridgeStatus.port}`
                    : `Locale :${bridgeStatus.port}`
                  : "Spento"}
              </span>
            </div>
            <div className="storage-muted">
              Permette di usare ATLAS dal browser di questo PC o da altri dispositivi sulla stessa rete Wi-Fi (con PIN).
            </div>
            <div className="device-context-row">
              {getTransport().configureWebBridge && (
                <>
                  <button
                    type="button"
                    className="small-btn"
                    disabled={bridgeBusy}
                    onClick={() => void handleToggleWebBridge(!bridgeStatus.enabled, bridgeStatus.lan_enabled)}
                  >
                    {bridgeStatus.enabled ? "Disattiva Bridge" : "Attiva Bridge"}
                  </button>
                  <button
                    type="button"
                    className="small-btn primary-mini"
                    disabled={bridgeBusy || !bridgeStatus.enabled}
                    onClick={() => void handleToggleWebBridge(true, !bridgeStatus.lan_enabled)}
                  >
                    {bridgeStatus.lan_enabled ? "Solo Locale (127.0.0.1)" : "Abilita Accesso LAN"}
                  </button>
                </>
              )}
              <button
                type="button"
                className="small-btn"
                onClick={() => void handleCopyText(bridgeStatus.local_url, "URL locale")}
              >
                Copia URL Locale
              </button>
            </div>
            {bridgeStatus.lan_enabled && bridgeStatus.lan_urls.length > 0 && (
              <div className="web-companion-links">
                {bridgeStatus.lan_urls.map((url) => {
                  const fullUrl = bridgeStatus.access_token
                    ? `${url}/?token=${encodeURIComponent(bridgeStatus.access_token)}`
                    : url;
                  return (
                    <div key={url} className="web-companion-link-row">
                      <code className="ops-path-code">{url}</code>
                      <button
                        type="button"
                        className="small-btn primary-mini"
                        onClick={() => void handleCopyText(fullUrl, "Link rapido con PIN")}
                      >
                        Copia Link LAN
                      </button>
                    </div>
                  );
                })}
              </div>
            )}
            {bridgeStatus.access_token && (
              <div className="web-companion-pin-row">
                <span className="storage-muted">
                  PIN Accesso LAN:{" "}
                  <strong>{showBridgePin ? bridgeStatus.access_token : "••••-••••"}</strong>
                </span>
                <div className="proactive-actions-inline">
                  <button
                    type="button"
                    className="small-btn"
                    onClick={() => setShowBridgePin((v) => !v)}
                  >
                    {showBridgePin ? "Nascondi" : "Mostra"}
                  </button>
                  {getTransport().regenerateWebBridgeToken && (
                    <button
                      type="button"
                      className="small-btn"
                      disabled={bridgeBusy}
                      onClick={() => void handleRegenerateBridgePin()}
                    >
                      Rigenera PIN
                    </button>
                  )}
                </div>
              </div>
            )}
            {(bridgeFeedback || bridgeStatus.last_error) && (
              <div className="storage-muted">{bridgeFeedback || bridgeStatus.last_error}</div>
            )}
          </div>
        )}

        {/* Sezione 4: ATLAS Mesh P2P cifrata AES-256-GCM e auto-discovery mDNS LAN */}
        <div className="device-profile-card">
          <div className="device-profile-head">
            <span className="storage-section-title">ATLAS MESH — SYNC P2P LAN CIFRATA</span>
            {meshInfo && <span className="proactive-chip">PIN {meshInfo.pairing_pin}</span>}
          </div>
          <div className="storage-muted">
            Sincronizzazione diretta Desktop ↔ Smartphone ↔ Tablet sulla stessa Wi-Fi con AES-256-GCM e PIN condiviso (zero cloud). Espone anche Ollama Desktop ai peer LAN via <code>/api/local-ai/*</code> protetto da PIN senza aprire la porta <code>:11434</code>.
          </div>
          {meshInfo && (
            <div className="device-context-row">
              <button
                type="button"
                className="small-btn"
                onClick={() => void handleCopyText(meshInfo.qr_payload, "Stringa pairing QR Mesh")}
              >
                Copia QR Pairing URI
              </button>
              <button
                type="button"
                className="small-btn"
                disabled={meshBusy}
                onClick={async () => {
                  setMeshBusy(true);
                  try {
                    setMeshInfo(await getTransport().regenerateMeshPin());
                    setMeshFeedback("Nuovo PIN Mesh rigenerato.");
                  } finally {
                    setMeshBusy(false);
                  }
                }}
              >
                Rigenera PIN Mesh
              </button>
              <button
                type="button"
                className="small-btn primary-mini"
                id="btn-scan-mesh-mdns"
                disabled={meshBusy}
                onClick={async () => {
                  setMeshBusy(true);
                  setMeshFeedback("Scansione mDNS Wi-Fi in corso...");
                  try {
                    // Interroga la LAN via mDNS per scoprire istanze ATLAS Companion / Ollama Mesh attive.
                    const found = await getTransport().discoverMeshLanCandidates();
                    setMeshCandidates(found);
                    setMeshFeedback(
                      found.length > 0
                        ? `Rilevati ${found.length} servizi LAN tramite mDNS.`
                        : "Nessun peer mDNS trovato al momento (assicurati che Web Companion LAN sia attivo sul PC).",
                    );
                  } catch (err) {
                    setMeshFeedback(err instanceof Error ? err.message : "Errore scansione mDNS.");
                  } finally {
                    setMeshBusy(false);
                  }
                }}
              >
                Scansiona Wi-Fi (mDNS)
              </button>
            </div>
          )}
          {meshCandidates.length > 0 && (
            <div className="mesh-mdns-list">
              {meshCandidates.map((cand) => (
                <div key={`${cand.kind}-${cand.endpoint_url}`} className="device-app-row">
                  <div className="device-app-info">
                    <span className="device-app-name">{cand.name}</span>
                    <span className="device-app-cat">
                      {cand.endpoint_url} · {cand.detail}
                    </span>
                  </div>
                  <button
                    type="button"
                    className="small-btn primary-mini"
                    onClick={() => {
                      setMeshPeerName(cand.name);
                      setMeshPeerUrl(cand.endpoint_url);
                      setMeshFeedback(`Endpoint ${cand.endpoint_url} pronto: inserisci il PIN e premi Aggiungi Peer.`);
                    }}
                  >
                    Seleziona
                  </button>
                </div>
              ))}
            </div>
          )}
          <div className="smarthome-form-row">
            <input
              type="text"
              className="storage-input"
              placeholder="Nome peer (es. Tablet Salotto)"
              value={meshPeerName}
              onChange={(e) => setMeshPeerName(e.target.value)}
            />
            <input
              type="url"
              className="storage-input"
              placeholder="URL LAN peer (es. http://192.168.1.42:47821)"
              style={{ flex: "2 1 220px" }}
              value={meshPeerUrl}
              onChange={(e) => setMeshPeerUrl(e.target.value)}
            />
            <input
              type="text"
              className="storage-input"
              placeholder="PIN 6 cifre"
              value={meshPeerPin}
              onChange={(e) => setMeshPeerPin(e.target.value)}
              style={{ flex: "0 1 115px", minWidth: 96 }}
            />
            <button
              type="button"
              className="small-btn primary-mini"
              disabled={meshBusy || !meshPeerName.trim() || !meshPeerUrl.trim()}
              onClick={async () => {
                setMeshBusy(true);
                try {
                  const peers = await getTransport().upsertMeshPeer({
                    id: null,
                    name: meshPeerName.trim(),
                    endpoint_url: meshPeerUrl.trim(),
                    pairing_pin: meshPeerPin.trim() || null,
                  });
                  setMeshInfo((prev) => (prev ? { ...prev, peers } : prev));
                  setMeshPeerName("");
                  setMeshPeerUrl("");
                  setMeshPeerPin("");
                  setMeshFeedback("Peer Mesh salvato.");
                } catch (err) {
                  setMeshFeedback(err instanceof Error ? err.message : "Errore peer Mesh.");
                } finally {
                  setMeshBusy(false);
                }
              }}
            >
              Aggiungi Peer
            </button>
          </div>
          {(meshInfo?.peers || []).map((peer) => (
            <div key={peer.id} className="device-app-row">
              <div className="device-app-info">
                <span className="device-app-name">{peer.name}</span>
                <span className="device-app-cat">
                  {peer.endpoint_url}
                  {peer.last_status ? ` · ${peer.last_status}` : ""}
                </span>
              </div>
              <div className="proactive-actions-inline">
                <button
                  type="button"
                  className="small-btn primary-mini"
                  disabled={meshBusy}
                  onClick={async () => {
                    setMeshBusy(true);
                    try {
                      const res = await getTransport().syncMeshPeer(peer.id);
                      setMeshFeedback(res.message);
                      setMeshInfo(await getTransport().getMeshInfo());
                    } finally {
                      setMeshBusy(false);
                    }
                  }}
                >
                  Sync P2P
                </button>
                <button
                  type="button"
                  className="small-btn btn-danger"
                  onClick={async () => {
                    const peers = await getTransport().deleteMeshPeer(peer.id);
                    setMeshInfo((prev) => (prev ? { ...prev, peers } : prev));
                  }}
                >
                  ✕
                </button>
              </div>
            </div>
          ))}
          {(meshFeedback || meshInfo?.last_sync_message) && (
            <div className="storage-muted">{meshFeedback || meshInfo?.last_sync_message}</div>
          )}
        </div>

        {/* Sezione 5: Plugin Utente Esterni JSON (registrazione dinamica senza ricompilazione) */}
        <div className="device-profile-card">
          <div className="device-profile-head">
            <span className="storage-section-title">
              PLUGIN UTENTE ESTERNI JSON ({userPlugins.length})
            </span>
          </div>
          <div className="storage-muted">
            Carica widget personalizzati dichiarativi da <code>&lt;data_dir&gt;/plugins/*.json</code> nel menu Widget senza ricompilare.
          </div>
          <div className="smarthome-form-row">
            <input
              type="text"
              className="storage-input"
              placeholder="Titolo plugin (es. Analisi Codice)"
              value={upTitle}
              onChange={(e) => setUpTitle(e.target.value)}
            />
            <input
              type="text"
              className="storage-input"
              placeholder="Chiave campo (es. argomento)"
              value={upFieldKey}
              onChange={(e) => setUpFieldKey(e.target.value)}
              style={{ flex: "0 1 155px", minWidth: 120 }}
            />
            <input
              type="text"
              className="storage-input"
              placeholder="Template prompt (usa {{argomento}})"
              style={{ flex: "2 1 220px" }}
              value={upPromptTpl}
              onChange={(e) => setUpPromptTpl(e.target.value)}
            />
          </div>
          <div className="smarthome-form-row">
            <input
              type="text"
              className="storage-input"
              placeholder="Descrizione breve (opzionale)"
              value={upDesc}
              onChange={(e) => setUpDesc(e.target.value)}
            />
            <button
              type="button"
              className="small-btn primary-mini"
              disabled={!upTitle.trim() || !upPromptTpl.trim()}
              onClick={async () => {
                try {
                  // Persiste il manifest JSON in `<data_dir>/plugins/` e notifica il registry UI tramite evento custom.
                  const list = await getTransport().saveUserPlugin({
                    id: "",
                    title: upTitle.trim(),
                    description: upDesc.trim() || "Widget utente JSON personalizzato.",
                    icon_emoji: "🧩",
                    version: "1.0.0",
                    fields: upFieldKey.trim()
                      ? [{ key: upFieldKey.trim(), label: upFieldKey.trim(), placeholder: "Inserisci valore...", default_value: "" }]
                      : [],
                    actions: [{ label: "Esegui in ATLAS", kind: "prompt", template: upPromptTpl.trim() }],
                    source_file: "",
                  });
                  setUserPlugins(list);
                  setUpTitle("");
                  setUpDesc("");
                  setUpFeedback("Plugin JSON salvato e registrato nel menu Widget.");
                  window.dispatchEvent(new CustomEvent("atlas:user-plugins-updated"));
                } catch (err) {
                  setUpFeedback(err instanceof Error ? err.message : "Errore salvataggio plugin.");
                }
              }}
            >
              Crea Plugin JSON
            </button>
          </div>
          {upFeedback && <div className="storage-muted">{upFeedback}</div>}
          {userPlugins.map((up) => (
            <div key={up.id} className="device-app-row">
              <div className="device-app-info">
                <span className="device-app-name">
                  {up.icon_emoji || "🧩"} {up.title}
                </span>
                <span className="device-app-cat">{up.source_file || up.id}</span>
              </div>
              <button
                type="button"
                className="small-btn"
                onClick={async () => {
                  const list = await getTransport().deleteUserPlugin(up.id);
                  setUserPlugins(list);
                  window.dispatchEvent(new CustomEvent("atlas:user-plugins-updated"));
                }}
              >
                Rimuovi
              </button>
            </div>
          ))}
        </div>

        {/* Sezione 6: Whitelist file locali autorizzati, ricerca debounced e anteprima */}
        <div className="device-profile-card sys-files-card">
          <div className="device-profile-head">
            <span className="storage-section-title">
              FILE LOCALI AUTORIZZATI ({fileEntries.length})
            </span>
            <button
              type="button"
              className="small-btn"
              disabled={fileBusy}
              onClick={() => void handleSearchFiles(fileQuery)}
            >
              {fileBusy ? "..." : "Aggiorna"}
            </button>
          </div>
          <div className="sys-dirs-chips">
            {(controlState?.allowed_dirs || []).map((dir) => (
              <span key={dir} className="proactive-chip sys-dir-chip" title={dir}>
                {dir}
                <button
                  type="button"
                  className="sys-dir-remove"
                  aria-label={`Rimuovi ${dir}`}
                  onClick={() => void handleRemoveAllowedDir(dir)}
                >
                  &times;
                </button>
              </span>
            ))}
          </div>
          <div className="sys-dir-add-row">
            <input
              type="text"
              className="storage-input"
              placeholder="Aggiungi percorso cartella autorizzata..."
              value={newDirInput}
              onChange={(e) => setNewDirInput(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  void handleAddAllowedDir();
                }
              }}
            />
            <button type="button" className="small-btn" onClick={() => void handleAddAllowedDir()}>
              Autorizza
            </button>
          </div>
          <input
            type="text"
            className="device-apps-search"
            placeholder="Cerca nei file delle cartelle autorizzate..."
            value={fileQuery}
            onChange={(e) => void handleSearchFiles(e.target.value)}
          />
          {fileFeedback && <div className="storage-muted">{fileFeedback}</div>}
          <div className="device-apps-list sys-files-list">
            {fileEntries.length === 0 ? (
              <div className="storage-muted">Nessun file trovato nelle cartelle autorizzate.</div>
            ) : (
              fileEntries.map((file) => (
                <div key={file.path} className="device-app-row">
                  <div className="device-app-info">
                    <span className="device-app-name">{file.name}</span>
                    <span className="storage-muted sys-file-meta">
                      {(file.size_bytes / 1024).toFixed(1)} KB · {file.modified_at}
                    </span>
                  </div>
                  <div className="proactive-actions-inline">
                    {file.readable_text && (
                      <>
                        <button
                          type="button"
                          className="small-btn"
                          onClick={() => void handlePreviewFile(file)}
                        >
                          Anteprima
                        </button>
                        <button
                          type="button"
                          className="small-btn primary-mini"
                          onClick={() => {
                            askAtlasPrompt(
                              `Leggi e riassumi il file locale "${file.path}".`,
                            );
                            onClose();
                          }}
                        >
                          Riassumi
                        </button>
                      </>
                    )}
                  </div>
                </div>
              ))
            )}
          </div>
          {filePreview && (
            <div className="sys-file-preview-box">
              <div className="storage-row-between">
                <strong>{filePreview.name}</strong>
                <button type="button" className="small-btn" onClick={() => setFilePreview(null)}>
                  Chiudi
                </button>
              </div>
              <pre className="sys-file-preview-pre">{filePreview.content}</pre>
            </div>
          )}
        </div>

        {/* Sezione 7: Catalogo applicazioni installate con filtro rapido e lancio OS */}
        <div className="device-apps-section">
          <div className="device-apps-header">
            <span className="storage-section-title">
              APP RILEVATE ({deviceProfile?.installed_apps_count ?? 0})
            </span>
            <button
              type="button"
              className="small-btn"
              onClick={() => refreshDeviceProfile(true)}
            >
              Aggiorna
            </button>
          </div>

          <div className="device-apps-search-wrap">
            <input
              type="text"
              className="device-apps-search"
              placeholder="Cerca app da aprire..."
              value={appQuery}
              onChange={(e) => setAppQuery(e.target.value)}
            />
            {appQuery.length > 0 && (
              <button
                type="button"
                className="device-apps-clear-btn"
                title="Azzera ricerca"
                aria-label="Azzera ricerca"
                onClick={() => {
                  setAppQuery("");
                  setLaunchFeedback("");
                }}
              >
                <svg className="ui-ico" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round">
                  <line x1="18" y1="6" x2="6" y2="18" />
                  <line x1="6" y1="6" x2="18" y2="18" />
                </svg>
              </button>
            )}
          </div>

          {launchFeedback && <div className="device-launch-msg">{launchFeedback}</div>}

          <div className="device-apps-list">
            {filteredApps.length === 0 ? (
              <div className="storage-muted">Nessuna applicazione corrispondente trovata.</div>
            ) : (
              filteredApps.map((app) => (
                <div key={`${app.id}-${app.target}`} className="device-app-row">
                  <div className="device-app-info">
                    <span className="device-app-name">{app.name}</span>
                    <span className={`device-app-cat ${app.category === "system" ? "sys" : ""}`}>
                      {app.category === "system" ? "Sistema" : "Installata"}
                    </span>
                  </div>
                  <button
                    type="button"
                    className="small-btn primary-mini"
                    onClick={() => handleOpenApp(app.name)}
                  >
                    Apri
                  </button>
                </div>
              ))
            )}
          </div>
        </div>
      </div>
    </DraggableModal>
  );
}

// ============================================================================
// 3. Definizione Plugin Esportata (Registrazione in `PluginRegistry`)
// ============================================================================

/**
 * Descrittore registrato in `PluginRegistry` per la modale Info/Diagnostica (`order: 20`).
 * Imposta `showInWidgetsMenu: false` perché la modale è richiamabile direttamente dalla barra HUD.
 */
export const systemPlugin: AtlasPluginDefinition = {
  id: "system",
  title: "Info",
  description: "Profilo dispositivo, tachimetri CPU, RAM, Disco, Batteria e lancio app",
  slot: "modal",
  order: 20,
  showInWidgetsMenu: false,
  icon: <IconInfo />,
  render: SystemModalPlugin,
};
