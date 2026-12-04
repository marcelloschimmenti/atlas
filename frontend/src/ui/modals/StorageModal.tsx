/**
 * ATLAS HUD Modal - Memoria SQLite, Ricerca FTS5 & Backup Cifrato `.atlasbak`
 *
 * Consente di verificare lo stato del database locale e del Vault cifrato,
 * cercare istantaneamente in annotazioni e chat salvate, esportare un
 * backup cifrato `.atlasbak` e ripristinare i dati su un altro dispositivo.
 */

import { useCallback, useEffect, useState, type ChangeEvent, type FormEvent } from "react";
import { getTransport } from "../../core/transport";
import type { CloudSyncStatus, MemorySearchHit, StorageStatus } from "../../core/types";
import { DraggableModal } from "../components/DraggableModal";
import { IconDatabase } from "../icons";

// ============================================================================
// 1. Tipi Props & Helper Download
// ============================================================================

export interface StorageModalProps {
  isOpen: boolean;
  onClose: () => void;
  onOpenSavedChat: (chatId: string) => Promise<void> | void;
  onRestored: (keysImported: number) => Promise<void> | void;
}

function triggerFileDownload(filename: string, content: string): void {
  const blob = new Blob([content], { type: "application/json;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  document.body.removeChild(a);
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

// ============================================================================
// 2. Componente StorageModal
// ============================================================================

/** Renderizza la modale dedicata a SQLite, ricerca FTS5 e backup `.atlasbak`. */
export function StorageModal({ isOpen, onClose, onOpenSavedChat, onRestored }: StorageModalProps) {
  const [status, setStatus] = useState<StorageStatus | null>(null);
  const [loadingStatus, setLoadingStatus] = useState(false);

  // Ricerca FTS5
  const [searchQuery, setSearchQuery] = useState("");
  const [searching, setSearching] = useState(false);
  const [searchHits, setSearchHits] = useState<MemorySearchHit[] | null>(null);

  // Export .atlasbak
  const [exportPass, setExportPass] = useState("");
  const [showExportPass, setShowExportPass] = useState(false);
  const [includeKeys, setIncludeKeys] = useState(false);
  const [exporting, setExporting] = useState(false);

  // Import .atlasbak
  const [importFileName, setImportFileName] = useState("");
  const [importContent, setImportContent] = useState("");
  const [importPass, setImportPass] = useState("");
  const [importMode, setImportMode] = useState<"merge" | "replace">("merge");
  const [importing, setImporting] = useState(false);

  // Cloud Sync (Google OAuth + Drive E2EE)
  const [cloudStatus, setCloudStatus] = useState<CloudSyncStatus | null>(null);
  const [oauthClientId, setOauthClientId] = useState("");
  const [oauthClientSecret, setOauthClientSecret] = useState("");
  const [savingCloudConfig, setSavingCloudConfig] = useState(false);
  const [authStarting, setAuthStarting] = useState(false);
  const [cloudPass, setCloudPass] = useState("");
  const [showCloudPass, setShowCloudPass] = useState(false);
  const [cloudIncludeKeys, setCloudIncludeKeys] = useState(false);
  const [syncingAction, setSyncingAction] = useState<"none" | "sync" | "push" | "pull">("none");
  const [codeCopied, setCodeCopied] = useState(false);

  // Feedback operazione
  const [feedbackMsg, setFeedbackMsg] = useState("");
  const [feedbackKind, setFeedbackKind] = useState<"none" | "info" | "ok" | "err">("none");

  const loadStatus = useCallback(async () => {
    setLoadingStatus(true);
    try {
      const st = await getTransport().getStorageStatus();
      setStatus(st);
    } catch {
      setStatus(null);
    } finally {
      setLoadingStatus(false);
    }
  }, []);

  const loadCloudStatus = useCallback(async () => {
    try {
      const cst = await getTransport().getCloudSyncStatus();
      setCloudStatus(cst);
    } catch {
      setCloudStatus(null);
    }
  }, []);

  useEffect(() => {
    if (!isOpen) return;
    setFeedbackMsg("");
    setFeedbackKind("none");
    setSearchHits(null);
    setShowExportPass(false);
    setShowCloudPass(false);
    setCodeCopied(false);
    loadStatus();
    loadCloudStatus();
  }, [isOpen, loadStatus, loadCloudStatus]);

  useEffect(() => {
    if (!isOpen || !cloudStatus?.auth_in_progress) return;
    const timer = window.setInterval(async () => {
      try {
        const next = await getTransport().getCloudSyncStatus();
        setCloudStatus(next);
        if (!next.auth_in_progress) {
          if (next.connected) {
            setFeedbackKind("ok");
            setFeedbackMsg(
              `Account Google collegato: ${next.google_email || "connessione attiva"}.`,
            );
          } else if (next.auth_error) {
            setFeedbackKind("err");
            setFeedbackMsg(next.auth_error);
          }
        }
      } catch {
        // Ignora errori transienti durante il polling
      }
    }, 1500);
    return () => window.clearInterval(timer);
  }, [isOpen, cloudStatus?.auth_in_progress]);

  const canIncludeKeys = exportPass.trim().length >= 8;
  const canCloudIncludeKeys = cloudPass.trim().length >= 8;

  const handleSearch = async (e: FormEvent) => {
    e.preventDefault();
    const q = searchQuery.trim();
    if (!q) {
      setSearchHits(null);
      return;
    }
    setSearching(true);
    try {
      const res = await getTransport().searchMemory(q, 20);
      setSearchHits(res.hits || []);
    } catch {
      setSearchHits([]);
    } finally {
      setSearching(false);
    }
  };

  const handleExport = async () => {
    if (exporting) return;
    const pass = exportPass.trim();
    if (pass && pass.length < 8) {
      setFeedbackKind("err");
      setFeedbackMsg("La passphrase deve avere almeno 8 caratteri (oppure lasciala vuota per backup non cifrato).");
      return;
    }
    setExporting(true);
    setFeedbackKind("info");
    setFeedbackMsg("Generazione backup in corso...");
    try {
      const res = await getTransport().exportBackup(pass || null, canIncludeKeys && includeKeys);
      triggerFileDownload(res.filename, res.content);
      setFeedbackKind("ok");
      setFeedbackMsg(
        res.encrypted
          ? `Backup cifrato esportato (${res.filename})${res.includes_keys ? " con chiavi API protette" : ""}.`
          : `Backup esportato (${res.filename}).`,
      );
    } catch (err) {
      setFeedbackKind("err");
      setFeedbackMsg(err instanceof Error ? err.message : "Errore durante l'esportazione del backup.");
    } finally {
      setExporting(false);
    }
  };

  const handleFileChange = async (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) {
      setImportFileName("");
      setImportContent("");
      return;
    }
    setImportFileName(file.name);
    const text = await file.text();
    setImportContent(text);
    setFeedbackMsg("");
    setFeedbackKind("none");
  };

  const handleImport = async () => {
    if (importing || !importContent.trim()) return;
    setImporting(true);
    setFeedbackKind("info");
    setFeedbackMsg("Ripristino backup in corso...");
    try {
      const res = await getTransport().importBackup(importContent, importPass.trim() || null, importMode);
      await loadStatus();
      await onRestored(res.keys_imported);
      setFeedbackKind("ok");
      setFeedbackMsg(
        `Ripristino completato (${res.mode === "replace" ? "sostituzione" : "unione"}): ${res.facts_imported} annotazioni, ${res.chats_imported} chat, ${res.keys_imported} chiavi.`,
      );
      setImportContent("");
      setImportFileName("");
      setImportPass("");
    } catch (err) {
      setFeedbackKind("err");
      setFeedbackMsg(err instanceof Error ? err.message : "Errore durante il ripristino del backup.");
    } finally {
      setImporting(false);
    }
  };

  const handleSaveCloudConfig = async (e: FormEvent) => {
    e.preventDefault();
    if (savingCloudConfig) return;
    const cid = oauthClientId.trim();
    if (!cid) {
      setFeedbackKind("err");
      setFeedbackMsg("Inserisci il Google OAuth Client ID.");
      return;
    }
    setSavingCloudConfig(true);
    setFeedbackKind("info");
    setFeedbackMsg("Salvataggio configurazione Google OAuth nel Vault...");
    try {
      const next = await getTransport().configureGoogleOAuth(
        cid,
        oauthClientSecret.trim() ? oauthClientSecret.trim() : null,
      );
      setCloudStatus(next);
      setOauthClientId("");
      setOauthClientSecret("");
      setFeedbackKind("ok");
      setFeedbackMsg("Client ID Google OAuth salvato nel Vault cifrato.");
    } catch (err) {
      setFeedbackKind("err");
      setFeedbackMsg(err instanceof Error ? err.message : "Errore configurazione Google OAuth.");
    } finally {
      setSavingCloudConfig(false);
    }
  };

  const handleStartGoogleAuth = async (flow: "pkce" | "device") => {
    if (authStarting) return;
    setAuthStarting(true);
    setCodeCopied(false);
    setFeedbackKind("info");
    setFeedbackMsg(
      flow === "device"
        ? "Generazione codice dispositivo Google..."
        : "Avvio accesso Google OAuth nel browser...",
    );
    try {
      const res = await getTransport().startGoogleAuth(flow);
      await loadCloudStatus();
      const targetUrl = res.auth_url || res.verification_url;
      if (flow === "pkce" && targetUrl) {
        await getTransport().openExternalUrl?.(targetUrl);
        setFeedbackMsg("Completa il login Google nella scheda del browser appena aperta.");
      } else if (res.user_code) {
        setFeedbackMsg(`Inserisci il codice ${res.user_code} su ${res.verification_url}.`);
      }
    } catch (err) {
      setFeedbackKind("err");
      setFeedbackMsg(err instanceof Error ? err.message : "Errore avvio Google OAuth.");
    } finally {
      setAuthStarting(false);
    }
  };

  const handleCancelGoogleAuth = async () => {
    try {
      await getTransport().cancelGoogleAuth();
      await loadCloudStatus();
      setFeedbackKind("info");
      setFeedbackMsg("Autenticazione Google annullata.");
    } catch {
      // ignore
    }
  };

  const handleDisconnectGoogle = async () => {
    try {
      const next = await getTransport().disconnectGoogle();
      setCloudStatus(next);
      setFeedbackKind("ok");
      setFeedbackMsg("Account Google scollegato da questo dispositivo.");
    } catch (err) {
      setFeedbackKind("err");
      setFeedbackMsg(err instanceof Error ? err.message : "Errore durante la disconnessione.");
    }
  };

  const handleCopyDeviceCode = async () => {
    const code = cloudStatus?.user_code;
    if (!code) return;
    try {
      await navigator.clipboard.writeText(code);
      setCodeCopied(true);
      setTimeout(() => setCodeCopied(false), 2000);
    } catch {
      // Fallback silenzioso se clipboard API bloccata
    }
  };

  const handleCloudSync = async (action: "sync" | "push" | "pull") => {
    if (syncingAction !== "none") return;
    const pass = cloudPass.trim();
    if (cloudIncludeKeys && pass.length < 8) {
      setFeedbackKind("err");
      setFeedbackMsg("Per sincronizzare le chiavi API inserisci una passphrase E2EE di almeno 8 caratteri.");
      return;
    }
    if (pass && pass.length < 8) {
      setFeedbackKind("err");
      setFeedbackMsg("La passphrase E2EE deve contenere almeno 8 caratteri (o rimanere vuota).");
      return;
    }

    setSyncingAction(action);
    setFeedbackKind("info");
    setFeedbackMsg(
      action === "push"
        ? "Caricamento snapshot cifrato su Google Drive..."
        : action === "pull"
          ? "Scaricamento snapshot da Google Drive..."
          : "Sincronizzazione bidirezionale con Google Drive...",
    );

    try {
      const res = await getTransport().syncGoogleDrive(
        action,
        pass || null,
        canCloudIncludeKeys && cloudIncludeKeys,
      );
      await loadStatus();
      await loadCloudStatus();
      if (action !== "push") {
        await onRestored(res.keys_imported);
      }
      setFeedbackKind("ok");
      setFeedbackMsg(res.message);
    } catch (err) {
      setFeedbackKind("err");
      setFeedbackMsg(err instanceof Error ? err.message : "Errore sincronizzazione Google Drive.");
    } finally {
      setSyncingAction("none");
    }
  };

  return (
    <DraggableModal
      id="storage-modal"
      isOpen={isOpen}
      onClose={onClose}
      cardClassName="storage-modal-card"
      title={
        <span className="card-title-ico">
          <IconDatabase />
          MEMORIA & BACKUP
        </span>
      }
    >
      <div className="storage-modal-body">
        {/* 1. Stato Archivio & Sicurezza */}
        <section className="storage-section">
          <div className="storage-section-title">ARCHIVIO & SICUREZZA LOCALE</div>
          {loadingStatus && !status ? (
            <div className="storage-muted">Lettura stato database...</div>
          ) : status ? (
            <div className="storage-stats-grid">
              <div className="storage-stat-item">
                <span className="storage-stat-lbl">Motore DB</span>
                <strong className="storage-stat-val">{status.engine}</strong>
              </div>
              <div className="storage-stat-item">
                <span className="storage-stat-lbl">Custodia Chiavi</span>
                <strong className="storage-stat-val">{status.vault_backend}</strong>
              </div>
              <div className="storage-stat-item">
                <span className="storage-stat-lbl">Dati Salvati</span>
                <strong className="storage-stat-val">
                  {`${status.facts_count} note · ${status.saved_chats_count} chat · ${status.protected_keys_count} chiavi`}
                </strong>
              </div>
              <div className="storage-stat-item">
                <span className="storage-stat-lbl">File & Schema</span>
                <strong className="storage-stat-val">
                  {`${status.db_file} (v${status.schema_version})${status.migrated_from_json ? " · Migrato da JSON" : ""}`}
                </strong>
              </div>
            </div>
          ) : (
            <div className="storage-muted">Stato storage non disponibile.</div>
          )}
        </section>

        {/* 2. Sincronizzazione Cloud (Google Drive E2EE appDataFolder) */}
        <section className="storage-section cloud-sync-section">
          <div className="cloud-sync-header">
            <div className="storage-section-title">SINCRONIZZAZIONE CLOUD (GOOGLE DRIVE E2EE)</div>
            <span
              className={`cloud-status-pill${
                cloudStatus?.connected
                  ? " connected"
                  : cloudStatus?.auth_in_progress
                    ? " pending"
                    : ""
              }`}
            >
              {cloudStatus?.connected
                ? `Connesso${cloudStatus.google_email ? `: ${cloudStatus.google_email}` : ""}`
                : cloudStatus?.auth_in_progress
                  ? "In attesa autorizzazione"
                  : cloudStatus?.configured
                    ? "Non collegato"
                    : "Non configurato"}
            </span>
          </div>

          <form className="cloud-config-form" onSubmit={handleSaveCloudConfig}>
            <div className="cloud-config-inputs">
              <input
                type="text"
                value={oauthClientId}
                onChange={(e) => setOauthClientId(e.target.value)}
                placeholder={
                  cloudStatus?.configured
                    ? `Client ID salvato (${cloudStatus.client_id_preview}) — sostituisci`
                    : "Google OAuth Client ID (...apps.googleusercontent.com)"
                }
                autoComplete="off"
              />
              <input
                type="password"
                value={oauthClientSecret}
                onChange={(e) => setOauthClientSecret(e.target.value)}
                placeholder={
                  cloudStatus?.has_client_secret
                    ? "Client Secret salvato (opzionale)"
                    : "Client Secret (opzionale per TV/Limited Input)"
                }
                autoComplete="off"
              />
            </div>
            <button type="submit" className="small-btn" disabled={savingCloudConfig}>
              {savingCloudConfig ? "Salvo..." : "Salva OAuth"}
            </button>
          </form>

          <details className="cloud-guide">
            <summary>Come ottenere un Client ID Google gratuito (3 minuti)</summary>
            <ol>
              <li>
                Apri{" "}
                <button
                  type="button"
                  className="cloud-link-btn"
                  onClick={() => getTransport().openExternalUrl?.("https://console.cloud.google.com/")}
                >
                  Google Cloud Console
                </button>{" "}
                e crea un progetto gratuito abilitando l&apos;API <strong>Google Drive API</strong>.
              </li>
              <li>
                In <strong>APIs &amp; Services → OAuth consent screen</strong> aggiungi lo scope{" "}
                <code>.../auth/drive.appdata</code> e la tua email nei Test Users.
              </li>
              <li>
                Crea credenziali <strong>OAuth Client ID</strong> di tipo <strong>Desktop App</strong>{" "}
                (per PKCE desktop) oppure <strong>TVs and Limited Input devices</strong> (per Device Flow mobile/TV) e incollalo sopra.
              </li>
            </ol>
          </details>

          {cloudStatus?.auth_in_progress ? (
            <div className="cloud-auth-box">
              <div className="cloud-auth-row">
                <span>
                  {cloudStatus.auth_flow === "device"
                    ? "Inserisci il codice dispositivo su Google:"
                    : "Completa l'accesso Google nel browser:"}
                </span>
                <div className="cloud-auth-actions">
                  {cloudStatus.verification_url && (
                    <button
                      type="button"
                      className="small-btn"
                      onClick={() => getTransport().openExternalUrl?.(cloudStatus.verification_url)}
                    >
                      Apri pagina Google
                    </button>
                  )}
                  <button type="button" className="small-btn" onClick={handleCancelGoogleAuth}>
                    Annulla
                  </button>
                </div>
              </div>
              {cloudStatus.user_code && (
                <div className="cloud-code-box">
                  <code>{cloudStatus.user_code}</code>
                  <button type="button" className="small-btn" onClick={handleCopyDeviceCode}>
                    {codeCopied ? "Copiato!" : "Copia codice"}
                  </button>
                </div>
              )}
              {cloudStatus.verification_url && (
                <div className="storage-muted cloud-url-hint">{cloudStatus.verification_url}</div>
              )}
            </div>
          ) : (
            cloudStatus?.configured &&
            !cloudStatus?.connected && (
              <div className="cloud-auth-buttons">
                <button
                  type="button"
                  className="ctrl-btn primary"
                  disabled={authStarting}
                  onClick={() => handleStartGoogleAuth("pkce")}
                >
                  Accedi con Google (Desktop)
                </button>
                <button
                  type="button"
                  className="ctrl-btn"
                  disabled={authStarting}
                  onClick={() => handleStartGoogleAuth("device")}
                >
                  Codice Dispositivo (Mobile / TV)
                </button>
              </div>
            )
          )}

          {cloudStatus?.connected && (
            <div className="cloud-connected-panel">
              <div className="storage-row-between">
                <div className="storage-muted">
                  {cloudStatus.last_sync_at
                    ? `Ultima sync: ${cloudStatus.last_sync_at} — ${cloudStatus.last_sync_summary}`
                    : "Nessuna sincronizzazione eseguita su questo dispositivo."}
                </div>
                <button type="button" className="small-btn" onClick={handleDisconnectGoogle}>
                  Disconnetti Google
                </button>
              </div>

              <div className="settings-input-row">
                <input
                  type={showCloudPass ? "text" : "password"}
                  value={cloudPass}
                  onChange={(e) => {
                    const v = e.target.value;
                    setCloudPass(v);
                    if (v.trim().length < 8) setCloudIncludeKeys(false);
                  }}
                  placeholder="Passphrase E2EE per Drive (min 8 caratteri per chiavi API)"
                  autoComplete="new-password"
                />
                <button
                  type="button"
                  className={`small-btn key-toggle-btn${showCloudPass ? " active" : ""}`}
                  onClick={() => setShowCloudPass((v) => !v)}
                >
                  {showCloudPass ? "Nascondi" : "Mostra"}
                </button>
              </div>

              <label className="storage-check-label">
                <input
                  type="checkbox"
                  checked={canCloudIncludeKeys && cloudIncludeKeys}
                  disabled={!canCloudIncludeKeys}
                  onChange={(e) => setCloudIncludeKeys(e.target.checked)}
                />
                <span>Sincronizza anche chiavi API cifrate (richiede passphrase ≥ 8 caratteri)</span>
              </label>

              <div className="cloud-sync-actions">
                <button
                  type="button"
                  className="ctrl-btn primary"
                  disabled={syncingAction !== "none"}
                  onClick={() => handleCloudSync("sync")}
                >
                  {syncingAction === "sync" ? "Sincronizzo..." : "Sincronizza ora"}
                </button>
                <button
                  type="button"
                  className="ctrl-btn"
                  disabled={syncingAction !== "none"}
                  onClick={() => handleCloudSync("push")}
                >
                  {syncingAction === "push" ? "Carico..." : "Carica su Drive"}
                </button>
                <button
                  type="button"
                  className="ctrl-btn"
                  disabled={syncingAction !== "none"}
                  onClick={() => handleCloudSync("pull")}
                >
                  {syncingAction === "pull" ? "Scarico..." : "Scarica da Drive"}
                </button>
              </div>
            </div>
          )}
        </section>

        {/* 3. Ricerca Rapida Memoria FTS5 */}
        <section className="storage-section">
          <div className="storage-section-title">RICERCA RAPIDA MEMORIA</div>
          <form className="storage-search-row" onSubmit={handleSearch}>
            <input
              type="text"
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              placeholder="Cerca in annotazioni e chat salvate..."
              aria-label="Cerca in annotazioni e chat salvate"
            />
            <button type="submit" className="small-btn" disabled={searching}>
              {searching ? "..." : "Cerca"}
            </button>
          </form>
          {searchHits !== null && (
            <ul className="storage-search-list">
              {searchHits.length === 0 ? (
                <li className="storage-muted">Nessun risultato trovato.</li>
              ) : (
                searchHits.map((hit, idx) => (
                  <li key={`${hit.kind}-${hit.id}-${idx}`} className="storage-hit-item">
                    <div className="storage-hit-head">
                      <span className="storage-hit-kind">{hit.kind === "chat" ? "CHAT" : "NOTA"}</span>
                      <strong className="storage-hit-title">{hit.title}</strong>
                      <span className="storage-hit-date">{hit.date}</span>
                    </div>
                    <p className="storage-hit-snippet">{hit.snippet}</p>
                    {hit.kind === "chat" && (
                      <button
                        type="button"
                        className="small-btn"
                        onClick={async () => {
                          await onOpenSavedChat(hit.id);
                          onClose();
                        }}
                      >
                        Apri chat
                      </button>
                    )}
                  </li>
                ))
              )}
            </ul>
          )}
        </section>

        {/* 4. Esporta Backup Cifrato (.atlasbak) */}
        <section className="storage-section">
          <div className="storage-section-title">ESPORTA BACKUP CIFRATO (.atlasbak)</div>
          <div className="settings-input-row">
            <input
              type={showExportPass ? "text" : "password"}
              value={exportPass}
              onChange={(e) => {
                const v = e.target.value;
                setExportPass(v);
                if (v.trim().length < 8) setIncludeKeys(false);
              }}
              placeholder="Passphrase cifratura (min 8 caratteri, opzionale)"
              autoComplete="new-password"
            />
            <button
              type="button"
              className={`small-btn key-toggle-btn${showExportPass ? " active" : ""}`}
              onClick={() => setShowExportPass((v) => !v)}
              title="Mostra o nascondi passphrase"
            >
              {showExportPass ? "Nascondi" : "Mostra"}
            </button>
          </div>
          <div className="storage-row-between">
            <label className="storage-check-label">
              <input
                type="checkbox"
                checked={canIncludeKeys && includeKeys}
                disabled={!canIncludeKeys}
                onChange={(e) => setIncludeKeys(e.target.checked)}
              />
              <span>Includi chiavi API (richiede passphrase ≥ 8 caratteri)</span>
            </label>
            <button type="button" className="ctrl-btn primary" disabled={exporting} onClick={handleExport}>
              {exporting ? "Esporto..." : "Esporta .atlasbak"}
            </button>
          </div>
        </section>

        {/* 5. Ripristina Backup (.atlasbak) */}
        <section className="storage-section">
          <div className="storage-section-title">RIPRISTINA BACKUP (.atlasbak)</div>
          <div className="storage-import-grid">
            <label className="small-btn storage-file-btn">
              <span>{importFileName ? `File: ${importFileName}` : "Scegli file .atlasbak"}</span>
              <input type="file" accept=".atlasbak,.json" onChange={handleFileChange} hidden />
            </label>
            <input
              type="password"
              value={importPass}
              onChange={(e) => setImportPass(e.target.value)}
              placeholder="Passphrase backup (se cifrato)"
              autoComplete="new-password"
            />
          </div>
          <div className="storage-row-between">
            <select
              value={importMode}
              onChange={(e) => setImportMode(e.target.value === "replace" ? "replace" : "merge")}
              aria-label="Modalità importazione backup"
            >
              <option value="merge">Unisci ai dati attuali</option>
              <option value="replace">Sostituisci tutto (tranne chiavi se assenti)</option>
            </select>
            <button
              type="button"
              className="ctrl-btn"
              disabled={importing || !importContent.trim()}
              onClick={handleImport}
            >
              {importing ? "Ripristino..." : "Ripristina"}
            </button>
          </div>
        </section>

        {feedbackKind !== "none" && feedbackMsg && (
          <div
            className={`settings-status${feedbackKind === "ok" ? " ok" : feedbackKind === "err" ? " err" : ""}`}
            aria-live="polite"
          >
            {feedbackMsg}
          </div>
        )}
      </div>
    </DraggableModal>
  );
}
