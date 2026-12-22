//! ATLAS Core - AI Locale & Ollama Multipiattaforma (Livelli 1, 2 e 3)
//!
//! # Ruolo del modulo
//! Orchestrazione completa e 100% gratuita dell'ecosistema AI locale di ATLAS su Desktop,
//! smartphone, tablet, Smart TV / Fire TV e Android Auto. Permette di operare senza chiavi
//! cloud o senza connessione Internet degradando progressivamente su 3 livelli:
//!
//! - **Livello 1 (Desktop locale)**: rileva il binario `ollama` nei percorsi OS/PATH o un
//!   server HTTP su `:11434`, consiglia il modello ottimale in base alla RAM fisica rilevata
//!   da `SistemaService`, avvia il daemon `ollama serve` in background, esegue installazione
//!   guidata tramite gli script `integrations/ollama/` e scarica modelli via `POST /api/pull`.
//! - **Livello 2 (LAN / ATLAS Mesh)**: scopre i peer in rete locale via mDNS
//!   (`224.0.0.251:5353`) con probe HTTP rapido (`:47821` / `:11434`) e interroga i nodi
//!   Ollama Desktop associati tramite header autenticato `X-Atlas-Mesh-Pin`.
//! - **Livello 3 (On-Device Offline)**: espone un catalogo SLM quantizzato `Q4_K_M`
//!   (`1B–1.5B`) scaricabile on-demand solo su dispositivi con RAM >= 6 GB (`~5.5 GiB` utili),
//!   verifica l'integrità del file tramite magic header `GGUF`, supporta l'esecuzione via
//!   runner locale `llama.cpp` / feature `embedded-slm` e fornisce infine uno **Stadio 5**
//!   deterministico basato su ora/sistema/meteo/SQLite/FTS5/RAG.
//!
//! # Sicurezza e vincoli di piattaforma
//! - Validazione rigorosa dei tag Ollama (`validate_ollama_model_tag`) per bloccare flag
//!   injection, path traversal (`..`, `\`) e caratteri speciali shell.
//! - Scrittura atomica dei download GGUF tramite file temporaneo `.part` con verifica della
//!   firma binaria `GGUF` e dimensione minima (`>= 1 MB`) prima del rename finale.
//! - Su Android/iOS non vengono eseguiti binari o script Desktop (`ollama serve`, `install.*`).
//! - Su Windows `ollama serve` e il runner SLM usano `CREATE_NO_WINDOW` per non aprire console.

use crate::mesh_plugins::MeshService;
use crate::models::{discover_local_models, normalize_local_api_base, provider_label};
use crate::notifications::RegistroNotifiche;
use crate::rag::RagService;
use crate::smarthome_realtime::scan_mdns_lan_packets;
use crate::storage::MemoriaStore;
use crate::system::SistemaService;
use crate::types::{
    AtlasError, AtlasResult, LocalAiActionResult, LocalAiGuide, MeshLanDiscoveryCandidate,
    MeshLocalAiNode, ModelloAi, OnDeviceSlmCatalogItem, OnDeviceSlmStatus, ValoreMetrico,
    WeatherData,
};
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

// ============================================================================
// 1. Costanti di Configurazione, Soglie RAM & Catalogo SLM Q4_K_M
// ============================================================================

/// Soglia pratica equivalente a 6 GB fisici (su Android/OS 6 GB spesso espongono ~5.5–5.8 GiB utilizzabili).
pub const SLM_MIN_RAM_GB: f64 = 5.5;
/// Nome della sottocartella locale in cui vengono salvati i pesi `.gguf` dei modelli on-device.
const SLM_MODELS_DIR: &str = "slm_models";
/// Chiave metadata SQLite usata per ricordare l'ID del modello SLM preferito dall'utente.
const META_ACTIVE_SLM_ID: &str = "atlas_active_slm_model_id_v1";
/// Lunghezza massima ammessa per un tag/nome modello Ollama passato a `/api/pull`.
const OLLAMA_MODEL_MAX_LEN: usize = 96;

/// Specifica statica di un modello SLM scaricabile on-demand nel catalogo gratuito ATLAS.
#[derive(Clone, Copy)]
struct SlmCatalogSpec {
    /// Identificativo univoco interno del modello (usato in metadata e comandi UI).
    id: &'static str,
    /// Nome leggibile mostrato nella schermata di gestione AI locale.
    name: &'static str,
    /// Dimensione approssimativa del file `.gguf` in megabyte (MB).
    size_mb: u64,
    /// Memoria RAM minima consigliata espressa in GiB (es. `5.5` ≈ 6 GB fisici).
    min_ram_gb: f64,
    /// Nome file locale su disco dentro `SLM_MODELS_DIR`.
    file_name: &'static str,
    /// URL HTTPS diretto per il download del modello quantizzato `Q4_K_M`.
    download_url: &'static str,
    /// Breve descrizione delle caratteristiche e dell'uso ideale del modello.
    description: &'static str,
}

/// Catalogo predefinito dei modelli Small Language Model `Q4_K_M` gratuiti e compatti.
const SLM_CATALOG: &[SlmCatalogSpec] = &[
    SlmCatalogSpec {
        id: "llama-3.2-1b-q4",
        name: "Llama 3.2 1B Instruct (Q4_K_M)",
        size_mb: 808,
        min_ram_gb: 5.5,
        file_name: "Llama-3.2-1B-Instruct-Q4_K_M.gguf",
        download_url: "https://huggingface.co/bartowski/Llama-3.2-1B-Instruct-GGUF/resolve/main/Llama-3.2-1B-Instruct-Q4_K_M.gguf",
        description: "Modello compatto 1B ideale per smartphone >= 6 GB RAM offline, risposte rapide e consumo ridotto.",
    },
    SlmCatalogSpec {
        id: "qwen2.5-1.5b-q4",
        name: "Qwen 2.5 1.5B Instruct (Q4_K_M)",
        size_mb: 986,
        min_ram_gb: 5.5,
        file_name: "qwen2.5-1.5b-instruct-q4_k_m.gguf",
        download_url: "https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct-GGUF/resolve/main/qwen2.5-1.5b-instruct-q4_k_m.gguf",
        description: "Modello 1.5B con buona resa in italiano e sintesi locale 100% offline.",
    },
];

// ============================================================================
// 2. Helper Puri: Consiglio Modello per RAM, Validazione & Rilevamento Binario
// ============================================================================

/// Consiglia il modello Ollama e il modello embedding ottimali in base alla RAM totale rilevata.
///
/// # Parametri
/// - `ram_total_gb`: memoria RAM totale del dispositivo espressa in GB/GiB.
///
/// # Valore restituito
/// Tupla `(modello_chat, etichetta, modello_embedding, fascia_ram, nota_esplicativa)`.
pub fn recommend_ollama_model(
    ram_total_gb: f64,
) -> (&'static str, &'static str, &'static str, &'static str, &'static str) {
    if ram_total_gb >= 18.0 {
        (
            "qwen2.5:14b",
            "Qwen 2.5 14B (Alta precisione)",
            "nomic-embed-text",
            "Workstation >= 18 GB RAM",
            "RAM abbondante: supporta modelli 14B con contesto esteso ed embedding locali.",
        )
    } else if ram_total_gb >= 10.0 {
        (
            "qwen2.5:7b",
            "Qwen 2.5 7B (Bilanciato Italiano)",
            "nomic-embed-text",
            "Desktop 12–16 GB RAM",
            "Equilibrio ottimale tra qualità in italiano, velocità e memoria su PC da 12–16 GB.",
        )
    } else if ram_total_gb >= 6.0 {
        (
            "llama3.2:3b",
            "Llama 3.2 3B (Veloce 8 GB)",
            "nomic-embed-text",
            "Laptop / Mini-PC 8 GB RAM",
            "Taglia consigliata per sistemi con ~8 GB RAM senza saturare la memoria di sistema.",
        )
    } else {
        (
            "llama3.2:1b",
            "Llama 3.2 1B (Ultra-leggero)",
            "all-minilm",
            "Hardware compatto < 6 GB RAM",
            "Profilo ultra-leggero adatto a macchine con poca RAM disponibile.",
        )
    }
}

