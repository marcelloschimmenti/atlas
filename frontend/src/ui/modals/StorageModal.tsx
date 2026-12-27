/**
 * ATLAS HUD Modal — Memoria SQLite, Ricerca FTS5, Cloud Sync E2EE & Backup `.atlasbak`
 *
 * Ruolo del file:
 *   Centralizza la gestione della persistenza locale e della continuità
 *   cross-device di ATLAS in cinque aree integrate:
 *     1. Stato del database SQLite (`atlas.db`), versione schema e backend del
 *        Vault cifrato (`vault.enc`);
 *     2. Accesso SSO OAuth (PKCE browser o Device Code per TV) e sync E2EE con
 *        Google Drive e Microsoft OneDrive, passphrase salvata nel Vault locale,
 *        scheduler automatico (intervallo, ora backup giornaliero, pausa batteria
 *        scarica, esecuzione background) e configurazione OAuth BYO avanzata;
 *     3. Ricerca full-text istantanea (FTS5) tra appunti e chat salvate;
 *     4. Esportazione di backup locali `.atlasbak` (opzionalmente cifrati con
 *        passphrase >= 8 caratteri e inclusione facoltativa delle chiavi API);
 *     5. Ripristino `.atlasbak` in modalità unione (`merge`) o sostituzione (`replace`).
 *
 * Architettura e flusso dati:
 *   - All'apertura carica in parallelo `getStorageStatus()`, `getCloudSyncStatus()`
 *     e `getContinuityState()`.
 *   - Quando un flusso OAuth è in corso (`auth_in_progress === true`) attiva un
 *     polling ogni 1500 ms integrato dai listener `focus` e `visibilitychange`
 *     per rilevare tempestivamente il ritorno dal browser esterno.
 *   - Dopo ripristini o sync di pull/bidirezionali invoca `onRestored(keysImported)`
 *     per aggiornare lo stato globale dell'HUD (modelli, chiavi, chat).
 *
 * Vincoli di sicurezza:
 *   - Passphrase E2EE e Client ID/Secret OAuth vengono custoditi solo nel Vault
 *     cifrato locale del backend (AES-256-GCM), mai esposti in `localStorage`.
 *   - Le chiavi API possono essere incluse nei backup o nel sync cloud solo se
 *     protette da una passphrase di almeno 8 caratteri (presente o nel Vault).
 *   - Il download locale `.atlasbak` usa `Blob` + `URL.createObjectURL` con
 *     revoca ritardata per evitare leak di memoria nel renderer.
 */

import { useCallback, useEffect, useRef, useState, type ChangeEvent, type FormEvent } from "react";
import { getTransport } from "../../core/transport";
import type {
  CloudProviderId,
  CloudSyncStatus,
  ContinuityState,
  MemorySearchHit,
  StorageStatus,
} from "../../core/types";
import { DraggableModal } from "../components/DraggableModal";
import { WebDavBackupCard } from "../components/ExtraIntegrationCards";
import { IconDatabase, IconGoogle, IconMicrosoft } from "../icons";

// ============================================================================
// 1. Tipi Props & Helper Pure (Download / Errori)
// ============================================================================

/**
 * Proprietà accettate dal componente `StorageModal`.
 *
 * @property isOpen - Controlla visibilità della modale e refresh dello stato.
 * @property onClose - Callback invocata per chiudere la modale.
 * @property onOpenSavedChat - Apre direttamente una conversazione individuata
 *   tramite ricerca FTS5.
 * @property onRestored - Callback asincrona invocata dopo importazione locale o
 *   sync cloud in ingresso; riceve il numero di chiavi API importate.
 * @property onContinuityChanged - Callback opzionale notificata quando cambiano
 *   passphrase salvata o parametri dello scheduler di continuità cross-device.
 */
export interface StorageModalProps {
  isOpen: boolean;
  onClose: () => void;
  onOpenSavedChat: (chatId: string) => Promise<void> | void;
  onRestored: (keysImported: number) => Promise<void> | void;
  onContinuityChanged?: () => void;
}

/**
 * Avvia il download lato client di un file testuale/JSON generando un `Blob`
 * temporaneo e simulando il clic su un ancora nascosta.
 *
 * Effetti collaterali:
 *   Manipola temporaneamente `document.body` e crea/revoca un Object URL dopo
 *   1000 ms per garantire che il browser/WebView completi l'avvio del salvataggio.
 *
 * @param filename - Nome file suggerito per il salvataggio (es. `atlas_backup.atlasbak`).
 * @param content - Contenuto serializzato (JSON in chiaro o envelope cifrato).
 */
