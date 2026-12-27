//! ATLAS Core — Test Unitari Modulo `ai` (estratti in Fase 48)

use super::*;
use crate::types::FattoMemoria;

/// Verifica che `safe_visible_len` nasconda i tag incompleti e tagli solo su confini UTF-8 validi.
#[test]
fn test_safe_visible_len_tag_e_utf8() {
    assert_eq!(safe_visible_len("[RICERCA:meteo roma]", true), 0);
    assert_eq!(safe_visible_len("  [RIC", true), 0);

    let s = "Città: 22°C — è sereno [AZIONE:MEM";
    let cut = safe_visible_len(s, true);
    assert!(s.is_char_boundary(cut));
    assert_eq!(&s[..cut], "Città: 22°C — è sereno ");

    let full = "Risposta completa.";
    assert_eq!(safe_visible_len(full, true), full.len());
}

/// Verifica che `wrap_pcm_to_wav_if_needed` non alteri WAV già validi e costruisca l'header RIFF da 44 byte per PCM grezzo.
#[test]
fn test_wrap_pcm_to_wav_if_needed() {
    let already_wav = b"RIFF\x24\x00\x00\x00WAVEfmt ".to_vec();
    assert_eq!(wrap_pcm_to_wav_if_needed(already_wav.clone()), already_wav);

    let pcm = vec![0xAAu8; 16];
    let wav = wrap_pcm_to_wav_if_needed(pcm);
    assert_eq!(wav.len(), 60);
    assert_eq!(&wav[0..4], b"RIFF");
    assert_eq!(&wav[8..12], b"WAVE");
    assert_eq!(&wav[36..40], b"data");
    assert_eq!(u32::from_le_bytes([wav[40], wav[41], wav[42], wav[43]]), 16);
}

/// Verifica la decodifica delle entità HTML e l'estrazione dell'URL pulito dai redirect DuckDuckGo `uddg=`.
#[test]
fn test_html_entities_e_ddg_url() {
    let decoded = decode_html_entities("<b>ATLAS &amp; Co</b> &#39;Test&#39; &quot;OK&quot;");
    assert_eq!(decoded, "ATLAS & Co 'Test' \"OK\"");

    let ddg = "//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.com%2Ftest&rut=1";
    assert_eq!(clean_ddg_url(ddg), "https://example.com/test");
}

/// Verifica che il prompt di sistema includa nome utente, memoria, meteo, hardware e blocco abitudini proattive.
#[test]
fn test_system_instruction_con_memoria_e_meteo() {
    let mut mem = MemoriaAtlas::default();
    mem.impostazioni.nome_utente = "Giulia".to_string();
    mem.fatti.push(FattoMemoria {
        id: 1,
        data: "03/12/2026 10:00".to_string(),
        testo: "Preferisce risposte concise".to_string(),
    });
    let weather = WeatherData {
        citta: "Palermo".to_string(),
        temp_c: ValoreMetrico::Intero(21),
        feels_like_c: ValoreMetrico::Intero(21),
        humidity: ValoreMetrico::Intero(60),
        wind_kmph: ValoreMetrico::Intero(12),
        desc: "Sereno".to_string(),
        weather_code: Some("113".to_string()),
        gps: true,
        manual: None,
        sunrise: None,
        sunset: None,
        forecast: Vec::new(),
        air_quality: None,
        ok: true,
        cached: false,
        cached_at: None,
    };
    let device = DeviceProfile {
        device_kind: "desktop".to_string(),
        device_label: "PC Desktop".to_string(),
        os_name: "Windows".to_string(),
        os_version: "Windows 11".to_string(),
        arch: "x86_64".to_string(),
        cpu_brand: "AMD Ryzen 7".to_string(),
        cpu_cores: 8,
        ram_total_gb: 32.0,
        disk_total_gb: 512.0,
        disk_free_gb: 200.0,
        ..Default::default()
    };
    let stats = SystemStats {
        cpu: 15.0,
        ram_percent: 40.0,
        ram_used_gb: 12.8,
        ram_total_gb: 32.0,
        disk_percent: 60.0,
        disk_used_gb: 312.0,
        disk_total_gb: 512.0,
        battery_percent: None,
        battery_plugged: None,
        uptime_seconds: 120,
    };

    let cloud_status = CloudSyncStatus {
        provider: "google_drive".to_string(),
        ..Default::default()
    };

    let prompt = build_system_instruction(
        &mem,
        Some(&weather),
        &device,
        &stats,
        &cloud_status,
        "- Temi ricorrenti dell'utente: Programmazione & Tech.",
        &[],
        "",
        "",
        "",
    );
    assert!(prompt.contains("Giulia"));
    assert!(prompt.contains("Preferisce risposte concise"));
    assert!(prompt.contains("Palermo"));
    assert!(prompt.contains("21°C"));
    assert!(prompt.contains("AMD Ryzen 7"));
    assert!(prompt.contains("PC Desktop"));
    assert!(prompt.contains("ABITUDINI E CONTESTO PROATTIVO UTENTE"));
}

