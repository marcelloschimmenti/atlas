//! Entrypoint eseguibile desktop per la shell nativa Tauri 2 di ATLAS.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    atlas_tauri_lib::run();
}
