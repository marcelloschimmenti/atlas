//! ATLAS Core — Test Unitari Modulo `storage` (estratti in Fase 48)

use super::*;
use serde_json::json;

/// Genera una directory temporanea univoca per isolare ogni test su SQLite e Vault.
fn temp_test_dir() -> PathBuf {
    std::env::temp_dir().join(format!("atlas_storage_test_{}", Uuid::new_v4()))
}

/// Verifica valori di default, patch parziale, persistenza su SQLite + Vault e assenza di chiavi in chiaro in `atlas.db`.
#[test]
fn test_default_e_persistenza_impostazioni() {
    let dir = temp_test_dir();
    let store = MemoriaStore::new(&dir);
    let imp_def = store.impostazioni();
    assert!(!imp_def.hotkey_attiva);
    assert_eq!(imp_def.voce, "Kore");
    assert!(imp_def.ragionamento_rapido);

    let (agg, keys_changed) = store.aggiorna_impostazioni(&json!({
        "nome_utente": "Marcello",
        "hotkey_attiva": true,
        "gemini_api_key": "AIzaTestKey1234567890",
        "meteo": { "modo": "manuale", "citta": "Palermo", "lat": 38.1157, "lon": 13.3615, "nome": "Palermo" }
    }));
    assert!(keys_changed);
    assert!(agg.hotkey_attiva);
    assert_eq!(agg.nome_utente, "Marcello");

    // Verifica che le chiavi API non siano mai scritte in chiaro dentro atlas.db
    let db_bytes = fs::read(dir.join("atlas.db")).expect("legge atlas.db");
    let needle = b"AIzaTestKey1234567890";
    assert!(
        !db_bytes.windows(needle.len()).any(|w| w == needle),
        "La chiave API non deve comparire in chiaro dentro atlas.db"
    );

    // Ricarica da una nuova istanza verificando persistenza su SQLite + Vault
    let store2 = MemoriaStore::new(&dir);
    let imp2 = store2.impostazioni();
    assert_eq!(imp2.nome_utente, "Marcello");
    assert!(imp2.hotkey_attiva);
    assert_eq!(imp2.gemini_api_key, "AIzaTestKey1234567890");
    assert_eq!(imp2.meteo.modo, "manuale");
    assert_eq!(imp2.meteo.citta, "Palermo");

    let status = store2.storage_status();
    assert_eq!(status.protected_keys_count, 1);
    assert!(status.encrypted_vault);

    let _ = fs::remove_dir_all(&dir);
}

/// Verifica la migrazione automatica da `memoria_atlas.json` verso SQLite + Vault con copia sanitizzata `.json.migrated`.
#[test]
fn test_retrocompatibilita_memoria_legacy() {
    let dir = temp_test_dir();
    fs::create_dir_all(&dir).expect("crea dir temporanea test");
    let legacy_json = json!({
        "fatti": [{ "id": 1, "data": "01/12/2026 10:00", "testo": "Nota migrata" }],
        "conversazione": [],
        "chat_salvate": [],
        "impostazioni": {
            "voce": "it-IT-DiegoNeural",
            "nome_utente": "Luca",
            "gemini_api_key": "AIzaLegacyMigratedKey"
        }
    });
    fs::write(
        dir.join("memoria_atlas.json"),
        serde_json::to_string_pretty(&legacy_json).unwrap(),
    )
    .expect("scrive json legacy");

    let store = MemoriaStore::new(&dir);
    let imp = store.impostazioni();
    assert_eq!(imp.voce, "Charon");
    assert_eq!(imp.nome_utente, "Luca");
    assert_eq!(imp.gemini_api_key, "AIzaLegacyMigratedKey");
    assert!(!imp.hotkey_attiva);
    assert_eq!(imp.hotkey_combo, DEFAULT_HOTKEY_COMBO);
    assert_eq!(store.get_memory_payload().fatti.len(), 1);
    assert!(!dir.join("memoria_atlas.json").exists());
    assert!(dir.join("memoria_atlas.json.migrated").exists());
    assert!(store.storage_status().migrated_from_json);

    let _ = fs::remove_dir_all(&dir);
}

