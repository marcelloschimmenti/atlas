//! ATLAS Shell Nativa — Registro Modulare dei Comandi IPC Tauri 2
//!
//! Ogni sottomodulo raggruppa un dominio coerente dell'interfaccia desktop/mobile:
//! - `core_cloud`: impostazioni, modelli, chat, memoria FTS5, backup, cloud sync, sistema e meteo.
//! - `device_smarthome`: voce/TTS/STT, notifiche, profilo dispositivo, workspace, file e domotica.
//! - `proactive_shell`: motore proattivo, notifiche OS native, ciclo di vita finestra e web bridge.
//! - `automation_mesh`: Studio, routine/Focus, Hub, Ops, AI locale, RAG, MCP, standard aperti e Mesh.

pub mod core_cloud;
pub mod device_smarthome;
pub mod proactive_shell;
pub mod automation_mesh;