/// Valida un identificativo/tag modello Ollama contro flag injection e path traversal.
///
/// Regole di sicurezza applicate:
/// - non vuoto e lunghezza massima `OLLAMA_MODEL_MAX_LEN` (96 caratteri);
/// - non può iniziare con `-` (evita interpretazione come flag CLI);
/// - non può contenere `..` né backslash `\` (evita attraversamento directory);
/// - ammette solo caratteri ASCII alfanumerici e `._:/-`.
///
/// # Errori
/// Restituisce `AtlasError::Messaggio` con descrizione in italiano se la validazione fallisce.
pub fn validate_ollama_model_tag(raw: &str) -> AtlasResult<String> {
    let clean = raw.trim();
    if clean.is_empty() || clean.len() > OLLAMA_MODEL_MAX_LEN {
        return Err(AtlasError::Messaggio(
            "Nome modello Ollama non valido o troppo lungo.".into(),
        ));
    }
    if clean.starts_with('-') || clean.contains("..") || clean.contains('\\') {
        return Err(AtlasError::Messaggio(
            "Formato nome modello Ollama non consentito.".into(),
        ));
    }
    if !clean
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '/' | '-'))
    {
        return Err(AtlasError::Messaggio(
            "Il nome del modello può contenere solo lettere, cifre e `._:/-`.".into(),
        ));
    }
    Ok(clean.to_string())
}

/// Verifica integrità minima di un file modello GGUF locale prima dell'uso o del commit finale.
///
/// Controlla che il file esista, abbia dimensione `>= 1 MB` (esclude download troncati o pagine
/// HTML di errore) e inizi esattamente con i 4 byte magic ASCII `GGUF`.
pub fn is_valid_gguf_file(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if meta.len() < 1_024 * 1_024 {
        return false;
    }
    let Ok(mut f) = File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 4];
    f.read_exact(&mut magic).is_ok() && &magic == b"GGUF"
}

/// Individua il percorso dell'eseguibile `ollama` nel `PATH` o nelle cartelle standard del OS.
///
/// # Vincoli di piattaforma
/// Restituisce sempre `None` su Android e iOS dove Ollama Desktop non è eseguibile.
/// Su Windows controlla `LOCALAPPDATA\Programs\Ollama` e `ProgramFiles\Ollama`;
/// su macOS il bundle `/Applications/Ollama.app`, Homebrew e `/usr/local/bin`;
/// su Linux `/usr/local/bin` e `/usr/bin`.
pub fn detect_ollama_binary() -> Option<String> {
    if cfg!(any(target_os = "android", target_os = "ios")) {
        return None;
    }

    let bin_name = if cfg!(target_os = "windows") {
        "ollama.exe"
    } else {
        "ollama"
    };

    if let Some(path_env) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_env) {
            let cand = dir.join(bin_name);
            if cand.is_file() {
                return Some(cand.to_string_lossy().to_string());
            }
        }
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    if cfg!(target_os = "windows") {
        if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
            candidates.push(PathBuf::from(local_app).join("Programs/Ollama/ollama.exe"));
        }
        if let Ok(prog) = std::env::var("ProgramFiles") {
            candidates.push(PathBuf::from(prog).join("Ollama/ollama.exe"));
        }
    } else if cfg!(target_os = "macos") {
        candidates.push(PathBuf::from(
            "/Applications/Ollama.app/Contents/Resources/ollama",
        ));
        candidates.push(PathBuf::from("/opt/homebrew/bin/ollama"));
        candidates.push(PathBuf::from("/usr/local/bin/ollama"));
    } else {
        candidates.push(PathBuf::from("/usr/local/bin/ollama"));
        candidates.push(PathBuf::from("/usr/bin/ollama"));
    }

    candidates
        .into_iter()
        .find(|p| p.is_file())
        .map(|p| p.to_string_lossy().to_string())
}

/// Cerca lo script guidato ufficiale di installazione Ollama in `integrations/ollama/`.
///
/// Risale alcune directory antenate partendo sia da `current_dir` sia dal percorso
/// dell'eseguibile (`current_exe`) per funzionare sia in sviluppo sia nei pacchetti installati.
/// Restituisce `None` su piattaforme mobile (`android`/`ios`).
pub fn find_install_script_path() -> Option<String> {
    if cfg!(any(target_os = "android", target_os = "ios")) {
        return None;
    }
    let rel = if cfg!(target_os = "windows") {
        Path::new("integrations").join("ollama").join("install.ps1")
    } else {
        Path::new("integrations").join("ollama").join("install.sh")
    };

    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        roots.extend(cwd.ancestors().take(4).map(Path::to_path_buf));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            roots.extend(parent.ancestors().take(5).map(Path::to_path_buf));
        }
    }

    for root in roots {
        let cand = root.join(&rel);
        if cand.is_file() {
            return Some(cand.to_string_lossy().to_string());
        }
    }
    None
}

/// Restituisce il percorso assoluto della cartella `slm_models` adiacente al database `MemoriaStore`.
fn slm_models_dir(store: &MemoriaStore) -> PathBuf {
    store
        .file_path()
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(SLM_MODELS_DIR)
}

/// Formatta un valore metrico eterogeneo (`Intero`, `Decimale` con 1 cifra, `Testo`) per il testo UI/offline.
fn fmt_metric(v: &ValoreMetrico) -> String {
    match v {
        ValoreMetrico::Intero(n) => n.to_string(),
        ValoreMetrico::Decimale(f) => format!("{f:.1}"),
        ValoreMetrico::Testo(s) => s.clone(),
    }
}

/// Indica se il profilo dispositivo corrisponde a una piattaforma mobile, TV o automotive.
fn is_mobile_or_tv_kind(kind: &str) -> bool {
    matches!(kind, "smartphone" | "tablet" | "fire_tv" | "smart_tv" | "car")
}

// ============================================================================
// 3. Livello 1, 2 e 3: Diagnostica, Installazione, Mesh LAN & Download SLM
// ============================================================================