/// Verifica ciclo CRUD completo per appunti, turni chat, archiviazione, apertura, biforcazione e troncamento.
#[test]
fn test_crud_fatti_e_chat_salvate() {
    let dir = temp_test_dir();
    let store = MemoriaStore::new(&dir);

    let f1 = store.aggiungi_fatto("Primo appunto");
    let f2 = store.aggiungi_fatto("Secondo appunto");
    assert_eq!(f1.id, 1);
    assert_eq!(f2.id, 2);
    assert!(store.elimina_fatto(1));
    assert!(!store.elimina_fatto(999));
    assert_eq!(store.get_memory_payload().fatti.len(), 1);

    store.registra_turno_chat("Ciao ATLAS", "Ciao, dimmi pure.");
    assert_eq!(store.get_memory_payload().conversazione.len(), 2);

    let new_res = store.nuova_chat();
    let saved_id = new_res.salvata.expect("chat salvata").id;
    assert!(store.get_memory_payload().conversazione.is_empty());
    assert!(store.get_memory_payload().fatti.is_empty());

    let elenco = store.ottieni_chat_salvate();
    assert_eq!(elenco.chats.len(), 1);
    assert_eq!(elenco.chats[0].appunti_count, 1);

    let open_res = store.apri_chat_salvata(&saved_id);
    assert!(open_res.ok);
    assert_eq!(store.get_memory_payload().conversazione.len(), 2);
    assert_eq!(store.get_memory_payload().fatti.len(), 1);

    store.biforca_chat(1);
    assert_eq!(store.get_memory_payload().conversazione.len(), 1);

    store.tronca_conversazione(0);
    assert!(store.get_memory_payload().conversazione.is_empty());

    assert!(store.elimina_chat_salvata(&saved_id));
    assert!(store.ottieni_chat_salvate().chats.is_empty());

    let _ = fs::remove_dir_all(&dir);
}

/// Verifica isolamento degli appunti per singola chat e indicizzazione FTS5 anche sulle chat archiviate.
#[test]
fn test_appunti_legati_alle_singole_chat() {
    let dir = temp_test_dir();
    let store = MemoriaStore::new(&dir);

    // Chat A: aggiunge un appunto e un turno
    store.aggiungi_fatto("Appunto esclusivo Chat A");
    store.registra_turno_chat("Domanda A", "Risposta A");
    let new_a = store.nuova_chat();
    let chat_a_id = new_a.salvata.expect("Chat A salvata").id;

    // Dopo Nuova Chat, gli appunti attivi devono essere vuoti
    assert!(store.get_memory_payload().fatti.is_empty());
    assert!(store.get_memory_payload().conversazione.is_empty());

    // Chat B: aggiunge un appunto diverso e un turno diverso
    store.aggiungi_fatto("Appunto esclusivo Chat B");
    store.registra_turno_chat("Domanda B", "Risposta B");

    // Riaprendo Chat A: Chat B viene salvata automaticamente e tornano messaggi + appunti di A
    let open_a = store.apri_chat_salvata(&chat_a_id);
    assert!(open_a.ok);
    let mem_a = store.get_memory_payload();
    assert_eq!(mem_a.fatti.len(), 1);
    assert_eq!(mem_a.fatti[0].testo, "Appunto esclusivo Chat A");
    assert_eq!(mem_a.conversazione[0].text, "Domanda A");

    // Anche FTS5 trova gli appunti nella Chat B salvata e chiusa
    let search_b = store.search_memory("esclusivo Chat B", 10);
    assert!(search_b.hits.iter().any(|h| h.kind == "chat"));

    // Trova Chat B nell'archivio e la riapre verificando il ripristino degli appunti di B
    let chat_b_id = store
        .ottieni_chat_salvate()
        .chats
        .into_iter()
        .find(|c| c.id != chat_a_id)
        .expect("Chat B archiviata")
        .id;
    let open_b = store.apri_chat_salvata(&chat_b_id);
    assert!(open_b.ok);
    assert_eq!(open_b.chat.and_then(|c| c.appunti).unwrap_or_default().len(), 1);
    assert_eq!(store.get_memory_payload().fatti[0].testo, "Appunto esclusivo Chat B");

    let _ = fs::remove_dir_all(&dir);
}

