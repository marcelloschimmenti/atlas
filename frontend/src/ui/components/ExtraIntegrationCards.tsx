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
import type { ObsidianNoteEntry, PushNotifyConfig, WebDavConfig } from "../../core/types";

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
