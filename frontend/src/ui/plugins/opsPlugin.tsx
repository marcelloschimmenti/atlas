/**
 * ATLAS HUD Frontend - Plugin Centro Ops: Manutenzione PC, Rete/VPN, Dev/Git & Browser (Fase 14)
 *
 * Raggruppa 4 strumenti operativi 100% gratuiti e locali:
 * 1) Manutenzione PC: analisi duplicati SHA-256 e file pesanti nelle cartelle autorizzate con pulizia protetta;
 * 2) Rete & VPN: rilevamento tunnel VPN, traffico interfacce e top processi CPU/RAM;
 * 3) Git & Script: stato repository (`git status`/`log`) e verifica/esecuzione script locali;
 * 4) Browser & Moduli: controllo modifiche pagine web pubbliche e Bookmarklet di autocompilazione moduli.
 */

import { useCallback, useEffect, useState } from "react";
import type { AtlasPluginDefinition, PluginRenderProps } from "../../core/pluginRegistry";
import { getTransport } from "../../core/transport";
import type {
  AutomationOverview,
  DevWatchCheckResult,
  FormAutofillProfile,
  FormFieldEntry,
  MaintenanceDeleteResult,
  McpServerConfig,
  McpToolCallResult,
  NetworkSecuritySnapshot,
  PcMaintenanceReport,
} from "../../core/types";
import { DraggableModal } from "../components/DraggableModal";
import { IconCheck, IconCopy, IconRefresh, IconShield, IconSparkles } from "../icons";

// ============================================================================
// 1. Tipi Interni & Helper Bookmarklet
// ============================================================================

type OpsTab = "maintenance" | "network" | "dev" | "browser" | "mcp";

function buildAutofillBookmarklet(profile: FormAutofillProfile): string {
  const jsonFields = JSON.stringify(profile.fields);
  return (
    "javascript:(function(){" +
    `const fs=${jsonFields};` +
    "document.querySelectorAll('input,textarea,select').forEach(el=>{" +
    "const k=((el.name||'')+' '+(el.id||'')+' '+(el.placeholder||'')).toLowerCase();" +
    "for(const f of fs){if(f.key&&k.includes(f.key.toLowerCase())){" +
    "el.value=f.value;el.dispatchEvent(new Event('input',{bubbles:true}));el.dispatchEvent(new Event('change',{bubbles:true}));break;}}" +
    "});})()"
  );
}

function parseFormFieldsLines(raw: string): FormFieldEntry[] {
  return raw
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean)
    .map((line) => {
      const idx = line.indexOf("=");
      if (idx <= 0) return null;
      return { key: line.slice(0, idx).trim(), value: line.slice(idx + 1).trim() };
    })
    .filter((x): x is FormFieldEntry => x !== null && x.key.length > 0);
}

