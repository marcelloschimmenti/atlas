/**
 * ATLAS HUD — Pannelli UI Compatti per Integrazioni v8.1–v8.3 (Fase 49, v8.5.0)
 *
 * Racchiude 4 card riutilizzabili e WCAG AA montate nelle rispettive modali:
 * - `PushNotifyCard` (`#ops-push-notify-card`): notifiche push remote `ntfy.sh` / `Gotify` in Centro Ops.
 * - `WebDavBackupCard` (`#storage-webdav-card`): backup E2EE self-hosted `WebDAV` / `Nextcloud` in Backup.
 * - `SearxngConfigCard` (`#searxng-config-card`): istanza ricerca web `SearXNG` in Accesso AI & Chiavi.
 * - `ObsidianVaultCard` (`#obsidian-vault-card`): verifica e anteprima note Vault `Obsidian` in Hub Conoscenza.
 */

import { useEffect, useState } from "react";
import { getTransport } from "../../core/transport";
import type {
  JellyfinSessionSummary,
  ObsidianNoteEntry,
  PaperlessDocSummary,
  PushNotifyConfig,
  SolarPowerFlow,
  ThreePhaseMeterReading,
  TravelEstimate,
  WebDavConfig,
} from "../../core/types";

// ============================================================================
// 1. Notifiche Push Remote (`ntfy.sh` / `Gotify`)
// ============================================================================

