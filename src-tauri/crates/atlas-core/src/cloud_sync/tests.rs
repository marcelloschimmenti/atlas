//! ATLAS Core — Test Unitari Modulo `cloud_sync` (estratti in Fase 48)

use super::*;
use std::path::PathBuf;
use uuid::Uuid;

/// Crea una directory temporanea univoca per isolare ogni test `CloudSyncService`.
fn temp_cloud_dir() -> PathBuf {
    std::env::temp_dir().join(format!("atlas_cloud_test_{}", Uuid::new_v4()))
}

/// Verifica la conformità di `pkce_challenge_s256` al vettore ufficiale RFC 7636 Appendice B.
#[test]
fn test_pkce_s256_rfc7636_vector() {
    // Vettore ufficiale RFC 7636 Appendice B
    let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
    let expected = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
    assert_eq!(pkce_challenge_s256(verifier), expected);

    let (gen_v, gen_c) = generate_pkce_pair();
    assert_eq!(gen_v.len(), 43);
    assert_eq!(pkce_challenge_s256(&gen_v), gen_c);
}

/// Verifica costruzione URL PKCE Google (Strada A) e payload `multipart/related` per Drive v3.
#[test]
fn test_build_google_auth_url_e_multipart_drive() {
    let url = build_pkce_auth_url(
        "12345-test.apps.googleusercontent.com",
        "http://127.0.0.1:49152/callback",
        "CHALLENGE_XYZ",
        "STATE_123",
    );
    assert!(url.starts_with(GOOGLE_AUTH_URL));
    assert!(url.contains("code_challenge_method=S256"));
    assert!(url.contains("access_type=offline"));
    assert!(url.contains("drive.appdata"));
    assert!(url.contains("calendar.events"));
    assert!(url.contains("tasks"));
    assert!(!url.contains("gmail."));
    assert!(url.contains("state=STATE_123"));

    let body_bytes = build_drive_multipart_body(
        "b123",
        r#"{"name":"atlas-sync-v1.atlasbak","parents":["appDataFolder"]}"#,
        r#"{"version":1}"#,
    );
    let body = String::from_utf8(body_bytes).expect("utf8 valido");
    assert!(body.contains("--b123\r\nContent-Type: application/json; charset=UTF-8"));
    assert!(body.contains("appDataFolder"));
    assert!(body.contains(r#"{"version":1}"#));
    assert!(body.ends_with("--b123--\r\n"));
}

/// Verifica la differenza tra scope Google Strada A vs BYO e l'URL PKCE di Microsoft Entra ID.
#[test]
fn test_google_strada_a_vs_byo_scopes_e_microsoft_pkce_url() {
    let std_scopes = google_pkce_scopes(false);
    assert!(std_scopes.contains("drive.appdata"));
    assert!(std_scopes.contains("drive.file"));
    assert!(std_scopes.contains("calendar.events"));
    assert!(std_scopes.contains("tasks"));
    assert!(!std_scopes.contains("gmail."));

    let byo_scopes = google_pkce_scopes(true);
    assert!(byo_scopes.contains("drive.readonly"));
    assert!(byo_scopes.contains("gmail.readonly"));
    assert!(byo_scopes.contains("gmail.compose"));

    let ms_url = build_microsoft_pkce_auth_url(
        "11111111-2222-3333-4444-555555555555",
        "http://localhost:52100",
        "MS_CHALLENGE",
        "MS_STATE",
    );
    assert!(ms_url.starts_with("https://login.microsoftonline.com/common/oauth2/v2.0/authorize"));
    assert!(ms_url.contains("Files.Read"));
    assert!(ms_url.contains("Files.ReadWrite.AppFolder"));
    assert!(ms_url.contains("Calendars.ReadWrite"));
    assert!(ms_url.contains("Tasks.ReadWrite"));
    assert!(ms_url.contains("Mail.ReadWrite"));
    assert!(!ms_url.contains("Mail.Send"));
    assert!(ms_url.contains("state=MS_STATE"));
}

/// Verifica configurazione BYO, stato connesso multi-provider e disconnessione selettiva Google/Microsoft.
#[test]
fn test_configure_e_disconnect_google_status() {
    let dir = temp_cloud_dir();
    let store = MemoriaStore::new(&dir);
    let svc = CloudSyncService::new(reqwest::Client::new());

    let initial = svc.get_status(&store);
    assert!(!initial.google_using_custom_client);
    assert!(!initial.connected);
    if !initial.google_builtin_available {
        assert!(!initial.configured);
    }

    let configured = svc
        .configure_oauth(
            &store,
            "998877665544-abcdef123456.apps.googleusercontent.com",
            Some("GOCSPX-secret-test"),
        )
        .expect("configurazione valida");
    assert!(configured.configured);
    assert!(configured.google_using_custom_client);
    assert!(configured.has_client_secret);
    assert!(!configured.connected);
    assert!(configured.client_id_preview.contains("99887766"));

    store
        .update_vault_secrets(|s| {
            s.google_refresh_token = "1//refresh-demo-token".to_string();
            s.google_email = "utente@gmail.com".to_string();
            s.microsoft_client_id = "11111111-2222-3333-4444-555555555555".to_string();
            s.microsoft_refresh_token = "ms-refresh-demo".to_string();
            s.microsoft_email = "utente@outlook.com".to_string();
        })
        .expect("salvataggio token simulato");

    let connected = svc.get_status(&store);
    assert!(connected.connected);
    assert!(connected.google_gmail_enabled);
    assert_eq!(connected.google_email, "utente@gmail.com");
    assert!(connected.microsoft_connected);
    assert_eq!(connected.microsoft_email, "utente@outlook.com");

    let disconnected = svc.disconnect(&store).expect("disconnect ok");
    assert!(disconnected.configured);
    assert!(!disconnected.connected);
    assert!(disconnected.google_email.is_empty());
    assert!(disconnected.microsoft_connected);

    let disconnected_ms = svc
        .disconnect_provider(&store, "microsoft")
        .expect("disconnect ms ok");
    assert!(!disconnected_ms.microsoft_connected);
    assert!(disconnected_ms.microsoft_email.is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}

/// Verifica validazione lunghezza minima, salvataggio cifrato e rimozione della passphrase cloud E2EE.
#[test]
fn test_save_e_forget_cloud_passphrase() {
    let dir = temp_cloud_dir();
    let store = MemoriaStore::new(&dir);
    let svc = CloudSyncService::new(reqwest::Client::new());

    assert!(!svc.get_status(&store).has_saved_passphrase);
    assert!(svc.save_sync_passphrase(&store, Some("corta"), true).is_err());

    let saved = svc
        .save_sync_passphrase(&store, Some("PassphraseCloud99"), true)
        .expect("salvataggio passphrase valido");
    assert!(saved.has_saved_passphrase);
    assert!(saved.saved_include_keys);
    assert_eq!(
        store.get_vault_secrets().cloud_sync_passphrase,
        "PassphraseCloud99"
    );

    let cleared = svc
        .save_sync_passphrase(&store, None, false)
        .expect("dimentica passphrase ok");
    assert!(!cleared.has_saved_passphrase);
    assert!(!cleared.saved_include_keys);
    assert!(store.get_vault_secrets().cloud_sync_passphrase.is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}

/// Verifica il parser `.env` con commenti, prefisso `export `, apici e valori contenenti `=`.
#[test]
fn test_parse_dotenv_content() {
    let raw = "\
# Commento iniziale
ATLAS_GOOGLE_CLIENT_ID=\"123456-abc.apps.googleusercontent.com\"
export ATLAS_GOOGLE_CLIENT_SECRET='sec=with=equals'
ATLAS_MICROSOFT_CLIENT_ID=11111111-2222-3333-4444-555555555555
MALFORMED_LINE_WITHOUT_EQUALS
";
    let map = parse_dotenv_content(raw);
    assert_eq!(
        map.get("ATLAS_GOOGLE_CLIENT_ID").map(String::as_str),
        Some("123456-abc.apps.googleusercontent.com")
    );
    assert_eq!(
        map.get("ATLAS_GOOGLE_CLIENT_SECRET").map(String::as_str),
        Some("sec=with=equals")
    );
    assert_eq!(
        map.get("ATLAS_MICROSOFT_CLIENT_ID").map(String::as_str),
        Some("11111111-2222-3333-4444-555555555555")
    );
    assert!(!map.contains_key("MALFORMED_LINE_WITHOUT_EQUALS"));
}

/// Verifica configurazione auto-sync, calcolo di `auto_sync_ready` e priorità target in modalità `"auto"`.
#[test]
fn test_auto_sync_config_e_ready_state() {
    let dir = temp_cloud_dir();
    let store = MemoriaStore::new(&dir);
    let svc = CloudSyncService::new(reqwest::Client::new());

    let initial = svc.get_continuity_state(&store, "desktop", "PC Test");
    assert!(initial.auto_sync_enabled);
    assert_eq!(initial.auto_sync_provider, "auto");
    assert!(!initial.auto_sync_ready);
    assert!(!initial.device_id.is_empty());
    assert!(!initial.session_id.is_empty());

    store
        .update_vault_secrets(|s| {
            s.google_client_id = "99887766-test.apps.googleusercontent.com".to_string();
            s.google_refresh_token = "1//rt-test".to_string();
        })
        .expect("salva token google");
    svc.save_sync_passphrase(&store, Some("PassphraseAutoSync1"), true)
        .expect("salva passphrase");

    let ready = svc.get_continuity_state(&store, "desktop", "PC Test");
    assert!(ready.auto_sync_ready);

    let updated = svc
        .configure_auto_sync(
            &store,
            false,
            Some("google"),
            None,
            None,
            None,
            None,
            "desktop",
            "PC Test",
        )
        .expect("disattiva auto-sync");
    assert!(!updated.auto_sync_enabled);
    assert_eq!(updated.auto_sync_provider, "google");
    assert!(!updated.auto_sync_ready);

    assert_eq!(
        resolve_auto_sync_targets("auto", "microsoft", true, true),
        vec!["microsoft", "google"]
    );
    assert_eq!(
        resolve_auto_sync_targets("auto", "google", true, true),
        vec!["google", "microsoft"]
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// Verifica impostazioni avanzate scheduler (intervallo, batteria, ora giornaliera) e ordine LIFO della sync history.
#[test]
fn test_scheduler_config_e_sync_history() {
    let dir = temp_cloud_dir();
    let store = MemoriaStore::new(&dir);
    let svc = CloudSyncService::new(reqwest::Client::new());

    let state = svc
        .configure_auto_sync(
            &store,
            true,
            Some("both"),
            Some(30),
            Some(true),
            Some(false),
            Some(21),
            "desktop",
            "PC Scheduler",
        )
        .expect("configura scheduler");
    assert_eq!(state.auto_sync_interval_minutes, 30);
    assert!(state.auto_sync_pause_on_low_battery);
    assert!(!state.auto_sync_allow_background);
    assert_eq!(state.auto_sync_daily_backup_hour, Some(21));

    CloudSyncService::append_sync_history(&store, "OneDrive", "sync", true, "Allineato 42.0 KB");
    CloudSyncService::append_sync_history(&store, "Google Drive", "pull", false, "Timeout rete");
    let after = svc.get_continuity_state(&store, "desktop", "PC Scheduler");
    assert_eq!(after.sync_history.len(), 2);
    assert_eq!(after.sync_history[0].provider, "Google Drive");
    assert!(!after.sync_history[0].ok);
    assert_eq!(after.sync_history[1].provider, "OneDrive");
    assert!(after.sync_history[1].ok);

    let cleared_hour = svc
        .configure_auto_sync(&store, true, None, Some(0), None, None, Some(-1), "desktop", "PC Scheduler")
        .expect("azzera ora backup giornaliero");
    assert_eq!(cleared_hour.auto_sync_interval_minutes, 0);
    assert_eq!(cleared_hour.auto_sync_daily_backup_hour, None);

    let _ = std::fs::remove_dir_all(&dir);
}

/// Verifica che `set_sync_include_keys` aggiorni il flag senza cancellare la passphrase E2EE salvata.
#[test]
fn test_set_sync_include_keys_preserva_passphrase() {
    let dir = temp_cloud_dir();
    let store = MemoriaStore::new(&dir);
    let svc = CloudSyncService::new(reqwest::Client::new());

    assert!(svc.set_sync_include_keys(&store, true).is_err());

    let saved = svc
        .save_sync_passphrase(&store, Some("PassphraseCloud99"), false)
        .expect("salvataggio passphrase valido");
    assert!(saved.has_saved_passphrase);
    assert!(!saved.saved_include_keys);

    let enabled = svc
        .set_sync_include_keys(&store, true)
        .expect("abilita include_keys");
    assert!(enabled.has_saved_passphrase);
    assert!(enabled.saved_include_keys);
    assert_eq!(
        store.get_vault_secrets().cloud_sync_passphrase,
        "PassphraseCloud99"
    );

    let disabled = svc
        .set_sync_include_keys(&store, false)
        .expect("disabilita include_keys");
    assert!(disabled.has_saved_passphrase);
    assert!(!disabled.saved_include_keys);
    assert_eq!(
        store.get_vault_secrets().cloud_sync_passphrase,
        "PassphraseCloud99"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