/// Verifica validazione di chiavi API segnaposto e configurazione meteo manuale/automatica.
#[test]
fn test_validazione_chiavi_e_meteo() {
    assert!(!chiave_valida(""));
    assert!(!chiave_valida("   "));
    assert!(!chiave_valida("INCOLLA_QUI_LA_TUA_CHIAVE"));
    assert!(chiave_valida("gsk_test12345"));

    let empty_manual = MeteoSetting {
        modo: "manuale".to_string(),
        citta: "".to_string(),
        lat: None,
        lon: None,
        nome: "".to_string(),
    };
    assert!(valida_nodo_meteo(&empty_manual).is_none());

    let valid_manual = MeteoSetting {
        modo: "manuale".to_string(),
        citta: "Roma".to_string(),
        lat: None,
        lon: None,
        nome: "Roma".to_string(),
    };
    assert!(valida_nodo_meteo(&valid_manual).is_some());

    let valid_auto = MeteoSetting::default();
    assert!(valida_nodo_meteo(&valid_auto).is_some());
}

/// Verifica ricerca FTS5 BM25 su appunti/chat e import/export cifrato `.atlasbak` in modalità `merge` e `replace`.
#[test]
fn test_fts5_search_e_backup_merge_replace() {
    let dir_src = temp_test_dir();
    let src = MemoriaStore::new(&dir_src);
    src.aggiorna_impostazioni(&json!({
        "gemini_api_key": "AIzaSourceBackupKey"
    }));
    src.aggiungi_fatto("Prenotare tagliando auto venerdì");
    src.registra_turno_chat("Ricordami cosa comprare per la spesa", "Latte, caffè e pane.");
    src.nuova_chat();
    src.aggiungi_fatto("Appunto attivo post-archiviazione");

    // Ricerca FTS5 su appunti attivi e chat salvate (inclusi i loro appunti)
    let res_fact = src.search_memory("archiviazione", 10);
    assert!(res_fact.hits.iter().any(|h| h.kind == "fact"));
    let res_chat = src.search_memory("caffè", 10);
    assert!(res_chat.hits.iter().any(|h| h.kind == "chat"));
    let res_chat_note = src.search_memory("tagliando", 10);
    assert!(res_chat_note.hits.iter().any(|h| h.kind == "chat"));

    // Export cifrato con chiavi
    let exported = src
        .export_backup(Some("PassphraseRobusta1"), true)
        .expect("export riuscito");
    assert!(exported.encrypted);
    assert!(exported.includes_keys);

    // Import in modalità merge su secondo store
    let dir_dst = temp_test_dir();
    let dst = MemoriaStore::new(&dir_dst);
    dst.aggiungi_fatto("Nota locale già presente");

    let merged = dst
        .import_backup(&exported.content, Some("PassphraseRobusta1"), "merge")
        .expect("merge riuscito");
    assert_eq!(merged.mode, "merge");
    assert_eq!(merged.facts_imported, 1);
    assert_eq!(merged.chats_imported, 1);
    assert_eq!(merged.keys_imported, 1);
    assert_eq!(dst.get_memory_payload().fatti.len(), 2);
    assert_eq!(dst.impostazioni().gemini_api_key, "AIzaSourceBackupKey");

    // Import in modalità replace rimpiazza la nota precedente
    let replaced = dst
        .import_backup(&exported.content, Some("PassphraseRobusta1"), "replace")
        .expect("replace riuscito");
    assert_eq!(replaced.mode, "replace");
    assert_eq!(dst.get_memory_payload().fatti.len(), 1);

    let _ = fs::remove_dir_all(&dir_src);
    let _ = fs::remove_dir_all(&dir_dst);
}