/// Costruisce lo stato completo dell'AI on-device (Livello 3) verificando RAM e modelli locali.
///
/// Scansiona il catalogo `SLM_CATALOG`, verifica la validità di ogni `.gguf` presente su disco,
/// seleziona il modello preferito salvato in `META_ACTIVE_SLM_ID` (o il primo valido disponibile)
/// e adatta il messaggio di stato al tipo di piattaforma (Android, iOS, Desktop con o senza
/// feature `embedded-slm`).
///
/// # Effetti collaterali
/// Esegue letture filesystem (`metadata` + magic header) e telemetria hardware da `SistemaService`.
pub fn get_on_device_slm_status(
    store: &MemoriaStore,
    sistema: &SistemaService,
) -> OnDeviceSlmStatus {
    let profile = sistema.ottieni_profilo_dispositivo(false);
    let stats = sistema.ottieni_stato();
    let ram_gb = if profile.ram_total_gb > 0.1 {
        profile.ram_total_gb
    } else {
        stats.ram_total_gb
    };
    let eligible = ram_gb >= SLM_MIN_RAM_GB;
    let dir = slm_models_dir(store);
    let preferred_id = store.get_meta_value(META_ACTIVE_SLM_ID);

    let mut catalog = Vec::with_capacity(SLM_CATALOG.len());
    let mut ready_item: Option<OnDeviceSlmCatalogItem> = None;

    for spec in SLM_CATALOG {
        let local_file = dir.join(spec.file_name);
        let downloaded = is_valid_gguf_file(&local_file);
        let item = OnDeviceSlmCatalogItem {
            id: spec.id.to_string(),
            name: spec.name.to_string(),
            size_mb: spec.size_mb,
            min_ram_gb: spec.min_ram_gb,
            file_name: spec.file_name.to_string(),
            download_url: spec.download_url.to_string(),
            description: spec.description.to_string(),
            downloaded,
            local_path: if downloaded {
                Some(local_file.to_string_lossy().to_string())
            } else {
                None
            },
        };
        if downloaded {
            let is_pref = preferred_id.as_deref() == Some(spec.id);
            if is_pref || ready_item.is_none() {
                ready_item = Some(item.clone());
            }
        }
        catalog.push(item);
    }

    let backend = if cfg!(target_os = "android") {
        "android_aicore_or_gguf"
    } else if cfg!(target_os = "ios") {
        "ios_coreml_or_gguf"
    } else if cfg!(feature = "embedded-slm") {
        "embedded_slm_gguf"
    } else {
        "gguf_on_demand"
    };

    let embedded_feature_enabled = cfg!(feature = "embedded-slm");
    let model_ready = ready_item.is_some();
    let active_model_id = ready_item.as_ref().map(|i| i.id.clone());
    let model_path = ready_item.and_then(|i| i.local_path);

    let status_message = if !eligible {
        format!(
            "RAM rilevata ({ram_gb:.1} GB) inferiore alla soglia consigliata (>= 6 GB) per SLM GGUF locali; attivo solo fallback Mesh/Offline."
        )
    } else if model_ready {
        format!(
            "Modello on-device {} pronto localmente ({ram_gb:.1} GB RAM).",
            active_model_id.as_deref().unwrap_or("SLM")
        )
    } else if cfg!(target_os = "android") {
        format!(
            "Dispositivo idoneo ({ram_gb:.1} GB RAM): pronto per bridge nativo Android AICore/MediaPipe o download Q4_K_M on-demand."
        )
    } else if cfg!(target_os = "ios") {
        format!(
            "Dispositivo idoneo ({ram_gb:.1} GB RAM): pronto per CoreML/Foundation Models o modello Q4_K_M on-demand."
        )
    } else {
        format!(
            "Dispositivo idoneo ({ram_gb:.1} GB RAM): puoi scaricare on-demand un modello Q4_K_M compatto (1B–1.5B)."
        )
    };

    OnDeviceSlmStatus {
        supported: eligible || cfg!(any(target_os = "android", target_os = "ios")),
        embedded_feature_enabled,
        backend: backend.to_string(),
        device_ram_gb: ram_gb,
        eligible_for_slm: eligible,
        active_model_id,
        model_ready,
        model_path,
        status_message,
        catalog,
    }
}

/// Interroga in sicurezza i modelli Ollama esposti dai peer **ATLAS Mesh** associati in LAN.
///
/// Per ogni peer registrato in `MeshService`:
/// - recupera il PIN di pairing dal vault/store (senza esporlo nei messaggi di errore);
/// - invia `GET /api/local-ai/status` con header `X-Atlas-Mesh-Pin`, `Accept-Encoding: identity`
///   (previene problemi di decompressione su bridge embedded/proxy LAN) e timeout `1400 ms`;
/// - popola i modelli con `uid` nel formato `mesh::<peer_id>::<model_id>` per distinguerli
///   dai modelli locali e cloud.
///
/// # Valore restituito
/// Lista di `MeshLocalAiNode` comprensiva anche dei peer offline o non autorizzati, con
/// relativo messaggio diagnostico leggibile in UI.
pub async fn discover_mesh_nodes(
    store: &MemoriaStore,
    mesh: &MeshService,
    client: &reqwest::Client,
) -> Vec<MeshLocalAiNode> {
    let peers = mesh.list_peers(store);
    let mut out = Vec::new();
    for peer in peers {
        let Some(pin) = mesh.get_peer_pin(store, &peer.id) else {
            out.push(MeshLocalAiNode {
                peer_id: peer.id,
                peer_name: peer.name,
                endpoint_url: peer.endpoint_url,
                ok: false,
                models: Vec::new(),
                embedding_models: Vec::new(),
                message: "PIN pairing Mesh mancante.".to_string(),
            });
            continue;
        };

        let url = format!("{}/api/local-ai/status", peer.endpoint_url.trim_end_matches('/'));
        match client
            .get(&url)
            .header("X-Atlas-Mesh-Pin", pin)
            .header("Accept-Encoding", "identity")
            .timeout(Duration::from_millis(1400))
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(payload) = resp.json::<Value>().await {
                    let ok = payload.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
                    let mut models = Vec::new();
                    if let Some(arr) = payload.get("models").and_then(|v| v.as_array()) {
                        for m in arr {
                            let id = m.get("id").and_then(|v| v.as_str()).unwrap_or("").trim();
                            if id.is_empty() {
                                continue;
                            }
                            models.push(ModelloAi {
                                uid: format!("mesh::{}::{}", peer.id, id),
                                provider: "mesh_local".to_string(),
                                provider_label: provider_label("mesh_local").to_string(),
                                id: id.to_string(),
                                label: format!("{id} (Mesh · {})", peer.name),
                            });
                        }
                    }
                    let embedding_models = payload
                        .get("embedding_models")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|x| x.as_str().map(str::to_string))
                                .collect()
                        })
                        .unwrap_or_default();
                    let message = payload
                        .get("message")
                        .and_then(|v| v.as_str())
                        .unwrap_or(if ok {
                            "Host Ollama Mesh raggiungibile"
                        } else {
                            "Host Ollama spento sul peer"
                        })
                        .to_string();

                    out.push(MeshLocalAiNode {
                        peer_id: peer.id,
                        peer_name: peer.name,
                        endpoint_url: peer.endpoint_url,
                        ok: ok && !models.is_empty(),
                        models,
                        embedding_models,
                        message,
                    });
                } else {
                    out.push(MeshLocalAiNode {
                        peer_id: peer.id,
                        peer_name: peer.name,
                        endpoint_url: peer.endpoint_url,
                        ok: false,
                        models: Vec::new(),
                        embedding_models: Vec::new(),
                        message: "Risposta status Mesh non valida.".to_string(),
                    });
                }
            }
            Ok(resp) => {
                out.push(MeshLocalAiNode {
                    peer_id: peer.id,
                    peer_name: peer.name,
                    endpoint_url: peer.endpoint_url,
                    ok: false,
                    models: Vec::new(),
                    embedding_models: Vec::new(),
                    message: format!("Autorizzazione o endpoint Mesh HTTP {}", resp.status().as_u16()),
                });
            }
            Err(err) => {
                out.push(MeshLocalAiNode {
                    peer_id: peer.id,
                    peer_name: peer.name,
                    endpoint_url: peer.endpoint_url,
                    ok: false,
                    models: Vec::new(),
                    embedding_models: Vec::new(),
                    message: format!("Peer non raggiungibile ({err})"),
                });
            }
        }
    }
    out
}

/// Estrae la porta TCP da un elenco di token TXT mDNS cercando la voce `port=<numero>`.
fn parse_mdns_txt_port(tokens: &[String]) -> Option<u16> {
    for t in tokens {
        if let Some(raw) = t.strip_prefix("port=") {
            if let Ok(p) = raw.trim().parse::<u16>() {
                if p > 0 {
                    return Some(p);
                }
            }
        }
    }
    None
}