async function copyPlainText(text: string): Promise<boolean> {
  try {
    if (navigator.clipboard && window.isSecureContext) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // Fallback sotto
  }
  try {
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

// ============================================================================
// 2. Componente Modale Centro Ops
// ============================================================================

function OpsModalPlugin({ isOpen, onClose }: PluginRenderProps) {
  const [activeTab, setActiveTab] = useState<OpsTab>("maintenance");
  const [busy, setBusy] = useState(false);
  const [statusMsg, setStatusMsg] = useState("");

  // --- Tab 1: Manutenzione PC ---
  const [minSizeMb, setMinSizeMb] = useState(50);
  const [maintReport, setMaintReport] = useState<PcMaintenanceReport | null>(null);
  const [pendingDel, setPendingDel] = useState<MaintenanceDeleteResult | null>(null);

  // --- Tab 2: Rete & VPN ---
  const [netSnap, setNetSnap] = useState<NetworkSecuritySnapshot | null>(null);
  const [vpnWatch, setVpnWatch] = useState(true);
  const [cpuThresh, setCpuThresh] = useState(65);
  const [ramThresh, setRamThresh] = useState(1536);

  // --- Tab 3: Git & Script ---
  const [autoOverview, setAutoOverview] = useState<AutomationOverview | null>(null);
  const [devName, setDevName] = useState("");
  const [devKind, setDevKind] = useState<"git_repo" | "script">("git_repo");
  const [devPath, setDevPath] = useState("");
  const [devCheckOut, setDevCheckOut] = useState<DevWatchCheckResult | null>(null);

  // --- Tab 4: Browser & Moduli ---
  const [webName, setWebName] = useState("");
  const [webUrl, setWebUrl] = useState("");
  const [profName, setProfName] = useState("");
  const [profHint, setProfHint] = useState("");
  const [profFieldsRaw, setProfFieldsRaw] = useState("nome=Mario Rossi\nemail=mario@example.com");
  const [copiedId, setCopiedId] = useState<string | null>(null);

  // --- Tab 5: Client Tool MCP Esterni ---
  const [mcpServers, setMcpServers] = useState<McpServerConfig[]>([]);
  const [mcpName, setMcpName] = useState("");
  const [mcpTransport, setMcpTransport] = useState<"http_sse" | "stdio">("http_sse");
  const [mcpEndpoint, setMcpEndpoint] = useState("http://127.0.0.1:8765/mcp");
  const [mcpCommand, setMcpCommand] = useState("");
  const [mcpArgsRaw, setMcpArgsRaw] = useState("");
  const [mcpPerm, setMcpPerm] = useState<"read_only" | "ask_write" | "trusted">("ask_write");
  const [mcpToken, setMcpToken] = useState("");
  const [mcpTestArgsRaw, setMcpTestArgsRaw] = useState("{}");
  const [mcpCallResult, setMcpCallResult] = useState<McpToolCallResult | null>(null);

  const loadNetwork = useCallback(async () => {
    try {
      const snap = await getTransport().getNetworkSecuritySnapshot();
      setNetSnap(snap);
      setVpnWatch(snap.config.vpn_watch_enabled);
      setCpuThresh(snap.config.cpu_alert_pct);
      setRamThresh(snap.config.ram_alert_mb);
    } catch {
      // Ignora su trasporto non pronto
    }
  }, []);

  const loadAutomation = useCallback(async () => {
    try {
      setAutoOverview(await getTransport().getAutomationOverview());
    } catch {
      // Ignora su trasporto non pronto
    }
  }, []);

  const loadMcpServers = useCallback(async () => {
    try {
      setMcpServers(await getTransport().listMcpServers());
    } catch {
      // Ignora su trasporto non pronto
    }
  }, []);

  useEffect(() => {
    if (!isOpen) return;
    void loadNetwork();
    void loadAutomation();
    void loadMcpServers();
  }, [isOpen, loadNetwork, loadAutomation, loadMcpServers]);

  // --- Azioni Manutenzione ---
  const handleScanMaintenance = async () => {
    setBusy(true);
    setPendingDel(null);
    setStatusMsg("Scansione cartelle autorizzate in corso...");
    try {
      const rep = await getTransport().scanPcMaintenance(minSizeMb);
      setMaintReport(rep);
      setStatusMsg(
        rep.ok
          ? `Scansionati ${rep.scanned_files} file (${rep.duplicate_groups.length} gruppi duplicati, ${rep.large_files.length} pesanti).`
          : rep.suggestions[0] || "Configura le cartelle autorizzate.",
      );
    } catch (err) {
      setStatusMsg(err instanceof Error ? err.message : "Errore scansione manutenzione.");
    } finally {
      setBusy(false);
    }
  };

  const handleRequestDeleteFile = async (path: string, confirmed: boolean) => {
    setBusy(true);
    try {
      const res = await getTransport().deleteMaintenanceFile(path, confirmed);
      if (res.requires_confirmation) {
        setPendingDel(res);
        setStatusMsg(res.message);
      } else {
        setPendingDel(null);
        setStatusMsg(res.message);
        if (res.ok) await handleScanMaintenance();
      }
    } catch (err) {
      setStatusMsg(err instanceof Error ? err.message : "Errore rimozione file.");
    } finally {
      setBusy(false);
    }
  };

  // --- Azioni Rete/VPN ---
  const handleSaveNetCfg = async () => {
    setBusy(true);
    try {
      await getTransport().saveNetworkMonitorConfig({
        vpn_watch_enabled: vpnWatch,
        cpu_alert_pct: cpuThresh,
        ram_alert_mb: ramThresh,
      });
      await loadNetwork();
      setStatusMsg("Soglie sicurezza rete/VPN aggiornate.");
    } catch (err) {
      setStatusMsg(err instanceof Error ? err.message : "Errore salvataggio config rete.");
    } finally {
      setBusy(false);
    }
  };

  // --- Azioni Git/Script ---
  const handleAddDevTarget = async () => {
    if (!devName.trim() || !devPath.trim()) return;
    setBusy(true);
    try {
      await getTransport().upsertDevTarget({
        id: "",
        name: devName,
        kind: devKind,
        path: devPath,
        last_status: "Mai controllato",
      });
      setDevName("");
      setDevPath("");
      await loadAutomation();
    } catch (err) {
      setStatusMsg(err instanceof Error ? err.message : "Errore salvataggio target.");
    } finally {
      setBusy(false);
    }
  };

  const handleCheckDevTarget = async (id: string, runScript: boolean) => {
    setBusy(true);
    setStatusMsg(runScript ? "Esecuzione script locale..." : "Controllo repository/file...");
    try {
      const res = await getTransport().checkDevTarget(id, runScript);
      setDevCheckOut(res);
      setStatusMsg(res.ok ? `Verifica '${res.name}' completata.` : `Errore '${res.name}'.`);
      await loadAutomation();
    } catch (err) {
      setStatusMsg(err instanceof Error ? err.message : "Errore controllo target.");
    } finally {
      setBusy(false);
    }
  };

  // --- Azioni Browser & Moduli ---
  const handleAddWebWatch = async () => {
    if (!webName.trim() || !webUrl.trim()) return;
    setBusy(true);
    try {
      await getTransport().upsertWebWatch({
        id: "",
        name: webName,
        url: webUrl,
        last_hash: "",
        last_excerpt: "",
        changed: false,
      });
      setWebName("");
      setWebUrl("");
      await loadAutomation();
    } catch (err) {
      setStatusMsg(err instanceof Error ? err.message : "URL non valido.");
    } finally {
      setBusy(false);
    }
  };

  const handleCheckWebWatch = async (id: string) => {
    setBusy(true);
    try {
      const res = await getTransport().checkWebWatch(id);
      setStatusMsg(
        res.last_error
          ? `Errore controllo '${res.name}': ${res.last_error}`
          : res.changed
            ? `Variazione rilevata su '${res.name}'!`
            : `Nessun cambiamento su '${res.name}'.`,
      );
      await loadAutomation();
    } catch (err) {
      setStatusMsg(err instanceof Error ? err.message : "Errore verifica pagina.");
    } finally {
      setBusy(false);
    }
  };

  const handleAddFormProfile = async () => {
    if (!profName.trim()) return;
    setBusy(true);
    try {
      await getTransport().upsertFormProfile({
        id: "",
        name: profName,
        url_hint: profHint,
        fields: parseFormFieldsLines(profFieldsRaw),
        updated_at: "",
      });
      setProfName("");
      setProfHint("");
      await loadAutomation();
      setStatusMsg("Profilo modulo browser salvato.");
    } catch (err) {
      setStatusMsg(err instanceof Error ? err.message : "Errore salvataggio profilo.");
    } finally {
      setBusy(false);
    }
  };

  // --- Azioni Client MCP ---
  const handleAddMcpServer = async () => {
    if (!mcpName.trim()) return;
    setBusy(true);
    try {
      const args = mcpArgsRaw
        .split(/\s+/)
        .map((s) => s.trim())
        .filter(Boolean);
      const list = await getTransport().upsertMcpServer({
        id: null,
        name: mcpName.trim(),
        transport: mcpTransport,
        endpoint: mcpTransport === "http_sse" ? mcpEndpoint.trim() : "",
        command: mcpTransport === "stdio" ? mcpCommand.trim() : "",
        args,
        bearer_token: mcpToken.trim() || null,
        enabled: true,
        permission_mode: mcpPerm,
      });
      setMcpServers(list);
      setMcpName("");
      setMcpToken("");
      setStatusMsg("Server MCP salvato (eventuale token cifrato nel Vault).");
    } catch (err) {
      setStatusMsg(err instanceof Error ? err.message : "Errore configurazione server MCP.");
    } finally {
      setBusy(false);
    }
  };

  const handleSyncMcp = async (serverId: string) => {
    setBusy(true);
    setStatusMsg("Discovery tool MCP in corso...");
    try {
      const updated = await getTransport().syncMcpServerTools(serverId);
      setStatusMsg(`Sincronizzati ${updated.discovered_tools.length} tool da '${updated.name}'.`);
      await loadMcpServers();
    } catch (err) {
      setStatusMsg(err instanceof Error ? err.message : "Errore sync tool MCP.");
    } finally {
      setBusy(false);
    }
  };

  const handleTestMcpTool = async (serverId: string, toolName: string, confirmed: boolean) => {
    setBusy(true);
    try {
      let parsedArgs: Record<string, unknown> = {};
      try {
        parsedArgs = JSON.parse(mcpTestArgsRaw || "{}") as Record<string, unknown>;
      } catch {
        setStatusMsg("JSON argomenti MCP non valido.");
        setBusy(false);
        return;
      }
      const res = await getTransport().callMcpTool(serverId, toolName, parsedArgs, confirmed);
      setMcpCallResult(res);
      setStatusMsg(
        res.requires_confirmation
          ? `Il tool '${toolName}' richiede conferma esplicita (modalità ask_write).`
          : res.ok
            ? `Tool MCP '${toolName}' eseguito.`
            : res.error || "Errore tool MCP.",
      );
    } catch (err) {
      setStatusMsg(err instanceof Error ? err.message : "Errore invocazione tool MCP.");
    } finally {
      setBusy(false);
    }
  };

  return (
    <DraggableModal
      id="ops-modal"
      isOpen={isOpen}
      onClose={onClose}
      cardClassName="studio-modal-card"
      title={
        <span className="card-title-ico">
          <IconShield />
          CENTRO OPS — MANUTENZIONE PC, RETE/VPN, GIT &amp; BROWSER
        </span>
      }
    >
      <div className="studio-tabs" role="tablist" aria-label="Pannelli Centro Ops">
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === "maintenance"}
          className={`studio-tab-btn${activeTab === "maintenance" ? " active" : ""}`}
          onClick={() => setActiveTab("maintenance")}
        >
          <span>Manutenzione PC</span>
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === "network"}
          className={`studio-tab-btn${activeTab === "network" ? " active" : ""}`}
          onClick={() => setActiveTab("network")}
        >
          <span>Rete &amp; VPN</span>
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === "dev"}
          className={`studio-tab-btn${activeTab === "dev" ? " active" : ""}`}
          onClick={() => setActiveTab("dev")}
        >
          <span>Git &amp; Script</span>
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === "browser"}
          className={`studio-tab-btn${activeTab === "browser" ? " active" : ""}`}
          onClick={() => setActiveTab("browser")}
        >
          <span>Browser &amp; Moduli</span>
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === "mcp"}
          className={`studio-tab-btn${activeTab === "mcp" ? " active" : ""}`}
          onClick={() => setActiveTab("mcp")}
        >
          <span>Tool MCP</span>
        </button>
      </div>

      <div className="studio-modal-body">
        {statusMsg && <div className="studio-status-line">{statusMsg}</div>}

      {activeTab === "maintenance" && (
        <div className="studio-pane">
          <div className="studio-inline-row">
            <label className="wakeword-field">
              <span>Soglia file pesanti (MB)</span>
              <input
                type="number"
                min={1}
                className="studio-input"
                value={minSizeMb}
                onChange={(e) => setMinSizeMb(Math.max(1, Number(e.target.value) || 50))}
              />
            </label>
            <button
              type="button"
              className="small-btn primary"
              disabled={busy}
              onClick={() => void handleScanMaintenance()}
            >
              <IconSparkles />
              <span>Scansiona Cartelle Autorizzate</span>
            </button>
          </div>

          {pendingDel && (
            <div className="msg-action-confirm">
              <div className="msg-action-summary">{pendingDel.message}</div>
              <div className="msg-action-buttons">
                <button
                  type="button"
                  className="small-btn primary"
                  disabled={busy}
                  onClick={() => void handleRequestDeleteFile(pendingDel.path, true)}
                >
                  Conferma Eliminazione Definitiva
                </button>
                <button type="button" className="small-btn" onClick={() => setPendingDel(null)}>
                  Annulla
                </button>
              </div>
            </div>
          )}

          {maintReport && (
            <>
              <div className="studio-result-box">
                <div className="studio-media-cap">SUGGERIMENTI MANUTENZIONE ({maintReport.scanned_at})</div>
                {maintReport.suggestions.map((s, idx) => (
                  <div key={idx} className="routine-card-desc">
                    • {s}
                  </div>
                ))}
              </div>

              {maintReport.duplicate_groups.length > 0 && (
                <div className="studio-result-box">
                  <div className="studio-media-cap">
                    FILE DUPLICATI (RECUPERABILI {maintReport.total_reclaimable_mb.toFixed(2)} MB)
                  </div>
                  {maintReport.duplicate_groups.map((grp) => (
                    <div key={grp.hash_short} className="ops-group-card">
                      <div className="routine-card-meta">
                        Hash {grp.hash_short} · {grp.size_mb.toFixed(2)} MB ciascuno (recuperabili{" "}
                        {grp.reclaimable_mb.toFixed(2)} MB)
                      </div>
                      {grp.files.map((fp, i) => (
                        <div key={fp} className="knowledge-action-row">
                          <code className="ops-path-code">{fp}</code>
                          {i > 0 && (
                            <button
                              type="button"
                              className="small-btn"
                              onClick={() => void handleRequestDeleteFile(fp, false)}
                            >
                              Elimina Copia
                            </button>
                          )}
                        </div>
                      ))}
                    </div>
                  ))}
                </div>
              )}

              {maintReport.large_files.length > 0 && (
                <div className="studio-result-box">
                  <div className="studio-media-cap">FILE PESANTI RILEVATI</div>
                  {maintReport.large_files.map((lf) => (
                    <div key={lf.path} className="knowledge-action-row">
                      <div>
                        <strong>{lf.name}</strong> ({lf.size_mb.toFixed(2)} MB)
                        <div className="routine-card-meta">{lf.path}</div>
                      </div>
                      <button
                        type="button"
                        className="small-btn"
                        onClick={() => void handleRequestDeleteFile(lf.path, false)}
                      >
                        Elimina
                      </button>
                    </div>
                  ))}
                </div>
              )}
            </>
          )}
        </div>
      )}

      {activeTab === "network" && (
        <div className="studio-pane">
          <div className="studio-editor-card">
            <div className="studio-inline-row">
              <span className={`ops-vpn-badge${netSnap?.vpn_detected ? " active" : ""}`}>
                {netSnap?.vpn_detected
                  ? `VPN ATTIVA (${netSnap.vpn_interfaces.join(", ")})`
                  : "NESSUN TUNNEL VPN RILEVATO"}
              </span>
              <button
                type="button"
                className="small-btn"
                disabled={busy}
                onClick={() => void loadNetwork()}
              >
                <IconRefresh />
                <span>Aggiorna Rete &amp; Processi</span>
              </button>
            </div>
            <div className="ops-thresholds-row">
              <label className="studio-check-label">
                <input
                  type="checkbox"
                  checked={vpnWatch}
                  onChange={(e) => setVpnWatch(e.target.checked)}
                />
                <span>Avvisa su disconnessione VPN</span>
              </label>
              <div className="ops-thresholds-inputs">
                <label className="wakeword-field">
                  <span>Allerta CPU %</span>
                  <input
                    type="number"
                    className="studio-input"
                    value={cpuThresh}
                    onChange={(e) => setCpuThresh(Number(e.target.value) || 65)}
                  />
                </label>
                <label className="wakeword-field">
                  <span>Allerta RAM MB</span>
                  <input
                    type="number"
                    className="studio-input"
                    value={ramThresh}
                    onChange={(e) => setRamThresh(Number(e.target.value) || 1536)}
                  />
                </label>
                <button
                  type="button"
                  className="small-btn primary"
                  disabled={busy}
                  onClick={() => void handleSaveNetCfg()}
                >
                  Salva Soglie
                </button>
              </div>
            </div>
          </div>

          {netSnap && netSnap.alerts.length > 0 && (
            <div className="studio-result-box">
              <div className="studio-media-cap">AVVISI SICUREZZA &amp; RISORSE</div>
              {netSnap.alerts.map((al, i) => (
                <div key={i} className="wakeword-hint warn">
                  • {al}
                </div>
              ))}
            </div>
          )}

          {netSnap && (
            <div className="studio-snippet-grid">
              <div className="studio-result-box">
                <div className="studio-media-cap">INTERFACCE RETE</div>
                {netSnap.interfaces.map((iface) => (
                  <div key={iface.name} className="knowledge-action-row">
                    <span>
                      <strong>{iface.name}</strong> {iface.is_vpn ? "(VPN)" : ""}
                    </span>
                    <span className="routine-card-meta">
                      RX {iface.rx_mb.toFixed(1)} MB · TX {iface.tx_mb.toFixed(1)} MB
                    </span>
                  </div>
                ))}
              </div>

              <div className="studio-result-box">
                <div className="studio-media-cap">TOP PROCESSI CPU / RAM</div>
                {netSnap.top_processes.map((proc) => (
                  <div key={proc.pid} className="knowledge-action-row">
                    <span className={proc.high_usage ? "wakeword-hint warn" : ""}>
                      {proc.name} ({proc.pid})
                    </span>
                    <span className="routine-card-meta">
                      {proc.ram_mb} MB · {proc.cpu_pct.toFixed(1)}% CPU
                    </span>
                  </div>
                ))}
              </div>
            </div>
          )}
        </div>
      )}

      {activeTab === "dev" && (
        <div className="studio-pane">
          <div className="studio-editor-card">
            <div className="studio-editor-grid">
              <select
                className="studio-input"
                value={devKind}
                onChange={(e) => setDevKind(e.target.value === "script" ? "script" : "git_repo")}
              >
                <option value="git_repo">Repository Git</option>
                <option value="script">Script Locale</option>
              </select>
              <input
                type="text"
                className="studio-input"
                placeholder="Nome (es. Repo ATLAS)"
                value={devName}
                onChange={(e) => setDevName(e.target.value)}
              />
              <input
                type="text"
                className="studio-input"
                placeholder="Percorso assoluto cartella repo o script"
                value={devPath}
                onChange={(e) => setDevPath(e.target.value)}
              />
              <button
                type="button"
                className="small-btn primary"
                disabled={busy}
                onClick={() => void handleAddDevTarget()}
              >
                + Aggiungi Target
              </button>
            </div>
          </div>

          <div className="routines-list">
            {(autoOverview?.dev_targets || []).map((t) => (
              <div key={t.id} className="routine-card">
                <div className="routine-card-main">
                  <div className="routine-card-head">
                    <strong>{t.name}</strong>
                    <span className="routine-trigger-badge">
                      {t.kind === "git_repo" ? "GIT" : "SCRIPT"} · {t.last_status}
                    </span>
                  </div>
                  <div className="routine-card-meta">{t.path}</div>
                </div>
                <div className="routine-card-actions">
                  <button
                    type="button"
                    className="small-btn primary"
                    disabled={busy}
                    onClick={() => void handleCheckDevTarget(t.id, false)}
                  >
                    Verifica
                  </button>
                  {t.kind === "script" && (
                    <button
                      type="button"
                      className="small-btn"
                      disabled={busy}
                      onClick={() => void handleCheckDevTarget(t.id, true)}
                    >
                      Esegui
                    </button>
                  )}
                  <button
                    type="button"
                    className="small-btn"
                    onClick={() =>
                      void getTransport().deleteDevTarget(t.id).then(() => loadAutomation())
                    }
                  >
                    ✕
                  </button>
                </div>
              </div>
            ))}
          </div>

          {devCheckOut && (
            <div className="studio-result-box">
              <div className="studio-result-head">
                <strong>
                  {devCheckOut.name}
                  {devCheckOut.branch ? ` (${devCheckOut.branch})` : ""}
                </strong>
                {devCheckOut.last_commit && (
                  <span className="routine-card-meta">{devCheckOut.last_commit}</span>
                )}
              </div>
              <pre className="studio-result-text">{devCheckOut.output}</pre>
            </div>
          )}
        </div>
      )}

      {activeTab === "browser" && (
        <div className="studio-pane">
          <div className="studio-editor-card">
            <div className="studio-media-cap">MONITORAGGIO PAGINE WEB (RILEVAMENTO VARIAZIONI)</div>
            <div className="studio-editor-grid">
              <input
                type="text"
                className="studio-input"
                placeholder="Etichetta pagina"
                value={webName}
                onChange={(e) => setWebName(e.target.value)}
              />
              <input
                type="url"
                className="studio-input"
                placeholder="https://esempio.org/stato"
                value={webUrl}
                onChange={(e) => setWebUrl(e.target.value)}
              />
              <button
                type="button"
                className="small-btn primary"
                disabled={busy}
                onClick={() => void handleAddWebWatch()}
              >
                + Monitora URL
              </button>
            </div>
          </div>

          <div className="routines-list">
            {(autoOverview?.web_watches || []).map((w) => (
              <div key={w.id} className="routine-card">
                <div className="routine-card-main">
                  <div className="routine-card-head">
                    <strong>{w.name}</strong>
                    {w.changed && <span className="ops-changed-badge">MODIFICATA</span>}
                    {w.last_checked_at && (
                      <span className="routine-card-meta">Ultimo check: {w.last_checked_at}</span>
                    )}
                  </div>
                  <div className="routine-card-meta">{w.url}</div>
                  {w.last_excerpt && <div className="routine-card-desc">{w.last_excerpt}</div>}
                </div>
                <div className="routine-card-actions">
                  <button
                    type="button"
                    className="small-btn primary"
                    disabled={busy}
                    onClick={() => void handleCheckWebWatch(w.id)}
                  >
                    Controlla Ora
                  </button>
                  <button
                    type="button"
                    className="small-btn"
                    onClick={() => void getTransport().openExternalUrl?.(w.url)}
                  >
                    Apri
                  </button>
                  <button
                    type="button"
                    className="small-btn"
                    onClick={() =>
                      void getTransport().deleteWebWatch(w.id).then(() => loadAutomation())
                    }
                  >
                    ✕
                  </button>
                </div>
              </div>
            ))}
          </div>

          <div className="studio-editor-card">
            <div className="studio-media-cap">PROFILI COMPILAZIONE MODULI RIPETITIVI (BOOKMARKLET)</div>
            <div className="studio-editor-grid">
              <input
                type="text"
                className="studio-input"
                placeholder="Nome profilo (es. Dati Fattura)"
                value={profName}
                onChange={(e) => setProfName(e.target.value)}
              />
              <input
                type="text"
                className="studio-input"
                placeholder="Dominio / URL hint"
                value={profHint}
                onChange={(e) => setProfHint(e.target.value)}
              />
            </div>
            <textarea
              className="studio-textarea"
              rows={3}
              placeholder="Un campo per riga nel formato chiave=valore (es. email=team@example.com)"
              value={profFieldsRaw}
              onChange={(e) => setProfFieldsRaw(e.target.value)}
            />
            <button
              type="button"
              className="small-btn primary"
              disabled={busy}
              onClick={() => void handleAddFormProfile()}
            >
              + Salva Profilo Modulo
            </button>
          </div>

          <div className="routines-list">
            {(autoOverview?.form_profiles || []).map((prof) => {
              const bookmarklet = buildAutofillBookmarklet(prof);
              // --- Azioni Client MCP ---
  const handleAddMcpServer = async () => {
    if (!mcpName.trim()) return;
    setBusy(true);
    try {
      const args = mcpArgsRaw
        .split(/\s+/)
        .map((s) => s.trim())
        .filter(Boolean);
      const list = await getTransport().upsertMcpServer({
        id: null,
        name: mcpName.trim(),
        transport: mcpTransport,
        endpoint: mcpTransport === "http_sse" ? mcpEndpoint.trim() : "",
        command: mcpTransport === "stdio" ? mcpCommand.trim() : "",
        args,
        bearer_token: mcpToken.trim() || null,
        enabled: true,
        permission_mode: mcpPerm,
      });
      setMcpServers(list);
      setMcpName("");
      setMcpToken("");
      setStatusMsg("Server MCP salvato (eventuale token cifrato nel Vault).");
    } catch (err) {
      setStatusMsg(err instanceof Error ? err.message : "Errore configurazione server MCP.");
    } finally {
      setBusy(false);
    }
  };

  const handleSyncMcp = async (serverId: string) => {
    setBusy(true);
    setStatusMsg("Discovery tool MCP in corso...");
    try {
      const updated = await getTransport().syncMcpServerTools(serverId);
      setStatusMsg(`Sincronizzati ${updated.discovered_tools.length} tool da '${updated.name}'.`);
      await loadMcpServers();
    } catch (err) {
      setStatusMsg(err instanceof Error ? err.message : "Errore sync tool MCP.");
    } finally {
      setBusy(false);
    }
  };

  const handleTestMcpTool = async (serverId: string, toolName: string, confirmed: boolean) => {
    setBusy(true);
    try {
      let parsedArgs: Record<string, unknown> = {};
      try {
        parsedArgs = JSON.parse(mcpTestArgsRaw || "{}") as Record<string, unknown>;
      } catch {
        setStatusMsg("JSON argomenti MCP non valido.");
        setBusy(false);
        return;
      }
      const res = await getTransport().callMcpTool(serverId, toolName, parsedArgs, confirmed);
      setMcpCallResult(res);
      setStatusMsg(
        res.requires_confirmation
          ? `Il tool '${toolName}' richiede conferma esplicita (modalità ask_write).`
          : res.ok
            ? `Tool MCP '${toolName}' eseguito.`
            : res.error || "Errore tool MCP.",
      );
    } catch (err) {
      setStatusMsg(err instanceof Error ? err.message : "Errore invocazione tool MCP.");
    } finally {
      setBusy(false);
    }
  };

  return (
                <div key={prof.id} className="routine-card">
                  <div className="routine-card-main">
                    <div className="routine-card-head">
                      <strong>{prof.name}</strong>
                      {prof.url_hint && <span className="routine-trigger-badge">{prof.url_hint}</span>}
                    </div>
                    <div className="routine-card-meta">
                      {prof.fields.map((f) => `${f.key}=${f.value}`).join(" · ")}
                    </div>
                  </div>
                  <div className="routine-card-actions">
                    <button
                      type="button"
                      className="small-btn primary"
                      onClick={() => {
                        void copyPlainText(bookmarklet).then((ok) => {
                          if (!ok) return;
                          setCopiedId(prof.id);
                          window.setTimeout(() => setCopiedId((c) => (c === prof.id ? null : c)), 1400);
                        });
                      }}
                    >
                      {copiedId === prof.id ? <IconCheck /> : <IconCopy />}
                      <span>{copiedId === prof.id ? "Bookmarklet Copiato" : "Copia Bookmarklet"}</span>
                    </button>
                    <button
                      type="button"
                      className="small-btn"
                      onClick={() =>
                        void getTransport().deleteFormProfile(prof.id).then(() => loadAutomation())
                      }
                    >
                      ✕
                    </button>
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      )}

      {activeTab === "mcp" && (
        <div className="studio-pane">
          <div className="studio-editor-card">
            <div className="studio-inline-row">
              <input
                type="text"
                className="studio-input"
                placeholder="Nome server MCP (es. Filesystem, Postgres, GitHub)"
                value={mcpName}
                onChange={(e) => setMcpName(e.target.value)}
              />
              <select
                className="studio-select"
                value={mcpTransport}
                onChange={(e) => setMcpTransport(e.target.value as "http_sse" | "stdio")}
              >
                <option value="http_sse">HTTP / SSE (Multipiattaforma)</option>
                <option value="stdio">Stdio Locale (Solo Desktop)</option>
              </select>
              <select
                className="studio-select"
                value={mcpPerm}
                onChange={(e) => setMcpPerm(e.target.value as "read_only" | "ask_write" | "trusted")}
              >
                <option value="ask_write">Chiedi prima di scrivere</option>
                <option value="read_only">Solo Lettura</option>
                <option value="trusted">Trusted (Auto)</option>
              </select>
            </div>

            <div className="studio-inline-row">
              {mcpTransport === "http_sse" ? (
                <input
                  type="url"
                  className="studio-input"
                  placeholder="Endpoint MCP HTTP/SSE (es. http://127.0.0.1:8765/mcp)"
                  value={mcpEndpoint}
                  onChange={(e) => setMcpEndpoint(e.target.value)}
                />
              ) : (
                <>
                  <input
                    type="text"
                    className="studio-input"
                    placeholder="Comando (es. npx o uvx)"
                    value={mcpCommand}
                    onChange={(e) => setMcpCommand(e.target.value)}
                  />
                  <input
                    type="text"
                    className="studio-input"
                    placeholder="Argomenti (es. -y @modelcontextprotocol/server-filesystem C:/Docs)"
                    value={mcpArgsRaw}
                    onChange={(e) => setMcpArgsRaw(e.target.value)}
                  />
                </>
              )}
              <input
                type="password"
                className="studio-input"
                placeholder="Bearer Token opzionale (Vault)"
                value={mcpToken}
                onChange={(e) => setMcpToken(e.target.value)}
              />
              <button
                type="button"
                className="small-btn primary"
                disabled={busy || !mcpName.trim()}
                onClick={() => void handleAddMcpServer()}
              >
                <span>Aggiungi Server MCP</span>
              </button>
            </div>

            <div className="studio-inline-row">
              <label className="wakeword-field" style={{ flex: 1 }}>
                <span>Argomenti Test JSON</span>
                <input
                  type="text"
                  className="studio-input"
                  style={{ maxWidth: "none" }}
                  placeholder='es. {"path":"README.md"}'
                  value={mcpTestArgsRaw}
                  onChange={(e) => setMcpTestArgsRaw(e.target.value)}
                />
              </label>
            </div>
          </div>

          {mcpCallResult && (
            <div className="studio-result-box">
              <div className="studio-result-head">
                <strong>
                  Esito Tool MCP: {mcpCallResult.tool_name} ({mcpCallResult.ok ? "OK" : "Bloccato/Errore"})
                </strong>
                {mcpCallResult.requires_confirmation && (
                  <button
                    type="button"
                    className="small-btn primary"
                    disabled={busy}
                    onClick={() => void handleTestMcpTool(mcpCallResult.server_id, mcpCallResult.tool_name, true)}
                  >
                    Conferma ed Esegui
                  </button>
                )}
              </div>
              <pre className="studio-result-text">
                {mcpCallResult.content || mcpCallResult.error || ""}
              </pre>
            </div>
          )}

          <div className="routines-list">
            {mcpServers.length === 0 && (
              <div className="studio-status-line">
                Nessun server MCP configurato. Aggiungi un endpoint gratuito locale o HTTP/SSE per estendere i tool di ATLAS.
              </div>
            )}
            {mcpServers.map((srv) => (
              <div key={srv.id} className="studio-editor-card">
                <div className="studio-result-head">
                  <div>
                    <strong>{srv.name}</strong>{" "}
                    <span className="routine-trigger-badge">{srv.transport}</span>{" "}
                    <span className="routine-trigger-badge">{srv.permission_mode}</span>
                    {srv.has_token && <span className="routine-trigger-badge">Vault Token</span>}
                  </div>
                  <div className="routine-card-actions">
                    <button
                      type="button"
                      className="small-btn primary"
                      disabled={busy}
                      onClick={() => void handleSyncMcp(srv.id)}
                    >
                      <IconRefresh />
                      <span>Sincronizza Tool ({srv.discovered_tools.length})</span>
                    </button>
                    <button
                      type="button"
                      className="small-btn"
                      disabled={busy}
                      onClick={() =>
                        void getTransport().deleteMcpServer(srv.id).then((list) => setMcpServers(list))
                      }
                    >
                      ✕
                    </button>
                  </div>
                </div>
                <div className="routine-card-meta">
                  {srv.transport === "stdio"
                    ? `${srv.command} ${srv.args.join(" ")}`
                    : srv.endpoint}
                  {srv.last_error ? ` · Errore: ${srv.last_error}` : ""}
                </div>
                {srv.discovered_tools.length > 0 && (
                  <div className="knowledge-sublist">
                    {srv.discovered_tools.map((tool) => (
                      <div key={`${srv.id}-${tool.name}`} className="mcp-tool-row">
                        <div>
                          <strong>{tool.name}</strong>{" "}
                          <span className={`knowledge-src-badge ${tool.is_write_hint ? "src-email" : "src-local_file"}`}>
                            {tool.is_write_hint ? "Scrittura" : "Lettura"}
                          </span>
                          <div className="routine-card-desc">{tool.description}</div>
                        </div>
                        <button
                          type="button"
                          className="small-btn"
                          disabled={busy}
                          onClick={() => void handleTestMcpTool(srv.id, tool.name, false)}
                        >
                          Esegui Test
                        </button>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            ))}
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

export const opsPlugin: AtlasPluginDefinition = {
  id: "ops",
  title: "Centro Ops",
  description: "Manutenzione PC, stato rete/VPN, monitoraggio Git/script e automazione browser.",
  slot: "modal",
  order: 29,
  showInWidgetsMenu: true,
  icon: <IconShield />,
  render: OpsModalPlugin,
};