/// Verifica che il prompt di sistema adatti lo stile mobile e riporti app installate e account cloud connesso.
#[test]
fn test_system_instruction_con_dispositivo_e_app() {
    let mem = MemoriaAtlas::default();
    let mut device = DeviceProfile {
        device_kind: "smartphone".to_string(),
        device_label: "Pixel 9".to_string(),
        os_name: "Android".to_string(),
        os_version: "15".to_string(),
        arch: "aarch64".to_string(),
        cpu_brand: "Tensor G4".to_string(),
        cpu_cores: 8,
        ram_total_gb: 12.0,
        installed_apps_count: 2,
        ..Default::default()
    };
    device.installed_apps.push(crate::types::InstalledApp {
        id: "com.whatsapp".to_string(),
        name: "WhatsApp".to_string(),
        target: "com.whatsapp".to_string(),
        category: "installed".to_string(),
    });
    let stats = SystemStats {
        cpu: 10.0,
        ram_percent: 50.0,
        ram_used_gb: 6.0,
        ram_total_gb: 12.0,
        disk_percent: 40.0,
        disk_used_gb: 50.0,
        disk_total_gb: 128.0,
        battery_percent: Some(80.0),
        battery_plugged: Some(false),
        uptime_seconds: 60,
    };
    let cloud_status = CloudSyncStatus {
        provider: "google_drive".to_string(),
        configured: true,
        client_id_preview: "123".to_string(),
        connected: true,
        google_email: "utente@gmail.com".to_string(),
        ..Default::default()
    };

    let prompt = build_system_instruction(&mem, None, &device, &stats, &cloud_status, "", &[], "", "", "");
    assert!(prompt.contains("Pixel 9"));
    assert!(prompt.contains("WhatsApp"));
    assert!(prompt.contains("dispositivo mobile"));
    assert!(prompt.contains("utente@gmail.com"));
}

/// Verifica la classificazione tra azioni agentiche di sola lettura e azioni mutanti/sensibili.
#[test]
fn test_agentic_read_action_classification() {
    assert!(is_agentic_read_action("RAG_CERCA"));
    assert!(is_agentic_read_action("MCP_CALL"));
    assert!(is_agentic_read_action("MAIL_LISTA"));
    assert!(!is_agentic_read_action("MAIL_BOZZA"));
    assert!(!is_agentic_read_action("SISTEMA_BLOCCA"));
}

/// Verifica il parsing della frequenza PCM, l'estrazione audio base64 e la formattazione compatta degli errori `429`.
#[test]
fn test_parse_pcm_sample_rate_e_estrazione_audio_gemini() {
    assert_eq!(parse_pcm_sample_rate(Some("audio/L16;codec=pcm;rate=24000")), 24000);
    assert_eq!(parse_pcm_sample_rate(Some("audio/pcm;RATE=16000")), 16000);
    assert_eq!(parse_pcm_sample_rate(None), 24000);

    let payload = json!({
        "candidates": [{
            "content": {
                "parts": [
                    { "text": "" },
                    { "inlineData": { "mimeType": "audio/L16;codec=pcm;rate=24000", "data": "AQI=" } }
                ]
            }
        }]
    });
    let extracted = extract_gemini_tts_audio(&payload);
    assert_eq!(extracted, Some(("AQI=", Some("audio/L16;codec=pcm;rate=24000"))));

    let err_429 = format_gemini_tts_http_error(
        "gemini-2.5-flash-preview-tts",
        429,
        r#"{"error":{"code":429,"message":"Too many requests","details":[{"retryDelay":"62100s"}]}}"#,
    );
    assert!(err_429.contains("429"));
    assert!(err_429.contains("17h 15m"));
    assert!(!err_429.contains("62100s"));
    assert!(!err_429.contains("details"));
    assert_eq!(format_retry_delay_human(95), "1m 35s");
    assert_eq!(format_retry_delay_human(28), "28s");
}