/// Classifica un pacchetto mDNS grezzo come candidato `atlas_mesh` (porta default `47821`)
/// oppure `ollama_lan` (porta default `11434`).
///
/// Restituisce `None` se l'IP è vuoto o se i token non corrispondono ai servizi AI riconosciuti.
pub fn classify_mdns_mesh_packet(
    ip: &str,
    tokens: &[String],
) -> Option<MeshLanDiscoveryCandidate> {
    let clean_ip = ip.trim();
    if clean_ip.is_empty() {
        return None;
    }
    let joined = tokens.join(" ").to_ascii_lowercase();
    let txt_port = parse_mdns_txt_port(tokens);

    if joined.contains("atlas-mesh") || joined.contains("atlas_mesh") {
        let port = txt_port.unwrap_or(47821);
        let detail = tokens.iter().take(4).cloned().collect::<Vec<_>>().join(" · ");
        return Some(MeshLanDiscoveryCandidate {
            name: format!("ATLAS Mesh ({clean_ip})"),
            kind: "atlas_mesh".to_string(),
            endpoint_url: format!("http://{clean_ip}:{port}"),
            ip: clean_ip.to_string(),
            port,
            detail,
        });
    }

    if joined.contains("_ollama") || joined.contains("ollama") {
        let port = txt_port.unwrap_or(11434);
        let detail = tokens.iter().take(4).cloned().collect::<Vec<_>>().join(" · ");
        return Some(MeshLanDiscoveryCandidate {
            name: format!("Ollama LAN ({clean_ip})"),
            kind: "ollama_lan".to_string(),
            endpoint_url: format!("http://{clean_ip}:{port}"),
            ip: clean_ip.to_string(),
            port,
            detail,
        });
    }

    None
}

/// Esegue auto-discovery mDNS Wi-Fi (`224.0.0.251:5353`) per nodi ATLAS Mesh e Ollama LAN.
///
/// # Flusso
/// 1. Avvia una scansione mDNS bloccante in `spawn_blocking` (`650 ms`) cercando servizi
///    `_atlas-mesh._tcp.local`, `_ollama._tcp.local` e `_http._tcp.local`.
/// 2. Classifica i pacchetti ricevuti deduplicando per chiave `<kind>|<endpoint_url>`.
/// 3. Sugli IP scoperti (massimo 12 per contenere i tempi), esegue un probe HTTP best-effort
///    (`450 ms`) su `:47821/api/health` e `:11434/api/tags` per confermare servizi attivi che
///    non pubblicano record TXT completi.
pub async fn discover_lan_mesh_candidates(
    client: &reqwest::Client,
) -> Vec<MeshLanDiscoveryCandidate> {
    let packets = tokio::task::spawn_blocking(|| {
        scan_mdns_lan_packets(
            &[
                "_atlas-mesh._tcp.local",
                "_ollama._tcp.local",
                "_http._tcp.local",
            ],
            650,
        )
    })
    .await
    .unwrap_or_default();

    let mut candidates: Vec<MeshLanDiscoveryCandidate> = Vec::new();
    let mut seen_endpoints: HashSet<String> = HashSet::new();
    let mut discovered_ips: Vec<String> = Vec::new();

    for (ip, tokens) in &packets {
        if !ip.is_empty() && !discovered_ips.contains(ip) {
            discovered_ips.push(ip.clone());
        }
        if let Some(cand) = classify_mdns_mesh_packet(ip, tokens) {
            if seen_endpoints.insert(format!("{}|{}", cand.kind, cand.endpoint_url)) {
                candidates.push(cand);
            }
        }
    }

    // Probe HTTP rapido best-effort su eventuali IP mDNS individuati per confermare Mesh (:47821) o Ollama (:11434)
    for ip in discovered_ips.into_iter().take(12) {
        let mesh_url = format!("http://{ip}:47821");
        if !seen_endpoints.contains(&format!("atlas_mesh|{mesh_url}")) {
            if let Ok(resp) = client
                .get(format!("{mesh_url}/api/health"))
                .header("Accept-Encoding", "identity")
                .timeout(Duration::from_millis(450))
                .send()
                .await
            {
                if resp.status().is_success() {
                    if let Ok(val) = resp.json::<Value>().await {
                        if val.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
                            let host = val
                                .get("app")
                                .and_then(|v| v.as_str())
                                .unwrap_or("ATLAS Peer");
                            let cand = MeshLanDiscoveryCandidate {
                                name: format!("{host} ({ip})"),
                                kind: "atlas_mesh".to_string(),
                                endpoint_url: mesh_url.clone(),
                                ip: ip.clone(),
                                port: 47821,
                                detail: "Confermato via /api/health mDNS".to_string(),
                            };
                            seen_endpoints.insert(format!("atlas_mesh|{mesh_url}"));
                            candidates.push(cand);
                        }
                    }
                }
            }
        }

        let ollama_url = format!("http://{ip}:11434");
        if !seen_endpoints.contains(&format!("ollama_lan|{ollama_url}")) {
            if let Ok(resp) = client
                .get(format!("{ollama_url}/api/tags"))
                .header("Accept-Encoding", "identity")
                .timeout(Duration::from_millis(450))
                .send()
                .await
            {
                if resp.status().is_success() {
                    if let Ok(val) = resp.json::<Value>().await {
                        let count = val
                            .get("models")
                            .and_then(|v| v.as_array())
                            .map(Vec::len)
                            .unwrap_or(0);
                        let cand = MeshLanDiscoveryCandidate {
                            name: format!("Ollama LAN ({ip})"),
                            kind: "ollama_lan".to_string(),
                            endpoint_url: ollama_url.clone(),
                            ip: ip.clone(),
                            port: 11434,
                            detail: format!("{count} modelli Ollama disponibili"),
                        };
                        seen_endpoints.insert(format!("ollama_lan|{ollama_url}"));
                        candidates.push(cand);
                    }
                }
            }
        }
    }

    candidates
}

/// Raccoglie la diagnostica unificata Ollama Multipiattaforma per i Livelli 1, 2 e 3.
///
/// Combina profilo hardware/RAM (`SistemaService`), stato del binario e dello script di
/// installazione Desktop, modelli locali attivi, nodi ATLAS Mesh LAN e stato SLM on-device.
pub async fn build_local_ai_guide(
    store: &MemoriaStore,
    sistema: &SistemaService,
    mesh: &MeshService,
    client: &reqwest::Client,
) -> LocalAiGuide {
    let imp = store.impostazioni();
    let profile = sistema.ottieni_profilo_dispositivo(false);
    let stats = sistema.ottieni_stato();
    let ram_total_gb = if profile.ram_total_gb > 0.1 {
        profile.ram_total_gb
    } else {
        stats.ram_total_gb
    };
    let (rec_model, rec_label, rec_embed, ram_tier, rec_notes) =
        recommend_ollama_model(ram_total_gb);

    let binary_path = detect_ollama_binary();
    let endpoint = normalize_local_api_base(&imp.local_ai_url);

    let (server_running, backend_kind, installed_models, installed_embedding_models) =
        match discover_local_models(client, &endpoint).await {
            Ok((chat, emb, kind)) => (true, kind, chat, emb),
            Err(_) => (false, "offline".to_string(), Vec::new(), Vec::new()),
        };

    let mesh_nodes = discover_mesh_nodes(store, mesh, client).await;
    let slm_status = get_on_device_slm_status(store, sistema);

    LocalAiGuide {
        platform: profile.device_kind.clone(),
        is_desktop: !is_mobile_or_tv_kind(&profile.device_kind),
        ram_total_gb,
        ram_tier_label: ram_tier.to_string(),
        recommended_model: rec_model.to_string(),
        recommended_label: rec_label.to_string(),
        recommended_embed_model: rec_embed.to_string(),
        recommendation_notes: rec_notes.to_string(),
        ollama_binary_installed: binary_path.is_some(),
        ollama_binary_path: binary_path,
        install_script_path: find_install_script_path(),
        server_running,
        endpoint,
        backend_kind,
        installed_models,
        installed_embedding_models,
        mesh_nodes,
        slm_status,
    }
}