/// Verifica invalidazione automatica della cache via `StorageStamp` quando un secondo store scrive su DB/WAL/Vault.
#[test]
fn test_condivisione_realtime_tra_due_store() {
    let dir = temp_test_dir();
    let store_a = MemoriaStore::new(&dir);
    let store_b = MemoriaStore::new(&dir);

    // Popola cache di A prima che B modifichi DB e Vault
    let _ = store_a.carica();

    store_b.aggiorna_impostazioni(&json!({
        "gemini_api_key": "AIzaRealtimeSharedKey",
        "nome_utente": "Marcello"
    }));
    store_b.aggiungi_fatto("Nota sincronizzata in tempo reale");
    store_b.registra_turno_chat("Ciao", "Risposta condivisa");

    let view_a = store_a.carica();
    assert_eq!(view_a.impostazioni.gemini_api_key, "AIzaRealtimeSharedKey");
    assert_eq!(view_a.impostazioni.nome_utente, "Marcello");
    assert_eq!(view_a.fatti.len(), 1);
    assert_eq!(view_a.fatti[0].testo, "Nota sincronizzata in tempo reale");
    assert_eq!(view_a.conversazione.len(), 2);

    let _ = fs::remove_dir_all(&dir);
}

/// Verifica sync multipiattaforma (backup / Cloud E2EE / Mesh) di dispositivi domotici,
/// alias rinominati, scene, metadati connettori e sicurezza dei segreti `smarthome_conn:*`.
#[test]
fn test_sync_cross_platform_dispositivi_alias_e_segreti() {
    let dir_pc = temp_test_dir();
    let dir_phone = temp_test_dir();
    let pc = MemoriaStore::new(&dir_pc);
    let phone = MemoriaStore::new(&dir_phone);

    pc.set_meta_value(
        "smarthome_custom_devices_v1",
        &json!([{
            "id": "conn_shelly_cloud_8caab542be81",
            "name": "Presa Caldaia",
            "kind": "plug",
            "protocol": "shelly_cloud",
            "room": "Cucina",
            "state": "on",
            "online": true,
            "controllable": true,
            "is_critical": false,
            "updated_at": "2026-12-25T11:50:00Z"
        }])
        .to_string(),
    )
    .unwrap();
    pc.set_meta_value(
        "smarthome_device_aliases_v1",
        &json!({
            "conn_shelly_cloud_8caab542be81": { "name": "Presa Caldaia", "room": "Cucina" }
        })
        .to_string(),
    )
    .unwrap();
    pc.set_meta_value(
        "smarthome_connectors_meta_v1",
        &json!({
            "shelly_cloud": {
                "enabled": true,
                "values": { "server_uri": "https://shelly-12-eu.shelly.cloud" },
                "status": "connected",
                "last_sync": "2026-12-25T11:50:00Z",
                "last_message": "OK"
            }
        })
        .to_string(),
    )
    .unwrap();
    pc.save_secret("smarthome_conn:shelly_cloud:auth_key", "SECRET_SHELLY_TOKEN")
        .unwrap();

    // 1. Export SENZA chiavi (es. Mesh senza chiavi): dispositivi e alias arrivano,
    //    ma il segreto del Vault NON deve essere esportato.
    let exp_no_keys = pc.export_backup(Some("PassphraseSync1"), false).unwrap();
    phone
        .import_backup(&exp_no_keys.content, Some("PassphraseSync1"), "merge")
        .unwrap();
    assert!(phone
        .get_meta_value("smarthome_custom_devices_v1")
        .unwrap()
        .contains("Presa Caldaia"));
    assert!(phone
        .get_meta_value("smarthome_device_aliases_v1")
        .unwrap()
        .contains("Cucina"));
    assert!(phone
        .get_secret("smarthome_conn:shelly_cloud:auth_key")
        .is_none());

    // 2. Export CON chiavi (Cloud E2EE protetto da passphrase): anche il token arriva nel Vault!
    let exp_with_keys = pc.export_backup(Some("PassphraseSync1"), true).unwrap();
    let res = phone
        .import_backup(&exp_with_keys.content, Some("PassphraseSync1"), "merge")
        .unwrap();
    assert!(res.keys_imported >= 1);
    assert_eq!(
        phone.get_secret("smarthome_conn:shelly_cloud:auth_key").as_deref(),
        Some("SECRET_SHELLY_TOKEN")
    );

    let _ = fs::remove_dir_all(&dir_pc);
    let _ = fs::remove_dir_all(&dir_phone);
}

