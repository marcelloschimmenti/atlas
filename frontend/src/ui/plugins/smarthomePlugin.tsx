/**
 * ATLAS HUD Frontend — Plugin Casa & Domotica (`smarthomePlugin.tsx`)
 *
 * Ruolo del modulo:
 *   Implementa la modale "Domotica" registrata in `PluginRegistry` (`id: "smarthome"`,
 *   `slot: "modal"`, `order: 28`, visibile nel menu Widget).
 *   Controlla dispositivi domestici gratuiti e locali via Home Assistant (REST e WebSocket)
 *   e protocolli LAN diretti (Shelly, Philips Hue Bridge, WLED, Tasmota, Webhook HTTP, MQTT v3.1.1).
 *
 * Architettura e tab esposti:
 *   1. `dashboard` ("Stanze & Controlli"): filtra i dispositivi per stanza e renderizza controlli
 *      adattivi in base alla categoria (`lock`, `alarm`, `cover`, `climate`, `light`/`wled`, toggle).
 *   2. `scenes` ("Scene"): gestione ed esecuzione di scene multi-step che combinano più comandi
 *      su dispositivi eterogenei.
 *   3. `setup` ("Dispositivi & Hub"): configurazione Home Assistant, Hue Bridge, frequenza di
 *      aggiornamento periodico, auto-discovery LAN tramite mDNS, client MQTT locale e CRUD dei
 *      dispositivi LAN diretti o alias.
 *
 * Sicurezza, I/O e fallback:
 *   - Guardrail critico (`require_confirm_critical`): qualsiasi comando o scena che coinvolga
 *     serrature (`lock`), allarmi (`alarm`), dispositivi marcati `is_critical`, oppure azioni di
 *     sblocco/inserimento/disinserimento richiede conferma esplicita inline prima dell'invio.
 *   - Long-Lived Token Home Assistant, API Key Hue e password MQTT sono salvati cifrati nel
 *     Vault lato backend; i campi password del form vengono svuotati subito dopo il salvataggio.
 *   - La dashboard supporta sia aggiornamento manuale sia polling automatico configurabile
 *     (clamped tra 5s e 3600s) attivo solo mentre la modale è aperta.
 */

import { useCallback, useEffect, useState, type FormEvent } from "react";
import { useAtlasPluginData } from "../../core/atlasContext";
import type { AtlasPluginDefinition, PluginRenderProps } from "../../core/pluginRegistry";
import { getTransport } from "../../core/transport";
import { isBarcodeScannerSupported, scanQrFromImageFile } from "../../core/qrScanner";
import type {
  DiscoveredLanDevice,
  MatterCommissionEntry,
  MqttConfig,
  SmartHomeConnectorInfo,
  SmartHomeDevice,
  SmartHomeScene,
  SmartHomeSceneStep,
  SmartHomeState,
} from "../../core/types";
import { DraggableModal } from "../components/DraggableModal";
import { MediaLanCard, SolarAnd3EmCard } from "../components/ExtraIntegrationCards";
import { IconHome } from "../icons";

// ============================================================================
// 1. Etichette, Opzioni Schedulazione & Helper Puri
// ============================================================================

/**
 * Traduzioni italiane per la categoria funzionale (`SmartHomeDevice.kind`)
 * visualizzate nelle schede dispositivo.
 */
const KIND_LABELS: Record<string, string> = {
  light: "Luce",
  switch: "Interruttore",
  plug: "Presa",
  climate: "Clima",
  cover: "Tapparella",
  fan: "Ventola",
  lock: "Serratura",
  alarm: "Allarme",
  sensor: "Sensore",
  scene: "Scena",
  media: "Media",
};

/**
 * Traduzioni leggibili dei protocolli di integrazione supportati dal modulo domotica.
 */
const PROTOCOL_LABELS: Record<string, string> = {
  home_assistant: "Home Assistant",
  shelly: "Shelly LAN",
  shelly_cloud: "Shelly Cloud",
  lg_thinq: "LG ThinQ",
  tuya_smartlife: "SmartLife / Tuya",
  smartthings: "SmartThings",
  bticino_legrand: "BTicino / Legrand",
  vimar: "Vimar",
  ave_domina: "AVE",
  tplink_tapo: "TP-Link Tapo",
  switchbot: "SwitchBot",
  ezviz: "EZVIZ",
  hue: "Philips Hue",
  wled: "WLED",
  tasmota: "Tasmota",
  webhook: "Webhook",
};

/**
 * Preset di intervallo (in secondi) per il polling automatico dello stato domestico.
 * Il valore `0` disattiva il timer lasciando esclusivamente l'aggiornamento manuale.
 */
const SMARTHOME_REFRESH_OPTIONS: Array<{ value: number; label: string; shortLabel: string }> = [
  { value: 0, label: "Solo manuale (tasto Aggiorna)", shortLabel: "Solo manuale" },
  { value: 10, label: "Ogni 10 secondi", shortLabel: "Auto ogni 10s" },
  { value: 15, label: "Ogni 15 secondi", shortLabel: "Auto ogni 15s" },
  { value: 30, label: "Ogni 30 secondi", shortLabel: "Auto ogni 30s" },
  { value: 60, label: "Ogni 1 minuto", shortLabel: "Auto ogni 1 min" },
  { value: 300, label: "Ogni 5 minuti", shortLabel: "Auto ogni 5 min" },
  { value: 900, label: "Ogni 15 minuti", shortLabel: "Auto ogni 15 min" },
];

/**
 * Determina se un dispositivo va evidenziato come attivo/acceso nella UI,
 * normalizzando i vari stati testuali restituiti da Home Assistant e dai connettori LAN.
 *
 * @param dev - Dispositivo domotico da valutare.
 * @returns `true` se lo stato corrisponde a un'attività in corso (acceso, aperto, clima attivo, allarme inserito, sbloccato, play).
 */
function isDeviceActive(dev: SmartHomeDevice): boolean {
  const s = dev.state.toLowerCase();
  return (
    s === "on" ||
    s === "open" ||
    s === "heat" ||
    s === "cool" ||
    s === "unlocked" ||
    s.startsWith("armed") ||
    s === "playing"
  );
}

/**
 * Converte lo stato tecnico di un dispositivo in un'etichetta italiana leggibile.
 * Per i sensori numerici o stati custom concatena l'unità di misura se presente.
 *
 * @param dev - Dispositivo domotico con campo `state` ed eventuale `unit`.
 * @returns Etichetta localizzata pronta per il badge della card.
 */
function formatStateLabel(dev: SmartHomeDevice): string {
  const s = dev.state.toLowerCase();
  if (s === "on") return "Acceso";
  if (s === "off") return "Spento";
  if (s === "open") return "Aperto";
  if (s === "closed") return "Chiuso";
  if (s === "locked") return "Bloccata";
  if (s === "unlocked") return "Sbloccata";
  if (s.startsWith("armed")) return "Inserito";
  if (s === "disarmed") return "Disinserito";
  if (s === "unavailable" || s === "unknown") return "Non raggiungibile";
  return dev.unit ? `${dev.state} ${dev.unit}` : dev.state;
}

/**
 * Formatta un timestamp ISO-8601 nell'orario locale italiano `HH:MM:SS`.
 * Restituisce stringa vuota se il valore manca o non è una data valida.
 *
 * @param iso - Timestamp ISO opzionale dell'ultima sincronizzazione.
 * @returns Orario formattato oppure `""`.
 */
function formatSyncTime(iso?: string | null): string {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  return d.toLocaleTimeString("it-IT", {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  });
}

/**
 * Restituisce una descrizione sintetica della frequenza di aggiornamento configurata,
 * gestendo anche eventuali intervalli personalizzati fuori dai preset standard.
 *
 * @param sec - Intervallo in secondi (`<= 0` significa modalità manuale).
 * @returns Descrizione breve per intestazione e barra stato.
 */
function describeRefreshSchedule(sec: number): string {
  if (sec <= 0) return "Solo manuale";
  const preset = SMARTHOME_REFRESH_OPTIONS.find((opt) => opt.value === sec);
  if (preset) return preset.shortLabel;
  if (sec >= 60 && sec % 60 === 0) return `Auto ogni ${sec / 60} min`;
  return `Auto ogni ${sec}s`;
}

// ============================================================================
// 2. Componente Modale Domotica (`SMARTHOME`)
// ============================================================================

/**
 * Componente React principale del plugin "Domotica".
 *
 * Coordina lettura e aggiornamento dello stato Home Assistant/LAN/MQTT, filtra per stanza,
 * applica i guardrail di conferma esplicita sulle operazioni critiche e gestisce CRUD di
 * dispositivi locali, scene multi-step, scoperta mDNS e pubblicazione MQTT manuale.
 *
 * @param props.isOpen - Mostra la modale e attiva il caricamento iniziale e l'eventuale timer di polling.
 * @param props.onClose - Callback di chiusura passata a `DraggableModal`.
 * @returns Modale draggable articolata nei tab Stanze & Controlli, Scene e Dispositivi & Hub.
 */