/// Avvia il demone `ollama serve` in background su Desktop se installato e non ancora raggiungibile.
///
/// # Comportamento e piattaforme
/// - Se l'endpoint locale risponde già, restituisce successo immediato senza spawn duplicati.
/// - Su Android e iOS ritorna esito negativo invitando all'uso di Mesh LAN o SLM On-Device.
/// - Su Windows imposta `CREATE_NO_WINDOW | DETACHED_PROCESS` per evitare finestre console residue.
/// - Dopo lo spawn esegue fino a 10 controlli ogni `450 ms` (~4.5 secondi totali) in attesa che
///   `/api/tags` diventi pronto.
pub async fn start_local_ollama(
    store: &MemoriaStore,
    client: &reqwest::Client,
) -> LocalAiActionResult {
    let endpoint = normalize_local_api_base(&store.impostazioni().local_ai_url);
    if discover_local_models(client, &endpoint).await.is_ok() {
        return LocalAiActionResult {
            ok: true,
            action: "start_ollama".to_string(),
            message: format!("Server Ollama già attivo su {endpoint}."),
            model: None,
        };
    }

    if cfg!(any(target_os = "android", target_os = "ios")) {
        return LocalAiActionResult {
            ok: false,
            action: "start_ollama".to_string(),
            message: "L'avvio di Ollama è disponibile sui nodi Desktop; su mobile usa Ollama Mesh LAN o SLM On-Device.".to_string(),
            model: None,
        };
    }

    let Some(bin) = detect_ollama_binary() else {
        return LocalAiActionResult {
            ok: false,
            action: "start_ollama".to_string(),
            message: "Binario `ollama` non rilevato sul PC: usa 'Installa Ollama' prima di avviare il servizio.".to_string(),
            model: None,
        };
    };

    let mut cmd = Command::new(&bin);
    cmd.arg("serve")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        cmd.creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS);
    }

    if let Err(err) = cmd.spawn() {
        return LocalAiActionResult {
            ok: false,
            action: "start_ollama".to_string(),
            message: format!("Impossibile avviare `{bin} serve`: {err}"),
            model: None,
        };
    }

    for _ in 0..10 {
        tokio::time::sleep(Duration::from_millis(450)).await;
        if discover_local_models(client, &endpoint).await.is_ok() {
            return LocalAiActionResult {
                ok: true,
                action: "start_ollama".to_string(),
                message: format!("Ollama avviato e pronto su {endpoint}."),
                model: None,
            };
        }
    }

    LocalAiActionResult {
        ok: false,
        action: "start_ollama".to_string(),
        message: "Processo `ollama serve` avviato ma l'endpoint non risponde ancora; attendi qualche secondo e premi Verifica Connessione.".to_string(),
        model: None,
    }
}

/// Avvia lo script leggero `integrations/ollama/install.{ps1,sh}` per installare Ollama su Desktop.
///
/// Su Windows invoca `powershell.exe -NoProfile -ExecutionPolicy Bypass -File <script>`;
/// su macOS/Linux invoca `sh <script>`. Lo script viene avviato in modo asincrono non bloccante.
/// Su Android/iOS o se lo script non è presente, restituisce `ok: false` con istruzioni utili.
pub fn install_local_ollama() -> LocalAiActionResult {
    if cfg!(any(target_os = "android", target_os = "ios")) {
        return LocalAiActionResult {
            ok: false,
            action: "install_ollama".to_string(),
            message: "Ollama Desktop si installa solo su Windows, macOS o Linux.".to_string(),
            model: None,
        };
    }

    let Some(script_path) = find_install_script_path() else {
        return LocalAiActionResult {
            ok: false,
            action: "install_ollama".to_string(),
            message: "Script `integrations/ollama/install` non trovato nella directory dell'applicazione. Scarica Ollama da https://ollama.com/download.".to_string(),
            model: None,
        };
    };

    #[cfg(target_os = "windows")]
    let spawn_res = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            &script_path,
        ])
        .stdin(Stdio::null())
        .spawn();

    #[cfg(not(target_os = "windows"))]
    let spawn_res = Command::new("sh")
        .arg(&script_path)
        .stdin(Stdio::null())
        .spawn();

    match spawn_res {
        Ok(_) => LocalAiActionResult {
            ok: true,
            action: "install_ollama".to_string(),
            message: format!(
                "Installazione guidata avviata tramite `{script_path}`. Al termine premi 'Avvia Ollama' o 'Verifica Connessione'."
            ),
            model: None,
        },
        Err(err) => LocalAiActionResult {
            ok: false,
            action: "install_ollama".to_string(),
            message: format!("Errore avvio script `{script_path}`: {err}"),
            model: None,
        },
    }
}

/// Scarica un modello su Ollama Desktop invocando l'endpoint HTTP nativo `POST /api/pull`.
///
/// # Sicurezza e timeout
/// - Valida prima il tag tramite `validate_ollama_model_tag` per bloccare caratteri pericolosi.
/// - Usa `stream: false` con timeout esteso a `900 s` (15 minuti) per gestire modelli 7B–14B.
/// - Controlla anche il campo JSON `error` nelle risposte HTTP 200 di Ollama.
pub async fn pull_local_ollama_model(
    store: &MemoriaStore,
    client: &reqwest::Client,
    raw_model: &str,
) -> LocalAiActionResult {
    let model = match validate_ollama_model_tag(raw_model) {
        Ok(m) => m,
        Err(e) => {
            return LocalAiActionResult {
                ok: false,
                action: "pull_model".to_string(),
                message: e.to_string(),
                model: None,
            }
        }
    };

    let endpoint = normalize_local_api_base(&store.impostazioni().local_ai_url);
    let root = endpoint.trim_end_matches("/v1");
    let pull_url = format!("{root}/api/pull");

    let resp = match client
        .post(&pull_url)
        .json(&json!({ "name": model, "stream": false }))
        .timeout(Duration::from_secs(900))
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return LocalAiActionResult {
                ok: false,
                action: "pull_model".to_string(),
                message: format!("Impossibile contattare Ollama su {root}: {e}"),
                model: Some(model),
            }
        }
    };

    let status = resp.status();
    let body_txt = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return LocalAiActionResult {
            ok: false,
            action: "pull_model".to_string(),
            message: format!("Download modello `{model}` fallito (HTTP {}): {body_txt}", status.as_u16()),
            model: Some(model),
        };
    }

    if let Ok(val) = serde_json::from_str::<Value>(&body_txt) {
        if let Some(err) = val.get("error").and_then(|v| v.as_str()) {
            return LocalAiActionResult {
                ok: false,
                action: "pull_model".to_string(),
                message: format!("Errore Ollama durante pull `{model}`: {err}"),
                model: Some(model),
            };
        }
    }

    LocalAiActionResult {
        ok: true,
        action: "pull_model".to_string(),
        message: format!("Modello `{model}` scaricato e pronto su Ollama."),
        model: Some(model),
    }
}