/// Verifica generazione `device_id`, export/import `active_session` e ciclo completo di handoff cross-device.
#[test]
fn test_session_uuid_e_handoff_cross_device() {
    let dir_phone = temp_test_dir();
    let dir_pc = temp_test_dir();
    let phone = MemoriaStore::new(&dir_phone);
    let pc = MemoriaStore::new(&dir_pc);

    assert_ne!(phone.get_or_create_device_id(), pc.get_or_create_device_id());

    phone.aggiungi_fatto("Appunto creato sullo smartphone");
    phone.registra_turno_chat("Ciao da mobile", "Eccomi pronto anche sul telefono.");
    let phone_mem = phone.get_memory_payload();
    assert!(!phone_mem.session_id.trim().is_empty());
    assert!(!phone_mem.session_updated_at.trim().is_empty());

    let phone_snap = phone
        .build_local_active_session("smartphone", "Pixel 9")
        .expect("snapshot smartphone valido");
    let backup = phone
        .export_backup_with_session(Some("PassphraseSync1"), false, Some(&phone_snap))
        .expect("export con active_session riuscito");

    // Sul PC è già presente un appunto locale che non deve andare perso
    pc.aggiungi_fatto("Appunto locale PC preesistente");
    let pc_initial_sid = pc.get_memory_payload().session_id;

    let (_, remote_session) = pc
        .import_backup_with_session(&backup.content, Some("PassphraseSync1"), "merge", true)
        .expect("import con sessione remota riuscito");
    let remote = remote_session.expect("active_session presente nel pacchetto");

    assert!(pc.evaluate_and_store_handoff(&remote, "google"));
    let candidate = pc
        .get_pending_handoff_candidate()
        .expect("candidato handoff disponibile su PC");
    assert_eq!(candidate.device_label, "Pixel 9");
    assert_eq!(candidate.messages_count, 2);

    // Accetta l'handoff: la chat locale PC viene archiviata e caricata la sessione mobile
    let (applied, _msg, loaded) = pc.accept_pending_handoff().expect("accetta handoff");
    assert!(applied);
    assert_eq!(loaded.session_id, phone_mem.session_id);
    assert_eq!(loaded.conversazione.len(), 2);
    assert_eq!(loaded.fatti[0].testo, "Appunto creato sullo smartphone");
    assert!(pc.get_pending_handoff_candidate().is_none());
    assert!(pc
        .ottieni_chat_salvate()
        .chats
        .iter()
        .any(|c| c.id == pc_initial_sid));

    // Un nuovo turno con stesso session_id e timestamp precedente non riapre il banner
    assert!(!pc.evaluate_and_store_handoff(&remote, "google"));

    let _ = fs::remove_dir_all(&dir_phone);
    let _ = fs::remove_dir_all(&dir_pc);
}