/// Verifica la normalizzazione della radice Ollama, gli status HTTP di fallback e il parsing NDJSON di `/api/chat`.
#[test]
fn test_ollama_native_root_e_ndjson_delta() {
    assert_eq!(
        ollama_native_root("http://127.0.0.1:11434/v1"),
        "http://127.0.0.1:11434"
    );
    assert_eq!(
        ollama_native_root("http://127.0.0.1:11434/v1/"),
        "http://127.0.0.1:11434"
    );
    assert_eq!(
        ollama_native_root("http://localhost:11434/"),
        "http://localhost:11434"
    );

    assert!(is_ollama_native_fallback_status(404));
    assert!(is_ollama_native_fallback_status(405));
    assert!(!is_ollama_native_fallback_status(500));

    assert_eq!(
        extract_ollama_chat_delta(r#"{"message":{"role":"assistant","content":"Ciao"},"done":false}"#),
        Ok(Some("Ciao".to_string()))
    );
    assert_eq!(
        extract_ollama_chat_delta(r#"{"message":{"role":"assistant","content":""},"done":true}"#),
        Ok(None)
    );
    assert_eq!(
        extract_ollama_chat_delta(r#"{"error":"model not found"}"#),
        Err("model not found".to_string())
    );
}

/// Verifica che il prompt compatto locale sia meno della metà di quello cloud pur preservando RAG, meteo e tag.
#[test]
fn test_compact_local_system_instruction_piu_snello() {
    let mut mem = MemoriaAtlas::default();
    mem.impostazioni.nome_utente = "Marco".to_string();
    let weather = WeatherData {
        citta: "Palermo".to_string(),
        temp_c: ValoreMetrico::Intero(19),
        feels_like_c: ValoreMetrico::Intero(19),
        humidity: ValoreMetrico::Intero(55),
        wind_kmph: ValoreMetrico::Intero(10),
        desc: "Sereno".to_string(),
        weather_code: Some("113".to_string()),
        gps: true,
        manual: None,
        sunrise: None,
        sunset: None,
        forecast: Vec::new(),
        air_quality: None,
        ok: true,
        cached: false,
        cached_at: None,
    };
    let device = DeviceProfile::default();
    let stats = SystemStats {
        cpu: 15.0,
        ram_percent: 50.0,
        ram_used_gb: 8.0,
        ram_total_gb: 16.0,
        disk_percent: 40.0,
        disk_used_gb: 200.0,
        disk_total_gb: 512.0,
        battery_percent: None,
        battery_plugged: None,
        uptime_seconds: 120,
    };
    let cloud = CloudSyncStatus::default();

    let full = build_system_instruction(
        &mem,
        Some(&weather),
        &device,
        &stats,
        &cloud,
        "",
        &[],
        "",
        "RAG_SNIPPET_DOC",
        "",
    );
    let compact = build_compact_local_system_instruction(
        &mem,
        Some(&weather),
        &device,
        &stats,
        "",
        "",
        "RAG_SNIPPET_DOC",
        "",
        true,
    );

    assert!(compact.len() * 2 < full.len());
    assert!(compact.contains("RAG_SNIPPET_DOC"));
    assert!(compact.contains("Palermo"));
    assert!(compact.contains("[RICERCA:"));
}

#[test]
fn test_build_cloud_failover_candidates() {
    let cands = build_cloud_failover_candidates("openrouter", true, true, true);
    assert!(cands.iter().any(|(p, _)| p == "groq"));
    assert!(cands.iter().any(|(p, _)| p == "gemini"));
    assert!(cands.iter().any(|(p, m)| p == "openrouter" && m == "openrouter/free"));

    let only_or = build_cloud_failover_candidates("gemini", true, false, true);
    assert_eq!(only_or, vec![("openrouter".to_string(), "openrouter/free".to_string())]);
}