function SmartHomeModalPlugin({ isOpen, onClose }: PluginRenderProps) {
  const { askAtlasPrompt } = useAtlasPluginData();
  const [tab, setTab] = useState<"dashboard" | "scenes" | "setup">("dashboard");
  const [state, setState] = useState<SmartHomeState | null>(null);
  const [loading, setLoading] = useState(false);
  // Chiave dell'operazione attualmente in corso (id dispositivo, id scena o codice sezione form).
  const [busyId, setBusyId] = useState("");
  const [selectedRoom, setSelectedRoom] = useState("Tutte");
  const [feedback, setFeedback] = useState("");
  const [feedbackKind, setFeedbackKind] = useState<"ok" | "err" | "info">("info");

  // Conferma esplicita inline per comandi/scene su dispositivi critici (lock/alarm o flag is_critical).
  const [pendingConfirm, setPendingConfirm] = useState<{
    type: "device" | "scene";
    id: string;
    label: string;
    command: string;
    value?: unknown;
  } | null>(null);

  // Stato form configurazione hub (Home Assistant + Hue Bridge) e schedulazione polling.
  const [cfgEnabled, setCfgEnabled] = useState(true);
  const [cfgHaUrl, setCfgHaUrl] = useState("");
  const [cfgHaToken, setCfgHaToken] = useState("");
  const [cfgHueIp, setCfgHueIp] = useState("");
  const [cfgHueKey, setCfgHueKey] = useState("");
  const [cfgConfirmCritical, setCfgConfirmCritical] = useState(true);
  const [cfgRefreshSec, setCfgRefreshSec] = useState(15);
  const [cfgPowerLimit, setCfgPowerLimit] = useState(3000);
  const [cfgEnergyPrice, setCfgEnergyPrice] = useState("0.25");
  const [cfgTempWarn, setCfgTempWarn] = useState(75);

  // Stato form nuovo dispositivo LAN diretto o alias di entità Home Assistant.
  const [devName, setDevName] = useState("");
  const [devKind, setDevKind] = useState("light");
  const [devProtocol, setDevProtocol] = useState("shelly");
  const [devRoom, setDevRoom] = useState("Soggiorno");
  const [devEndpoint, setDevEndpoint] = useState("");
  const [devEntityId, setDevEntityId] = useState("");
  const [devWebhookOff, setDevWebhookOff] = useState("");
  const [devCritical, setDevCritical] = useState(false);

  // Stato form creazione nuova scena multi-step.
  const [sceneName, setSceneName] = useState("");
  const [sceneDesc, setSceneDesc] = useState("");
  const [sceneSteps, setSceneSteps] = useState<SmartHomeSceneStep[]>([]);
  const [stepDevId, setStepDevId] = useState("");
  const [stepCommand, setStepCommand] = useState("turn_on");
  const [stepValue, setStepValue] = useState("");

  // Stato Real-Time WebSocket HA, broker MQTT v3.1.1 locale e auto-discovery mDNS LAN.
  const [discoveredLan, setDiscoveredLan] = useState<DiscoveredLanDevice[]>([]);
  const [mqttCfg, setMqttCfg] = useState<MqttConfig | null>(null);
  const [mqttEnabled, setMqttEnabled] = useState(false);
  const [mqttHost, setMqttHost] = useState("127.0.0.1");
  const [mqttPort, setMqttPort] = useState(1883);
  const [mqttUser, setMqttUser] = useState("");
  const [mqttPass, setMqttPass] = useState("");
  const [mqttTopic, setMqttTopic] = useState("atlas/home/command");
  const [mqttPayload, setMqttPayload] = useState("ON");

  // Stato diagnostico live delle connessioni real-time (Fase 28):
  // - Home Assistant WebSocket (`unconfigured` / `idle` / `connected` / `error`)
  // - Broker MQTT v3.1.1 locale (`disabled` / `ready` / `ok` / `error`)
  const [haWsState, setHaWsState] = useState<{
    kind: "unconfigured" | "idle" | "connected" | "error";
    detail: string;
    lastAt: string | null;
  }>({ kind: "unconfigured", detail: "Non configurato", lastAt: null });
  const [mqttLiveState, setMqttLiveState] = useState<{
    kind: "disabled" | "ready" | "ok" | "error";
    detail: string;
    lastAt: string | null;
  }>({ kind: "disabled", detail: "Disattivo", lastAt: null });

  // Catalogo Connettori & Integrazioni Domotica ("Skill" Cloud / OAuth / LAN, Fase 30).
  const [connectors, setConnectors] = useState<SmartHomeConnectorInfo[]>([]);
  const [activeConnectorId, setActiveConnectorId] = useState<string | null>(null);
  const [connectorDraft, setConnectorDraft] = useState<Record<string, string>>({});
  const [connectorDraftEnabled, setConnectorDraftEnabled] = useState(true);
  const [manualLanOpen, setManualLanOpen] = useState(false);
  // Sezione "Connettori Cloud Avanzati" (Fase 40): chiusa di default per utenti nuovi, aperta se già in uso.
  const [advancedConnectorsOpen, setAdvancedConnectorsOpen] = useState(false);
  const [haOAuthCode, setHaOAuthCode] = useState("");
  // Matter Multi-Admin (Fase 41, v7.7.0): codice 11/21 cifre o QR `MT:` condiviso da Google/Alexa/Apple.
  const [matterEntries, setMatterEntries] = useState<MatterCommissionEntry[]>([]);
  const [matterLabel, setMatterLabel] = useState("");
  const [matterRoom, setMatterRoom] = useState("Casa");
  const [matterPayload, setMatterPayload] = useState("");

  // Stato editor inline per rinominare dispositivi, cambiare stanza e/o tipologia.
  const [editingDeviceId, setEditingDeviceId] = useState<string | null>(null);
  const [editDevName, setEditDevName] = useState("");
  const [editDevRoom, setEditDevRoom] = useState("");
  const [editDevKind, setEditDevKind] = useState("switch");

  /**
   * Aggiorna il banner di feedback inline nella parte superiore della modale.
   *
   * @param msg - Testo del messaggio da visualizzare.
   * @param kind - Severità/stile del banner (`"ok"`, `"err"`, `"info"`).
   */
  const notify = (msg: string, kind: "ok" | "err" | "info" = "info") => {
    setFeedback(msg);
    setFeedbackKind(kind);
  };

  /**
   * Allinea i campi del form di configurazione hub con l'ultimo `SmartHomeState` letto
   * dal backend e preseleziona il primo dispositivo controllabile per il builder scene.
   */
  const syncFormFromState = useCallback(
    (data: SmartHomeState) => {
      setCfgEnabled(data.config.enabled);
      setCfgHaUrl(data.config.ha_url);
      setCfgHueIp(data.config.hue_bridge_ip);
      setCfgConfirmCritical(data.config.require_confirm_critical);
      setCfgRefreshSec(
        typeof data.config.auto_refresh_sec === "number" ? data.config.auto_refresh_sec : 15,
      );
      if (typeof data.config.power_limit_watts === "number") {
        setCfgPowerLimit(data.config.power_limit_watts);
      }
      if (typeof data.config.energy_price_eur_kwh === "number") {
        setCfgEnergyPrice(data.config.energy_price_eur_kwh.toFixed(2));
      }
      if (typeof data.config.device_temp_warn_c === "number") {
        setCfgTempWarn(data.config.device_temp_warn_c);
      }
      if (data.devices.length > 0 && !stepDevId) {
        const firstCtrl = data.devices.find((d) => d.controllable) || data.devices[0];
        if (firstCtrl) setStepDevId(firstCtrl.id);
      }
    },
    [stepDevId],
  );

  /**
   * Carica in parallelo stato domotica e configurazione MQTT locale.
   *
   * @param silent - Se `true` (polling automatico o refresh post-azione) non mostra spinner né sovrascrive errori.
   */
  const loadState = useCallback(
    async (silent = false) => {
      if (!silent) setLoading(true);
      try {
        const [data, mq, conns, matters] = await Promise.all([
          getTransport().getSmartHomeState(),
          getTransport().getMqttConfig(),
          getTransport().listSmartHomeConnectors().catch(() => [] as SmartHomeConnectorInfo[]),
          getTransport().listMatterEntries().catch(() => [] as MatterCommissionEntry[]),
        ]);
        setState(data);
        syncFormFromState(data);
        setMqttCfg(mq);
        setConnectors(conns);
        setMatterEntries(matters);
        if (conns.some((c) => c.configured)) {
          setAdvancedConnectorsOpen(true);
        }
        setMqttEnabled(mq.enabled);
        setMqttHost(mq.broker_host || "127.0.0.1");
        setMqttPort(mq.broker_port || 1883);
        setMqttUser(mq.username || "");
        setMqttTopic(mq.default_topic || "atlas/home/command");
        // Aggiorna le pillole live solo senza sovrascrivere un eventuale esito esplicito recente.
        setHaWsState((prev) => {
          const haReady = Boolean(data.config.ha_url?.trim() && data.config.ha_token_saved);
          if (!haReady) {
            return { kind: "unconfigured", detail: "Non configurato", lastAt: null };
          }
          if (prev.kind === "connected" || prev.kind === "error") return prev;
          return {
            kind: "idle",
            detail: "Pronto per sync WS",
            lastAt: data.last_sync || null,
          };
        });
        setMqttLiveState((prev) => {
          if (!mq.enabled || !mq.broker_host?.trim()) {
            return { kind: "disabled", detail: "Disattivo", lastAt: null };
          }
          if (prev.kind === "ok" || prev.kind === "error") return prev;
          return {
            kind: "ready",
            detail: `Broker ${mq.broker_host}:${mq.broker_port || 1883}`,
            lastAt: null,
          };
        });
      } catch (err) {
        if (!silent) notify(err instanceof Error ? err.message : String(err), "err");
      } finally {
        if (!silent) setLoading(false);
      }
    },
    [syncFormFromState],
  );

  // Caricamento iniziale sincrono all'apertura della modale.
  useEffect(() => {
    if (!isOpen) return;
    void loadState(false);
  }, [isOpen, loadState]);

  const activeRefreshSec =
    typeof state?.config.auto_refresh_sec === "number" ? state.config.auto_refresh_sec : cfgRefreshSec;

  // Schedulazione periodica automatica attiva solo a modale aperta e con intervallo positivo (clamp 5s..3600s).
  useEffect(() => {
    if (!isOpen || activeRefreshSec <= 0) return;
    const ms = Math.max(5, Math.min(3600, activeRefreshSec)) * 1000;
    const id = window.setInterval(() => {
      void loadState(true);
    }, ms);
    return () => window.clearInterval(id);
  }, [isOpen, activeRefreshSec, loadState]);

  /**
   * Aggiorna rapidamente la sola frequenza di auto-refresh dalla barra superiore
   * senza dover passare al tab "Dispositivi & Hub".
   *
   * @param sec - Nuovo intervallo in secondi (`0` per solo aggiornamento manuale).
   */
  const handleQuickRefreshSchedule = async (sec: number) => {
    setCfgRefreshSec(sec);
    setBusyId("schedule");
    try {
      const updatedCfg = await getTransport().saveSmartHomeConfig({ auto_refresh_sec: sec });
      setState((prev) => (prev ? { ...prev, config: updatedCfg } : prev));
      notify(
        sec > 0
          ? `Aggiornamento automatico domotica impostato (${describeRefreshSchedule(sec)}).`
          : "Aggiornamento periodico disattivato: usa il tasto Aggiorna in alto.",
        "ok",
      );
    } catch (err) {
      notify(err instanceof Error ? err.message : String(err), "err");
    } finally {
      setBusyId("");
    }
  };

  /**
   * Invia un comando a un singolo dispositivo domotico passando dal guardrail di sicurezza.
   * Quando `require_confirm_critical` è attivo e il dispositivo/comando è critico
   * (`lock`, `alarm`, `is_critical`, `unlock`, `disarm`, `arm`), blocca l'esecuzione
   * diretta salvando la richiesta in `pendingConfirm`.
   *
   * @param dev - Dispositivo bersaglio.
   * @param command - Azione da eseguire (es. `"turn_on"`, `"set_brightness"`, `"unlock"`).
   * @param value - Eventuale parametro numerico/testuale (es. temperatura o luminosità).
   * @param bypassConfirm - `true` solo alla conferma esplicita dal banner inline.
   */
  const executeDeviceCommand = async (
    dev: SmartHomeDevice,
    command: string,
    value?: unknown,
    bypassConfirm = false,
  ) => {
    const needsGuard =
      Boolean(state?.config.require_confirm_critical ?? true) &&
      (dev.is_critical ||
        dev.kind === "lock" ||
        dev.kind === "alarm" ||
        command === "unlock" ||
        command === "disarm" ||
        command === "arm");
    if (needsGuard && !bypassConfirm) {
      setPendingConfirm({
        type: "device",
        id: dev.id,
        label: `${dev.name} (${dev.room})`,
        command,
        value,
      });
      return;
    }

    setBusyId(dev.id);
    setPendingConfirm(null);
    try {
      const res = await getTransport().runSmartHomeCommand(dev.id, command, value, true);
      notify(res.message, res.ok ? "ok" : "err");
      await loadState(true);
      // Secondo refresh differito per consolidare eventuali letture di potenza cloud post-commutazione.
      window.setTimeout(() => {
        void loadState(true);
      }, 2500);
    } catch (err) {
      notify(err instanceof Error ? err.message : String(err), "err");
    } finally {
      setBusyId("");
    }
  };

  /**
   * Esegue una scena multi-step verificando preventivamente se almeno un passo tocca
   * un dispositivo o un comando critico (`lock`, `alarm`, `is_critical`, `unlock`, `disarm`).
   *
   * @param scene - Scena salvata da avviare.
   * @param bypassConfirm - `true` solo dopo conferma esplicita dell'utente.
   */
  const executeScene = async (scene: SmartHomeScene, bypassConfirm = false) => {
    const needsGuard =
      Boolean(state?.config.require_confirm_critical ?? true) &&
      scene.steps.some((st) => {
        const dev = state?.devices.find((d) => d.id === st.device_id);
        return Boolean(
          dev?.is_critical ||
            dev?.kind === "lock" ||
            dev?.kind === "alarm" ||
            st.command === "unlock" ||
            st.command === "disarm",
        );
      });
    if (needsGuard && !bypassConfirm) {
      setPendingConfirm({
        type: "scene",
        id: scene.id,
        label: `Scena "${scene.name}"`,
        command: "run_scene",
      });
      return;
    }

    setBusyId(scene.id);
    setPendingConfirm(null);
    try {
      const res = await getTransport().runSmartHomeScene(scene.id, true);
      notify(res.message, res.ok ? "ok" : "err");
      await loadState(true);
      // Secondo refresh differito per riallineare potenza e stati di tutti i dispositivi della scena.
      window.setTimeout(() => {
        void loadState(true);
      }, 2500);
    } catch (err) {
      notify(err instanceof Error ? err.message : String(err), "err");
    } finally {
      setBusyId("");
    }
  };

  /**
   * Valida e abbina un dispositivo **Matter Multi-Admin** condiviso da Google Home, Alexa o Apple Home.
   * Su Android con Google Play Services avvia inoltre l'intent nativo Commissioning API.
   */
  const handleAddMatterDevice = async () => {
    const raw = matterPayload.trim();
    if (!raw) {
      notify("Incolla un codice Matter di 11 o 21 cifre oppure un QR 'MT:...' condiviso da Google Home / Alexa.", "err");
      return;
    }
    setBusyId("matter_add");
    try {
      const bridge = (
        window as unknown as {
          AtlasAndroid?: {
            isMatterCommissioningSupported?: () => boolean;
            startMatterCommissioning?: (payload: string, label: string) => boolean;
          };
        }
      ).AtlasAndroid;
      const androidLaunched =
        bridge?.isMatterCommissioningSupported?.() &&
        bridge?.startMatterCommissioning?.(raw, matterLabel.trim() || "Dispositivo Matter");

      const entry = await getTransport().saveMatterEntry(
        matterLabel.trim() || "Dispositivo Matter",
        matterRoom.trim() || "Casa",
        raw,
        androidLaunched ? "commissioned_android" : "queued_desktop",
      );
      setMatterEntries((prev) => [...prev, entry]);
      setMatterLabel("");
      setMatterPayload("");
      notify(
        androidLaunched
          ? `'${entry.label}' inviato alla schermata nativa Android Matter Multi-Admin (${entry.code_masked}).`
          : `'${entry.label}' validato e salvato (${entry.code_masked}). Su Desktop/Fire TV è pronto per bridge HA Matter Server o controller nativo.`,
        "ok",
      );
      await loadState(true);
    } catch (err) {
      notify(err instanceof Error ? err.message : String(err), "err");
    } finally {
      setBusyId("");
    }
  };

  /**
   * Rimuove una voce Matter Multi-Admin salvata localmente.
   */
  const handleRemoveMatterEntry = async (entryId: string) => {
    setBusyId(`matter_del_${entryId}`);
    try {
      await getTransport().removeMatterEntry(entryId);
      setMatterEntries((prev) => prev.filter((e) => e.id !== entryId));
      notify("Dispositivo Matter Multi-Admin rimosso.", "info");
      await loadState(true);
    } catch (err) {
      notify(err instanceof Error ? err.message : String(err), "err");
    } finally {
      setBusyId("");
    }
  };

  /**
   * Avvia il pairing automatico locale con un Philips Hue Bridge dopo la pressione del tasto fisico.
   */
  const handlePairHue = async () => {
    const ip = cfgHueIp.trim();
    if (!ip) {
      notify("Premi prima 'Trova Dispositivi' oppure inserisci l'IP del Philips Hue Bridge.", "err");
      return;
    }
    setBusyId("pair_hue");
    try {
      const updated = await getTransport().pairHueBridge(ip);
      setState((prev) => (prev ? { ...prev, config: updated } : prev));
      setCfgHueIp(updated.hue_bridge_ip);
      notify("Philips Hue Bridge collegato automaticamente (chiave cifrata nel Vault).", "ok");
      await loadState(true);
    } catch (err) {
      notify(err instanceof Error ? err.message : String(err), "err");
    } finally {
      setBusyId("");
    }
  };

  /**
   * Apre la pagina di login ufficiale Home Assistant (IndieAuth OAuth 2.0) nel browser di sistema.
   */
  const handleOpenHaLogin = () => {
    const base = cfgHaUrl.trim().replace(/\/+$/, "");
    if (!base || (!base.startsWith("http://") && !base.startsWith("https://"))) {
      notify("Inserisci prima l'indirizzo del tuo Home Assistant (es. http://homeassistant.local:8123).", "err");
      return;
    }
    const clientId = "http://127.0.0.1:47821/";
    const oauthUrl =
      `${base}/auth/authorize?response_type=code` +
      `&client_id=${encodeURIComponent(clientId)}` +
      `&redirect_uri=${encodeURIComponent(clientId)}`;
    // Delega l'apertura al trasporto attivo (IPC Rust `open_external_url` / Android Intent)
    // perché WebView2 su Windows blocca `window.open` diretto fuori dal contesto browser puro.
    const tr = getTransport();
    if (tr.openExternalUrl) {
      void tr.openExternalUrl(oauthUrl).catch((err) => {
        notify(err instanceof Error ? err.message : String(err), "err");
      });
    } else {
      window.open(oauthUrl, "_blank", "noopener,noreferrer");
    }
    notify(
      "Accedi nel browser e incolla qui sotto l'URL di ritorno (o il codice '?code=...') per completare il collegamento.",
      "info",
    );
  };

  /**
   * Scambia il codice OAuth di Home Assistant e salva il token nel Vault locale.
   */
  const handleExchangeHaOAuth = async () => {
    const base = cfgHaUrl.trim();
    const rawCode = haOAuthCode.trim();
    if (!base || !rawCode) {
      notify("Inserisci indirizzo Home Assistant e codice (o URL di ritorno) del login browser.", "err");
      return;
    }
    setBusyId("ha_oauth");
    try {
      const updated = await getTransport().exchangeHaOAuthCode(
        base,
        "http://127.0.0.1:47821/",
        rawCode,
      );
      setHaOAuthCode("");
      setState((prev) => (prev ? { ...prev, config: updated } : prev));
      notify("Home Assistant collegato tramite login OAuth (token cifrato nel Vault).", "ok");
      await loadState(false);
    } catch (err) {
      notify(err instanceof Error ? err.message : String(err), "err");
    } finally {
      setBusyId("");
    }
  };

  /**
   * Aggiunge in 1 clic un dispositivo trovato dalla scansione Wi-Fi locale (Shelly, WLED, Tasmota).
   */
  const handleQuickConnectLan = async (d: DiscoveredLanDevice) => {
    if (d.protocol === "home_assistant") {
      setCfgHaUrl(d.endpoint_url);
      notify(`Home Assistant rilevato (${d.endpoint_url}): usa 'Apri Login HA ↗' per collegarlo.`, "info");
      return;
    }
    if (d.protocol === "hue") {
      setCfgHueIp(d.ip);
      notify(`Bridge Hue rilevato (${d.ip}): premi il tasto fisico sul Bridge e clicca 'Collega Hue'.`, "info");
      return;
    }
    setBusyId(`quick_${d.endpoint_url}`);
    try {
      await getTransport().upsertSmartHomeDevice({
        id: "",
        name: d.name && d.name !== "Shelly mDNS" ? d.name : `${d.protocol.toUpperCase()} (${d.ip})`,
        kind: d.protocol === "wled" ? "light" : "switch",
        protocol: d.protocol,
        room: "Casa",
        state: "off",
        online: true,
        controllable: true,
        is_critical: false,
        endpoint_url: d.endpoint_url,
        updated_at: new Date().toISOString(),
      });
      notify(`'${d.ip}' collegato in 1 clic! Lo trovi in Stanze & Controlli.`, "ok");
      await loadState(true);
    } catch (err) {
      notify(err instanceof Error ? err.message : String(err), "err");
    } finally {
      setBusyId("");
    }
  };

  /**
   * Persiste configurazione Home Assistant, Philips Hue Bridge, guardrail critico e
   * intervallo di refresh. Invia token e API key solo se valorizzati (evitando di
   * sovrascrivere segreti già cifrati nel Vault) e svuota subito i campi password locali.
   */
  const handleSaveConfig = async (e: FormEvent) => {
    e.preventDefault();
    setBusyId("cfg");
    try {
      await getTransport().saveSmartHomeConfig({
        enabled: cfgEnabled,
        ha_url: cfgHaUrl.trim(),
        ...(cfgHaToken.trim() ? { ha_token: cfgHaToken.trim() } : {}),
        hue_bridge_ip: cfgHueIp.trim(),
        ...(cfgHueKey.trim() ? { hue_api_key: cfgHueKey.trim() } : {}),
        require_confirm_critical: cfgConfirmCritical,
        auto_refresh_sec: cfgRefreshSec,
        power_limit_watts: Math.max(0, Number(cfgPowerLimit) || 0),
        energy_price_eur_kwh: Math.max(0.01, parseFloat(cfgEnergyPrice.replace(",", ".")) || 0.25),
        device_temp_warn_c: Math.max(50, Math.min(92, Number(cfgTempWarn) || 75)),
      });
      setCfgHaToken("");
      setCfgHueKey("");
      notify("Configurazione domotica salvata (eventuali token cifrati nel Vault).", "ok");
      await loadState(false);
    } catch (err) {
      notify(err instanceof Error ? err.message : String(err), "err");
    } finally {
      setBusyId("");
    }
  };

  /**
   * Avvia una scansione mDNS sulla LAN locale per rilevare Home Assistant, Hue Bridge
   * e dispositivi compatibili (Shelly, WLED, Tasmota).
   */
  const handleDiscoverLan = async () => {
    setBusyId("mdns");
    try {
      const res = await getTransport().discoverLanDevices();
      setDiscoveredLan(res.devices);
      notify(res.message, res.devices.length > 0 ? "ok" : "info");
    } catch (err) {
      notify(err instanceof Error ? err.message : String(err), "err");
    } finally {
      setBusyId("");
    }
  };

  /**
   * Esegue la sincronizzazione istantanea con Home Assistant tentando il canale WebSocket
   * real-time (con fallback gestito lato backend) e aggiorna la dashboard se riuscita.
   */
  const handleHaRealtimeSync = async () => {
    setBusyId("ha_ws");
    try {
      const res = await getTransport().syncHomeAssistantRealtime();
      const nowIso = new Date().toISOString();
      setHaWsState({
        kind: res.ok ? "connected" : "error",
        detail: res.ok ? `Sincronizzato (${res.transport_used})` : res.message,
        lastAt: nowIso,
      });
      notify(`${res.message} (${res.transport_used})`, res.ok ? "ok" : "err");
      if (res.ok) await loadState(true);
    } catch (err) {
      const msg = typeof err === "string" ? err : err instanceof Error ? err.message : String(err);
      setHaWsState({ kind: "error", detail: msg, lastAt: new Date().toISOString() });
      notify(msg, "err");
    } finally {
      setBusyId("");
    }
  };

  /**
   * Salva i parametri del broker MQTT v3.1.1 locale. Ricava automaticamente `topic_prefix`
   * dai primi due segmenti di `mqttTopic` e invia la password solo se ridefinita.
   */
  const handleSaveMqtt = async (e: FormEvent) => {
    e.preventDefault();
    setBusyId("mqtt");
    try {
      const saved = await getTransport().saveMqttConfig({
        enabled: mqttEnabled,
        broker_host: mqttHost.trim(),
        broker_port: Number(mqttPort) || 1883,
        username: mqttUser.trim(),
        ...(mqttPass.trim() ? { password: mqttPass.trim() } : {}),
        topic_prefix: mqttTopic.split("/").slice(0, 2).join("/") || "atlas/home",
        default_topic: mqttTopic.trim() || "atlas/home/command",
      });
      setMqttCfg(saved);
      setMqttPass("");
      setMqttLiveState(
        saved.enabled && saved.broker_host?.trim()
          ? {
              kind: "ready",
              detail: `Broker ${saved.broker_host}:${saved.broker_port || 1883}`,
              lastAt: null,
            }
          : { kind: "disabled", detail: "Disattivo", lastAt: null },
      );
      notify("Configurazione MQTT locale salvata (eventuale password nel Vault).", "ok");
    } catch (err) {
      notify(err instanceof Error ? err.message : String(err), "err");
    } finally {
      setBusyId("");
    }
  };

  /**
   * Pubblica un messaggio manuale sul broker MQTT configurato usando topic e payload correnti.
   */
  const handlePublishMqtt = async () => {
    setBusyId("mqtt_pub");
    try {
      const res = await getTransport().publishMqttMessage(mqttTopic, mqttPayload);
      const nowIso = new Date().toISOString();
      setMqttLiveState({
        kind: res.ok ? "ok" : "error",
        detail: res.ok ? "Ultima pubblicazione OK" : res.message,
        lastAt: nowIso,
      });
      notify(res.message, res.ok ? "ok" : "err");
    } catch (err) {
      const msg = typeof err === "string" ? err : err instanceof Error ? err.message : String(err);
      setMqttLiveState({ kind: "error", detail: msg, lastAt: new Date().toISOString() });
      notify(msg, "err");
    } finally {
      setBusyId("");
    }
  };

  /**
   * Invia un ping diagnostico MQTT (`atlas/home/ping` o prefisso configurato)
   * per verificare in tempo reale raggiungibilità TCP e autenticazione del broker.
   */
  const handleTestMqtt = async () => {
    setBusyId("mqtt_test");
    const prefix = mqttTopic.split("/").slice(0, 2).join("/") || "atlas/home";
    const pingTopic = `${prefix}/ping`;
    try {
      const res = await getTransport().publishMqttMessage(pingTopic, "ATLAS_PING");
      const nowIso = new Date().toISOString();
      setMqttLiveState({
        kind: res.ok ? "ok" : "error",
        detail: res.ok ? `Broker raggiungibile (${pingTopic})` : res.message,
        lastAt: nowIso,
      });
      notify(
        res.ok ? `Test MQTT riuscito su ${pingTopic}.` : `Test MQTT fallito: ${res.message}`,
        res.ok ? "ok" : "err",
      );
    } catch (err) {
      const msg = typeof err === "string" ? err : err instanceof Error ? err.message : String(err);
      setMqttLiveState({ kind: "error", detail: msg, lastAt: new Date().toISOString() });
      notify(`Test MQTT fallito: ${msg}`, "err");
    } finally {
      setBusyId("");
    }
  };

  /**
   * Apre il pannello di configurazione guidata per un connettore del catalogo "Skill Domotica",
   * precompilando solo i campi non segreti (i segreti già salvati nel Vault restano oscurati).
   */
  const openConnectorEditor = (conn: SmartHomeConnectorInfo) => {
    const draft: Record<string, string> = {};
    for (const f of conn.fields) {
      draft[f.key] = f.secret ? "" : f.value || (f.kind === "select" ? f.options[0] || "" : "");
    }
    setConnectorDraft(draft);
    setConnectorDraftEnabled(conn.configured ? conn.enabled : true);
    setActiveConnectorId(conn.id);
  };

  /**
   * Salva credenziali e stato di attivazione di un connettore nel backend/Vault locale.
   */
  const handleSaveConnector = async (e: FormEvent, conn: SmartHomeConnectorInfo) => {
    e.preventDefault();
    setBusyId(`conn_save_${conn.id}`);
    try {
      const updated = await getTransport().configureSmartHomeConnector({
        connector_id: conn.id,
        enabled: connectorDraftEnabled,
        values: connectorDraft,
      });
      setConnectors((prev) => prev.map((c) => (c.id === updated.id ? updated : c)));
      // Svuota subito i campi segreti dal form React dopo il salvataggio nel Vault.
      setConnectorDraft((prev) => {
        const next = { ...prev };
        for (const f of conn.fields) {
          if (f.secret) next[f.key] = "";
        }
        return next;
      });
      notify(updated.last_message || `Connettore '${updated.name}' aggiornato.`, "ok");
    } catch (err) {
      const msg = typeof err === "string" ? err : err instanceof Error ? err.message : String(err);
      notify(msg, "err");
    } finally {
      setBusyId("");
    }
  };

  /**
   * Avvia una sincronizzazione manuale su un connettore configurato (rispettando il rate-limit).
   */
  const handleSyncConnector = async (conn: SmartHomeConnectorInfo) => {
    setBusyId(`conn_sync_${conn.id}`);
    try {
      const res = await getTransport().syncSmartHomeConnector(conn.id);
      notify(res.message, res.ok ? "ok" : "err");
      await loadState(true);
    } catch (err) {
      const msg = typeof err === "string" ? err : err instanceof Error ? err.message : String(err);
      notify(msg, "err");
    } finally {
      setBusyId("");
    }
  };

  /**
   * Disconnette un connettore rimuovendo segreti cifrati dal Vault e dispositivi importati.
   */
  const handleDisconnectConnector = async (conn: SmartHomeConnectorInfo) => {
    setBusyId(`conn_disc_${conn.id}`);
    try {
      const updated = await getTransport().disconnectSmartHomeConnector(conn.id);
      setConnectors((prev) => prev.map((c) => (c.id === updated.id ? updated : c)));
      if (activeConnectorId === conn.id) setActiveConnectorId(null);
      notify(`Connettore '${conn.name}' disconnesso e segreti rimossi dal Vault.`, "ok");
      await loadState(true);
    } catch (err) {
      const msg = typeof err === "string" ? err : err instanceof Error ? err.message : String(err);
      notify(msg, "err");
    } finally {
      setBusyId("");
    }
  };

  /**
   * Registra un nuovo dispositivo LAN diretto o alias Home Assistant.
   * Forza `is_critical = true` per serrature e allarmi indipendentemente dal checkbox,
   * e imposta `controllable = false` per i sensori di sola lettura.
   */
  const handleAddDevice = async (e: FormEvent) => {
    e.preventDefault();
    if (!devName.trim()) return;
    setBusyId("add_dev");
    try {
      const created = await getTransport().upsertSmartHomeDevice({
        id: "",
        name: devName.trim(),
        kind: devKind,
        protocol: devProtocol,
        room: devRoom.trim() || "Casa",
        state: "off",
        online: true,
        controllable: devKind !== "sensor",
        is_critical: devCritical || devKind === "lock" || devKind === "alarm",
        endpoint_url: devEndpoint.trim() || null,
        entity_id: devEntityId.trim() || null,
        webhook_on_url: devProtocol === "webhook" ? devEndpoint.trim() || null : null,
        webhook_off_url: devProtocol === "webhook" ? devWebhookOff.trim() || null : null,
        updated_at: new Date().toISOString(),
      });
      setDevName("");
      setDevEndpoint("");
      setDevEntityId("");
      setDevWebhookOff("");
      setDevCritical(false);
      notify(`Dispositivo '${created.name}' aggiunto in ${created.room}.`, "ok");
      await loadState(false);
    } catch (err) {
      notify(err instanceof Error ? err.message : String(err), "err");
    } finally {
      setBusyId("");
    }
  };

  /**
   * Apre l'editor inline di rinomina, cambio stanza e tipologia per un qualsiasi dispositivo.
   */
  const startRenameDevice = (dev: SmartHomeDevice) => {
    setEditingDeviceId(dev.id);
    setEditDevName(dev.name);
    setEditDevRoom(dev.room);
    setEditDevKind(dev.kind || "switch");
  };

  /**
   * Annulla la modifica inline senza alterare lo stato.
   */
  const cancelRenameDevice = () => {
    setEditingDeviceId(null);
    setEditDevName("");
    setEditDevRoom("");
    setEditDevKind("switch");
  };

  /**
   * Salva il nuovo nome, stanza e tipologia tramite `upsertSmartHomeDevice`.
   * Il backend conserva automaticamente l'override negli alias persistenti così sopravvive
   * alle risincronizzazioni periodiche dei connettori cloud e di Home Assistant.
   */
  const handleSaveRenameDevice = async (dev: SmartHomeDevice) => {
    const cleanName = editDevName.trim();
    if (!cleanName) {
      notify("Inserisci un nome valido per il dispositivo.", "err");
      return;
    }
    const cleanRoom = editDevRoom.trim() || dev.room || "Casa";
    const cleanKind = editDevKind.trim() || dev.kind || "switch";
    setBusyId(`rename_${dev.id}`);
    try {
      await getTransport().upsertSmartHomeDevice({
        ...dev,
        name: cleanName,
        room: cleanRoom,
        kind: cleanKind,
        controllable: cleanKind !== "sensor",
        is_critical: dev.is_critical || cleanKind === "lock" || cleanKind === "alarm",
      });
      cancelRenameDevice();
      notify(
        `Dispositivo aggiornato: "${cleanName}" (${cleanRoom} · ${KIND_LABELS[cleanKind] || cleanKind}).`,
        "ok",
      );
      await loadState(true);
    } catch (err) {
      const msg = typeof err === "string" ? err : err instanceof Error ? err.message : String(err);
      notify(msg, "err");
    } finally {
      setBusyId("");
    }
  };

  /**
   * Rimuove un dispositivo LAN locale dall'elenco persistito e ricarica lo stato.
   *
   * @param devId - Identificatore del dispositivo locale da eliminare.
   */
  const handleDeleteDevice = async (devId: string) => {
    setBusyId(devId);
    try {
      await getTransport().removeSmartHomeDevice(devId);
      notify("Dispositivo locale rimosso.", "ok");
      await loadState(false);
    } catch (err) {
      notify(err instanceof Error ? err.message : String(err), "err");
    } finally {
      setBusyId("");
    }
  };

  /**
   * Aggiunge un passaggio alla bozza di scena multi-step, convertendo automaticamente
   * `stepValue` in numero se rappresenta un valore numerico valido (es. luminosità o gradi).
   */
  const handleAddSceneStep = () => {
    if (!stepDevId || !stepCommand) return;
    const rawVal = stepValue.trim();
    let parsedVal: unknown = undefined;
    if (rawVal !== "") {
      const n = Number(rawVal);
      parsedVal = Number.isNaN(n) ? rawVal : n;
    }
    setSceneSteps((prev) => [...prev, { device_id: stepDevId, command: stepCommand, value: parsedVal }]);
    setStepValue("");
  };

  /**
   * Salva una nuova scena multi-step verificando che disponga di nome e almeno un passaggio.
   */
  const handleSaveScene = async (e: FormEvent) => {
    e.preventDefault();
    if (!sceneName.trim() || sceneSteps.length === 0) {
      notify("Inserisci il nome della scena e almeno un passaggio.", "err");
      return;
    }
    setBusyId("add_scene");
    try {
      const saved = await getTransport().upsertSmartHomeScene({
        id: "",
        name: sceneName.trim(),
        description: sceneDesc.trim(),
        steps: sceneSteps,
        updated_at: new Date().toISOString(),
      });
      setSceneName("");
      setSceneDesc("");
      setSceneSteps([]);
      notify(`Scena '${saved.name}' salvata.`, "ok");
      await loadState(false);
    } catch (err) {
      notify(err instanceof Error ? err.message : String(err), "err");
    } finally {
      setBusyId("");
    }
  };

  /**
   * Elimina una scena salvata dal backend e ricarica lo stato della dashboard.
   *
   * @param sceneId - Identificatore univoco della scena da rimuovere.
   */
  const handleDeleteScene = async (sceneId: string) => {
    setBusyId(sceneId);
    try {
      await getTransport().removeSmartHomeScene(sceneId);
      notify("Scena eliminata.", "ok");
      await loadState(false);
    } catch (err) {
      notify(err instanceof Error ? err.message : String(err), "err");
    } finally {
      setBusyId("");
    }
  };

  // Elenco stanze con prefisso "Tutte" e dispositivi filtrati per la selezione corrente.
  const rooms = ["Tutte", ...(state?.rooms || [])];
  const visibleDevices = (state?.devices || []).filter(
    (d) => selectedRoom === "Tutte" || d.room === selectedRoom,
  );
  const lastSyncFormatted = formatSyncTime(state?.last_sync);
  // Permette di preservare in `<select>` un intervallo custom non presente nei preset standard.
  const hasCustomRefresh =
    !SMARTHOME_REFRESH_OPTIONS.some((opt) => opt.value === activeRefreshSec) && activeRefreshSec > 0;

  return (
    <DraggableModal
      id="smarthomeModal"
      isOpen={isOpen}
      onClose={onClose}
      cardClassName="workspace-modal-card smarthome-dialog"
      title={
        <span className="card-title-ico">
          <IconHome />
          DOMOTICA
        </span>
      }
      headerActions={
        <button
          type="button"
          className="small-btn"
          onClick={() => void loadState(false)}
          disabled={loading}
          title="Aggiorna manualmente stato dispositivi e hub"
        >
          {loading ? "..." : "Aggiorna"}
        </button>
      }
    >
      <div className="workspace-modal-body smarthome-body">
        <div className="workspace-account-bar">
          <div className="workspace-account-pills">
            <span className={`cloud-status-pill${state?.ha_connected ? " connected" : ""}`}>
              {state?.ha_connected ? "Home Assistant connesso" : "Hub LAN / Locale"}
            </span>
            <span className="proactive-chip">
              {state?.devices.length ?? 0} dispositivi · {state?.scenes.length ?? 0} scene
            </span>
          </div>
          <div className="smarthome-refresh-bar">
            <select
              className="workspace-provider-select smarthome-refresh-select"
              value={activeRefreshSec}
              disabled={busyId === "schedule"}
              aria-label="Frequenza aggiornamento automatico domotica"
              title="Schedulazione periodica aggiornamento stato casa"
              onChange={(e) => void handleQuickRefreshSchedule(Number(e.target.value))}
            >
              {hasCustomRefresh && (
                <option value={activeRefreshSec}>{describeRefreshSchedule(activeRefreshSec)}</option>
              )}
              {SMARTHOME_REFRESH_OPTIONS.map((opt) => (
                <option key={opt.value} value={opt.value}>
                  {opt.value === 0 ? "Aggiorna: Solo manuale" : `Aggiorna: ${opt.shortLabel}`}
                </option>
              ))}
            </select>
          </div>
        </div>

        <div className="smarthome-sync-meta storage-muted">
          <span>
            {lastSyncFormatted
              ? `Ultimo controllo alle ${lastSyncFormatted}`
              : "In attesa del primo rilevamento"}
            {` · ${describeRefreshSchedule(activeRefreshSec)}`}
          </span>
          {state?.ha_error && <span className="smarthome-err-inline">{state.ha_error}</span>}
        </div>

        <div className="workspace-tabs" role="tablist" aria-label="Sezioni Casa e Domotica">
          <button
            type="button"
            role="tab"
            aria-selected={tab === "dashboard"}
            className={`small-btn workspace-tab-btn${tab === "dashboard" ? " active" : ""}`}
            onClick={() => setTab("dashboard")}
          >
            Stanze &amp; Controlli ({state?.devices.length ?? 0})
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={tab === "scenes"}
            className={`small-btn workspace-tab-btn${tab === "scenes" ? " active" : ""}`}
            onClick={() => setTab("scenes")}
          >
            Scene ({state?.scenes.length ?? 0})
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={tab === "setup"}
            className={`small-btn workspace-tab-btn${tab === "setup" ? " active" : ""}`}
            onClick={() => setTab("setup")}
          >
            Dispositivi &amp; Hub
          </button>
        </div>

        {feedback && (
          <div className={`smarthome-feedback ${feedbackKind}`}>
            <span>{feedback}</span>
            <button type="button" className="small-btn" onClick={() => setFeedback("")}>
              ×
            </button>
          </div>
        )}

        {/* Banner di conferma esplicita per operazioni su dispositivi/scene critici */}
        {pendingConfirm && (
          <div className="smarthome-confirm-bar">
            <div className="smarthome-confirm-text">
              <strong>Conferma azione critica:</strong> eseguire <code>{pendingConfirm.command}</code> su{" "}
              <span>{pendingConfirm.label}</span>?
            </div>
            <div className="smarthome-confirm-actions">
              <button
                type="button"
                className="small-btn primary-mini"
                onClick={() => {
                  if (pendingConfirm.type === "device") {
                    const dev = state?.devices.find((d) => d.id === pendingConfirm.id);
                    if (dev) void executeDeviceCommand(dev, pendingConfirm.command, pendingConfirm.value, true);
                  } else {
                    const sc = state?.scenes.find((s) => s.id === pendingConfirm.id);
                    if (sc) void executeScene(sc, true);
                  }
                }}
              >
                Conferma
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

        {/* --- Tab 1: Dashboard Stanze & Controlli Adattivi per Tipologia --- */}
        {tab === "dashboard" && (
          <div className="smarthome-section">
            {/* Mini-dashboard energetica & stato elettrodomestici (Fase 35, v7.0.0) */}
            {(state?.devices.length ?? 0) > 0 && (() => {
              const allDevs = state?.devices ?? [];
              const activeCount = allDevs.filter((d) => isDeviceActive(d)).length;
              const wattsByRoom = new Map<string, number>();
              let totalWatts = 0;
              for (const d of allDevs) {
                if (typeof d.power_watts === "number" && Number.isFinite(d.power_watts) && d.power_watts >= 0) {
                  totalWatts += d.power_watts;
                  wattsByRoom.set(d.room, (wattsByRoom.get(d.room) ?? 0) + d.power_watts);
                }
              }
              const topRooms = Array.from(wattsByRoom.entries())
                .sort((a, b) => b[1] - a[1])
                .slice(0, 4);
              const energy = state?.energy;
              const limitWatts = energy?.power_limit_watts ?? cfgPowerLimit;
              const loadPct =
                limitWatts > 0 ? Math.min(100, Math.round((totalWatts / limitWatts) * 100)) : 0;
              const dailyPts = energy?.daily ?? [];
              const maxDayWh = Math.max(
                10,
                ...dailyPts.map((pt) => (Number.isFinite(pt.wh) ? pt.wh : 0)),
              );
              const alerts = energy?.active_alerts ?? [];
              const thinqTimers = allDevs.filter(
                (d) => d.protocol === "lg_thinq" && Boolean(d.unit),
              );
              return (
                <div className="device-profile-card" id="smarthome-energy-dashboard">
                  <div className="device-profile-head">
                    <span className="storage-section-title">ENERGIA &amp; RIEPILOGO CASA</span>
                    <button
                      type="button"
                      className="small-btn"
                      onClick={() => {
                        askAtlasPrompt(
                          "Analizza lo stato attuale della casa smart, i consumi in watt e kWh (oggi e ultimi 7 giorni), il costo stimato ed eventuali alert termici o di soglia contatore.",
                        );
                        onClose();
                      }}
                    >
                      Chiedi in Chat
                    </button>
                  </div>
                  <div className="onboarding-status-row" style={{ marginTop: 6 }}>
                    <span className="onboarding-pill is-ok">
                      Attivi: {activeCount}/{allDevs.length}
                    </span>
                    <span className="onboarding-pill">
                      Consumo live: {totalWatts > 0 ? `${totalWatts.toFixed(1)} W` : "0 W"}
                    </span>
                    <span className="onboarding-pill">
                      Oggi: {(energy?.today_kwh ?? 0).toFixed(2)} kWh (~€
                      {(energy?.estimated_today_eur ?? 0).toFixed(2)})
                    </span>
                    <span className="onboarding-pill">
                      7gg: {(energy?.week_kwh ?? 0).toFixed(2)} kWh
                    </span>
                    {energy?.arera_band && (
                      <span
                        className={`onboarding-pill${
                          energy.arera_band === "F3"
                            ? " is-ok"
                            : energy.arera_band === "F1"
                              ? " is-warn"
                              : ""
                        }`}
                        title={energy.arera_tip || energy.arera_label}
                      >
                        Fascia {energy.arera_band}
                      </span>
                    )}
                    {topRooms.map(([room, w]) => (
                      <span key={room} className="onboarding-pill">
                        {room}: {w.toFixed(0)} W
                      </span>
                    ))}
                    {thinqTimers.map((d) => (
                      <span key={d.id} className="onboarding-pill is-ok">
                        {d.name}: {d.unit}
                      </span>
                    ))}
                  </div>

                  {/* Barra carico istantaneo vs soglia contatore domestico */}
                  {limitWatts > 0 && (
                    <div className="smarthome-energy-bar-wrap">
                      <div className="smarthome-dev-meta" style={{ display: "flex", justifyContent: "space-between" }}>
                        <span>Carico contatore</span>
                        <span>
                          {totalWatts.toFixed(0)} / {limitWatts} W ({loadPct}%)
                        </span>
                      </div>
                      <div className="smarthome-energy-bar-track" aria-hidden="true">
                        <div
                          className={`smarthome-energy-bar-fill${
                            loadPct >= 100 ? " is-crit" : loadPct >= 80 ? " is-warn" : ""
                          }`}
                          style={{ width: `${Math.max(loadPct, totalWatts > 0 ? 2 : 0)}%` }}
                        />
                      </div>
                    </div>
                  )}

                  {/* Grafico barre SVG 7 giorni (zero dipendenze esterne) */}
                  {dailyPts.length > 0 && (
                    <div className="smarthome-energy-chart" role="img" aria-label="Storico consumi ultimi 7 giorni">
                      <svg viewBox="0 0 280 58" preserveAspectRatio="none">
                        {dailyPts.map((pt, idx) => {
                          const barH = Math.max(2, Math.round((Math.max(0, pt.wh) / maxDayWh) * 38));
                          const x = idx * 40 + 8;
                          const y = 42 - barH;
                          const shortDate = pt.date.length >= 10 ? `${pt.date.slice(8, 10)}/${pt.date.slice(5, 7)}` : pt.date;
                          return (
                            <g key={pt.date}>
                              <rect
                                x={x}
                                y={y}
                                width={24}
                                height={barH}
                                rx={3}
                                className={idx === dailyPts.length - 1 ? "energy-bar-today" : "energy-bar"}
                              >
                                <title>{`${shortDate}: ${(pt.wh / 1000).toFixed(3)} kWh (picco ${pt.peak_watts.toFixed(0)} W)`}</title>
                              </rect>
                              <text x={x + 12} y={54} textAnchor="middle" className="energy-bar-label">
                                {shortDate}
                              </text>
                            </g>
                          );
                        })}
                      </svg>
                    </div>
                  )}

                  {/* Eventuali alert attivi di carico o surriscaldamento chip */}
                  {alerts.length > 0 && (
                    <div className="smarthome-alert-strip" role="alert">
                      {alerts.map((al) => (
                        <div key={al.id} className={`onboarding-pill ${al.level === "critical" ? "is-err" : ""}`}>
                          ⚠ {al.message}
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              );
            })()}
            {rooms.length > 1 && (
              <div className="smarthome-rooms-bar">
                {rooms.map((r) => (
                  <button
                    key={r}
                    type="button"
                    className={`small-btn workspace-tab-btn${selectedRoom === r ? " active" : ""}`}
                    onClick={() => setSelectedRoom(r)}
                  >
                    {r}
                  </button>
                ))}
              </div>
            )}

            {visibleDevices.length === 0 ? (
              <section className="storage-section smarthome-empty">
                <span className="storage-section-title">NESSUN DISPOSITIVO CONFIGURATO</span>
                <p className="notes-hint">
                  Apri <strong>Dispositivi &amp; Hub</strong> per collegare <strong>Home Assistant</strong> oppure
                  aggiungere luci/prese LAN (Shelly, Philips Hue, WLED, Tasmota, Webhook HTTP).
                </p>
                <button
                  type="button"
                  className="small-btn primary-mini"
                  onClick={() => setTab("setup")}
                >
                  Configura Casa
                </button>
              </section>
            ) : (
              <div className="smarthome-grid">
                {visibleDevices.map((dev) => {
                  const active = isDeviceActive(dev);
                  const isBusy = busyId === dev.id;
                  return (
                    <div
                      key={dev.id}
                      className={`smarthome-card ${active ? "active" : ""} ${dev.is_critical ? "critical" : ""}`}
                    >
                      <div className="smarthome-card-top">
                        <div style={{ minWidth: 0, flex: 1 }}>
                          <div className="smarthome-dev-name">{dev.name}</div>
                          <div className="smarthome-dev-meta">
                            {dev.room} · {KIND_LABELS[dev.kind] || dev.kind} ·{" "}
                            {dev.model?.trim() || PROTOCOL_LABELS[dev.protocol] || dev.protocol}
                          </div>
                        </div>
                        <div className="smarthome-card-head-right">
                          <button
                            type="button"
                            className="smarthome-rename-btn"
                            title="Rinomina dispositivo o cambia stanza"
                            aria-label={`Rinomina ${dev.name}`}
                            onClick={() =>
                              editingDeviceId === dev.id
                                ? cancelRenameDevice()
                                : startRenameDevice(dev)
                            }
                          >
                            ✎
                          </button>
                          <span className={`smarthome-state-badge ${active ? "on" : ""}`}>
                            {formatStateLabel(dev)}
                          </span>
                        </div>
                      </div>

                      {editingDeviceId === dev.id && (
                        <form
                          className="smarthome-rename-form"
                          onSubmit={(e) => {
                            e.preventDefault();
                            void handleSaveRenameDevice(dev);
                          }}
                        >
                          <input
                            type="text"
                            className="storage-input"
                            placeholder="Nuovo nome dispositivo"
                            value={editDevName}
                            autoFocus
                            onChange={(e) => setEditDevName(e.target.value)}
                            onKeyDown={(e) => {
                              if (e.key === "Escape") cancelRenameDevice();
                            }}
                          />
                          <input
                            type="text"
                            className="storage-input"
                            placeholder="Stanza (es. Soggiorno, Studio)"
                            value={editDevRoom}
                            onChange={(e) => setEditDevRoom(e.target.value)}
                            onKeyDown={(e) => {
                              if (e.key === "Escape") cancelRenameDevice();
                            }}
                          />
                          <select
                            className="storage-input"
                            aria-label="Tipologia dispositivo"
                            value={editDevKind}
                            onChange={(e) => setEditDevKind(e.target.value)}
                          >
                            <option value="light">Luce</option>
                            <option value="switch">Interruttore</option>
                            <option value="plug">Presa</option>
                            <option value="climate">Clima</option>
                            <option value="cover">Tapparella</option>
                            <option value="fan">Ventola</option>
                            <option value="lock">Serratura (Critico)</option>
                            <option value="alarm">Allarme (Critico)</option>
                            <option value="sensor">Sensore</option>
                            <option value="media">Media</option>
                          </select>
                          <div className="smarthome-rename-actions">
                            <button
                              type="submit"
                              className="small-btn primary-mini"
                              disabled={busyId === `rename_${dev.id}`}
                            >
                              {busyId === `rename_${dev.id}` ? "Salvo..." : "Salva"}
                            </button>
                            <button
                              type="button"
                              className="small-btn"
                              onClick={cancelRenameDevice}
                            >
                              Annulla
                            </button>
                          </div>
                        </form>
                      )}

                      {(typeof dev.temperature === "number" ||
                        typeof dev.device_temperature === "number" ||
                        typeof dev.target_temperature === "number" ||
                        typeof dev.power_watts === "number") && (
                        <div className="smarthome-metrics">
                          {typeof dev.temperature === "number" && (
                            <span title="Temperatura ambientale rilevata da sensore esterno o termostato">
                              Temp. amb.: {dev.temperature.toFixed(1)}°C
                            </span>
                          )}
                          {typeof dev.device_temperature === "number" && (
                            <span
                              className={
                                dev.device_temperature >= 75 ? "smarthome-metric-warn" : undefined
                              }
                              title="Temperatura interna della scheda/chip del dispositivo (protezione termica hardware a 95°C)"
                            >
                              Temp. disp.: {dev.device_temperature.toFixed(1)}°C
                            </span>
                          )}
                          {typeof dev.target_temperature === "number" && (
                            <span>Target: {dev.target_temperature.toFixed(1)}°C</span>
                          )}
                          {typeof dev.power_watts === "number" && (
                            <span>
                              Potenza:{" "}
                              {dev.power_watts >= 10
                                ? Math.round(dev.power_watts)
                                : Number(dev.power_watts.toFixed(1))}{" "}
                              W
                            </span>
                          )}
                        </div>
                      )}

                      {/* Controlli adattivi in base alla categoria dispositivo (critici protetti da conferma). */}
                      {dev.controllable && (
                        <div className="smarthome-controls">
                          {dev.kind === "lock" ? (
                            <div className="proactive-actions-inline">
                              <button
                                type="button"
                                className="small-btn"
                                disabled={isBusy}
                                onClick={() => void executeDeviceCommand(dev, "lock")}
                              >
                                Blocca
                              </button>
                              <button
                                type="button"
                                className="small-btn smarthome-danger-btn"
                                disabled={isBusy}
                                onClick={() => void executeDeviceCommand(dev, "unlock")}
                              >
                                Sblocca
                              </button>
                            </div>
                          ) : dev.kind === "alarm" ? (
                            <div className="proactive-actions-inline">
                              <button
                                type="button"
                                className="small-btn"
                                disabled={isBusy}
                                onClick={() => void executeDeviceCommand(dev, "arm")}
                              >
                                Inserisci
                              </button>
                              <button
                                type="button"
                                className="small-btn smarthome-danger-btn"
                                disabled={isBusy}
                                onClick={() => void executeDeviceCommand(dev, "disarm")}
                              >
                                Disinserisci
                              </button>
                            </div>
                          ) : dev.kind === "cover" ? (
                            <div className="proactive-actions-inline">
                              <button
                                type="button"
                                className="small-btn"
                                disabled={isBusy}
                                onClick={() => void executeDeviceCommand(dev, "open")}
                              >
                                Apri
                              </button>
                              <button
                                type="button"
                                className="small-btn"
                                disabled={isBusy}
                                onClick={() => void executeDeviceCommand(dev, "close")}
                              >
                                Chiudi
                              </button>
                            </div>
                          ) : dev.kind === "climate" ? (
                            <div className="smarthome-climate-row">
                              <button
                                type="button"
                                className="small-btn"
                                disabled={isBusy}
                                onClick={() =>
                                  void executeDeviceCommand(
                                    dev,
                                    "set_temperature",
                                    (dev.target_temperature ?? 21) - 0.5,
                                  )
                                }
                              >
                                -0.5°
                              </button>
                              <span className="smarthome-temp-val">
                                {(dev.target_temperature ?? dev.temperature ?? 21).toFixed(1)}°C
                              </span>
                              <button
                                type="button"
                                className="small-btn"
                                disabled={isBusy}
                                onClick={() =>
                                  void executeDeviceCommand(
                                    dev,
                                    "set_temperature",
                                    (dev.target_temperature ?? 21) + 0.5,
                                  )
                                }
                              >
                                +0.5°
                              </button>
                            </div>
                          ) : (
                            <button
                              type="button"
                              className={`small-btn ${active ? "primary-mini" : ""}`}
                              disabled={isBusy}
                              onClick={() =>
                                void executeDeviceCommand(dev, active ? "turn_off" : "turn_on")
                              }
                            >
                              {isBusy ? "..." : active ? "Spegni" : "Accendi"}
                            </button>
                          )}

                          {(dev.kind === "light" || dev.protocol === "wled") && (
                            <div className="smarthome-slider-row">
                              <input
                                type="range"
                                min={0}
                                max={100}
                                step={5}
                                value={dev.brightness ?? (active ? 100 : 0)}
                                aria-label={`Luminosità ${dev.name}`}
                                onChange={(e) =>
                                  void executeDeviceCommand(
                                    dev,
                                    "set_brightness",
                                    Number(e.target.value),
                                  )
                                }
                              />
                              <span>{dev.brightness ?? (active ? 100 : 0)}%</span>
                            </div>
                          )}
                        </div>
                      )}
                      {/* Azione snapshot HTTPS on-demand per telecamere EZVIZ Open Platform */}
                      {dev.protocol === "ezviz" && dev.entity_id && (
                        <div className="smarthome-controls">
                          <button
                            type="button"
                            className="small-btn"
                            disabled={isBusy}
                            onClick={() => void executeDeviceCommand(dev, "capture_snapshot")}
                          >
                            {isBusy ? "Cattura..." : "Snapshot"}
                          </button>
                          {dev.endpoint_url &&
                            dev.endpoint_url.startsWith("https://") &&
                            !dev.endpoint_url.endsWith("open.ezvizlife.com") && (
                              <img
                                src={dev.endpoint_url}
                                alt={`Snapshot ${dev.name}`}
                                referrerPolicy="no-referrer"
                                style={{
                                  width: "100%",
                                  borderRadius: 8,
                                  marginTop: 6,
                                  maxHeight: 160,
                                  objectFit: "cover",
                                }}
                              />
                            )}
                        </div>
                      )}
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        )}

        {/* --- Tab 2: Elenco e Creazione Scene Multi-Step --- */}
        {tab === "scenes" && (
          <div className="smarthome-section">
            <section className="storage-section">
              <span className="storage-section-title">SCENE SALVATE ({state?.scenes.length ?? 0})</span>
              {(state?.scenes || []).length === 0 ? (
                <p className="storage-muted">
                  Nessuna scena ancora creata. Combina più dispositivi (es. &quot;Sera Cinema&quot; o
                  &quot;Esco di casa&quot;) nel riquadro qui sotto.
                </p>
              ) : (
                <div className="smarthome-scene-list">
                  {state?.scenes.map((sc) => (
                    <div key={sc.id} className="smarthome-scene-card">
                      <div>
                        <div className="smarthome-dev-name">{sc.name}</div>
                        <div className="smarthome-dev-meta">
                          {sc.description || `${sc.steps.length} azioni collegate`}
                        </div>
                      </div>
                      <div className="smarthome-confirm-actions">
                        <button
                          type="button"
                          className="small-btn primary-mini"
                          disabled={busyId === sc.id}
                          onClick={() => void executeScene(sc)}
                        >
                          {busyId === sc.id ? "Avvio..." : "Esegui"}
                        </button>
                        <button
                          type="button"
                          className="small-btn"
                          disabled={busyId === sc.id}
                          onClick={() => void handleDeleteScene(sc.id)}
                        >
                          Elimina
                        </button>
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </section>

            <form className="storage-section" onSubmit={(e) => void handleSaveScene(e)}>
              <span className="storage-section-title">NUOVA SCENA MULTI-STEP</span>
              <div className="smarthome-form-row">
                <input
                  type="text"
                  className="storage-input"
                  placeholder="Nome scena (es. Buonanotte)"
                  value={sceneName}
                  onChange={(e) => setSceneName(e.target.value)}
                />
                <input
                  type="text"
                  className="storage-input"
                  placeholder="Descrizione breve (opzionale)"
                  value={sceneDesc}
                  onChange={(e) => setSceneDesc(e.target.value)}
                />
              </div>
              <div className="smarthome-form-row">
                <select
                  className="storage-input"
                  value={stepDevId}
                  onChange={(e) => setStepDevId(e.target.value)}
                >
                  <option value="">Seleziona dispositivo...</option>
                  {(state?.devices || [])
                    .filter((d) => d.controllable)
                    .map((d) => (
                      <option key={d.id} value={d.id}>
                        {d.name} ({d.room})
                      </option>
                    ))}
                </select>
                <select
                  className="storage-input"
                  value={stepCommand}
                  onChange={(e) => setStepCommand(e.target.value)}
                >
                  <option value="turn_on">Accendi</option>
                  <option value="turn_off">Spegni</option>
                  <option value="toggle">Inverti</option>
                  <option value="set_brightness">Luminosità (%)</option>
                  <option value="set_temperature">Temperatura (°C)</option>
                  <option value="open">Apri</option>
                  <option value="close">Chiudi</option>
                  <option value="lock">Blocca</option>
                </select>
                <input
                  type="text"
                  className="storage-input"
                  placeholder="Valore opz."
                  value={stepValue}
                  onChange={(e) => setStepValue(e.target.value)}
                  style={{ maxWidth: 100 }}
                />
                <button type="button" className="small-btn" onClick={handleAddSceneStep}>
                  + Passo
                </button>
              </div>
              {sceneSteps.length > 0 && (
                <div className="smarthome-step-pills">
                  {sceneSteps.map((st, idx) => (
                    <span key={`${st.device_id}-${idx}`} className="proactive-chip smarthome-step-chip">
                      {st.device_id} → {st.command}
                      {st.value !== undefined ? `(${String(st.value)})` : ""}
                      <button
                        type="button"
                        onClick={() => setSceneSteps((prev) => prev.filter((_, i) => i !== idx))}
                      >
                        ×
                      </button>
                    </span>
                  ))}
                </div>
              )}
              <div>
                <button
                  type="submit"
                  className="small-btn primary-mini"
                  disabled={busyId === "add_scene"}
                >
                  Salva Scena
                </button>
              </div>
            </form>
          </div>
        )}

        {/* --- Tab 3: Modalità Semplice 1-clic, Configurazione Hub, mDNS, MQTT & Connettori Avanzati --- */}
        {tab === "setup" && (
          <div className="smarthome-section">
            {/* Wizard guidato "Collega Casa in 1 clic" (Fase 40, v7.6.0) */}
            <section className="storage-section" id="smarthome-easy-setup">
              <div className="device-profile-head">
                <span className="storage-section-title">
                  COLLEGA CASA IN 1 CLIC (MODALITÀ SEMPLICE)
                </span>
                <span className="onboarding-pill is-ok">Zero chiavi · 100% Locale</span>
              </div>
              <p className="smarthome-dev-meta" style={{ margin: "2px 0 8px" }}>
                Pensata per collegare luci, prese e hub in casa senza creare account sviluppatore né
                copiare token tecnici.
              </p>

              <div className="smarthome-easy-grid">
                <div className="smarthome-easy-card">
                  <div className="smarthome-dev-name">1. Wi-Fi di casa</div>
                  <div className="smarthome-dev-meta">
                    Trova automaticamente Shelly, Hue, WLED, Tasmota e Home Assistant sulla tua rete.
                  </div>
                  <button
                    type="button"
                    className="small-btn primary-mini"
                    disabled={busyId === "mdns"}
                    onClick={() => void handleDiscoverLan()}
                  >
                    {busyId === "mdns" ? "Ricerca in corso..." : "Trova Dispositivi"}
                  </button>
                </div>

                <div className="smarthome-easy-card">
                  <div className="smarthome-dev-name">2. Philips Hue (tasto fisico)</div>
                  <div className="smarthome-dev-meta">
                    Premi il tasto rotondo sul Bridge Hue, poi clicca <strong>Collega Hue</strong> entro 30s.
                  </div>
                  <input
                    type="text"
                    className="storage-input"
                    placeholder="IP Bridge Hue (es. 192.168.1.50)"
                    value={cfgHueIp}
                    onChange={(e) => setCfgHueIp(e.target.value)}
                  />
                  <button
                    type="button"
                    className="small-btn primary-mini"
                    disabled={busyId === "pair_hue"}
                    onClick={() => void handlePairHue()}
                  >
                    {busyId === "pair_hue"
                      ? "Abbinamento..."
                      : state?.config.hue_key_saved
                        ? "Ricollega Hue"
                        : "Collega Hue"}
                  </button>
                </div>

                <div className="smarthome-easy-card">
                  <div className="smarthome-dev-name">3. Home Assistant (login browser)</div>
                  <div className="smarthome-dev-meta">
                    Accedi col tuo account normale: nessun <em>Long-Lived Token</em> manuale.
                  </div>
                  <input
                    type="text"
                    className="storage-input"
                    placeholder="http://homeassistant.local:8123"
                    value={cfgHaUrl}
                    onChange={(e) => setCfgHaUrl(e.target.value)}
                  />
                  <div className="smarthome-rename-actions">
                    <button
                      type="button"
                      className="small-btn"
                      onClick={handleOpenHaLogin}
                    >
                      Apri Login HA ↗
                    </button>
                    <input
                      type="text"
                      className="storage-input"
                      placeholder="Incolla URL ritorno / codice"
                      value={haOAuthCode}
                      onChange={(e) => setHaOAuthCode(e.target.value)}
                    />
                    <button
                      type="button"
                      className="small-btn primary-mini"
                      disabled={busyId === "ha_oauth"}
                      onClick={() => void handleExchangeHaOAuth()}
                    >
                      {busyId === "ha_oauth" ? "Salvo..." : "Completa Login"}
                    </button>
                  </div>
                </div>
              </div>

              {/* Card 4 (Fase 41, v7.7.0): Matter Multi-Admin (Google Home / Alexa / Apple Home) */}
              <div className="smarthome-easy-card" id="smarthome-matter-card" style={{ marginTop: 8 }}>
                <div className="device-profile-head">
                  <div className="smarthome-dev-name">
                    4. Matter Multi-Admin (Google Home / Alexa / Apple Home)
                  </div>
                  <span className="onboarding-pill is-ok">100% Locale · Zero password</span>
                </div>
                <div className="smarthome-dev-meta">
                  Su Google Home, Alexa o Apple Home apri il dispositivo Matter →{" "}
                  <strong>Condividi codice abbinamento</strong>, poi incolla qui il codice di 11/21
                  cifre (o QR <code>MT:...</code>).
                </div>
                <div className="smarthome-form-row">
                  <input
                    type="text"
                    className="storage-input"
                    placeholder="Nome (es. Lampada Letto)"
                    value={matterLabel}
                    onChange={(e) => setMatterLabel(e.target.value)}
                  />
                  <input
                    type="text"
                    className="storage-input"
                    placeholder="Stanza"
                    value={matterRoom}
                    onChange={(e) => setMatterRoom(e.target.value)}
                    style={{ maxWidth: 140 }}
                  />
                  <input
                    type="text"
                    className="storage-input"
                    placeholder="Codice 11 cifre o MT:..."
                    value={matterPayload}
                    onChange={(e) => setMatterPayload(e.target.value)}
                  />
                  {isBarcodeScannerSupported() && (
                    <label
                      className="small-btn"
                      title="Scansiona un codice QR Matter MT:... da fotocamera o foto"
                      style={{ cursor: "pointer" }}
                    >
                      QR
                      <input
                        type="file"
                        accept="image/*"
                        capture="environment"
                        style={{ display: "none" }}
                        onChange={(e) => {
                          const file = e.target.files?.[0];
                          e.target.value = "";
                          if (!file) return;
                          void scanQrFromImageFile(file)
                            .then((val) => {
                              if (val) {
                                setMatterPayload(val);
                                notify("Codice QR letto nel campo Matter.", "ok");
                              } else {
                                notify("Nessun codice QR riconosciuto nell'immagine.", "err");
                              }
                            })
                            .catch((err) => {
                              notify(err instanceof Error ? err.message : String(err), "err");
                            });
                        }}
                      />
                    </label>
                  )}
                  <button
                    type="button"
                    className="small-btn primary-mini"
                    disabled={busyId === "matter_add"}
                    onClick={() => void handleAddMatterDevice()}
                  >
                    {busyId === "matter_add" ? "Verifica..." : "Collega Matter"}
                  </button>
                </div>
                {matterEntries.length > 0 && (
                  <div className="smarthome-scene-list" style={{ marginTop: 4 }}>
                    {matterEntries.map((me) => (
                      <div key={me.id} className="smarthome-scene-card">
                        <div>
                          <div className="smarthome-dev-name">
                            {me.label} · {me.room}
                          </div>
                          <div className="smarthome-dev-meta">
                            {me.code_masked} · {me.code_kind} ·{" "}
                            {me.status === "commissioned_android"
                              ? "Avviato su Android GMS"
                              : "Pronto (bridge locale / Matter Server)"}
                          </div>
                        </div>
                        <button
                          type="button"
                          className="small-btn"
                          disabled={busyId === `matter_del_${me.id}`}
                          onClick={() => void handleRemoveMatterEntry(me.id)}
                        >
                          Rimuovi
                        </button>
                      </div>
                    ))}
                  </div>
                )}
              </div>

              {discoveredLan.length > 0 && (
                <div className="smarthome-scene-list" style={{ marginTop: 8 }}>
                  {discoveredLan.map((d) => (
                    <div key={`easy-${d.protocol}-${d.endpoint_url}`} className="smarthome-scene-card">
                      <div>
                        <div className="smarthome-dev-name">{d.name}</div>
                        <div className="smarthome-dev-meta">
                          {d.protocol.toUpperCase()} · {d.endpoint_url}
                        </div>
                      </div>
                      <button
                        type="button"
                        className="small-btn primary-mini"
                        disabled={busyId === `quick_${d.endpoint_url}`}
                        onClick={() => void handleQuickConnectLan(d)}
                      >
                        {busyId === `quick_${d.endpoint_url}` ? "Collego..." : "Collega"}
                      </button>
                    </div>
                  ))}
                </div>
              )}
            </section>

            <SolarAnd3EmCard />
            <MediaLanCard />

            <form className="storage-section" onSubmit={(e) => void handleSaveConfig(e)}>
              <div className="device-profile-head">
                <span className="storage-section-title">
                  HUB HOME ASSISTANT, PHILIPS HUE &amp; SCHEDULAZIONE (TOKEN CIFRATI NEL VAULT)
                </span>
                <span
                  className={`onboarding-pill${
                    haWsState.kind === "connected"
                      ? " is-ok"
                      : haWsState.kind === "error"
                        ? " is-err"
                        : ""
                  }`}
                >
                  HA WS: {haWsState.detail}
                  {haWsState.lastAt ? ` · ${formatSyncTime(haWsState.lastAt)}` : ""}
                </span>
              </div>
              <div className="proactive-prefs-grid">
                <label className="storage-check-label">
                  <input
                    type="checkbox"
                    checked={cfgEnabled}
                    onChange={(e) => setCfgEnabled(e.target.checked)}
                  />
                  <span>Abilita integrazione domotica e contesto casa in chat AI</span>
                </label>
                <label className="storage-check-label">
                  <input
                    type="checkbox"
                    checked={cfgConfirmCritical}
                    onChange={(e) => setCfgConfirmCritical(e.target.checked)}
                  />
                  <span>Richiedi conferma esplicita per serrature, allarmi e sblocchi</span>
                </label>
              </div>

              <div className="smarthome-form-row">
                <input
                  type="text"
                  className="storage-input"
                  placeholder="URL Home Assistant (es. http://homeassistant.local:8123)"
                  value={cfgHaUrl}
                  onChange={(e) => setCfgHaUrl(e.target.value)}
                />
                <input
                  type="password"
                  className="storage-input"
                  placeholder={
                    state?.config.ha_token_saved
                      ? "Token HA già salvato nel Vault (scrivi per sostituire)"
                      : "Long-Lived Access Token Home Assistant"
                  }
                  value={cfgHaToken}
                  onChange={(e) => setCfgHaToken(e.target.value)}
                />
              </div>

              <div className="smarthome-form-row">
                <input
                  type="text"
                  className="storage-input"
                  placeholder="IP Bridge Philips Hue (es. 192.168.1.50)"
                  value={cfgHueIp}
                  onChange={(e) => setCfgHueIp(e.target.value)}
                />
                <input
                  type="password"
                  className="storage-input"
                  placeholder={
                    state?.config.hue_key_saved
                      ? "API Key Hue salvata nel Vault (scrivi per sostituire)"
                      : "Philips Hue API Key (opzionale)"
                  }
                  value={cfgHueKey}
                  onChange={(e) => setCfgHueKey(e.target.value)}
                />
              </div>

              <div className="proactive-selects-grid">
                <label className="proactive-select-field">
                  <span>Aggiornamento automatico periodico</span>
                  <select
                    value={cfgRefreshSec}
                    onChange={(e) => setCfgRefreshSec(Number(e.target.value))}
                  >
                    {hasCustomRefresh && cfgRefreshSec > 0 && (
                      <option value={cfgRefreshSec}>Ogni {cfgRefreshSec} secondi</option>
                    )}
                    {SMARTHOME_REFRESH_OPTIONS.map((opt) => (
                      <option key={opt.value} value={opt.value}>
                        {opt.label}
                      </option>
                    ))}
                  </select>
                </label>
                <label className="proactive-select-field">
                  <span>Soglia contatore (W, 0 = off)</span>
                  <input
                    type="number"
                    className="storage-input"
                    min={0}
                    max={50000}
                    step={100}
                    value={cfgPowerLimit}
                    onChange={(e) => setCfgPowerLimit(Number(e.target.value))}
                  />
                </label>
                <label className="proactive-select-field">
                  <span>Tariffa energia (€/kWh)</span>
                  <input
                    type="text"
                    className="storage-input"
                    inputMode="decimal"
                    placeholder="0.25"
                    value={cfgEnergyPrice}
                    onChange={(e) => setCfgEnergyPrice(e.target.value)}
                  />
                </label>
                <label className="proactive-select-field">
                  <span>Alert temp. chip (°C)</span>
                  <input
                    type="number"
                    className="storage-input"
                    min={50}
                    max={92}
                    step={1}
                    value={cfgTempWarn}
                    onChange={(e) => setCfgTempWarn(Number(e.target.value))}
                  />
                </label>
              </div>

              <div className="smarthome-form-row">
                <button type="submit" className="small-btn primary-mini" disabled={busyId === "cfg"}>
                  {busyId === "cfg" ? "Salvataggio..." : "Salva Hub & Sicurezza"}
                </button>
                <button
                  type="button"
                  className="small-btn"
                  disabled={busyId === "ha_ws"}
                  onClick={() => void handleHaRealtimeSync()}
                >
                  {busyId === "ha_ws" ? "Connessione WS..." : "Riconnetti HA WS"}
                </button>
                <button
                  type="button"
                  className="small-btn"
                  disabled={busyId === "mdns"}
                  onClick={() => void handleDiscoverLan()}
                >
                  {busyId === "mdns" ? "Scansione mDNS..." : "Auto-Discovery LAN (mDNS)"}
                </button>
              </div>
            </form>

            {discoveredLan.length > 0 && (
              <section className="storage-section">
                <span className="storage-section-title">DISPOSITIVI RILEVATI IN LAN ({discoveredLan.length})</span>
                <div className="smarthome-scene-list">
                  {discoveredLan.map((d) => (
                    <div key={`${d.protocol}-${d.endpoint_url}`} className="smarthome-scene-card">
                      <div>
                        <div className="smarthome-dev-name">{d.name}</div>
                        <div className="smarthome-dev-meta">
                          {d.protocol.toUpperCase()} · {d.endpoint_url}
                          {d.detail ? ` · ${d.detail}` : ""}
                        </div>
                      </div>
                      <button
                        type="button"
                        className="small-btn primary-mini"
                        onClick={() => {
                          // Precompila i campi corretti in base al protocollo scoperto via mDNS (hub vs dispositivo LAN).
                          if (d.protocol === "home_assistant") {
                            setCfgHaUrl(d.endpoint_url);
                            notify(`URL Home Assistant impostato a ${d.endpoint_url}: salva la configurazione.`, "info");
                          } else if (d.protocol === "hue") {
                            setCfgHueIp(d.ip);
                            notify(`IP Hue Bridge impostato a ${d.ip}: salva la configurazione.`, "info");
                          } else {
                            setDevName(d.name);
                            setDevProtocol(d.protocol);
                            setDevEndpoint(d.endpoint_url);
                            notify(
        `Campi precompilati per '${d.name}': apri la sezione Avanzate in basso e premi Aggiungi Dispositivo.`,
        "info",
      );
      setManualLanOpen(true);
                          }
                        }}
                      >
                        Usa Indirizzo
                      </button>
                    </div>
                  ))}
                </div>
              </section>
            )}

            <form className="storage-section" onSubmit={(e) => void handleSaveMqtt(e)}>
              <div className="device-profile-head">
                <span className="storage-section-title">CLIENT MQTT LOCALE (v3.1.1 — LAN)</span>
                <span
                  className={`onboarding-pill${
                    mqttLiveState.kind === "ok"
                      ? " is-ok"
                      : mqttLiveState.kind === "error"
                        ? " is-err"
                        : ""
                  }`}
                >
                  MQTT: {mqttLiveState.detail}
                  {mqttLiveState.lastAt ? ` · ${formatSyncTime(mqttLiveState.lastAt)}` : ""}
                </span>
              </div>
              <label className="storage-check-label">
                <input
                  type="checkbox"
                  checked={mqttEnabled}
                  onChange={(e) => setMqttEnabled(e.target.checked)}
                />
                <span>Abilita pubblicazione/comandi verso broker MQTT locale</span>
              </label>
              <div className="smarthome-form-row">
                <input
                  type="text"
                  className="storage-input"
                  placeholder="Host broker MQTT (es. 192.168.1.50)"
                  value={mqttHost}
                  onChange={(e) => setMqttHost(e.target.value)}
                />
                <input
                  type="number"
                  className="storage-input"
                  placeholder="Porta (1883)"
                  value={mqttPort}
                  onChange={(e) => setMqttPort(Number(e.target.value))}
                  style={{ flex: "0 1 110px", minWidth: 88 }}
                />
              </div>
              <div className="smarthome-form-row">
                <input
                  type="text"
                  className="storage-input"
                  placeholder="Username MQTT (opzionale)"
                  value={mqttUser}
                  onChange={(e) => setMqttUser(e.target.value)}
                />
                <input
                  type="password"
                  className="storage-input"
                  placeholder={mqttCfg?.has_password ? "Password salvata nel Vault" : "Password MQTT (opzionale)"}
                  value={mqttPass}
                  onChange={(e) => setMqttPass(e.target.value)}
                />
              </div>
              <div className="smarthome-form-row">
                <input
                  type="text"
                  className="storage-input"
                  placeholder="Topic MQTT (es. cmnd/tasmota/POWER)"
                  value={mqttTopic}
                  onChange={(e) => setMqttTopic(e.target.value)}
                />
                <input
                  type="text"
                  className="storage-input"
                  placeholder="Payload (es. ON / TOGGLE)"
                  value={mqttPayload}
                  onChange={(e) => setMqttPayload(e.target.value)}
                  style={{ maxWidth: 150 }}
                />
              </div>
              <div className="smarthome-form-row">
                <button type="submit" className="small-btn primary-mini" disabled={busyId === "mqtt"}>
                  {busyId === "mqtt" ? "Salvataggio..." : "Salva MQTT"}
                </button>
                <button
                  type="button"
                  className="small-btn"
                  disabled={busyId === "mqtt_pub" || busyId === "mqtt_test" || !mqttEnabled}
                  onClick={() => void handlePublishMqtt()}
                >
                  Pubblica Messaggio MQTT
                </button>
                <button
                  type="button"
                  className="small-btn"
                  disabled={busyId === "mqtt_test" || busyId === "mqtt_pub" || !mqttEnabled}
                  onClick={() => void handleTestMqtt()}
                >
                  {busyId === "mqtt_test" ? "Test in corso..." : "Test MQTT"}
                </button>
              </div>
            </form>

            {/* Sezione richiudibile "Connettori Cloud Avanzati" (Fase 40, v7.6.0): preserva tutti i 10 connettori */}
            <section className="storage-section">
              <div className="device-profile-head">
                <button
                  type="button"
                  className="small-btn"
                  aria-expanded={advancedConnectorsOpen}
                  onClick={() => setAdvancedConnectorsOpen((v) => !v)}
                >
                  {advancedConnectorsOpen ? "▾" : "▸"} Connettori Cloud Avanzati (utenti esperti · Client ID / PAT / Auth Key)
                </button>
                <span className="proactive-chip">
                  {connectors.filter((c) => c.configured && c.enabled).length} attivi ·{" "}
                  {connectors.length} disponibili
                </span>
              </div>
              {advancedConnectorsOpen && (
                <div id="smarthome-connectors-section" style={{ marginTop: 8 }}>
              <p className="smarthome-dev-meta" style={{ margin: "2px 0 8px" }}>
                Collega i tuoi ecosistemi smart home con credenziali API/PAT o token locali:
                le chiavi restano cifrate solo nel Vault AES-256-GCM locale.
              </p>

              <div className="smarthome-connectors-grid">
                {connectors.map((conn) => {
                  const isEditing = activeConnectorId === conn.id;
                  const statusLabel = !conn.configured
                    ? "Non collegato"
                    : conn.status === "connected"
                      ? `Connesso · ${conn.device_count} disp.`
                      : conn.status === "error"
                        ? "Errore"
                        : conn.enabled
                          ? "Pronto"
                          : "Disattivo";
                  return (
                    <div
                      key={conn.id}
                      className={`smarthome-connector-card${conn.configured && conn.enabled ? " is-active" : ""}`}
                    >
                      <div className="smarthome-connector-head">
                        <div>
                          <div className="smarthome-dev-name">{conn.name}</div>
                          <div className="smarthome-dev-meta">{conn.vendor}</div>
                        </div>
                        <span className={`smarthome-badge kind-${conn.badge_kind}`}>
                          {conn.badge}
                        </span>
                      </div>

                      <div className="smarthome-dev-meta">{conn.description}</div>
                      <div className="smarthome-connector-status">
                        <span
                          className={`onboarding-pill${
                            conn.status === "error"
                              ? " is-err"
                              : conn.status === "connected" || (conn.configured && conn.enabled)
                                ? " is-ok"
                                : ""
                          }`}
                        >
                          {statusLabel}
                        </span>
                        {conn.live_implemented && (
                          <span className="proactive-chip">API Live</span>
                        )}
                        {conn.last_sync && (
                          <span className="smarthome-dev-meta">
                            Sync: {formatSyncTime(conn.last_sync)}
                          </span>
                        )}
                      </div>

                      {conn.last_message && (conn.status === "error" || isEditing) && (
                        <div
                          className="smarthome-dev-meta"
                          style={conn.status === "error" ? { color: "#f87171" } : undefined}
                        >
                          {conn.last_message}
                        </div>
                      )}

                      <div className="smarthome-connector-actions">
                        <button
                          type="button"
                          className="small-btn primary-mini"
                          onClick={() =>
                            isEditing ? setActiveConnectorId(null) : openConnectorEditor(conn)
                          }
                        >
                          {isEditing ? "Chiudi" : conn.configured ? "Gestisci" : "Configura"}
                        </button>
                        {conn.configured && (
                          <>
                            <button
                              type="button"
                              className="small-btn"
                              disabled={busyId === `conn_sync_${conn.id}`}
                              onClick={() => void handleSyncConnector(conn)}
                            >
                              {busyId === `conn_sync_${conn.id}` ? "Sync..." : "Sincronizza"}
                            </button>
                            <button
                              type="button"
                              className="small-btn"
                              disabled={busyId === `conn_disc_${conn.id}`}
                              onClick={() => void handleDisconnectConnector(conn)}
                            >
                              Disconnetti
                            </button>
                          </>
                        )}
                      </div>

                      {isEditing && (
                        <form
                          className="smarthome-connector-editor"
                          onSubmit={(e) => void handleSaveConnector(e, conn)}
                        >
                          <div className="smarthome-dev-meta">
                            <strong>Nota gratuita:</strong> {conn.free_note}
                          </div>
                          {conn.setup_steps.length > 0 && (
                            <ol className="smarthome-connector-steps">
                              {conn.setup_steps.map((step, i) => (
                                <li key={`${conn.id}-step-${i}`}>{step}</li>
                              ))}
                            </ol>
                          )}
                          <div className="smarthome-connector-fields">
                            {conn.fields.map((field) => (
                              <label key={`${conn.id}-${field.key}`} className="proactive-select-field">
                                <span>
                                  {field.label}
                                  {field.required ? " *" : ""}
                                  {field.secret && field.saved ? " (salvato nel Vault)" : ""}
                                </span>
                                {field.kind === "select" ? (
                                  <select
                                    className="storage-input"
                                    value={connectorDraft[field.key] ?? field.value}
                                    onChange={(e) =>
                                      setConnectorDraft((prev) => ({
                                        ...prev,
                                        [field.key]: e.target.value,
                                      }))
                                    }
                                  >
                                    {field.options.map((opt) => (
                                      <option key={opt} value={opt}>
                                        {opt}
                                      </option>
                                    ))}
                                  </select>
                                ) : (
                                  <input
                                    type={
                                      field.secret
                                        ? "password"
                                        : field.kind === "url"
                                          ? "url"
                                          : "text"
                                    }
                                    className="storage-input"
                                    placeholder={
                                      field.secret && field.saved
                                        ? "Lascia vuoto per mantenere il segreto salvato"
                                        : field.placeholder
                                    }
                                    value={connectorDraft[field.key] ?? ""}
                                    onChange={(e) =>
                                      setConnectorDraft((prev) => ({
                                        ...prev,
                                        [field.key]: e.target.value,
                                      }))
                                    }
                                    autoComplete="off"
                                  />
                                )}
                                <small className="smarthome-dev-meta">{field.help}</small>
                              </label>
                            ))}
                          </div>
                          <label className="storage-check-label">
                            <input
                              type="checkbox"
                              checked={connectorDraftEnabled}
                              onChange={(e) => setConnectorDraftEnabled(e.target.checked)}
                            />
                            <span>Abilita connettore nella sincronizzazione domotica</span>
                          </label>
                          <div className="smarthome-form-row">
                            <button
                              type="submit"
                              className="small-btn primary-mini"
                              disabled={busyId === `conn_save_${conn.id}`}
                            >
                              {busyId === `conn_save_${conn.id}` ? "Salvataggio..." : "Salva nel Vault"}
                            </button>
                            <a
                              href={conn.docs_url}
                              target="_blank"
                              rel="noopener noreferrer"
                              className="small-btn"
                            >
                              Portale ufficiale ↗
                            </a>
                          </div>
                        </form>
                      )}
                    </div>
                  );
                })}
              </div>
                </div>
              )}
            </section>

            {/* Sezione avanzata collassabile: preserva l'aggiunta manuale LAN / Webhook / Alias */}
            <section className="storage-section">
              <div className="device-profile-head">
                <button
                  type="button"
                  className="small-btn"
                  aria-expanded={manualLanOpen}
                  onClick={() => setManualLanOpen((v) => !v)}
                >
                  {manualLanOpen ? "▾" : "▸"} Avanzate: Aggiungi dispositivo LAN manuale / Webhook / Alias
                </button>
              </div>
              {manualLanOpen && (
                <form className="smarthome-manual-form" onSubmit={(e) => void handleAddDevice(e)}>
              <div className="smarthome-form-row">
                <input
                  type="text"
                  className="storage-input"
                  placeholder="Nome dispositivo (es. Luce Scrivania)"
                  value={devName}
                  onChange={(e) => setDevName(e.target.value)}
                />
                <input
                  type="text"
                  className="storage-input"
                  placeholder="Stanza (es. Studio)"
                  value={devRoom}
                  onChange={(e) => setDevRoom(e.target.value)}
                />
              </div>
              <div className="smarthome-form-row">
                <select
                  className="storage-input"
                  value={devProtocol}
                  onChange={(e) => setDevProtocol(e.target.value)}
                >
                  <option value="shelly">Shelly Gen1/Gen2 (LAN)</option>
                  <option value="hue">Philips Hue Luce (LAN)</option>
                  <option value="wled">WLED LED Strip (LAN)</option>
                  <option value="tasmota">Tasmota HTTP (LAN)</option>
                  <option value="webhook">Webhook HTTP Locale</option>
                  <option value="home_assistant">Entity Home Assistant</option>
                </select>
                <select
                  className="storage-input"
                  value={devKind}
                  onChange={(e) => setDevKind(e.target.value)}
                >
                  <option value="light">Luce</option>
                  <option value="switch">Interruttore</option>
                  <option value="plug">Presa Smart</option>
                  <option value="climate">Termostato / Clima</option>
                  <option value="cover">Tapparella</option>
                  <option value="fan">Ventilatore</option>
                  <option value="lock">Serratura (Critico)</option>
                  <option value="alarm">Allarme (Critico)</option>
                </select>
              </div>
              <div className="smarthome-form-row">
                <input
                  type="text"
                  className="storage-input"
                  placeholder={
                    devProtocol === "webhook"
                      ? "URL Webhook ON (es. http://192.168.1.90/on)"
                      : devProtocol === "home_assistant"
                        ? "Entity ID (es. light.studio)"
                        : "URL o IP dispositivo (es. http://192.168.1.77)"
                  }
                  value={devProtocol === "home_assistant" ? devEntityId : devEndpoint}
                  onChange={(e) =>
                    devProtocol === "home_assistant"
                      ? setDevEntityId(e.target.value)
                      : setDevEndpoint(e.target.value)
                  }
                />
                {devProtocol === "hue" && (
                  <input
                    type="text"
                    className="storage-input"
                    placeholder="ID Luce Hue (es. 1)"
                    value={devEntityId}
                    onChange={(e) => setDevEntityId(e.target.value)}
                    style={{ maxWidth: 140 }}
                  />
                )}
                {devProtocol === "webhook" && (
                  <input
                    type="text"
                    className="storage-input"
                    placeholder="URL Webhook OFF (opz.)"
                    value={devWebhookOff}
                    onChange={(e) => setDevWebhookOff(e.target.value)}
                  />
                )}
              </div>
              <label className="storage-check-label">
                <input
                  type="checkbox"
                  checked={devCritical}
                  onChange={(e) => setDevCritical(e.target.checked)}
                />
                <span>Dispositivo critico (richiede conferma prima dell&apos;esecuzione)</span>
              </label>
              <div>
                <button
                  type="submit"
                  className="small-btn primary-mini"
                  disabled={busyId === "add_dev"}
                >
                  Aggiungi Dispositivo
                </button>
              </div>
                </form>
              )}
            </section>

            {(state?.devices || []).filter((d) => d.protocol !== "home_assistant").length > 0 && (
              <section className="storage-section">
                <span className="storage-section-title">DISPOSITIVI LOCALI SALVATI</span>
                <div className="smarthome-scene-list">
                  {state?.devices
                    .filter((d) => d.protocol !== "home_assistant")
                    .map((d) => (
                      <div key={d.id} className="smarthome-scene-card">
                        <div style={{ minWidth: 0, flex: 1 }}>
                          <div className="smarthome-dev-name">{d.name}</div>
                          <div className="smarthome-dev-meta">
                            {d.room} · {d.model?.trim() || PROTOCOL_LABELS[d.protocol] || d.protocol} · {d.endpoint_url || d.entity_id || d.id}
                          </div>
                          {editingDeviceId === d.id && (
                            <form
                              className="smarthome-rename-form"
                              onSubmit={(e) => {
                                e.preventDefault();
                                void handleSaveRenameDevice(d);
                              }}
                            >
                              <input
                                type="text"
                                className="storage-input"
                                placeholder="Nuovo nome dispositivo"
                                value={editDevName}
                                autoFocus
                                onChange={(e) => setEditDevName(e.target.value)}
                                onKeyDown={(e) => {
                                  if (e.key === "Escape") cancelRenameDevice();
                                }}
                              />
                              <input
                                type="text"
                                className="storage-input"
                                placeholder="Stanza"
                                value={editDevRoom}
                                onChange={(e) => setEditDevRoom(e.target.value)}
                                onKeyDown={(e) => {
                                  if (e.key === "Escape") cancelRenameDevice();
                                }}
                              />
                              <select
                                className="storage-input"
                                aria-label="Tipologia dispositivo"
                                value={editDevKind}
                                onChange={(e) => setEditDevKind(e.target.value)}
                              >
                                <option value="light">Luce</option>
                                <option value="switch">Interruttore</option>
                                <option value="plug">Presa</option>
                                <option value="climate">Clima</option>
                                <option value="cover">Tapparella</option>
                                <option value="fan">Ventola</option>
                                <option value="lock">Serratura (Critico)</option>
                                <option value="alarm">Allarme (Critico)</option>
                                <option value="sensor">Sensore</option>
                                <option value="media">Media</option>
                              </select>
                              <div className="smarthome-rename-actions">
                                <button
                                  type="submit"
                                  className="small-btn primary-mini"
                                  disabled={busyId === `rename_${d.id}`}
                                >
                                  Salva
                                </button>
                                <button
                                  type="button"
                                  className="small-btn"
                                  onClick={cancelRenameDevice}
                                >
                                  Annulla
                                </button>
                              </div>
                            </form>
                          )}
                        </div>
                        <div className="smarthome-connector-actions">
                          <button
                            type="button"
                            className="small-btn"
                            onClick={() =>
                              editingDeviceId === d.id
                                ? cancelRenameDevice()
                                : startRenameDevice(d)
                            }
                          >
                            Rinomina
                          </button>
                          <button
                            type="button"
                            className="small-btn"
                            onClick={() => void handleDeleteDevice(d.id)}
                          >
                            Rimuovi
                          </button>
                        </div>
                      </div>
                    ))}
                </div>
              </section>
            )}
          </div>
        )}
      </div>
    </DraggableModal>
  );
}

// ============================================================================
// 3. Definizione Plugin Esportata (Registrazione in `PluginRegistry`)
// ============================================================================

/**
 * Descrittore registrato in `PluginRegistry` per esporre la modale Domotica
 * (posizione `order: 28`, visibile nel menu Widget di ATLAS).
 */
export const smarthomePlugin: AtlasPluginDefinition = {
  id: "smarthome",
  title: "Domotica",
  description: "Luci, prese, termostati, tapparelle, scene e Home Assistant",
  slot: "modal",
  order: 28,
  showInWidgetsMenu: true,
  icon: <IconHome />,
  render: SmartHomeModalPlugin,
};