/// Verifica che i tombstones impediscano la resurrezione di chat/appunti eliminati e si puliscano su reinserimento.
#[test]
fn test_tombstones_cancellazione_chat_e_appunti() {
    let dir_a = temp_test_dir();
    let dir_b = temp_test_dir();
    let dev_a = MemoriaStore::new(&dir_a);
    let dev_b = MemoriaStore::new(&dir_b);

    // Dispositivo A crea una chat salvata e un appunto attivo, poi genera snapshot cloud V1
    let f = dev_a.aggiungi_fatto("Appunto da eliminare");
    dev_a.registra_turno_chat("Domanda test", "Risposta test");
    let saved = dev_a.nuova_chat().salvata.expect("chat archiviata");
    let _ = dev_a.aggiungi_fatto("Appunto attivo post nuova chat");
    let snap_v1 = dev_a
        .build_local_active_session("desktop", "PC A")
        .expect("snapshot a v1");
    let backup_v1 = dev_a
        .export_backup_with_session(Some("PassTombstone1"), false, Some(&snap_v1))
        .expect("export v1");

    // Dispositivo B importa V1: ora possiede la chat archiviata e vede gli stessi dati
    dev_b
        .import_backup_with_session(&backup_v1.content, Some("PassTombstone1"), "merge", true)
        .expect("import v1 su B");
    assert!(dev_b
        .ottieni_chat_salvate()
        .chats
        .iter()
        .any(|c| c.id == saved.id));

    // Su A si riapre la chat e si eliminano sia la chat salvata sia un appunto nella nuova sessione
    assert!(dev_a.elimina_chat_salvata(&saved.id));
    let f_active = dev_a.aggiungi_fatto("Appunto effimero");
    assert!(dev_a.elimina_fatto(f_active.id));
    let _ = f;

    // 1. Anche facendo merge su A dello snapshot V1 vecchio, la chat e l'appunto eliminati NON risorgono
    //    e i vecchi appunti dello stesso dispositivo non trapelano nella nuova chat.
    dev_a
        .import_backup_with_session(&backup_v1.content, Some("PassTombstone1"), "merge", true)
        .expect("re-merge vecchio snapshot su A");
    assert!(
        !dev_a
            .ottieni_chat_salvate()
            .chats
            .iter()
            .any(|c| c.id == saved.id),
        "La chat eliminata non deve risorgere"
    );
    assert!(
        !dev_a
            .get_memory_payload()
            .fatti
            .iter()
            .any(|x| x.testo == "Appunto da eliminare" || x.testo == "Appunto effimero"),
        "I vecchi appunti o quelli cancellati non devono rientrare nella nuova chat"
    );

    // 2. Lo snapshot V2 di A propaga il tombstone su B eliminando la chat anche da B
    let snap_v2 = dev_a.build_local_active_session("desktop", "PC A");
    let backup_v2 = dev_a
        .export_backup_with_session(Some("PassTombstone1"), false, snap_v2.as_ref())
        .expect("export v2");
    dev_b
        .import_backup_with_session(&backup_v2.content, Some("PassTombstone1"), "merge", true)
        .expect("merge v2 su B");
    assert!(
        !dev_b
            .ottieni_chat_salvate()
            .chats
            .iter()
            .any(|c| c.id == saved.id),
        "Il tombstone deve eliminare la chat anche su B"
    );

    // 3. Se A reinserisce intenzionalmente lo stesso testo dell'appunto, il tombstone viene pulito
    let readded = dev_a.aggiungi_fatto("Appunto effimero");
    assert_eq!(readded.testo, "Appunto effimero");
    assert!(!dev_a
        .load_tombstone_map(META_DELETED_FACTS)
        .contains_key("appunto effimero"));

    let _ = fs::remove_dir_all(&dir_a);
    let _ = fs::remove_dir_all(&dir_b);
}