/// Scarica on-demand un modello SLM `Q4_K_M` solo se la RAM fisica soddisfa `SLM_MIN_RAM_GB`.
///
/// # Garantire integrità e atomicità
/// 1. Verifica che `model_id` appartenga al catalogo gratuito `SLM_CATALOG` e che il dispositivo sia idoneo.
/// 2. Se il file `.gguf` finale esiste già ed è valido, aggiorna `META_ACTIVE_SLM_ID` e termina.
/// 3. Scrive lo stream HTTP (timeout `1800 s`) su un file temporaneo `<nome>.part`, rimuovendolo
///    in caso di errori di rete o scrittura I/O.
/// 4. Verifica dimensione >= 1 MB e firma magica `GGUF` sul `.part`, poi esegue `fs::rename` atomico.
///
/// # Effetti collaterali
/// Crea directory `slm_models`, scrive/rinomina file di grandi dimensioni (800–1000 MB) e
/// aggiorna i metadata in `MemoriaStore`.
pub async fn download_on_device_slm_model(
    store: &MemoriaStore,
    sistema: &SistemaService,
    client: &reqwest::Client,
    model_id: &str,
) -> LocalAiActionResult {
    let clean_id = model_id.trim();
    let Some(spec) = SLM_CATALOG.iter().find(|s| s.id == clean_id) else {
        return LocalAiActionResult {
            ok: false,
            action: "download_slm".to_string(),
            message: "Modello SLM non presente nel catalogo gratuito ATLAS.".to_string(),
            model: Some(clean_id.to_string()),
        };
    };

    let status = get_on_device_slm_status(store, sistema);
    if !status.eligible_for_slm {
        return LocalAiActionResult {
            ok: false,
            action: "download_slm".to_string(),
            message: format!(
                "Dispositivo con {:.1} GB RAM: il download GGUF on-demand richiede almeno 6 GB di RAM fisica.",
                status.device_ram_gb
            ),
            model: Some(spec.id.to_string()),
        };
    }

    let dir = slm_models_dir(store);
    if let Err(err) = fs::create_dir_all(&dir) {
        return LocalAiActionResult {
            ok: false,
            action: "download_slm".to_string(),
            message: format!("Impossibile creare cartella SLM locali: {err}"),
            model: Some(spec.id.to_string()),
        };
    }

    let final_path = dir.join(spec.file_name);
    if is_valid_gguf_file(&final_path) {
        let _ = store.set_meta_value(META_ACTIVE_SLM_ID, spec.id);
        return LocalAiActionResult {
            ok: true,
            action: "download_slm".to_string(),
            message: format!("Modello `{}` già presente e pronto on-device.", spec.name),
            model: Some(spec.id.to_string()),
        };
    }

    let part_path = dir.join(format!("{}.part", spec.file_name));
    let resp = match client
        .get(spec.download_url)
        .timeout(Duration::from_secs(1800))
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return LocalAiActionResult {
                ok: false,
                action: "download_slm".to_string(),
                message: format!("Download SLM fallito: {e}"),
                model: Some(spec.id.to_string()),
            }
        }
    };

    if !resp.status().is_success() {
        return LocalAiActionResult {
            ok: false,
            action: "download_slm".to_string(),
            message: format!("Download SLM HTTP {}", resp.status().as_u16()),
            model: Some(spec.id.to_string()),
        };
    }

    let mut file = match File::create(&part_path) {
        Ok(f) => f,
        Err(e) => {
            return LocalAiActionResult {
                ok: false,
                action: "download_slm".to_string(),
                message: format!("Errore apertura file temporaneo SLM: {e}"),
                model: Some(spec.id.to_string()),
            }
        }
    };

    let mut stream = resp.bytes_stream();
    while let Some(chunk_res) = stream.next().await {
        match chunk_res {
            Ok(bytes) => {
                if let Err(e) = file.write_all(&bytes) {
                    let _ = fs::remove_file(&part_path);
                    return LocalAiActionResult {
                        ok: false,
                        action: "download_slm".to_string(),
                        message: format!("Errore scrittura file SLM: {e}"),
                        model: Some(spec.id.to_string()),
                    };
                }
            }
            Err(e) => {
                let _ = fs::remove_file(&part_path);
                return LocalAiActionResult {
                    ok: false,
                    action: "download_slm".to_string(),
                    message: format!("Connessione interrotta durante il download SLM: {e}"),
                    model: Some(spec.id.to_string()),
                };
            }
        }
    }
    let _ = file.flush();
    drop(file);

    if !is_valid_gguf_file(&part_path) {
        let _ = fs::remove_file(&part_path);
        return LocalAiActionResult {
            ok: false,
            action: "download_slm".to_string(),
            message: "File scaricato non valido (header GGUF mancante).".to_string(),
            model: Some(spec.id.to_string()),
        };
    }

    if let Err(e) = fs::rename(&part_path, &final_path) {
        let _ = fs::remove_file(&part_path);
        return LocalAiActionResult {
            ok: false,
            action: "download_slm".to_string(),
            message: format!("Errore salvataggio modello SLM: {e}"),
            model: Some(spec.id.to_string()),
        };
    }

    let _ = store.set_meta_value(META_ACTIVE_SLM_ID, spec.id);
    LocalAiActionResult {
        ok: true,
        action: "download_slm".to_string(),
        message: format!("Modello SLM `{}` scaricato on-device e pronto offline.", spec.name),
        model: Some(spec.id.to_string()),
    }
}

/// Rimuove dallo storage locale il file `.gguf` del modello SLM indicato liberando spazio disco.
///
/// Non fallisce se il file era già stato eliminato manualmente; segnala errore solo per ID
/// sconosciuti o errori di permesso/I/O durante `fs::remove_file`.
pub fn delete_on_device_slm_model(store: &MemoriaStore, model_id: &str) -> LocalAiActionResult {
    let clean_id = model_id.trim();
    let Some(spec) = SLM_CATALOG.iter().find(|s| s.id == clean_id) else {
        return LocalAiActionResult {
            ok: false,
            action: "delete_slm".to_string(),
            message: "Modello SLM sconosciuto.".to_string(),
            model: Some(clean_id.to_string()),
        };
    };
    let target = slm_models_dir(store).join(spec.file_name);
    if target.exists() {
        if let Err(err) = fs::remove_file(&target) {
            return LocalAiActionResult {
                ok: false,
                action: "delete_slm".to_string(),
                message: format!("Impossibile rimuovere `{}`: {err}", spec.file_name),
                model: Some(spec.id.to_string()),
            };
        }
    }
    LocalAiActionResult {
        ok: true,
        action: "delete_slm".to_string(),
        message: format!("Modello `{}` rimosso dallo storage locale.", spec.name),
        model: Some(spec.id.to_string()),
    }
}

/// Rileva un runner locale compatibile `llama.cpp` (`llama-cli`, `llama`, `main`, `llamafile`) per SLM GGUF offline.
///
/// Ordine di ricerca:
/// 1. Variabile d'ambiente esplicita `ATLAS_SLM_RUNNER`;
/// 2. Cartella dati applicazione `slm_bin/`;
/// 3. Percorsi presenti nel `PATH` di sistema.
pub fn detect_embedded_slm_runner(store: &MemoriaStore) -> Option<PathBuf> {
    if let Ok(custom) = std::env::var("ATLAS_SLM_RUNNER") {
        let p = PathBuf::from(custom.trim());
        if p.is_file() {
            return Some(p);
        }
    }

    let bin_dir = store
        .file_path()
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("slm_bin");
    let exe_names = if cfg!(target_os = "windows") {
        ["llama-cli.exe", "main.exe", "llamafile.exe"]
    } else {
        ["llama-cli", "llama", "llamafile"]
    };

    for exe in exe_names {
        let in_data = bin_dir.join(exe);
        if in_data.is_file() {
            return Some(in_data);
        }
    }

    for exe in exe_names {
        if let Some(found) = find_binary_in_path(exe) {
            return Some(found);
        }
    }
    None
}

