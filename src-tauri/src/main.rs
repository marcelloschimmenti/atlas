//! Entrypoint eseguibile desktop per la shell nativa Tauri 2 di ATLAS.
//!
//! ## Ruolo e architettura
//! Questo file è deliberatamente minimale perché tutta la logica applicativa,
//! i comandi IPC, la gestione della system tray, il bridge HTTP/SSE locale e
//! l'integrazione mobile (Android/iOS) risiedono nel crate libreria
//! `atlas_tauri_lib` (`src/lib.rs`). Mantenere un binario sottile garantisce
//! che la stessa logica di bootstrap sia riutilizzata sia dagli eseguibili
//! desktop sia dalle librerie dinamiche mobile (`cdylib`/`staticlib`).
//!
//! ## Comportamento su Windows
//! In compilazione di rilascio (`not(debug_assertions)`) viene impostato il
//! sottosistema grafico `"windows"` per evitare l'apertura di una console nera
//! accanto all'interfaccia grafica di ATLAS. Nelle build di debug la console
//! resta invece visibile per ispezionare log e panic in tempo reale.

// ============================================================================
// 1. Attributi di Sottosistema Windows
// ============================================================================

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// ============================================================================
// 2. Entrypoint Principale
// ============================================================================

/// Avvia la shell nativa desktop di ATLAS delegando al runtime Tauri 2 condiviso.
///
/// ### Effetti collaterali
/// - Inizializza l'istanza di `AtlasCore`, SQLite, Vault cifrato e plugin nativi
///   all'interno di `atlas_tauri_lib::run()`.
/// - Avvia il loop di eventi della WebView e blocca il thread principale fino
///   alla chiusura esplicita dell'applicazione.
fn main() {
    atlas_tauri_lib::run();
}