/// Verifica idempotenza di `salva_chat_attiva` evitando duplicati e riscritture superflue.
#[test]
fn test_salva_chat_attiva_idempotente() {
    let dir = std::env::temp_dir().join(format!("atlas_test_autosave_{}", Uuid::new_v4()));
    let store = MemoriaStore::new(dir.clone());

    assert!(!store.salva_chat_attiva());

    store.registra_turno_chat("Ciao ATLAS", "Ciao! Come posso aiutarti?");
    assert!(store.salva_chat_attiva());
    assert_eq!(store.ottieni_chat_salvate().chats.len(), 1);

    // Nessuna modifica: la seconda chiamata non deve riscrivere né duplicare
    assert!(!store.salva_chat_attiva());
    assert_eq!(store.ottieni_chat_salvate().chats.len(), 1);

    // Nuovo turno: sync_attiva_se_presente aggiorna già la chat attiva in-place senza duplicati
    store.registra_turno_chat("Che ore sono?", "Ecco l'orario corrente.");
    assert!(!store.salva_chat_attiva());
    let saved = store.ottieni_chat_salvate();
    assert_eq!(saved.chats.len(), 1);
    assert_eq!(saved.chats[0].count, 4);

    let _ = fs::remove_dir_all(&dir);
}

/// Verifica export/import E2EE di PAT, Client ID/Secret (OAuth BYO e connettori domotica) e chiavi AI extra,
/// assicurando che refresh token, passphrase cloud e PIN Mesh restino sempre strettamente locali.
#[test]
fn test_backup_sync_pat_client_id_secret_e_guardie() {
    let dir_pc = temp_test_dir();
    let dir_phone = temp_test_dir();
    let dir_builtin = temp_test_dir();
    let pc = MemoriaStore::new(&dir_pc);
    let phone = MemoriaStore::new(&dir_phone);
    let phone_builtin = MemoriaStore::new(&dir_builtin);

    // Popola sul PC credenziali OAuth BYO, refresh token (da NON esportare), passphrase (da NON esportare),
    // PAT domotica, Client ID/Secret BTicino/Tuya, OpenRouter/GitHub Models PAT e PIN Mesh locale.
    pc.update_vault_secrets(|s| {
        s.google_client_id = "123456-byo.apps.googleusercontent.com".to_string();
        s.google_client_secret = "GOCSPX-byo-secret".to_string();
        s.google_refresh_token = "1//local-only-google-rt".to_string();
        s.microsoft_client_id = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".to_string();
        s.microsoft_refresh_token = "ms-local-only-rt".to_string();
        s.cloud_sync_passphrase = "PassphraseLocaleSoloPC".to_string();
        s.extra_tokens
            .insert("smarthome_conn:lg_thinq:pat_token".into(), "LG_PAT_999".into());
        s.extra_tokens
            .insert("smarthome_conn:bticino_legrand:client_secret".into(), "NETATMO_SEC".into());
        s.extra_tokens
            .insert("openrouter_api_key".into(), "sk-or-v1-test".into());
        s.extra_tokens
            .insert("github_models_api_key".into(), "ghp_test_pat".into());
        s.extra_tokens
            .insert("mesh_pin:peer-1".into(), "123456".into());
    })
    .unwrap();

    pc.set_meta_value(
        "smarthome_connectors_meta_v1",
        &json!({
            "bticino_legrand": {
                "enabled": true,
                "values": { "client_id": "NETATMO_CID_V2" },
                "status": "ready",
                "updated_at": "2026-12-27T16:00:00Z",
                "last_sync": "2026-12-27T10:00:00Z"
            }
        })
        .to_string(),
    )
    .unwrap();

    // Su telefono esiste una vecchia configurazione BTicino con client_id V1 (stesso last_sync).
    phone
        .set_meta_value(
            "smarthome_connectors_meta_v1",
            &json!({
                "bticino_legrand": {
                    "enabled": true,
                    "values": { "client_id": "NETATMO_CID_V1" },
                    "status": "ready",
                    "updated_at": "2026-12-27T12:00:00Z",
                    "last_sync": "2026-12-27T10:00:00Z"
                }
            })
            .to_string(),
        )
        .unwrap();

    // 1. Backup non cifrato senza chiavi: non deve esportare alcun segreto.
    let plain = pc.export_backup(None, false).unwrap();
    assert!(!plain.content.contains("GOCSPX-byo-secret"));
    assert!(!plain.content.contains("LG_PAT_999"));
    assert!(!plain.content.contains("ghp_test_pat"));

    // 2. Conteggio segreti sincronizzabili include PAT, Client ID/Secret e chiavi AI extra (mai RT/PIN).
    assert_eq!(pc.count_syncable_secrets(), 7);

    // 3. Export E2EE con chiavi -> import su smartphone privo di token OAuth Google/MS.
    let enc = pc.export_backup(Some("PassphraseRobusta1"), true).unwrap();
    assert!(crate::vault::backup_envelope_includes_keys(&enc.content));
    let imp = phone
        .import_backup(&enc.content, Some("PassphraseRobusta1"), "merge")
        .unwrap();
    assert!(imp.keys_imported >= 7);

    let ph_sec = phone.get_vault_secrets();
    assert_eq!(ph_sec.google_client_id, "123456-byo.apps.googleusercontent.com");
    assert_eq!(ph_sec.google_client_secret, "GOCSPX-byo-secret");
    assert_eq!(ph_sec.microsoft_client_id, "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee");
    assert!(ph_sec.google_refresh_token.is_empty(), "refresh token Google mai esportato");
    assert!(ph_sec.microsoft_refresh_token.is_empty(), "refresh token MS mai esportato");
    assert!(ph_sec.cloud_sync_passphrase.is_empty(), "passphrase cloud mai esportata");
    assert_eq!(phone.get_secret("smarthome_conn:lg_thinq:pat_token").as_deref(), Some("LG_PAT_999"));
    assert_eq!(
        phone.get_secret("smarthome_conn:bticino_legrand:client_secret").as_deref(),
        Some("NETATMO_SEC")
    );
    assert_eq!(phone.get_secret("openrouter_api_key").as_deref(), Some("sk-or-v1-test"));
    assert_eq!(phone.get_secret("github_models_api_key").as_deref(), Some("ghp_test_pat"));
    assert!(phone.get_secret("mesh_pin:peer-1").is_none(), "PIN Mesh locale mai esportato");

    // Il merge dei metadati connettore deve aver recepito `NETATMO_CID_V2` grazie a `updated_at`.
    let meta_after = phone.get_meta_value("smarthome_connectors_meta_v1").unwrap();
    assert!(meta_after.contains("NETATMO_CID_V2"));

    // 4. Guardia anti-rottura: un dispositivo già connesso con Client ID Google built-in
    //    (refresh token valorizzato + client_id vuoto) non viene sovrascritto dal merge.
    phone_builtin
        .update_vault_secrets(|s| {
            s.google_refresh_token = "1//builtin-active-session".to_string();
        })
        .unwrap();
    phone_builtin
        .import_backup(&enc.content, Some("PassphraseRobusta1"), "merge")
        .unwrap();
    let bi_sec = phone_builtin.get_vault_secrets();
    assert!(bi_sec.google_client_id.is_empty());
    assert_eq!(bi_sec.google_refresh_token, "1//builtin-active-session");
    // I PAT domotici e il Client ID Microsoft (non connesso localmente) vengono comunque importati.
    assert_eq!(bi_sec.microsoft_client_id, "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee");
    assert_eq!(
        phone_builtin.get_secret("smarthome_conn:lg_thinq:pat_token").as_deref(),
        Some("LG_PAT_999")
    );

    let _ = fs::remove_dir_all(&dir_pc);
    let _ = fs::remove_dir_all(&dir_phone);
    let _ = fs::remove_dir_all(&dir_builtin);
}