/// Cerca un eseguibile per nome scorrendo le directory elencate nella variabile d'ambiente `PATH`.
fn find_binary_in_path(bin: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&paths) {
        let full = dir.join(bin);
        if full.is_file() {
            return Some(full);
        }
    }
    None
}

/// Costruisce gli argomenti CLI sicuri (passati senza shell) per l'inferenza GGUF one-shot.
///
/// Adatta il numero di thread CPU in base al parallelismo disponibile (clamped tra 2 e 8),
/// limita la generazione a `256` token con contesto `2048` e temperatura `0.6`, disabilitando
/// l'eco del prompt (`--no-display-prompt`).
pub fn build_embedded_slm_cli_args(model_path: &str, full_prompt: &str) -> Vec<String> {
    let threads = std::thread::available_parallelism()
        .map(|n| n.get().clamp(2, 8))
        .unwrap_or(4);
    vec![
        "--model".to_string(),
        model_path.to_string(),
        "--prompt".to_string(),
        full_prompt.to_string(),
        "--n-predict".to_string(),
        "256".to_string(),
        "--ctx-size".to_string(),
        "2048".to_string(),
        "--threads".to_string(),
        threads.to_string(),
        "--temp".to_string(),
        "0.6".to_string(),
        "--no-display-prompt".to_string(),
    ]
}

/// Tenta la generazione locale on-device (Stadio 4) tramite modello GGUF `Q4_K_M` e runner `llama.cpp`.
///
/// Si attiva esclusivamente se:
/// - un modello GGUF valido è già pronto su disco (`status.model_ready`);
/// - la build abilita la feature `embedded-slm` oppure è valorizzata la variabile `ATLAS_SLM_RUNNER`;
/// - viene trovato un eseguibile runner valido.
///
/// Tronca il prompt di sistema a 1200 caratteri per contenere latenza e consumo RAM su CPU,
/// ed esegue il processo in `spawn_blocking` (con `CREATE_NO_WINDOW` su Windows).
///
/// # Valore restituito
/// `Some((testo_generato, model_id))` se l'inferenza riesce con output non vuoto; `None` altrimenti,
/// consentendo al chiamante di scendere allo Stadio 5 offline deterministico.
pub async fn try_generate_embedded_slm_for_chat(
    store: &MemoriaStore,
    sistema: &SistemaService,
    system_instruction: &str,
    user_message: &str,
) -> Option<(String, String)> {
    let status = get_on_device_slm_status(store, sistema);
    if !status.model_ready {
        return None;
    }
    if !(cfg!(feature = "embedded-slm") || std::env::var("ATLAS_SLM_RUNNER").is_ok()) {
        return None;
    }
    let model_path = status.model_path?;
    let model_id = status
        .active_model_id
        .unwrap_or_else(|| "slm_gguf".to_string());
    let runner = detect_embedded_slm_runner(store)?;

    let compact_sys: String = system_instruction.chars().take(1200).collect();
    let prompt_text = format!(
        "<|system|>\n{compact_sys}\n<|user|>\n{}\n<|assistant|>\n",
        user_message.trim()
    );
    let args = build_embedded_slm_cli_args(&model_path, &prompt_text);

    let out = tokio::task::spawn_blocking(move || {
        let mut cmd = Command::new(&runner);
        cmd.args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        cmd.output().ok()
    })
    .await
    .ok()??;

    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if text.is_empty() {
        return None;
    }
    Some((text, model_id))
}

// ============================================================================
// 4. Stadio 5: Fallback Deterministico 100% Offline su SQLite, RAG & Sistema
// ============================================================================

/// Costruisce una risposta offline deterministica (Stadio 5) senza alcun modello generativo.
///
/// Quando Cloud, Ollama locale, Mesh LAN e SLM on-device non sono disponibili, estrae
/// informazioni reali e verificabili interrogando localmente:
/// 1. Data e ora di sistema (se la domanda contiene riferimenti temporali);
/// 2. Telemetria hardware `SistemaService` (CPU, RAM, disco, batteria);
/// 3. Ultimo snapshot meteo locale in cache (`weather_context`, se valido);
/// 4. Appunti memorizzati con ranking per numero di keyword significative (>= 4 caratteri,
///    escluse stopword italiane comuni);
/// 5. Ricerca full-text FTS5 su tutta la memoria SQLite (`store.search_memory`);
/// 6. Ricerca locale FTS5 nei documenti RAG indicizzati (disattivando esplicitamente `local_ai_enabled`
///    per garantire assenza totale di chiamate di rete).
///
/// # Parametri
/// - `upstream_error`: descrizione dell'ultimo errore di rete/provider da mostrare in nota trasparente.
pub async fn build_deterministic_offline_reply(
    store: &MemoriaStore,
    sistema: &SistemaService,
    rag: &RagService,
    notifiche: &Arc<RegistroNotifiche>,
    messaggio: &str,
    weather_context: Option<&WeatherData>,
    upstream_error: &str,
) -> String {
    let q = messaggio.trim();
    let low = q.to_lowercase();
    let mut sections: Vec<String> = Vec::new();

    if low.contains("ora") || low.contains("giorno") || low.contains("data") || low.contains("che ore") {
        let now = chrono::Local::now();
        sections.push(format!(
            "Ora locale rilevata offline: **{}** del **{}**.",
            now.format("%H:%M"),
            now.format("%d/%m/%Y")
        ));
    }

    if low.contains("cpu")
        || low.contains("ram")
        || low.contains("batteria")
        || low.contains("disco")
        || low.contains("stato pc")
        || low.contains("sistema")
    {
        let st = sistema.ottieni_stato();
        let batt = st
            .battery_percent
            .map(|p| format!(" · Batteria {:.0}%", p))
            .unwrap_or_default();
        sections.push(format!(
            "Stato sistema locale: CPU **{:.1}%** · RAM **{:.1}/{:.1} GB** ({:.0}%) · Disco **{:.0}%**{batt}.",
            st.cpu, st.ram_used_gb, st.ram_total_gb, st.ram_percent, st.disk_percent
        ));
    }

    if low.contains("meteo") || low.contains("tempo") || low.contains("piov") || low.contains("temperatura") {
        if let Some(w) = weather_context.filter(|w| w.ok) {
            sections.push(format!(
                "Ultimo meteo locale per **{}**: **{}°C**, {} (percepita {}°C, umidità {}%, vento {} km/h).",
                w.citta,
                fmt_metric(&w.temp_c),
                w.desc,
                fmt_metric(&w.feels_like_c),
                fmt_metric(&w.humidity),
                fmt_metric(&w.wind_kmph)
            ));
        }
    }

    // Ricerca deterministica in memoria locale (appunti / chat salvate con matching multi-keyword + FTS5)
    let keywords: Vec<String> = q
        .split(|c: char| !c.is_alphanumeric())
        .map(|s| s.trim().to_lowercase())
        .filter(|s| {
            s.chars().count() >= 4
                && !matches!(
                    s.as_str(),
                    "quale" | "quali" | "quanto" | "quanta" | "come" | "dove" | "quando" | "sono"
                        | "della" | "delle" | "dello" | "degli" | "nella" | "nelle" | "sulla"
                        | "questo" | "questa" | "quello" | "quella" | "cosa" | "puoi" | "dimmi"
                )
        })
        .collect();

    let mem_data = store.carica();
    let mut scored_facts: Vec<(usize, String)> = mem_data
        .fatti
        .iter()
        .filter_map(|f| {
            let low_fact = f.testo.to_lowercase();
            let hits = keywords.iter().filter(|k| low_fact.contains(k.as_str())).count();
            if hits > 0 {
                Some((hits, f.testo.clone()))
            } else {
                None
            }
        })
        .collect();
    scored_facts.sort_by_key(|item| std::cmp::Reverse(item.0));

    let mut mem_lines: Vec<String> = scored_facts
        .into_iter()
        .take(3)
        .map(|(_, txt)| format!("- [Appunto] {txt}"))
        .collect();

    if mem_lines.is_empty() {
        let fts_hits = store.search_memory(q, 4);
        for h in fts_hits.hits.into_iter().take(3) {
            mem_lines.push(format!("- [{}] {}: {}", h.kind, h.title, h.snippet));
        }
    }
    if !mem_lines.is_empty() {
        sections.push(format!(
            "**Riscontri trovati offline nella tua memoria locale:**\n{}",
            mem_lines.join("\n")
        ));
    }

    // Ricerca deterministica nei documenti locali indicizzati (FTS5) forzando modalità senza rete
    let imp = store.impostazioni();
    let mut offline_imp = imp.clone();
    offline_imp.local_ai_enabled = false;
    if let Ok(rag_res) = rag.search(store, &offline_imp, q, 3).await {
        if !rag_res.hits.is_empty() {
            let doc_lines: Vec<String> = rag_res
                .hits
                .iter()
                .map(|h| format!("- **{} ({})**: {}", h.doc_name, h.page_label, h.snippet))
                .collect();
            sections.push(format!(
                "**Frammenti dai tuoi documenti indicizzati offline:**\n{}",
                doc_lines.join("\n")
            ));
        }
    }

    // Mantiene la firma uniforme con gli altri helper diagnostici anche se non registra errori qui
    let _ = notifiche;
    let body = if sections.is_empty() {
        format!(
            "Modalità Offline attiva: nessun provider Cloud, Ollama locale o nodo Mesh LAN ha risposto in questo momento ({upstream_error}).\n\n\
Puoi comunque consultare i tuoi **Appunti**, i **Documenti RAG** già indicizzati e lo **Stato Sistema**, oppure attivare **Ollama / Mesh / SLM On-Device** in **Widget → Sistema → Chiavi**."
        )
    } else {
        format!(
            "**Modalità Offline Deterministica** _(modelli generativi non raggiungibili: {upstream_error})_\n\n{}",
            sections.join("\n\n")
        )
    };
    body
}

