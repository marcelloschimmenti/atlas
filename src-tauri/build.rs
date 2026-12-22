//! Script di build Tauri 2 per la generazione metadati e risorse native.
//!
//! ## Ruolo e flusso di compilazione
//! Cargo esegue questo script prima di compilare `atlas-tauri`. La chiamata a
//! `tauri_build::build()` legge `tauri.conf.json`, le icone e le configurazioni
//! di capability/permessi per generare gli artefatti necessari alla macro
//! `tauri::generate_context!()`:
//! - metadati e manifest dell'applicazione (es. risorse Win32 su Windows);
//! - schema delle capability e ACL per i comandi IPC;
//! - inclusione statica degli asset compilati dal frontend (`frontend/dist/`).
//!
//! Non contiene logica applicativa né dipendenze da rete: tutta la build
//! avviene localmente e in modo deterministico.

// ============================================================================
// 1. Entrypoint Script di Build
// ============================================================================

/// Esegue la fase di preparazione risorse richiesta dal framework Tauri 2.
///
/// ### Effetti collaterali
/// - Emette direttive `cargo:` su stdout e scrive artefatti nella directory
///   `OUT_DIR` gestita da Cargo.
/// - Interrompe la compilazione se `tauri.conf.json` o le risorse dichiarate
///   risultano mancanti o non valide.
fn main() {
    tauri_build::build();
}