function triggerFileDownload(filename: string, content: string): void {
  const blob = new Blob([content], { type: "application/json;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  document.body.removeChild(a);
  // Revoca differita per non invalidare l'URL prima che il download parta
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

/** Chiave `localStorage` per le preferenze del backup automatico locale / NAS (Fase 28). */
const LOCAL_AUTO_BACKUP_KEY = "atlas_local_auto_backup_v1";

/** Intervalli supportati per il promemoria/esportazione automatica locale `.atlasbak`. */
type LocalAutoBackupInterval = "off" | "daily" | "weekly";

/** Preferenze persistenti lato client per l'esportazione locale / NAS periodica. */
interface LocalAutoBackupPrefs {
  /** Frequenza desiderata: disattivato, giornaliero o settimanale. */
  interval: LocalAutoBackupInterval;
  /** Nome della cartella/NAS selezionata tramite File System Access API (se supportata). */
  folderName: string;
  /** Timestamp ISO-8601 dell'ultimo backup locale completato (manuale o automatico). */
  lastBackupAt: string | null;
}

/** Riferimento tipizzato minimale per l'API browser File System Access (`showDirectoryPicker`). */
interface DirectoryHandleLike {
  name: string;
  getFileHandle: (
    name: string,
    opts?: { create?: boolean },
  ) => Promise<{
    createWritable: () => Promise<{
      write: (data: string) => Promise<void>;
      close: () => Promise<void>;
    }>;
  }>;
}

/**
 * Legge in modo sicuro le preferenze del backup locale automatico da `localStorage`.
 * Restituisce i valori predefiniti (`off`, nessuna cartella, nessun backup) in caso
 * di assenza o JSON danneggiato.
 *
 * @returns Oggetto `LocalAutoBackupPrefs` validato.
 */
function loadLocalAutoBackupPrefs(): LocalAutoBackupPrefs {
  try {
    const raw = window.localStorage.getItem(LOCAL_AUTO_BACKUP_KEY);
    if (!raw) return { interval: "off", folderName: "", lastBackupAt: null };
    const parsed = JSON.parse(raw) as Partial<LocalAutoBackupPrefs>;
    const interval: LocalAutoBackupInterval =
      parsed.interval === "daily" || parsed.interval === "weekly" ? parsed.interval : "off";
    return {
      interval,
      folderName: typeof parsed.folderName === "string" ? parsed.folderName : "",
      lastBackupAt: typeof parsed.lastBackupAt === "string" ? parsed.lastBackupAt : null,
    };
  } catch {
    return { interval: "off", folderName: "", lastBackupAt: null };
  }
}

/**
 * Persiste in `localStorage` la configurazione e il timestamp dell'ultimo backup
 * locale / NAS senza propagare eccezioni in caso di storage bloccato.
 *
 * @param prefs Preferenze aggiornate da salvare.
 */
function saveLocalAutoBackupPrefs(prefs: LocalAutoBackupPrefs): void {
  try {
    window.localStorage.setItem(LOCAL_AUTO_BACKUP_KEY, JSON.stringify(prefs));
  } catch {
    // Ignora errori di quota o storage non disponibile.
  }
}

/**
 * Verifica se il backup locale periodico è scaduto rispetto all'intervallo scelto.
 *
 * @param prefs Preferenze attuali contenenti `interval` e `lastBackupAt`.
 * @returns `true` quando occorre eseguire un nuovo backup automatico locale.
 */
function isLocalBackupDue(prefs: LocalAutoBackupPrefs): boolean {
  if (prefs.interval === "off") return false;
  if (!prefs.lastBackupAt) return true;
  const lastMs = new Date(prefs.lastBackupAt).getTime();
  if (Number.isNaN(lastMs)) return true;
  const intervalMs = prefs.interval === "weekly" ? 7 * 24 * 3600_000 : 24 * 3600_000;
  return Date.now() - lastMs >= intervalMs;
}

/**
 * Formatta un timestamp ISO-8601 nel formato italiano `DD/MM/YYYY HH:MM`.
 *
 * @param iso Timestamp ISO opzionale.
 * @returns Stringa leggibile oppure `"Mai eseguito"`.
 */
function formatLocalBackupTime(iso: string | null): string {
  if (!iso) return "Mai eseguito";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return d.toLocaleString("it-IT", {
    day: "2-digit",
    month: "2-digit",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

/**
 * Rileva se il runtime espone la File System Access API (`window.showDirectoryPicker`)
 * utile per salvare `.atlasbak` direttamente in una cartella locale o NAS montato.
 *
 * @returns `true` se `showDirectoryPicker` è disponibile come funzione.
 */
function supportsDirectoryPicker(): boolean {
  return (
    typeof window !== "undefined" &&
    typeof (window as unknown as { showDirectoryPicker?: unknown }).showDirectoryPicker === "function"
  );
}

/**
 * Estrae un messaggio d'errore leggibile da eccezioni eterogenee (stringhe,
 * istanze `Error` o oggetti IPC con proprietà `message`), evitando testi vuoti.
 *
 * @param err - Errore catturato nel blocco `catch`.
 * @param fallback - Messaggio di ripiego mostrato se `err` non contiene testo utile.
 * @returns Stringa pulita pronta per essere visualizzata nel banner di stato.
 */
function extractErrorMessage(err: unknown, fallback: string): string {
  if (typeof err === "string" && err.trim()) return err.trim();
  if (err instanceof Error && err.message.trim()) return err.message.trim();
  if (err && typeof err === "object" && "message" in err) {
    const msg = String((err as { message?: unknown }).message || "").trim();
    if (msg) return msg;
  }
  return fallback;
}

// ============================================================================
// 2. Componente StorageModal
// ============================================================================

/**
 * Renderizza la modale dedicata a stato SQLite/Vault, Cloud Sync E2EE
 * (Google Drive e Microsoft OneDrive), ricerca FTS5 e backup `.atlasbak`.
 *
 * Effetti collaterali:
 *   - Interroga stato storage, cloud e scheduler ad ogni apertura.
 *   - Esegue polling temporizzato durante i flussi OAuth attivi.
 *   - Consente operazioni persistenti sul Vault (passphrase, credenziali OAuth BYO),
 *     sul cloud remoto (push/pull/sync) e sul database locale (import/export).
 */
export function StorageModal({
  isOpen,
  onClose,
  onOpenSavedChat,
  onRestored,
  onContinuityChanged,
}: StorageModalProps) {
  // Stato sintetico di database SQLite e backend Vault
  const [status, setStatus] = useState<StorageStatus | null>(null);
  const [loadingStatus, setLoadingStatus] = useState(false);

  // Stato sezione Ricerca Full-Text FTS5 (`null` = nessuna ricerca eseguita)
  const [searchQuery, setSearchQuery] = useState("");
  const [searching, setSearching] = useState(false);
  const [searchHits, setSearchHits] = useState<MemorySearchHit[] | null>(null);

  // Stato sezione Export locale `.atlasbak`
  const [exportPass, setExportPass] = useState("");
  const [showExportPass, setShowExportPass] = useState(false);
  const [includeKeys, setIncludeKeys] = useState(false);
  const [exporting, setExporting] = useState(false);

  // Stato Backup automatico locale / NAS (Fase 28):
  // La handle directory resta solo in RAM per la sessione corrente (vincolo browser).
  const [localAutoPrefs, setLocalAutoPrefs] = useState<LocalAutoBackupPrefs>(() =>
    loadLocalAutoBackupPrefs(),
  );
  const localDirHandleRef = useRef<DirectoryHandleLike | null>(null);
  const [localAutoBusy, setLocalAutoBusy] = useState(false);
  const [localAutoMsg, setLocalAutoMsg] = useState("");

  // Stato sezione Import/Ripristino `.atlasbak`
  const [importFileName, setImportFileName] = useState("");
  const [importContent, setImportContent] = useState("");
  const [importPass, setImportPass] = useState("");
  const [importMode, setImportMode] = useState<"merge" | "replace">("merge");
  const [importing, setImporting] = useState(false);

  // Stato sezione Cloud Sync E2EE (Google Strada A / BYO + Microsoft OneDrive)
  const [cloudStatus, setCloudStatus] = useState<CloudSyncStatus | null>(null);
  const [oauthClientId, setOauthClientId] = useState("");
  const [oauthClientSecret, setOauthClientSecret] = useState("");
  const [msClientId, setMsClientId] = useState("");
  const [savingCloudConfig, setSavingCloudConfig] = useState(false);
  const [authStarting, setAuthStarting] = useState<CloudProviderId | null>(null);
  const [cloudPass, setCloudPass] = useState("");
  const [showCloudPass, setShowCloudPass] = useState(false);
  const [cloudIncludeKeys, setCloudIncludeKeys] = useState(false);
  const [savingCloudPass, setSavingCloudPass] = useState(false);
  const [continuity, setContinuity] = useState<ContinuityState | null>(null);
  const [savingAutoSync, setSavingAutoSync] = useState(false);
  // Traccia quale provider e quale azione (sync/push/pull) sono attualmente attivi
  const [syncingAction, setSyncingAction] = useState<{
    provider: CloudProviderId;
    action: "sync" | "push" | "pull";
  } | null>(null);
  const [codeCopied, setCodeCopied] = useState(false);
  const [advancedOpen, setAdvancedOpen] = useState(false);

  // Feedback separati per area cloud e area backup/ripristino locale
  const [cloudFeedbackMsg, setCloudFeedbackMsg] = useState("");
  const [cloudFeedbackKind, setCloudFeedbackKind] = useState<"none" | "info" | "ok" | "err">("none");
  const [feedbackMsg, setFeedbackMsg] = useState("");
  const [feedbackKind, setFeedbackKind] = useState<"none" | "info" | "ok" | "err">("none");

  /**
   * Aggiorna congiuntamente severità e testo del banner feedback cloud.
   */
  const setCloudFeedback = useCallback((kind: "none" | "info" | "ok" | "err", msg: string) => {
    setCloudFeedbackKind(kind);
    setCloudFeedbackMsg(msg);
  }, []);

  /**
   * Recupera dal backend metriche di storage (motore DB, Vault, conteggi record).
   */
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

  /**
   * Carica in parallelo stato OAuth/Cloud Sync e configurazione di continuità
   * automatica; se la passphrase è già custodita nel Vault, riallinea il toggle
   * `cloudIncludeKeys` al valore memorizzato.
   */
  const loadCloudStatus = useCallback(async () => {
    try {
      const [cst, cont] = await Promise.all([
        getTransport().getCloudSyncStatus(),
        getTransport().getContinuityState().catch(() => null),
      ]);
      setCloudStatus(cst);
      setContinuity(cont);
      if (cst.has_saved_passphrase) {
        setCloudIncludeKeys(Boolean(cst.saved_include_keys));
      }
    } catch {
      setCloudStatus(null);
      setContinuity(null);
    }
  }, []);

  // All'apertura azzera i feedback e i campi sensibili in chiaro, chiude la
  // sezione avanzata BYO e avvia il refresh dello stato locale e cloud.
  useEffect(() => {
    if (!isOpen) return;
    setCloudFeedback("none", "");
    setFeedbackMsg("");
    setFeedbackKind("none");
    setSearchHits(null);
    setShowExportPass(false);
    setShowCloudPass(false);
    setCodeCopied(false);
    setAdvancedOpen(false);
    loadStatus();
    loadCloudStatus();
  }, [isOpen, loadStatus, loadCloudStatus, setCloudFeedback]);

  // Polling attivo solo durante un accesso OAuth in corso: interroga lo stato
  // ogni 1500 ms e reagisce subito anche a `focus` / `visibilitychange` quando
  // l'utente torna dal browser esterno dopo aver completato il consenso.
  useEffect(() => {
    if (!isOpen || !cloudStatus?.auth_in_progress) return;
    const prevAuthProv = cloudStatus.auth_provider === "microsoft" ? "microsoft" : "google";
    const pollStatus = async () => {
      try {
        const next = await getTransport().getCloudSyncStatus();
        setCloudStatus(next);
        if (!next.auth_in_progress) {
          const isNowConnected =
            prevAuthProv === "microsoft" ? next.microsoft_connected : next.connected;
          const email = prevAuthProv === "microsoft" ? next.microsoft_email : next.google_email;
          const label = prevAuthProv === "microsoft" ? "Microsoft" : "Google";
          if (isNowConnected) {
            setCloudFeedback(
              "ok",
              `Account ${label} collegato: ${email || "connessione attiva"}.`,
            );
          } else if (next.auth_error) {
            setCloudFeedback("err", next.auth_error);
          }
        }
      } catch {
        // Ignora errori transienti durante il polling
      }
    };
    const timer = window.setInterval(() => {
      void pollStatus();
    }, 1500);
    const onResume = () => {
      if (document.visibilityState === "visible") {
        void pollStatus();
      }
    };
    window.addEventListener("focus", onResume);
    document.addEventListener("visibilitychange", onResume);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("focus", onResume);
      document.removeEventListener("visibilitychange", onResume);
    };
  }, [isOpen, cloudStatus?.auth_in_progress, cloudStatus?.auth_provider, setCloudFeedback]);

  // Vincolo crittografico UI: l'inclusione delle chiavi API nei backup o nel
  // sync cloud è abilitata esclusivamente in presenza di una passphrase >= 8 char
  // (digitata sul momento oppure già salvata nel Vault locale).
  const canIncludeKeys = exportPass.trim().length >= 8;
  const canCloudIncludeKeys =
    cloudPass.trim().length >= 8 || Boolean(cloudStatus?.has_saved_passphrase);

  /**
   * Esegue una ricerca full-text FTS5 su appunti e chat salvate (limite 20 hit).
   */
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

  /**
   * Genera e scarica localmente un file `.atlasbak` (JSON in chiaro oppure
   * cifrato se è impostata una passphrase di almeno 8 caratteri).
   */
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
      const nowIso = new Date().toISOString();
      setLocalAutoPrefs((prev) => {
        const next = { ...prev, lastBackupAt: nowIso };
        saveLocalAutoBackupPrefs(next);
        return next;
      });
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

  /**
   * Aggiorna la frequenza del backup automatico locale / NAS e la salva subito
   * in `localStorage` senza alterare la cartella o il timestamp precedente.
   *
   * @param nextInterval Nuovo intervallo (`"off"`, `"daily"` o `"weekly"`).
   */
  const handleLocalAutoIntervalChange = (nextInterval: LocalAutoBackupInterval) => {
    setLocalAutoPrefs((prev) => {
      const next = { ...prev, interval: nextInterval };
      saveLocalAutoBackupPrefs(next);
      return next;
    });
    setLocalAutoMsg(
      nextInterval === "off"
        ? "Backup automatico locale disattivato."
        : `Backup automatico locale impostato (${nextInterval === "weekly" ? "ogni settimana" : "ogni giorno"}).`,
    );
  };

  /**
   * Apre il selettore nativo di cartella (`showDirectoryPicker`) per indicare un
   * percorso locale, disco esterno o condivisione NAS montata sul sistema.
   * In assenza di supporto API mostra un avviso chiaro e mantiene attivo il fallback download.
   */
  const handlePickLocalBackupFolder = async () => {
    if (!supportsDirectoryPicker()) {
      setLocalAutoMsg("Selezione cartella diretta non supportata su questo runtime: verrà usato il download standard .atlasbak.");
      return;
    }
    try {
      const picker = (
        window as unknown as {
          showDirectoryPicker: (opts?: { mode?: string }) => Promise<DirectoryHandleLike>;
        }
      ).showDirectoryPicker;
      const handle = await picker({ mode: "readwrite" });
      localDirHandleRef.current = handle;
      setLocalAutoPrefs((prev) => {
        const next = { ...prev, folderName: handle.name };
        saveLocalAutoBackupPrefs(next);
        return next;
      });
      setLocalAutoMsg(`Cartella locale / NAS pronta per questa sessione: "${handle.name}".`);
    } catch (err) {
      // L'annullamento da parte dell'utente (AbortError) non è un errore critico.
      const msg = extractErrorMessage(err, "");
      if (msg && !/abort|cancel/i.test(msg)) {
        setLocalAutoMsg(`Impossibile selezionare la cartella: ${msg}`);
      }
    }
  };

  /**
   * Esporta immediatamente un backup `.atlasbak`: se una handle cartella/NAS è
   * disponibile nella sessione scrive direttamente il file su disco, altrimenti
   * ricade sul download standard nel browser/WebView.
   *
   * @param isAuto `true` se invocata automaticamente allo scadere dell'intervallo.
   */
  const runLocalAutoBackup = useCallback(
    async (isAuto: boolean) => {
      if (localAutoBusy) return;
      const pass = exportPass.trim();
      if (pass && pass.length < 8) {
        if (!isAuto) {
          setLocalAutoMsg("Per cifrare il backup locale usa una passphrase di almeno 8 caratteri.");
        }
        return;
      }
      setLocalAutoBusy(true);
      setLocalAutoMsg(isAuto ? "Esecuzione backup automatico locale..." : "Salvataggio backup locale / NAS...");
      try {
        const res = await getTransport().exportBackup(pass || null, pass.length >= 8 && includeKeys);
        const dirHandle = localDirHandleRef.current;
        let savedTarget = "download standard";
        if (dirHandle) {
          const fileHandle = await dirHandle.getFileHandle(res.filename, { create: true });
          const writable = await fileHandle.createWritable();
          await writable.write(res.content);
          await writable.close();
          savedTarget = `cartella "${dirHandle.name}"`;
        } else {
          // Fallback portabile compatibile con Mobile, Safari/WebView e sessioni riavviate.
          triggerFileDownload(res.filename, res.content);
        }
        const nowIso = new Date().toISOString();
        setLocalAutoPrefs((prev) => {
          const next = { ...prev, lastBackupAt: nowIso };
          saveLocalAutoBackupPrefs(next);
          return next;
        });
        setLocalAutoMsg(`Backup ${res.filename} salvato (${savedTarget}).`);
      } catch (err) {
        setLocalAutoMsg(extractErrorMessage(err, "Errore durante il backup locale automatico."));
      } finally {
        setLocalAutoBusy(false);
      }
    },
    [localAutoBusy, exportPass, includeKeys],
  );

  // Al controllo dell'apertura modale, se l'intervallo periodico è scaduto:
  // - con cartella/NAS già autorizzata nella sessione scrive subito il backup;
  // - altrimenti avvisa l'utente senza avviare download inattesi al caricamento.
  useEffect(() => {
    if (!isOpen || !isLocalBackupDue(localAutoPrefs)) return;
    if (localDirHandleRef.current) {
      void runLocalAutoBackup(true);
    } else {
      setLocalAutoMsg(
        `Backup locale periodico scaduto (ultimo: ${formatLocalBackupTime(localAutoPrefs.lastBackupAt)}). Premi "Esegui backup locale ora" per salvarlo.`,
      );
    }
  }, [isOpen, localAutoPrefs.interval, localAutoPrefs.lastBackupAt, runLocalAutoBackup]);

  /**
   * Legge in memoria il file `.atlasbak` / `.json` selezionato dall'utente
   * preparandolo per il ripristino.
   */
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

  /**
   * Esegue l'importazione/ripristino del file `.atlasbak` in modalità unione
   * (`merge`) o sostituzione (`replace`), aggiornando statistiche e stato padre.
   */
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
        `Ripristino completato (${res.mode === "replace" ? "sostituzione" : "unione"}): ${res.facts_imported} appunti, ${res.chats_imported} chat, ${res.keys_imported} chiavi.`,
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

  /**
   * Salva nel Vault cifrato un Client ID (e per Google opzionalmente il Client
   * Secret) personalizzato in modalità BYO per sbloccare scope extra (es. Gmail).
   */
  const handleSaveCloudConfig = async (e: FormEvent, provider: CloudProviderId) => {
    e.preventDefault();
    if (savingCloudConfig) return;
    const cid = (provider === "microsoft" ? msClientId : oauthClientId).trim();
    const label = provider === "microsoft" ? "Microsoft" : "Google";
    if (!cid) {
      setCloudFeedback("err", `Inserisci il Client ID ${label}.`);
      return;
    }
    setSavingCloudConfig(true);
    setCloudFeedback("info", `Salvataggio configurazione ${label} OAuth nel Vault...`);
    try {
      const next = await getTransport().configureCloudOAuth(
        provider,
        cid,
        provider === "google" && oauthClientSecret.trim() ? oauthClientSecret.trim() : null,
      );
      setCloudStatus(next);
      if (provider === "microsoft") {
        setMsClientId("");
      } else {
        setOauthClientId("");
        setOauthClientSecret("");
      }
      setCloudFeedback("ok", `Client ID ${label} salvato nel Vault cifrato.`);
    } catch (err) {
      setCloudFeedback("err", extractErrorMessage(err, `Errore configurazione ${label} OAuth.`));
    } finally {
      setSavingCloudConfig(false);
    }
  };

  /**
   * Rimuove la configurazione OAuth BYO ripristinando il Client ID predefinito
   * integrato nella build ufficiale di ATLAS.
   */
  const handleResetBuiltinClient = async (provider: CloudProviderId) => {
    if (savingCloudConfig) return;
    const label = provider === "microsoft" ? "Microsoft" : "Google";
    setSavingCloudConfig(true);
    setCloudFeedback("info", `Ripristino Client ID predefinito ${label}...`);
    try {
      const next = await getTransport().configureCloudOAuth(provider, "", null);
      setCloudStatus(next);
      setCloudFeedback("ok", `Ripristinato Client ID ATLAS predefinito per ${label}.`);
    } catch (err) {
      setCloudFeedback("err", extractErrorMessage(err, "Errore ripristino OAuth."));
    } finally {
      setSavingCloudConfig(false);
    }
  };

  /**
   * Avvia il login OAuth per Google o Microsoft in modalità PKCE (browser
   * locale) oppure Device Flow (codice numerico ideale per TV/dispositivi senza
   * browser comodo). Se nella build locale manca il Client ID predefinito,
   * espande automaticamente il pannello di configurazione OAuth avanzata.
   */
  const handleStartCloudAuth = async (provider: CloudProviderId, flow: "pkce" | "device") => {
    if (authStarting) return;
    const label = provider === "microsoft" ? "Microsoft" : "Google";
    const isConfigured =
      provider === "microsoft"
        ? Boolean(cloudStatus?.microsoft_configured)
        : Boolean(cloudStatus?.configured);
    if (!isConfigured) {
      setAdvancedOpen(true);
      setCloudFeedback(
        "info",
        `Client ID ${label} predefinito non presente in questa build locale: inseriscilo qui sotto in Configurazione OAuth avanzata.`,
      );
      return;
    }

    setAuthStarting(provider);
    setCodeCopied(false);
    setCloudFeedback(
      "info",
      flow === "device"
        ? `Generazione codice dispositivo ${label}...`
        : `Avvio accesso ${label} nel browser...`,
    );
    try {
      const res = await getTransport().startCloudAuth(provider, flow);
      await loadCloudStatus();
      const targetUrl = res.auth_url || res.verification_url;
      if (flow === "pkce" && targetUrl) {
        await getTransport().openExternalUrl?.(targetUrl);
        setCloudFeedback("info", `Completa il login ${label} nella scheda del browser appena aperta.`);
      } else if (res.user_code) {
        setCloudFeedback("info", `Inserisci il codice ${res.user_code} su ${res.verification_url}.`);
      }
    } catch (err) {
      setCloudFeedback("err", extractErrorMessage(err, `Errore avvio ${label} OAuth.`));
    } finally {
      setAuthStarting(null);
    }
  };

  /**
   * Annulla il flusso di autenticazione OAuth attualmente in attesa.
   */
  const handleCancelCloudAuth = async () => {
    try {
      await getTransport().cancelCloudAuth();
      await loadCloudStatus();
      setCloudFeedback("info", "Autenticazione cloud annullata.");
    } catch {
      // ignore
    }
  };

  /**
   * Revoca localmente i token salvati scollegando l'account cloud dal dispositivo.
   */
  const handleDisconnectCloud = async (provider: CloudProviderId) => {
    const label = provider === "microsoft" ? "Microsoft" : "Google";
    try {
      const next = await getTransport().disconnectCloud(provider);
      setCloudStatus(next);
      setCloudFeedback("ok", `Account ${label} scollegato da questo dispositivo.`);
    } catch (err) {
      setCloudFeedback("err", extractErrorMessage(err, "Errore durante la disconnessione."));
    }
  };

  /**
   * Copia negli appunti il codice dispositivo del flusso Device OAuth mostrando
   * una conferma temporanea di 2 secondi.
   */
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

  /**
   * Salva la passphrase E2EE (minimo 8 caratteri) nel solo Vault cifrato
   * locale per abilitare auto-sync e continuità cross-device senza ridigitarla.
   */
  const handleSaveCloudPassphrase = async () => {
    if (savingCloudPass) return;
    const pass = cloudPass.trim();
    if (pass.length < 8) {
      setCloudFeedback("err", "La passphrase E2EE da salvare deve avere almeno 8 caratteri.");
      return;
    }
    setSavingCloudPass(true);
    setCloudFeedback("info", "Salvataggio passphrase E2EE nel Vault locale...");
    try {
      const next = await getTransport().saveCloudPassphrase(pass, cloudIncludeKeys);
      setCloudStatus(next);
      setCloudPass("");
      setShowCloudPass(false);
      await loadCloudStatus();
      onContinuityChanged?.();
      setCloudFeedback("ok", "Passphrase E2EE salvata nel Vault cifrato locale.");
    } catch (err) {
      setCloudFeedback("err", extractErrorMessage(err, "Errore salvataggio passphrase."));
    } finally {
      setSavingCloudPass(false);
    }
  };

  /**
   * Aggiorna lo stato del toggle `cloudIncludeKeys` e, se una passphrase E2EE è
   * già custodita nel Vault locale, persiste subito la scelta tramite
   * `setCloudIncludeKeys` così che resti attiva anche dopo la chiusura della
   * modale e durante i cicli di auto-sync cross-device.
   *
   * Effetti collaterali:
   *   - Aggiorna immediatamente lo stato locale ottimistico e, in caso di errore
   *     IPC/Vault, esegue rollback ripristinando il valore precedente.
   *   - Mostra un feedback esplicito di conferma o errore nel banner cloud.
   *
   * @param checked Nuovo stato del flag di inclusione segreti nel sync E2EE.
   */
  const handleToggleCloudIncludeKeys = async (checked: boolean) => {
    setCloudIncludeKeys(checked);
    if (!cloudStatus?.has_saved_passphrase) return;
    try {
      const next = await getTransport().setCloudIncludeKeys(checked);
      setCloudStatus(next);
      setCloudFeedback(
        "ok",
        checked
          ? "Sincronizzazione cifrata di chiavi API, PAT, Client ID/Secret e token domotica attivata."
          : "Sincronizzazione automatica dei segreti disattivata.",
      );
    } catch (err) {
      setCloudIncludeKeys(!checked);
      setCloudFeedback(
        "err",
        extractErrorMessage(err, "Errore salvataggio preferenza inclusione chiavi."),
      );
    }
  };

  /**
   * Rimuove la passphrase E2EE memorizzata nel Vault locale e disattiva
   * l'inclusione automatica delle chiavi API nel sync cloud.
   */
  const handleForgetCloudPassphrase = async () => {
    if (savingCloudPass) return;
    setSavingCloudPass(true);
    setCloudFeedback("info", "Rimozione passphrase dal Vault locale...");
    try {
      const next = await getTransport().saveCloudPassphrase(null, false);
      setCloudStatus(next);
      setCloudPass("");
      setCloudIncludeKeys(false);
      await loadCloudStatus();
      onContinuityChanged?.();
      setCloudFeedback("ok", "Passphrase E2EE rimossa dal Vault locale.");
    } catch (err) {
      setCloudFeedback("err", extractErrorMessage(err, "Errore rimozione passphrase."));
    } finally {
      setSavingCloudPass(false);
    }
  };

  /**
   * Aggiorna lo scheduler di continuità automatica cross-device (abilitazione,
   * provider preferito, intervallo in minuti, ora backup giornaliero, pausa con
   * batteria scarica ed esecuzione in background / System Tray).
   */
  const handleAutoSyncChange = async (
    enabled: boolean,
    providerOverride?: string,
    options?: {
      interval_minutes?: number;
      pause_on_low_battery?: boolean;
      allow_background?: boolean;
      daily_backup_hour?: number | null;
    },
  ) => {
    if (savingAutoSync) return;
    setSavingAutoSync(true);
    try {
      const next = await getTransport().configureAutoSync(
        enabled,
        providerOverride ?? continuity?.auto_sync_provider ?? cloudStatus?.auto_sync_provider ?? "auto",
        options,
      );
      setContinuity(next);
      await loadCloudStatus();
      onContinuityChanged?.();
      setCloudFeedback(
        "ok",
        enabled
          ? "Continuità automatica cross-device E2EE attivata."
          : "Continuità automatica cross-device disattivata.",
      );
    } catch (err) {
      setCloudFeedback("err", extractErrorMessage(err, "Errore configurazione auto-sync."));
    } finally {
      setSavingAutoSync(false);
    }
  };

  /**
   * Esegue una sincronizzazione manuale (`sync` bidirezionale, `push` solo
   * caricamento, `pull` solo scaricamento) verso Google Drive o OneDrive.
   * Per operazioni diverse da `push` invoca anche `onRestored` per propagare
   * all'HUD eventuali nuove chat/appunti/chiavi ricevuti dal cloud.
   */
  const handleCloudSync = async (
    provider: CloudProviderId,
    action: "sync" | "push" | "pull",
  ) => {
    if (syncingAction) return;
    const cloudLabel = provider === "microsoft" ? "OneDrive" : "Google Drive";
    const pass = cloudPass.trim();
    const hasVaultOrInputPass = pass.length >= 8 || Boolean(cloudStatus?.has_saved_passphrase);
    if (cloudIncludeKeys && !hasVaultOrInputPass) {
      setCloudFeedback("err", "Per sincronizzare le chiavi API inserisci una passphrase E2EE di almeno 8 caratteri.");
      return;
    }
    if (pass && pass.length < 8) {
      setCloudFeedback("err", "La passphrase E2EE deve contenere almeno 8 caratteri (o rimanere vuota).");
      return;
    }

    setSyncingAction({ provider, action });
    setCloudFeedback(
      "info",
      action === "push"
        ? `Caricamento snapshot cifrato su ${cloudLabel}...`
        : action === "pull"
          ? `Scaricamento snapshot da ${cloudLabel}...`
          : `Sincronizzazione bidirezionale con ${cloudLabel}...`,
    );

    try {
      const res = await getTransport().syncCloud(
        provider,
        action,
        pass || null,
        canCloudIncludeKeys && cloudIncludeKeys,
      );
      await loadStatus();
      await loadCloudStatus();
      if (action !== "push") {
        await onRestored(res.keys_imported);
      }
      setCloudFeedback("ok", res.message);
    } catch (err) {
      setCloudFeedback("err", extractErrorMessage(err, `Errore sincronizzazione ${cloudLabel}.`));
    } finally {
      setSyncingAction(null);
    }
  };

  const anyCloudConnected = Boolean(cloudStatus?.connected || cloudStatus?.microsoft_connected);
  const authProviderLabel = cloudStatus?.auth_provider === "microsoft" ? "Microsoft" : "Google";

  return (
    <DraggableModal
      id="storage-modal"
      isOpen={isOpen}
      onClose={onClose}
      cardClassName="storage-modal-card"
      title={
        <span className="card-title-ico">
          <IconDatabase />
          BACKUP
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
                  {`${status.facts_count} appunti · ${status.saved_chats_count} chat · ${status.protected_keys_count} chiavi`}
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

        {/* 2. Account SSO & Sincronizzazione Cloud E2EE (Google + Microsoft) */}
        <section className="storage-section cloud-sync-section">
          <div className="cloud-sync-header">
            <div className="storage-section-title">ACCOUNT &amp; SINCRONIZZAZIONE CLOUD (E2EE)</div>
            <span
              className={`cloud-status-pill${
                anyCloudConnected
                  ? " connected"
                  : cloudStatus?.auth_in_progress
                    ? " pending"
                    : ""
              }`}
            >
              {cloudStatus?.auth_in_progress
                ? `Accesso ${authProviderLabel}...`
                : cloudStatus?.connected && cloudStatus?.microsoft_connected
                  ? "Google + Microsoft attivi"
                  : cloudStatus?.connected
                    ? `Google: ${cloudStatus.google_email || "Connesso"}`
                    : cloudStatus?.microsoft_connected
                      ? `Microsoft: ${cloudStatus.microsoft_email || "Connesso"}`
                      : "Non collegato"}
            </span>
          </div>

          <div className="cloud-providers-grid">
            {/* Card Google SSO */}
            <div className={`cloud-provider-card${cloudStatus?.connected ? " is-connected" : ""}`}>
              <div className="cloud-provider-head">
                <div className="cloud-provider-id">
                  <IconGoogle className="cloud-provider-ico" />
                  <div>
                    <strong>Google</strong>
                    <span className="cloud-provider-caps">
                      Drive E2EE · Calendar · Tasks{cloudStatus?.google_gmail_enabled ? " · Gmail" : ""}
                    </span>
                  </div>
                </div>
                {cloudStatus?.connected ? (
                  <button
                    type="button"
                    className="small-btn"
                    onClick={() => handleDisconnectCloud("google")}
                  >
                    Disconnetti
                  </button>
                ) : null}
              </div>

              {cloudStatus?.connected ? (
                <div className="cloud-provider-body">
                  <div className="storage-muted">
                    {cloudStatus.google_email || "Account Google collegato"}
                    {cloudStatus.last_sync_at ? ` · Sync ${cloudStatus.last_sync_at}` : ""}
                  </div>
                  {cloudStatus.last_sync_summary && (
                    <div className="cloud-sync-summary">{cloudStatus.last_sync_summary}</div>
                  )}
                  <div className="cloud-sync-actions">
                    <button
                      type="button"
                      className="small-btn primary-mini"
                      disabled={syncingAction !== null}
                      onClick={() => handleCloudSync("google", "sync")}
                    >
                      {syncingAction?.provider === "google" && syncingAction.action === "sync"
                        ? "Sincronizzo..."
                        : "Sincronizza"}
                    </button>
                    <button
                      type="button"
                      className="small-btn"
                      disabled={syncingAction !== null}
                      onClick={() => handleCloudSync("google", "push")}
                    >
                      Carica
                    </button>
                    <button
                      type="button"
                      className="small-btn"
                      disabled={syncingAction !== null}
                      onClick={() => handleCloudSync("google", "pull")}
                    >
                      Scarica
                    </button>
                  </div>
                </div>
              ) : (
                <div className="cloud-provider-actions">
                  <button
                    type="button"
                    className="cloud-sso-btn cloud-sso-btn--google"
                    disabled={Boolean(authStarting || cloudStatus?.auth_in_progress)}
                    onClick={() => handleStartCloudAuth("google", "pkce")}
                  >
                    <IconGoogle className="cloud-sso-ico" />
                    <span>
                      {authStarting === "google" ? "Apertura browser..." : "Accedi con Google"}
                    </span>
                  </button>
                  <button
                    type="button"
                    className="small-btn cloud-tv-btn"
                    disabled={Boolean(authStarting || cloudStatus?.auth_in_progress)}
                    onClick={() => handleStartCloudAuth("google", "device")}
                    title="Collegamento tramite codice su TV o dispositivo secondario"
                  >
                    Codice TV
                  </button>
                </div>
              )}
            </div>

            {/* Card Microsoft SSO */}
            <div className={`cloud-provider-card${cloudStatus?.microsoft_connected ? " is-connected" : ""}`}>
              <div className="cloud-provider-head">
                <div className="cloud-provider-id">
                  <IconMicrosoft className="cloud-provider-ico" />
                  <div>
                    <strong>Microsoft</strong>
                    <span className="cloud-provider-caps">
                      OneDrive E2EE · Calendario · To Do · Outlook
                    </span>
                  </div>
                </div>
                {cloudStatus?.microsoft_connected ? (
                  <button
                    type="button"
                    className="small-btn"
                    onClick={() => handleDisconnectCloud("microsoft")}
                  >
                    Disconnetti
                  </button>
                ) : null}
              </div>

              {cloudStatus?.microsoft_connected ? (
                <div className="cloud-provider-body">
                  <div className="storage-muted">
                    {cloudStatus.microsoft_email || "Account Microsoft collegato"}
                    {cloudStatus.microsoft_last_sync_at
                      ? ` · Sync ${cloudStatus.microsoft_last_sync_at}`
                      : ""}
                  </div>
                  {cloudStatus.microsoft_last_sync_summary && (
                    <div className="cloud-sync-summary">{cloudStatus.microsoft_last_sync_summary}</div>
                  )}
                  <div className="cloud-sync-actions">
                    <button
                      type="button"
                      className="small-btn primary-mini"
                      disabled={syncingAction !== null}
                      onClick={() => handleCloudSync("microsoft", "sync")}
                    >
                      {syncingAction?.provider === "microsoft" && syncingAction.action === "sync"
                        ? "Sincronizzo..."
                        : "Sincronizza"}
                    </button>
                    <button
                      type="button"
                      className="small-btn"
                      disabled={syncingAction !== null}
                      onClick={() => handleCloudSync("microsoft", "push")}
                    >
                      Carica
                    </button>
                    <button
                      type="button"
                      className="small-btn"
                      disabled={syncingAction !== null}
                      onClick={() => handleCloudSync("microsoft", "pull")}
                    >
                      Scarica
                    </button>
                  </div>
                </div>
              ) : (
                <div className="cloud-provider-actions">
                  <button
                    type="button"
                    className="cloud-sso-btn cloud-sso-btn--microsoft"
                    disabled={Boolean(authStarting || cloudStatus?.auth_in_progress)}
                    onClick={() => handleStartCloudAuth("microsoft", "pkce")}
                  >
                    <IconMicrosoft className="cloud-sso-ico" />
                    <span>
                      {authStarting === "microsoft"
                        ? "Apertura browser..."
                        : "Accedi con Microsoft"}
                    </span>
                  </button>
                  <button
                    type="button"
                    className="small-btn cloud-tv-btn"
                    disabled={Boolean(authStarting || cloudStatus?.auth_in_progress)}
                    onClick={() => handleStartCloudAuth("microsoft", "device")}
                    title="Collegamento tramite codice su TV o dispositivo secondario"
                  >
                    Codice TV
                  </button>
                </div>
              )}
            </div>
          </div>

          {cloudFeedbackKind !== "none" && cloudFeedbackMsg && (
            <div
              className={`settings-status${cloudFeedbackKind === "ok" ? " ok" : cloudFeedbackKind === "err" ? " err" : ""}`}
              aria-live="polite"
            >
              {cloudFeedbackMsg}
            </div>
          )}

          {/* Box transitorio di stato mostrato solo durante l'autenticazione OAuth attiva */}
          {cloudStatus?.auth_in_progress && (
            <div className="cloud-auth-box">
              <div className="cloud-auth-row">
                <span>
                  {cloudStatus.auth_flow === "device"
                    ? `Inserisci il codice dispositivo su ${authProviderLabel}:`
                    : `Completa l'accesso ${authProviderLabel} nel browser:`}
                </span>
                <div className="cloud-auth-actions">
                  {cloudStatus.verification_url && (
                    <button
                      type="button"
                      className="small-btn"
                      onClick={() => getTransport().openExternalUrl?.(cloudStatus.verification_url)}
                    >
                      Apri pagina {authProviderLabel}
                    </button>
                  )}
                  <button type="button" className="small-btn" onClick={handleCancelCloudAuth}>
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
          )}

          {/* Pannello Vault passphrase E2EE, scheduler auto-sync e storico recenti */}
          {anyCloudConnected && (
            <div className="cloud-connected-panel">
              {cloudStatus?.has_saved_passphrase && (
                <div className="cloud-pass-saved-row">
                  <span className="storage-muted">
                    Passphrase E2EE salvata nel Vault cifrato locale.
                  </span>
                  <button
                    type="button"
                    className="small-btn"
                    disabled={savingCloudPass}
                    onClick={handleForgetCloudPassphrase}
                  >
                    {savingCloudPass ? "..." : "Dimentica"}
                  </button>
                </div>
              )}
              <div className="settings-input-row">
                <input
                  type={showCloudPass ? "text" : "password"}
                  value={cloudPass}
                  onChange={(e) => {
                    const v = e.target.value;
                    setCloudPass(v);
                    if (v.trim().length < 8 && !cloudStatus?.has_saved_passphrase) {
                      setCloudIncludeKeys(false);
                    }
                  }}
                  placeholder={
                    cloudStatus?.has_saved_passphrase
                      ? "Passphrase nel Vault (lascia vuoto per usarla o scrivi per sostituire)"
                      : "Passphrase E2EE per sync cloud (min 8 caratteri per chiavi API)"
                  }
                  autoComplete="new-password"
                />
                <button
                  type="button"
                  className={`small-btn key-toggle-btn${showCloudPass ? " active" : ""}`}
                  onClick={() => setShowCloudPass((v) => !v)}
                >
                  {showCloudPass ? "Nascondi" : "Mostra"}
                </button>
                {cloudPass.trim().length >= 8 && (
                  <button
                    type="button"
                    className="small-btn primary-mini"
                    disabled={savingCloudPass}
                    onClick={handleSaveCloudPassphrase}
                    title="Custodisci la passphrase solo nel Vault cifrato di questo dispositivo"
                  >
                    {savingCloudPass ? "..." : "Salva"}
                  </button>
                )}
              </div>
              <label className="storage-check-label">
                <input
                  type="checkbox"
                  checked={canCloudIncludeKeys && cloudIncludeKeys}
                  disabled={!canCloudIncludeKeys}
                  onChange={(e) => void handleToggleCloudIncludeKeys(e.target.checked)}
                />
                <span>Sincronizza anche chiavi API, PAT, Client ID/Secret e token domotica cifrati (passphrase ≥ 8 caratteri)</span>
              </label>

              <div className="cloud-autosync-box">
                <div className="cloud-autosync-row">
                  <label className="storage-check-label">
                    <input
                      type="checkbox"
                      checked={Boolean(
                        continuity?.auto_sync_enabled ?? cloudStatus?.auto_sync_enabled ?? true,
                      )}
                      disabled={savingAutoSync}
                      onChange={(e) => handleAutoSyncChange(e.target.checked)}
                    />
                    <span>Continuità automatica cross-device E2EE (chat + appunti + handoff)</span>
                  </label>
                  {cloudStatus?.connected && cloudStatus?.microsoft_connected && (
                    <select
                      className="workspace-provider-select"
                      aria-label="Provider auto-sync E2EE"
                      disabled={savingAutoSync}
                      value={continuity?.auto_sync_provider ?? cloudStatus?.auto_sync_provider ?? "auto"}
                      onChange={(e) =>
                        handleAutoSyncChange(
                          Boolean(continuity?.auto_sync_enabled ?? cloudStatus?.auto_sync_enabled ?? true),
                          e.target.value,
                        )
                      }
                    >
                      <option value="auto">Automatico (tutti i connessi)</option>
                      <option value="google">Solo Google Drive</option>
                      <option value="microsoft">Solo OneDrive</option>
                      <option value="both">Google Drive + OneDrive</option>
                    </select>
                  )}
                </div>
                {/* Opzioni dettagliate dello scheduler visibili solo con passphrase nel Vault */}
                {cloudStatus?.has_saved_passphrase && (
                  <div className="sync-scheduler-grid">
                    <label className="proactive-select-field">
                      <span>Frequenza auto-sync</span>
                      <select
                        disabled={savingAutoSync}
                        value={continuity?.auto_sync_interval_minutes ?? 2}
                        onChange={(e) =>
                          void handleAutoSyncChange(
                            Boolean(continuity?.auto_sync_enabled ?? cloudStatus?.auto_sync_enabled),
                            undefined,
                            { interval_minutes: Number(e.target.value) },
                          )
                        }
                      >
                        <option value={0}>Solo manuale</option>
                        <option value={2}>Ogni 2 minuti</option>
                        <option value={5}>Ogni 5 minuti</option>
                        <option value={15}>Ogni 15 minuti</option>
                        <option value={30}>Ogni 30 minuti</option>
                        <option value={60}>Ogni ora</option>
                      </select>
                    </label>
                    <label className="proactive-select-field">
                      <span>Backup automatico giornaliero</span>
                      <select
                        disabled={savingAutoSync}
                        value={continuity?.auto_sync_daily_backup_hour ?? -1}
                        onChange={(e) =>
                          void handleAutoSyncChange(
                            Boolean(continuity?.auto_sync_enabled ?? cloudStatus?.auto_sync_enabled),
                            undefined,
                            { daily_backup_hour: Number(e.target.value) },
                          )
                        }
                      >
                        <option value={-1}>Disattivato</option>
                        <option value={8}>08:00</option>
                        <option value={12}>12:00</option>
                        <option value={18}>18:00</option>
                        <option value={21}>21:00</option>
                        <option value={23}>23:00</option>
                      </select>
                    </label>
                    <label className="storage-check-label">
                      <input
                        type="checkbox"
                        disabled={savingAutoSync}
                        checked={continuity?.auto_sync_pause_on_low_battery !== false}
                        onChange={(e) =>
                          void handleAutoSyncChange(
                            Boolean(continuity?.auto_sync_enabled ?? cloudStatus?.auto_sync_enabled),
                            undefined,
                            { pause_on_low_battery: e.target.checked },
                          )
                        }
                      />
                      Pausa con batteria scarica (&le; 20%)
                    </label>
                    <label className="storage-check-label">
                      <input
                        type="checkbox"
                        disabled={savingAutoSync}
                        checked={continuity?.auto_sync_allow_background !== false}
                        onChange={(e) =>
                          void handleAutoSyncChange(
                            Boolean(continuity?.auto_sync_enabled ?? cloudStatus?.auto_sync_enabled),
                            undefined,
                            { allow_background: e.target.checked },
                          )
                        }
                      />
                      Esegui anche in background / System Tray
                    </label>
                  </div>
                )}
                {!cloudStatus?.has_saved_passphrase ? (
                  <div className="storage-muted">
                    Salva la passphrase E2EE nel Vault locale con il tasto <strong>Salva</strong> qui sopra per abilitare la sincronizzazione automatica e il banner di handoff PC ↔ Smartphone.
                  </div>
                ) : (
                  <>
                    <div className="storage-muted">
                      Sessione: <code>{(continuity?.session_id || cloudStatus?.session_id || "").slice(0, 8)}</code>
                      {continuity?.last_auto_sync_at ? ` · Auto-sync ${continuity.last_auto_sync_at}` : " · Auto-sync pronto"}
                      {continuity?.last_auto_sync_error ? ` · Avviso: ${continuity.last_auto_sync_error}` : ""}
                    </div>
                    {(continuity?.sync_history?.length ?? 0) > 0 && (
                      <details className="sync-history-details">
                        <summary>Storico ultimi sync ({continuity?.sync_history?.length})</summary>
                        <ul className="sync-history-list">
                          {continuity?.sync_history?.map((item, idx) => (
                            <li
                              key={`${item.timestamp}-${idx}`}
                              className={`sync-history-row ${item.ok ? "is-ok" : "is-err"}`}
                            >
                              <span className="sync-history-time">{item.timestamp}</span>
                              <span className="sync-history-meta">
                                {item.provider} · {item.action}
                              </span>
                              <span className="sync-history-msg">{item.summary}</span>
                            </li>
                          ))}
                        </ul>
                      </details>
                    )}
                  </>
                )}
              </div>
            </div>
          )}

          {/* Sezione collassabile per configurazione OAuth BYO (Google / Microsoft) */}
          <details
            className="cloud-guide cloud-advanced-details"
            open={advancedOpen}
            onToggle={(e) => setAdvancedOpen((e.currentTarget as HTMLDetailsElement).open)}
          >
            <summary>Configurazione OAuth avanzata (Client ID personalizzato / Gmail API)</summary>
            <div className="cloud-advanced-body">
              <p className="storage-muted">
                L&apos;accesso 1-click Google usa i permessi standard gratuiti (Drive E2EE, Calendar, Tasks).
                Per sbloccare anche <strong>Gmail OAuth</strong> inserisci un Client ID personale Google Cloud
                oppure usa <strong>Microsoft Outlook</strong> 1-click già incluso.
              </p>

              <form className="cloud-config-form" onSubmit={(e) => handleSaveCloudConfig(e, "google")}>
                <div className="cloud-config-inputs">
                  <input
                    type="text"
                    value={oauthClientId}
                    onChange={(e) => setOauthClientId(e.target.value)}
                    placeholder={
                      cloudStatus?.google_using_custom_client
                        ? `Google BYO attivo (${cloudStatus.client_id_preview}) — sostituisci`
                        : cloudStatus?.configured
                          ? `Google predefinito (${cloudStatus.client_id_preview}) — opzionale BYO`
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
                        ? "Google Client Secret salvato (opzionale)"
                        : "Google Client Secret (per app Desktop)"
                    }
                    autoComplete="off"
                  />
                </div>
                <div className="cloud-auth-actions">
                  <button type="submit" className="small-btn" disabled={savingCloudConfig}>
                    Salva Google
                  </button>
                  {cloudStatus?.google_using_custom_client && cloudStatus?.google_builtin_available && (
                    <button
                      type="button"
                      className="small-btn"
                      disabled={savingCloudConfig}
                      onClick={() => handleResetBuiltinClient("google")}
                    >
                      Ripristina default ATLAS
                    </button>
                  )}
                </div>
              </form>

              <form className="cloud-config-form" onSubmit={(e) => handleSaveCloudConfig(e, "microsoft")}>
                <div className="cloud-config-inputs">
                  <input
                    type="text"
                    value={msClientId}
                    onChange={(e) => setMsClientId(e.target.value)}
                    placeholder={
                      cloudStatus?.microsoft_using_custom_client
                        ? `Microsoft BYO attivo (${cloudStatus.microsoft_client_id_preview}) — sostituisci`
                        : cloudStatus?.microsoft_configured
                          ? `Microsoft predefinito (${cloudStatus.microsoft_client_id_preview}) — opzionale BYO`
                          : "Microsoft Application (Client) ID (UUID, senza Secret)"
                    }
                    autoComplete="off"
                  />
                </div>
                <div className="cloud-auth-actions">
                  <button type="submit" className="small-btn" disabled={savingCloudConfig}>
                    Salva Microsoft
                  </button>
                  {cloudStatus?.microsoft_using_custom_client && cloudStatus?.microsoft_builtin_available && (
                    <button
                      type="button"
                      className="small-btn"
                      disabled={savingCloudConfig}
                      onClick={() => handleResetBuiltinClient("microsoft")}
                    >
                      Ripristina default ATLAS
                    </button>
                  )}
                </div>
              </form>

              <ol>
                <li>
                  <strong>Google BYO (gratuito — sblocca tutto Google Drive e Gmail):</strong>
                  apri{" "}
                  <button
                    type="button"
                    className="cloud-link-btn"
                    onClick={() => getTransport().openExternalUrl?.("https://console.cloud.google.com/")}
                  >
                    Google Cloud Console
                  </button>{" "}
                  → crea un progetto gratuito → abilita <em>Google Drive API</em>, <em>Calendar API</em>, <em>Tasks API</em> e <em>Gmail API</em> →
                  in <em>Schermata consenso OAuth</em> scegli <strong>Esterno / Modalità Test</strong> e aggiungi la tua email tra i <em>Test Users</em> →
                  in <em>Credenziali</em> crea un <strong>ID client OAuth (App desktop)</strong>, incolla qui Client ID e Secret, salva e ricollega Google.
                  Con il tuo Client ID personale ATLAS attiva lo scope <code>drive.readonly</code> e trova anche i file condivisi o creati fuori dall&apos;app.
                </li>
                <li>
                  <strong>Microsoft BYO:</strong> su{" "}
                  <button
                    type="button"
                    className="cloud-link-btn"
                    onClick={() => getTransport().openExternalUrl?.("https://entra.microsoft.com/")}
                  >
                    Microsoft Entra App Registrations
                  </button>{" "}
                  aggiungi Redirect URI <code>http://localhost</code> (Public client/native), abilita <em>Allow public client flows</em> e delega <code>Files.ReadWrite.AppFolder</code>, <code>Calendars.ReadWrite</code>, <code>Tasks.ReadWrite</code>, <code>Mail.Read</code>, <code>Mail.ReadWrite</code>.
                </li>
              </ol>
            </div>
          </details>
        </section>

        {/* 3. Ricerca Rapida Memoria FTS5 */}
        <section className="storage-section">
          <div className="storage-section-title">RICERCA RAPIDA MEMORIA</div>
          <form className="storage-search-row" onSubmit={handleSearch}>
            <input
              type="text"
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              placeholder="Cerca in appunti e chat salvate..."
              aria-label="Cerca in appunti e chat salvate"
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
                      <span className="storage-hit-kind">{hit.kind === "chat" ? "CHAT" : "APPUNTO"}</span>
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
              <span>Includi chiavi API e token domotica (richiede passphrase ≥ 8 caratteri)</span>
            </label>
            <button type="button" className="small-btn primary-mini" disabled={exporting} onClick={handleExport}>
              {exporting ? "Esporto..." : "Esporta .atlasbak"}
            </button>
          </div>

          {/* Backup automatico periodico su cartella locale / disco esterno / NAS (Fase 28) */}
          <div className="storage-local-auto" id="local-auto-backup-box">
            <div className="storage-row-between">
              <label className="storage-local-auto-label">
                <span>Backup automatico locale / NAS</span>
                <select
                  value={localAutoPrefs.interval}
                  onChange={(e) =>
                    handleLocalAutoIntervalChange(e.target.value as LocalAutoBackupInterval)
                  }
                  aria-label="Frequenza backup automatico locale"
                >
                  <option value="off">Disattivato</option>
                  <option value="daily">Ogni giorno</option>
                  <option value="weekly">Ogni settimana</option>
                </select>
              </label>
              <span className="storage-muted">
                Ultimo: {formatLocalBackupTime(localAutoPrefs.lastBackupAt)}
              </span>
            </div>
            <div className="storage-row-between">
              <span className="storage-muted">
                {localAutoPrefs.folderName
                  ? `Destinazione: ${localAutoPrefs.folderName}${localDirHandleRef.current ? " (attiva)" : " (seleziona di nuovo per scrittura diretta)"}`
                  : supportsDirectoryPicker()
                    ? "Nessuna cartella/NAS scelta (fallback download)"
                    : "Fallback download .atlasbak attivo"}
              </span>
              <div className="storage-local-auto-actions">
                {supportsDirectoryPicker() && (
                  <button
                    type="button"
                    className="small-btn"
                    onClick={() => void handlePickLocalBackupFolder()}
                  >
                    Scegli cartella / NAS
                  </button>
                )}
                <button
                  type="button"
                  className="small-btn primary-mini"
                  disabled={localAutoBusy}
                  onClick={() => void runLocalAutoBackup(false)}
                >
                  {localAutoBusy ? "Salvo..." : "Esegui backup locale ora"}
                </button>
              </div>
            </div>
            {localAutoMsg && (
              <div className="storage-muted" aria-live="polite">
                {localAutoMsg}
              </div>
            )}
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
              className="small-btn primary-mini"
              disabled={importing || !importContent.trim()}
              onClick={handleImport}
            >
              {importing ? "Ripristino..." : "Ripristina"}
            </button>
          </div>
        </section>

        <WebDavBackupCard />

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
