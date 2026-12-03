/**
 * ATLAS HUD Frontend - Implementazione Trasporto Nativo Tauri 2 (IPC Rust)
 *
 * Connette direttamente l'interfaccia React 19 al crate Rust `atlas-core`
 * tramite comandi `invoke` ed eventi asincroni `atlas://chat-stream/<id>`,
 * eliminando Express locale e limiti CORS su desktop e mobile.
 */

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { AtlasTransport } from "./transport";
import type {
  CatalogoModelliAi,
  ChatSalvataMeta,
  FattoMemoria,
  ImpostazioniComplete,
  MemoriaPayload,
  NotifichePayload,
  StreamEvent,
  SystemStats,
  VoicesPayload,
  WeatherData,
  WeatherSuggestion,
} from "./types";

// ============================================================================
// 1. Rilevamento Runtime Tauri 2
// ============================================================================

/** Verifica se l'app è in esecuzione dentro una WebView nativa Tauri 2. */
export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

// ============================================================================
// 2. Implementazione TauriTransport
// ============================================================================

export class TauriTransport implements AtlasTransport {
  isDesktopNative(): boolean {
    const ua = typeof navigator !== "undefined" ? navigator.userAgent || "" : "";
    return !/Android|iPhone|iPad|iPod/i.test(ua);
  }

  async getSettings(forceRefresh = false): Promise<ImpostazioniComplete> {
    return invoke<ImpostazioniComplete>("get_settings", { forceRefresh });
  }

  async saveSettings(patch: Record<string, unknown>): Promise<ImpostazioniComplete> {
    return invoke<ImpostazioniComplete>("save_settings", { patch });
  }

  async syncModels(forceRefresh = false): Promise<CatalogoModelliAi> {
    return invoke<CatalogoModelliAi>("sync_models", { forceRefresh });
  }

  async streamChat(
    message: string,
    weatherContext: WeatherData | null,
    onEvent: (evt: StreamEvent) => void,
  ): Promise<void> {
    const streamId =
      typeof crypto !== "undefined" && typeof crypto.randomUUID === "function"
        ? crypto.randomUUID()
        : `stream-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;

    let unlisten: UnlistenFn | null = null;
    try {
      unlisten = await listen<StreamEvent>(`atlas://chat-stream/${streamId}`, (event) => {
        if (event.payload) {
          onEvent(event.payload);
        }
      });
      await invoke("stream_chat", { streamId, message, weatherContext });
    } finally {
      if (unlisten) {
        unlisten();
      }
    }
  }

  async clearChat(): Promise<void> {
    await invoke("clear_chat");
  }

  async truncateChat(keepCount: number): Promise<void> {
    await invoke("truncate_chat", { keepCount });
  }

  async forkChat(keepCount: number): Promise<void> {
    await invoke("fork_chat", { keepCount });
  }

  async getSavedChats(): Promise<{ chats: ChatSalvataMeta[]; active_id?: string | null }> {
    return invoke("get_saved_chats");
  }

  async newChat(): Promise<{ ok: boolean; salvata?: ChatSalvataMeta | null }> {
    return invoke("new_chat");
  }

  async openSavedChat(chatId: string): Promise<{ ok: boolean; chat?: ChatSalvataMeta }> {
    return invoke("open_saved_chat", { chatId });
  }

  async deleteSavedChat(chatId: string): Promise<{ eliminata: boolean }> {
    return invoke("delete_saved_chat", { chatId });
  }

  async getMemory(): Promise<MemoriaPayload> {
    return invoke("get_memory");
  }

  async addMemory(testo: string): Promise<FattoMemoria> {
    return invoke("add_memory", { testo });
  }

  async deleteMemory(fattoId: number): Promise<void> {
    await invoke("delete_memory", { fattoId });
  }

  async getStats(): Promise<SystemStats> {
    return invoke("get_stats");
  }

  async getWeather(params = ""): Promise<WeatherData> {
    return invoke("get_weather", { params });
  }

  async suggestCities(query: string): Promise<WeatherSuggestion[]> {
    return invoke("suggest_cities", { query });
  }

  async getVoices(): Promise<VoicesPayload> {
    return invoke("get_voices");
  }

  async selectVoice(voiceId: string): Promise<{ ok: boolean; current: string }> {
    return invoke("select_voice", { voiceId });
  }

  async synthesizeTts(text: string, voiceId: string | null = null): Promise<Blob> {
    const bytes = await invoke<number[]>("synthesize_tts", { text, voiceId });
    return new Blob([new Uint8Array(bytes)], { type: "audio/wav" });
  }

  async getNotifications(): Promise<NotifichePayload> {
    return invoke("get_notifications");
  }

  async clearNotifications(): Promise<NotifichePayload> {
    return invoke("clear_notifications");
  }

  async restartServer(): Promise<void> {
    await invoke("restart_app");
  }

  async shutdownServer(): Promise<void> {
    await invoke("shutdown_app");
  }

  async setGlobalShortcut(
    enabled: boolean,
    shortcut?: string,
  ): Promise<{ ok: boolean; enabled: boolean; shortcut: string; error?: string }> {
    return invoke("set_global_shortcut", { enabled, shortcut: shortcut ?? null });
  }
}