// ============================================================================
// 5. Unit Test Livelli 1, 2 e 3
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifica che `recommend_ollama_model` selezioni la taglia corretta per ogni fascia RAM.
    #[test]
    fn test_recommend_ollama_model_per_ram() {
        assert_eq!(recommend_ollama_model(4.0).0, "llama3.2:1b");
        assert_eq!(recommend_ollama_model(8.0).0, "llama3.2:3b");
        assert_eq!(recommend_ollama_model(16.0).0, "qwen2.5:7b");
        assert_eq!(recommend_ollama_model(32.0).0, "qwen2.5:14b");
    }

    /// Verifica la protezione contro tag vuoti, flag CLI (`--help`), command injection e path traversal.
    #[test]
    fn test_validate_ollama_model_tag_sicurezza() {
        assert_eq!(
            validate_ollama_model_tag("qwen2.5:7b").unwrap(),
            "qwen2.5:7b"
        );
        assert_eq!(
            validate_ollama_model_tag("hf.co/user/model-q4:latest").unwrap(),
            "hf.co/user/model-q4:latest"
        );
        assert!(validate_ollama_model_tag("").is_err());
        assert!(validate_ollama_model_tag("--help").is_err());
        assert!(validate_ollama_model_tag("llama3; rm -rf /").is_err());
        assert!(validate_ollama_model_tag("../etc/passwd").is_err());
    }

    /// Verifica il controllo su dimensione minima + firma magica `GGUF` e la rimozione pulita del file.
    #[test]
    fn test_slm_gguf_validation_e_soglia_ram() {
        let dir = std::env::temp_dir().join(format!("atlas-slm-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let store = MemoriaStore::new(&dir);
        let sistema = SistemaService::new();

        let status = get_on_device_slm_status(&store, &sistema);
        assert!(!status.catalog.is_empty());
        assert!(!status.model_ready);

        // File troppo piccolo / senza header GGUF deve fallire
        let bad = dir.join(SLM_MODELS_DIR).join(SLM_CATALOG[0].file_name);
        let _ = fs::create_dir_all(bad.parent().unwrap());
        fs::write(&bad, b"NOT_GGUF").unwrap();
        assert!(!is_valid_gguf_file(&bad));

        // File >= 1 MB con magic "GGUF" deve risultare valido
        let mut ok_bytes = Vec::with_capacity(1_048_600);
        ok_bytes.extend_from_slice(b"GGUF");
        ok_bytes.resize(1_048_600, 0);
        fs::write(&bad, ok_bytes).unwrap();
        assert!(is_valid_gguf_file(&bad));

        let del = delete_on_device_slm_model(&store, SLM_CATALOG[0].id);
        assert!(del.ok);
        assert!(!bad.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    /// Verifica che il fallback deterministico offline recuperi sia fatti SQLite sia telemetria RAM.
    #[tokio::test]
    async fn test_deterministic_offline_reply_usa_memoria_e_sistema() {
        let dir = std::env::temp_dir().join(format!("atlas-offline-rep-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let store = MemoriaStore::new(&dir);
        store.aggiungi_fatto("Codice Wi-Fi ufficio Palermo: ATLAS-2026");
        let sistema = SistemaService::new();
        let rag = RagService::new(reqwest::Client::new());
        let notifiche = Arc::new(RegistroNotifiche::new());

        let reply = build_deterministic_offline_reply(
            &store,
            &sistema,
            &rag,
            &notifiche,
            "Qual è il codice Wi-Fi e quanta RAM usa il sistema?",
            None,
            "Rete assente",
        )
        .await;

        assert!(reply.contains("ATLAS-2026"));
        assert!(reply.contains("RAM"));

        let _ = fs::remove_dir_all(&dir);
    }

    /// Verifica la classificazione dei pacchetti mDNS per nodi ATLAS Mesh, Ollama LAN e servizi estranei.
    #[test]
    fn test_mdns_mesh_and_ollama_packet_parsing() {
        let tokens_mesh = vec![
            "pc-studio".to_string(),
            "_atlas-mesh._tcp.local".to_string(),
            "port=47821".to_string(),
            "kind=atlas_mesh".to_string(),
        ];
        let cand = classify_mdns_mesh_packet("192.168.1.44", &tokens_mesh).expect("mesh candidate");
        assert_eq!(cand.kind, "atlas_mesh");
        assert_eq!(cand.endpoint_url, "http://192.168.1.44:47821");

        let tokens_ollama = vec![
            "_ollama._tcp.local".to_string(),
            "port=11434".to_string(),
        ];
        let cand2 = classify_mdns_mesh_packet("192.168.1.80", &tokens_ollama).expect("ollama cand");
        assert_eq!(cand2.kind, "ollama_lan");
        assert_eq!(cand2.endpoint_url, "http://192.168.1.80:11434");

        assert!(classify_mdns_mesh_packet("192.168.1.2", &["printer.local".into()]).is_none());
    }

    /// Verifica che gli argomenti CLI per `llama.cpp` includano `--model` e `--no-display-prompt`.
    #[test]
    fn test_embedded_slm_cli_args_and_guardrail() {
        let args = build_embedded_slm_cli_args("/tmp/model.gguf", "Ciao ATLAS");
        assert!(args.windows(2).any(|w| w[0] == "--model" && w[1] == "/tmp/model.gguf"));
        assert!(args.contains(&"--no-display-prompt".to_string()));
    }
}