/** Card di configurazione e test per notifiche push remote fuori LAN (Vault AES-256-GCM). */
export function PushNotifyCard() {
  const [cfg, setCfg] = useState<PushNotifyConfig>({
    enabled: false,
    provider: "ntfy",
    server_url: "https://ntfy.sh",
    topic: "",
    token_saved: false,
  });
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState("");
  const [isErr, setIsErr] = useState(false);

  useEffect(() => {
    let active = true;
    getTransport()
      .getPushConfig()
      .then((res) => {
        if (active) setCfg(res);
      })
      .catch((err) => {
        console.debug("[ATLAS PushNotifyCard] Configurazione non caricata:", err);
      });
    return () => {
      active = false;
    };
  }, []);

  /** Salva la configurazione push mantenendo il token solo nel Vault cifrato. */
  const handleSave = async () => {
    setBusy(true);
    setMsg("");
    setIsErr(false);
    try {
      const saved = await getTransport().savePushConfig({
        enabled: cfg.enabled,
        provider: cfg.provider,
        server_url: cfg.server_url,
        topic: cfg.topic,
        token: token.trim() ? token.trim() : null,
      });
      setCfg(saved);
      setToken("");
      setMsg("✓ Configurazione push salvata nel Vault locale.");
    } catch (err) {
      setIsErr(true);
      setMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  /** Invia una notifica di test verso il server push configurato. */
  const handleTest = async () => {
    setBusy(true);
    setMsg("");
    setIsErr(false);
    try {
      await getTransport().testPushNotification();
      setMsg("✓ Notifica di test inviata!");
    } catch (err) {
      setIsErr(true);
      setMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="device-profile-card" id="ops-push-notify-card" style={{ marginTop: 10 }}>
      <div className="device-profile-head">
        <span className="storage-section-title">NOTIFICHE PUSH REMOTE (NTFY / GOTIFY)</span>
        <span className={`onboarding-pill${cfg.enabled ? " is-ok" : ""}`}>
          {cfg.enabled ? "Attivo" : "Disattivo"}
        </span>
      </div>
      <small className="settings-hint">
        Ricevi alert critici domotica fuori LAN gratis e open-source. Token salvato nel Vault AES-256-GCM.
      </small>
      <label className="settings-check-row" style={{ marginTop: 6 }}>
        <input
          type="checkbox"
          checked={cfg.enabled}
          onChange={(e) => setCfg((p) => ({ ...p, enabled: e.target.checked }))}
        />
        <span>Abilita inoltro alert critici via push remoto</span>
      </label>
      <div className="smarthome-form-row" style={{ marginTop: 6 }}>
        <select
          className="storage-input"
          value={cfg.provider}
          onChange={(e) => setCfg((p) => ({ ...p, provider: e.target.value }))}
          aria-label="Provider push"
        >
          <option value="ntfy">ntfy.sh / self-hosted</option>
          <option value="gotify">Gotify</option>
        </select>
        <input
          type="url"
          className="storage-input"
          placeholder="https://ntfy.sh"
          value={cfg.server_url}
          onChange={(e) => setCfg((p) => ({ ...p, server_url: e.target.value }))}
          spellCheck={false}
        />
        {cfg.provider !== "gotify" && (
          <input
            type="text"
            className="storage-input"
            placeholder="Topic (es. atlas-casa-xyz)"
            value={cfg.topic}
            onChange={(e) => setCfg((p) => ({ ...p, topic: e.target.value }))}
            spellCheck={false}
          />
        )}
        <input
          type="password"
          className="storage-input"
          placeholder={cfg.token_saved ? "Token salvato (lascia vuoto)" : "Token opzionale"}
          value={token}
          onChange={(e) => setToken(e.target.value)}
          autoComplete="new-password"
        />
      </div>
      <div className="smarthome-rename-actions" style={{ marginTop: 6 }}>
        <button type="button" className="small-btn primary-mini" disabled={busy} onClick={() => void handleSave()}>
          Salva Push
        </button>
        <button type="button" className="small-btn" disabled={busy} onClick={() => void handleTest()}>
          Invia Test
        </button>
      </div>
      {msg && <div className={`settings-status ${isErr ? "err" : "ok"}`} style={{ marginTop: 6 }}>{msg}</div>}
    </div>
  );
}

// ============================================================================
// 2. Cloud Self-Hosted (`WebDAV` / `Nextcloud`)
// ============================================================================

/** Card per configurare il backup cifrato `.atlasbak` su server WebDAV o Nextcloud personale. */
export function WebDavBackupCard() {
  const [cfg, setCfg] = useState<WebDavConfig>({
    enabled: false,
    base_url: "",
    remote_path: "atlas/atlas_backup.atlasbak",
    username: "",
    password_saved: false,
  });
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState("");
  const [isErr, setIsErr] = useState(false);

  useEffect(() => {
    let active = true;
    getTransport()
      .getWebDavConfig()
      .then((res) => {
        if (active) setCfg(res);
      })
      .catch((err) => {
        console.debug("[ATLAS WebDavBackupCard] Configurazione non caricata:", err);
      });
    return () => {
      active = false;
    };
  }, []);

  /** Salva endpoint e credenziali WebDAV cifrando la password nel Vault. */
  const handleSave = async () => {
    setBusy(true);
    setMsg("");
    setIsErr(false);
    try {
      const saved = await getTransport().saveWebDavConfig({
        enabled: cfg.enabled,
        base_url: cfg.base_url,
        remote_path: cfg.remote_path,
        username: cfg.username,
        password: password ? password : null,
      });
      setCfg(saved);
      setPassword("");
      setMsg("✓ Configurazione WebDAV / Nextcloud salvata.");
    } catch (err) {
      setIsErr(true);
      setMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  /** Carica immediatamente un backup `.atlasbak` sul server WebDAV/Nextcloud configurato. */
  const handleUploadWebDav = async () => {
    setBusy(true);
    setMsg("");
    setIsErr(false);
    try {
      await getTransport().uploadBackupWebDav(undefined, false);
      setMsg("✓ Backup caricato su WebDAV / Nextcloud!");
    } catch (err) {
      setIsErr(true);
      setMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  /** Scarica e unisce (`merge`) l'ultimo backup `.atlasbak` dal server WebDAV/Nextcloud. */
  const handleRestoreWebDav = async () => {
    setBusy(true);
    setMsg("");
    setIsErr(false);
    try {
      const res = await getTransport().restoreBackupWebDav(undefined, "merge");
      setMsg(`✓ Ripristinato: ${res.facts_imported} fatti, ${res.chats_imported} chat.`);
    } catch (err) {
      setIsErr(true);
      setMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="device-profile-card" id="storage-webdav-card" style={{ marginTop: 10 }}>
      <div className="device-profile-head">
        <span className="storage-section-title">CLOUD SELF-HOSTED (WEBDAV / NEXTCLOUD)</span>
        <span className={`onboarding-pill${cfg.enabled ? " is-ok" : ""}`}>
          {cfg.enabled ? "Abilitato" : "Opzionale"}
        </span>
      </div>
      <small className="settings-hint">
        Backup E2EE su NAS o Nextcloud personale senza account Big Tech. Password salvata solo nel Vault.
      </small>
      <label className="settings-check-row" style={{ marginTop: 6 }}>
        <input
          type="checkbox"
          checked={cfg.enabled}
          onChange={(e) => setCfg((p) => ({ ...p, enabled: e.target.checked }))}
        />
        <span>Abilita destinazione WebDAV / Nextcloud</span>
      </label>
      <div className="smarthome-form-row" style={{ marginTop: 6 }}>
        <input
          type="url"
          className="storage-input"
          placeholder="https://cloud.tuo-dominio/remote.php/dav/files/utente"
          value={cfg.base_url}
          onChange={(e) => setCfg((p) => ({ ...p, base_url: e.target.value }))}
          spellCheck={false}
        />
        <input
          type="text"
          className="storage-input"
          placeholder="atlas/atlas_backup.atlasbak"
          value={cfg.remote_path}
          onChange={(e) => setCfg((p) => ({ ...p, remote_path: e.target.value }))}
          spellCheck={false}
        />
        <input
          type="text"
          className="storage-input"
          placeholder="Utente"
          value={cfg.username}
          onChange={(e) => setCfg((p) => ({ ...p, username: e.target.value }))}
          autoComplete="off"
        />
        <input
          type="password"
          className="storage-input"
          placeholder={cfg.password_saved ? "Password salvata (lascia vuoto)" : "App password"}
          value={password}
          onChange={(e) => setPassword(e.target.value)}
          autoComplete="new-password"
        />
      </div>
      <div className="smarthome-rename-actions" style={{ marginTop: 6 }}>
        <button type="button" className="small-btn primary-mini" disabled={busy} onClick={() => void handleSave()}>
          Salva WebDAV
        </button>
        <button type="button" className="small-btn" disabled={busy || !cfg.base_url.trim()} onClick={() => void handleUploadWebDav()}>
          Carica ora
        </button>
        <button type="button" className="small-btn" disabled={busy || !cfg.base_url.trim()} onClick={() => void handleRestoreWebDav()}>
          Ripristina
        </button>
      </div>
      {msg && <div className={`settings-status ${isErr ? "err" : "ok"}`} style={{ marginTop: 6 }}>{msg}</div>}
    </div>
  );
}

// ============================================================================
// 3. Ricerca Web Self-Hosted (`SearXNG`)
// ============================================================================

/** Card compatta per collegare un'istanza SearXNG personale (100% gratuita, zero chiavi). */
export function SearxngConfigCard() {
  const [url, setUrl] = useState("");
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState("");
  const [isErr, setIsErr] = useState(false);

  useEffect(() => {
    let active = true;
    getTransport()
      .getSearxngUrl()
      .then((res) => {
        if (active) setUrl(res || "");
      })
      .catch((err) => {
        console.debug("[ATLAS SearxngConfigCard] URL non caricato:", err);
      });
    return () => {
      active = false;
    };
  }, []);

  /** Salva o disattiva (campo vuoto) l'endpoint SearXNG. */
  const handleSave = async () => {
    setBusy(true);
    setMsg("");
    setIsErr(false);
    try {
      const saved = await getTransport().saveSearxngUrl(url);
      setUrl(saved);
      setMsg(saved ? `✓ SearXNG collegato: ${saved}` : "SearXNG disattivato (attivi DuckDuckGo + Wikipedia).");
    } catch (err) {
      setIsErr(true);
      setMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="settings-field" id="searxng-config-card">
      <label htmlFor="input-searxng-url">
        <span className="key-label-main">
          <span>Ricerca Web SearXNG (self-hosted, opzionale)</span>
        </span>
        <span className="key-badge optional">Zero chiavi</span>
      </label>
      <div className="settings-input-row">
        <input
          id="input-searxng-url"
          type="url"
          placeholder="http://192.168.1.10:8080 (vuoto = off)"
          value={url}
          onChange={(e) => setUrl(e.target.value)}
          spellCheck={false}
        />
        <button type="button" className="small-btn" disabled={busy} onClick={() => void handleSave()}>
          Salva
        </button>
      </div>
      {msg && <small className={`settings-hint${isErr ? " err" : ""}`}>{msg}</small>}
    </div>
  );
}

// ============================================================================
// 4. Verifica Vault Locale `Obsidian`
// ============================================================================

/** Card rapida per controllare una cartella Vault Obsidian e visualizzarne le prime note/tag. */
export function ObsidianVaultCard() {
  const [path, setPath] = useState("");
  const [busy, setBusy] = useState(false);
  const [checked, setChecked] = useState(false);
  const [valid, setValid] = useState(false);
  const [notes, setNotes] = useState<ObsidianNoteEntry[]>([]);

  /** Esegue il controllo `.obsidian/` sul percorso locale indicato dall'utente. */
  const handleInspect = async () => {
    if (!path.trim()) return;
    setBusy(true);
    try {
      const [ok, list] = await getTransport().inspectObsidianVault(path.trim());
      setValid(ok);
      setNotes(list || []);
      setChecked(true);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="device-profile-card" id="obsidian-vault-card" style={{ marginTop: 10 }}>
      <div className="device-profile-head">
        <span className="storage-section-title">VAULT OBSIDIAN LOCALE</span>
        {checked && (
          <span className={`onboarding-pill${valid ? " is-ok" : " is-err"}`}>
            {valid ? `${notes.length} note` : "Non valido"}
          </span>
        )}
      </div>
      <div className="smarthome-form-row" style={{ marginTop: 6 }}>
        <input
          type="text"
          className="storage-input"
          placeholder="Percorso cartella vault (contiene .obsidian)"
          value={path}
          onChange={(e) => setPath(e.target.value)}
          spellCheck={false}
        />
        <button type="button" className="small-btn primary-mini" disabled={busy || !path.trim()} onClick={() => void handleInspect()}>
          Verifica Vault
        </button>
      </div>
      {checked && valid && notes.length > 0 && (
        <div className="onboarding-status-row" style={{ marginTop: 6 }}>
          {notes.slice(0, 6).map((n) => (
            <span key={n.relative_path} className="onboarding-pill" title={n.tags.join(", ")}>
              {n.title}
            </span>
          ))}
        </div>
      )}
    </div>
  );
}

// ============================================================================
// 5. Mobilità Casa ↔ Lavoro (`OSRM` gratuito, zero chiavi)
// ============================================================================

/** Mini-UI per stimare tempi e distanze in auto tramite `router.project-osrm.org`. */
export function MobilityOsrmCard() {
  const [fromCoord, setFromCoord] = useState("41.9028,12.4964");
  const [toCoord, setToCoord] = useState("41.8902,12.4922");
  const [busy, setBusy] = useState(false);
  const [est, setEst] = useState<TravelEstimate | null>(null);
  const [err, setErr] = useState("");

  const handleCalc = async () => {
    const parse = (raw: string): [number, number] | null => {
      const p = raw.split(",").map((s) => Number(s.trim()));
      return p.length === 2 && Number.isFinite(p[0]) && Number.isFinite(p[1]) ? [p[0], p[1]] : null;
    };
    const f = parse(fromCoord);
    const t = parse(toCoord);
    if (!f || !t) {
      setErr("Inserisci coordinate valide nel formato lat,lon.");
      return;
    }
    setBusy(true);
    setErr("");
    try {
      setEst(await getTransport().estimateTravelTime(f[0], f[1], t[0], t[1]));
    } catch (e) {
      setErr(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="device-profile-card" id="proactive-osrm-card" style={{ marginTop: 10 }}>
      <div className="device-profile-head">
        <span className="storage-section-title">MOBILITÀ CASA ↔ LAVORO (OSRM)</span>
        <span className="onboarding-pill is-ok">Gratis · Zero chiavi</span>
      </div>
      <div className="smarthome-form-row" style={{ marginTop: 6 }}>
        <input
          type="text"
          className="storage-input"
          placeholder="Partenza (lat,lon)"
          value={fromCoord}
          onChange={(e) => setFromCoord(e.target.value)}
        />
        <input
          type="text"
          className="storage-input"
          placeholder="Arrivo (lat,lon)"
          value={toCoord}
          onChange={(e) => setToCoord(e.target.value)}
        />
        <button type="button" className="small-btn primary-mini" disabled={busy} onClick={() => void handleCalc()}>
          {busy ? "Calcolo..." : "Calcola"}
        </button>
      </div>
      {est && <div className="settings-status ok" style={{ marginTop: 6 }}>{est.summary}</div>}
      {err && <div className="settings-status err" style={{ marginTop: 6 }}>{err}</div>}
    </div>
  );
}

// ============================================================================
// 6. Fotovoltaico `Fronius` & Misuratore Trifase `Shelly Pro 3EM`
// ============================================================================

/** Mini-UI locale per leggere potenza istantanea da inverter Fronius o Shelly Pro 3EM. */
export function SolarAnd3EmCard() {
  const [url, setUrl] = useState("http://192.168.1.50");
  const [busy, setBusy] = useState(false);
  const [solar, setSolar] = useState<SolarPowerFlow | null>(null);
  const [meter, setMeter] = useState<ThreePhaseMeterReading | null>(null);
  const [err, setErr] = useState("");

  const handleFronius = async () => {
    setBusy(true);
    setErr("");
    setMeter(null);
    try {
      setSolar(await getTransport().probeSolarFronius(url));
    } catch (e) {
      setErr(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const handle3em = async () => {
    setBusy(true);
    setErr("");
    setSolar(null);
    try {
      setMeter(await getTransport().probeShelly3em(url));
    } catch (e) {
      setErr(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="device-profile-card" id="smarthome-solar-3em-card" style={{ marginTop: 8 }}>
      <div className="device-profile-head">
        <span className="storage-section-title">FOTOVOLTAICO FRONIUS / SHELLY PRO 3EM</span>
        <span className="onboarding-pill">LAN Locale</span>
      </div>
      <div className="smarthome-form-row" style={{ marginTop: 6 }}>
        <input
          type="url"
          className="storage-input"
          placeholder="http://192.168.1.50"
          value={url}
          onChange={(e) => setUrl(e.target.value)}
          spellCheck={false}
        />
        <button type="button" className="small-btn" disabled={busy} onClick={() => void handleFronius()}>
          Leggi Fronius
        </button>
        <button type="button" className="small-btn" disabled={busy} onClick={() => void handle3em()}>
          Leggi 3EM
        </button>
      </div>
      {solar && (
        <div className="onboarding-status-row" style={{ marginTop: 6 }}>
          <span className="onboarding-pill is-ok">FV: {solar.pv_watts.toFixed(0)} W</span>
          <span className="onboarding-pill">Rete: {solar.grid_watts.toFixed(0)} W</span>
          <span className="onboarding-pill">Carico: {solar.load_watts.toFixed(0)} W</span>
          {solar.battery_soc_pct != null && <span className="onboarding-pill">Batt: {solar.battery_soc_pct.toFixed(0)}%</span>}
        </div>
      )}
      {meter && (
        <div className="onboarding-status-row" style={{ marginTop: 6 }}>
          <span className="onboarding-pill is-ok">Totale: {meter.total_act_power_w.toFixed(0)} W</span>
          <span className="onboarding-pill">L1: {meter.phase_powers_w[0].toFixed(0)} W</span>
          <span className="onboarding-pill">L2: {meter.phase_powers_w[1].toFixed(0)} W</span>
          <span className="onboarding-pill">L3: {meter.phase_powers_w[2].toFixed(0)} W</span>
        </div>
      )}
      {err && <div className="settings-status err" style={{ marginTop: 6 }}>{err}</div>}
    </div>
  );
}

// ============================================================================
// 7. Media LAN (`Kodi` JSON-RPC & `Jellyfin`)
// ============================================================================

/** Mini-UI locale per controllare rapidamente Kodi e vedere le sessioni Jellyfin attive. */
export function MediaLanCard() {
  const [url, setUrl] = useState("http://192.168.1.20:8080");
  const [busy, setBusy] = useState(false);
  const [sessions, setSessions] = useState<JellyfinSessionSummary[]>([]);
  const [msg, setMsg] = useState("");
  const [isErr, setIsErr] = useState(false);

  const sendKodi = async (action: "play_pause" | "stop" | "mute") => {
    setBusy(true);
    setMsg("");
    setIsErr(false);
    try {
      await getTransport().controlKodiLan(url, action);
      setMsg(`✓ Comando Kodi '${action}' inviato.`);
    } catch (e) {
      setIsErr(true);
      setMsg(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const loadJellyfin = async () => {
    setBusy(true);
    setMsg("");
    setIsErr(false);
    try {
      const list = await getTransport().listJellyfinSessions(url);
      setSessions(list);
      setMsg(`Trovate ${list.length} sessioni Jellyfin attive.`);
    } catch (e) {
      setIsErr(true);
      setMsg(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="device-profile-card" id="smarthome-media-lan-card" style={{ marginTop: 8 }}>
      <div className="device-profile-head">
        <span className="storage-section-title">MEDIA LAN (KODI / JELLYFIN)</span>
        <span className="onboarding-pill">100% Locale</span>
      </div>
      <div className="smarthome-form-row" style={{ marginTop: 6 }}>
        <input
          type="url"
          className="storage-input"
          placeholder="http://192.168.1.20:8080 o :8096"
          value={url}
          onChange={(e) => setUrl(e.target.value)}
          spellCheck={false}
        />
        <button type="button" className="small-btn" disabled={busy} onClick={() => void sendKodi("play_pause")}>Play/Pausa</button>
        <button type="button" className="small-btn" disabled={busy} onClick={() => void sendKodi("stop")}>Stop</button>
        <button type="button" className="small-btn" disabled={busy} onClick={() => void sendKodi("mute")}>Mute</button>
        <button type="button" className="small-btn primary-mini" disabled={busy} onClick={() => void loadJellyfin()}>Jellyfin</button>
      </div>
      {sessions.length > 0 && (
        <div className="onboarding-status-row" style={{ marginTop: 6 }}>
          {sessions.map((s, i) => (
            <span key={`${s.device_name}-${i}`} className="onboarding-pill is-ok">
              {s.device_name}: {s.now_playing}{s.is_paused ? " (pausa)" : ""}
            </span>
          ))}
        </div>
      )}
      {msg && <div className={`settings-status ${isErr ? "err" : "ok"}`} style={{ marginTop: 6 }}>{msg}</div>}
    </div>
  );
}

// ============================================================================
// 8. Documenti `Paperless-ngx`
// ============================================================================

/** Mini-UI per consultare gli ultimi documenti di un'istanza Paperless-ngx self-hosted. */
export function PaperlessDocsCard() {
  const [url, setUrl] = useState("");
  const [busy, setBusy] = useState(false);
  const [docs, setDocs] = useState<PaperlessDocSummary[]>([]);
  const [err, setErr] = useState("");

  const handleLoad = async () => {
    if (!url.trim()) return;
    setBusy(true);
    setErr("");
    try {
      setDocs(await getTransport().listPaperlessDocs(url.trim()));
    } catch (e) {
      setErr(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="device-profile-card" id="paperless-docs-card" style={{ marginTop: 10 }}>
      <div className="device-profile-head">
        <span className="storage-section-title">DOCUMENTI PAPERLESS-NGX</span>
        {docs.length > 0 && <span className="onboarding-pill is-ok">{docs.length} docs</span>}
      </div>
      <div className="smarthome-form-row" style={{ marginTop: 6 }}>
        <input
          type="url"
          className="storage-input"
          placeholder="http://192.168.1.50:8000"
          value={url}
          onChange={(e) => setUrl(e.target.value)}
          spellCheck={false}
        />
        <button type="button" className="small-btn primary-mini" disabled={busy || !url.trim()} onClick={() => void handleLoad()}>
          Carica Documenti
        </button>
      </div>
      {docs.length > 0 && (
        <div className="onboarding-status-row" style={{ marginTop: 6 }}>
          {docs.slice(0, 6).map((d) => (
            <span key={d.id} className="onboarding-pill" title={d.created}>{d.title}</span>
          ))}
        </div>
      )}
      {err && <div className="settings-status err" style={{ marginTop: 6 }}>{err}</div>}
    </div>
  );
}

// ============================================================================
// 9. Chiavi Extra Vault (`Mistral AI` & `GitHub Models`)
// ============================================================================

/** Mini-UI avanzata dentro `Chiavi API Manuali` per Mistral Free Tier e GitHub Models. */
export function ExtraAiKeysCard() {
  const [saved, setSaved] = useState<Record<string, boolean>>({});
  const [mistral, setMistral] = useState("");
  const [gh, setGh] = useState("");
  const [msg, setMsg] = useState("");

  useEffect(() => {
    let active = true;
    getTransport()
      .getExtraAiKeysStatus()
      .then((s) => {
        if (active) setSaved(s || {});
      })
      .catch((err) => {
        console.debug("[ATLAS ExtraAiKeysCard] Stato chiavi extra non caricato:", err);
      });
    return () => {
      active = false;
    };
  }, []);

  const saveOne = async (pid: string, val: string, clear: () => void) => {
    try {
      const isNowSaved = await getTransport().saveExtraAiKey(pid, val);
      setSaved((p) => ({ ...p, [pid]: isNowSaved }));
      clear();
      setMsg(isNowSaved ? `✓ Chiave ${pid} salvata nel Vault.` : `Chiave ${pid} rimossa.`);
    } catch (e) {
      setMsg(e instanceof Error ? e.message : String(e));
    }
  };

  return (
    <div className="settings-field" id="extra-ai-keys-card">
      <label>
        <span className="key-label-main"><span>Provider Open/Free Extra (Mistral / GitHub Models)</span></span>
        <span className="key-badge optional">Vault AES-256</span>
      </label>
      <div className="settings-input-row" style={{ marginBottom: 6 }}>
        <input
          type="password"
          placeholder={saved.mistral ? "Mistral salvata (vuoto = rimuovi)" : "API key Mistral AI"}
          value={mistral}
          onChange={(e) => setMistral(e.target.value)}
          autoComplete="new-password"
        />
        <button type="button" className="small-btn" onClick={() => void saveOne("mistral", mistral, () => setMistral(""))}>
          {saved.mistral ? "Aggiorna" : "Salva"}
        </button>
      </div>
      <div className="settings-input-row">
        <input
          type="password"
          placeholder={saved.github_models ? "GitHub Models salvata (vuoto = rimuovi)" : "PAT GitHub Models (free)"}
          value={gh}
          onChange={(e) => setGh(e.target.value)}
          autoComplete="new-password"
        />
        <button type="button" className="small-btn" onClick={() => void saveOne("github_models", gh, () => setGh(""))}>
          {saved.github_models ? "Aggiorna" : "Salva"}
        </button>
      </div>
      {msg && <small className="settings-hint">{msg}</small>}
    </div>
  );
}
