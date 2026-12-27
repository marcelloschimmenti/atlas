//! ATLAS Core — Test Unitari Connettori Domotica
//!
//! Verifica catalogo/sicurezza Vault, parser Shelly Cloud Gen1/Gen2/Gen3,
//! LG ThinQ Connect, firma HMAC-SHA256 SmartLife/Tuya, SmartThings,
//! SwitchBot v1.1, BTicino/Legrand Netatmo, EZVIZ, deduplica LAN ↔ Cloud
//! e rate-limiting / disconnessione.

use super::*;
use std::path::PathBuf;

    fn temp_store(label: &str) -> MemoriaStore {
        let dir: PathBuf = std::env::temp_dir().join(format!(
            "atlas_connectors_test_{}_{}",
            label,
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        MemoriaStore::new(dir)
    }

    #[test]
    fn test_catalogo_connettori_e_sicurezza_vault() {
        let store = temp_store("vault");
        let svc = SmartHomeConnectorsService::new(Client::new());

        let list = svc.list_connectors(&store);
        assert_eq!(list.len(), 10, "il catalogo deve esporre i 10 ecosistemi inclusi EZVIZ");
        assert!(list.iter().any(|c| c.id == "ezviz"));
        assert!(list.iter().any(|c| c.id == "shelly_cloud"));
        assert!(list.iter().any(|c| c.id == "lg_thinq"));
        assert!(list.iter().any(|c| c.id == "bticino_legrand"));
        assert!(list.iter().any(|c| c.id == "vimar"));
        assert!(list.iter().any(|c| c.id == "ave_domina"));
        assert!(list.iter().any(|c| c.id == "tplink_tapo"));

        // Salvataggio credenziali Shelly Cloud: il segreto deve andare solo nel Vault.
        let mut values = HashMap::new();
        values.insert("server_uri".into(), "https://shelly-12-eu.shelly.cloud".into());
        values.insert("auth_key".into(), "SUPER_SECRET_SHELLY_KEY".into());

        let info = svc
            .configure_connector(
                &store,
                SmartHomeConnectorConfigInput {
                    connector_id: "shelly_cloud".into(),
                    enabled: true,
                    values,
                },
            )
            .expect("configurazione shelly_cloud valida");

        assert!(info.configured);
        assert!(info.enabled);
        let auth_field = info.fields.iter().find(|f| f.key == "auth_key").unwrap();
        assert!(auth_field.saved, "flag saved deve essere true");
        assert!(auth_field.value.is_empty(), "il segreto non deve mai essere esposto in chiaro");

        // Il segreto deve invece essere leggibile internamente dal Vault.
        assert_eq!(
            store.get_secret("smarthome_conn:shelly_cloud:auth_key").as_deref(),
            Some("SUPER_SECRET_SHELLY_KEY")
        );

        // Lasciare vuoto il campo password durante un nuovo salvataggio preserva il segreto.
        let mut update_only_url = HashMap::new();
        update_only_url.insert("auth_key".into(), "".into());
        let info2 = svc
            .configure_connector(
                &store,
                SmartHomeConnectorConfigInput {
                    connector_id: "shelly_cloud".into(),
                    enabled: true,
                    values: update_only_url,
                },
            )
            .expect("aggiornamento senza sovrascrivere il segreto");
        assert!(info2.configured);
        assert_eq!(
            store.get_secret("smarthome_conn:shelly_cloud:auth_key").as_deref(),
            Some("SUPER_SECRET_SHELLY_KEY")
        );
    }

    #[tokio::test]
    async fn test_sync_rate_limit_e_disconnessione() {
        let store = temp_store("sync");
        let svc = SmartHomeConnectorsService::new(Client::new());

        let mut values = HashMap::new();
        values.insert("server_uri".into(), "https://shelly-12-eu.shelly.cloud".into());
        values.insert("auth_key".into(), "KEY_TEST".into());
        svc.configure_connector(
            &store,
            SmartHomeConnectorConfigInput {
                connector_id: "shelly_cloud".into(),
                enabled: true,
                values,
            },
        )
        .unwrap();

        // Inserisce un dispositivo collegato al connettore per verificarne la rimozione al disconnect.
        let sample_dev = SmartHomeDevice {
            id: "relay_1".into(),
            name: "Presa Studio".into(),
            kind: "plug".into(),
            protocol: "shelly_cloud".into(),
            room: "Studio".into(),
            state: "on".into(),
            online: true,
            controllable: true,
            ..Default::default()
        };
        let (imp, upd) = upsert_connector_devices(&store, "shelly_cloud", &[sample_dev]).unwrap();
        assert_eq!((imp, upd), (1, 0));

        // Prima chiamata al rate-limiter consentita, seconda immediata bloccata.
        assert!(svc.check_and_mark_rate_limit("shelly_cloud", 1100).is_none());
        assert!(svc.check_and_mark_rate_limit("shelly_cloud", 1100).is_some());

        // Sync offline su connettore LAN locale (tplink_tapo in modalità lan_local): zero rete.
        let mut tapo_vals = HashMap::new();
        tapo_vals.insert("mode".into(), "lan_local".into());
        tapo_vals.insert("email".into(), "user@example.it".into());
        tapo_vals.insert("password".into(), "PASS".into());
        svc.configure_connector(
            &store,
            SmartHomeConnectorConfigInput {
                connector_id: "tplink_tapo".into(),
                enabled: true,
                values: tapo_vals,
            },
        )
        .unwrap();
        let res = svc.sync_connector(&store, "tplink_tapo").await.unwrap();
        assert!(res.ok);
        let err = svc.sync_connector(&store, "tplink_tapo").await.unwrap_err();
        assert!(err.to_string().contains("Attendi"));

        // La disconnessione rimuove segreto nel Vault e dispositivi importati.
        let disconnected = svc.disconnect_connector(&store, "shelly_cloud").unwrap();
        assert!(!disconnected.configured);
        assert_eq!(disconnected.device_count, 0);
        assert!(store.get_secret("smarthome_conn:shelly_cloud:auth_key").is_none());
        assert!(
            !load_custom_devices(&store).iter().any(|d| d.protocol == "shelly_cloud"),
            "i dispositivi shelly_cloud devono essere rimossi alla disconnessione"
        );
    }

    #[test]
    fn test_parse_shelly_cloud_e_lg_thinq() {
        let shelly_json = serde_json::json!({
            "data": {
                "devices_status": {
                    "abc123def": {
                        "_dev_info": { "online": true, "code": "S3SW-001P16EU", "gen": "G3" },
                        "switch:0": { "output": true, "apower": 42.5, "temperature": { "tC": 36.4, "tF": 97.5 } }
                    },
                    "cov456": {
                        "_dev_info": { "online": true, "code": "SHSW-25" },
                        "relays": [{ "ison": false }],
                        "cover:0": { "state": "open", "current_pos": 80 },
                        "tmp": { "tC": 29.2, "is_valid": true }
                    }
                }
            }
        });
        let sh_devs = parse_shelly_cloud_devices(&shelly_json, "https://shelly-12-eu.shelly.cloud");
        assert_eq!(sh_devs.len(), 2);
        let sw = sh_devs.iter().find(|d| d.entity_id.as_deref() == Some("abc123def")).unwrap();
        assert_eq!(sw.state, "on");
        assert_eq!(sw.power_watts, Some(42.5));
        assert_eq!(sw.model.as_deref(), Some("Shelly 1PM Gen3"));

        // Verifica estrazione energia cumulativa `energy_wh` (Gen2 aenergy.total, Gen1 meters/60, Gen1 emeters).
        let energy_sample = serde_json::json!({
            "switch:0": { "aenergy": { "total": 1250.5 } }
        });
        assert_eq!(extract_shelly_energy_wh(&energy_sample), Some(1250.5));
        let gen1_meters = serde_json::json!({
            "meters": [{ "total": 3600.0 }]
        });
        assert_eq!(extract_shelly_energy_wh(&gen1_meters), Some(60.0));
        let gen1_emeters = serde_json::json!({
            "emeters": [{ "total": 400.0 }, { "total": 125.0 }]
        });
        assert_eq!(extract_shelly_energy_wh(&gen1_emeters), Some(525.0));
        assert_eq!(sw.temperature, None, "switch:0.temperature.tC è temperatura interna, non ambientale");
        assert_eq!(sw.device_temperature, Some(36.4), "temperatura interna Gen2/Gen3 da switch:0.temperature.tC");
        let cov = sh_devs.iter().find(|d| d.entity_id.as_deref() == Some("cov456")).unwrap();
        assert_eq!(cov.model.as_deref(), Some("Shelly 2.5 (Gen1)"));
        assert_eq!(cov.temperature, None, "tmp.tC su attuatore Gen1 è temperatura interna, non ambientale");
        assert_eq!(cov.device_temperature, Some(29.2), "temperatura interna Gen1 da tmp.tC");

        // Verifica anche formati Shelly PM Mini (`pm1:0`), sensore ambientale `temperature:0`, `tmp.is_valid: false` e multi-canale.
        let shelly_pm_json = serde_json::json!({
            "data": {
                "devices_status": {
                    "pmmini1": {
                        "_dev_info": { "online": true },
                        "switch:0": { "output": true },
                        "pm1:0": { "apower": 12.3, "temperature": { "tC": 31.8 } }
                    },
                    "dual2pm": {
                        "_dev_info": { "online": true },
                        "switch:0": { "output": true, "apower": 10.0, "temperature": { "tC": 41.4 } },
                        "switch:1": { "output": true, "apower": 5.5 },
                        "temperature:0": { "tC": 22.5 }
                    },
                    "invalidtmp": {
                        "_dev_info": { "online": true },
                        "relays": [{ "ison": false }],
                        "tmp": { "tC": 99.0, "is_valid": false }
                    }
                }
            }
        });
        let pm_devs = parse_shelly_cloud_devices(&shelly_pm_json, "https://shelly-12-eu.shelly.cloud");
        let pm = pm_devs.iter().find(|d| d.entity_id.as_deref() == Some("pmmini1")).unwrap();
        assert_eq!(pm.power_watts, Some(12.3));
        assert_eq!(pm.device_temperature, Some(31.8), "temperatura interna da pm1:0.temperature.tC");
        assert_eq!(pm.temperature, None);
        let dual = pm_devs.iter().find(|d| d.entity_id.as_deref() == Some("dual2pm")).unwrap();
        assert_eq!(dual.power_watts, Some(15.5));
        assert_eq!(dual.temperature, Some(22.5), "temperatura ambientale da sensore dedicato temperature:0.tC");
        assert_eq!(dual.device_temperature, Some(41.4), "temperatura interna chip da switch:0.temperature.tC");
        let inv = pm_devs.iter().find(|d| d.entity_id.as_deref() == Some("invalidtmp")).unwrap();
        assert_eq!(inv.temperature, None, "tmp.is_valid=false deve essere ignorato");
        assert_eq!(inv.device_temperature, None, "tmp.is_valid=false deve essere ignorato");

        // Verifica mappatura modelli Shelly Cloud API v2 (`code` + `type` + `gen`).
        assert_eq!(shelly_model_label("SNSW-001P16EU", "switch", "2").as_deref(), Some("Shelly Plus 1PM"));
        assert_eq!(shelly_model_label("S3SW-001P8EU", "switch", "G3").as_deref(), Some("Shelly 1PM Mini Gen3"));
        assert_eq!(shelly_model_label("SHSW-PM", "", "1").as_deref(), Some("Shelly 1PM (Gen1)"));
        assert_eq!(shelly_model_label("S4SW-002P16EU", "", "4").as_deref(), Some("Shelly 2PM Gen4"));
        assert_eq!(shelly_model_label("UNKNOWN-X99", "switch", "G3").as_deref(), Some("Shelly UNKNOWN-X99 (Gen3)"));
        let v2_models = parse_shelly_v2_models(&serde_json::json!([
            { "id": "cc8da25a2640", "code": "S3SW-001P16EU", "type": "switch", "gen": "G3" },
            { "id": "8caab542be81", "code": "SHSW-PM", "type": "relay", "gen": 1 }
        ]));
        assert_eq!(v2_models.get("cc8da25a2640").map(String::as_str), Some("Shelly 1PM Gen3"));
        assert_eq!(v2_models.get("8caab542be81").map(String::as_str), Some("Shelly 1PM (Gen1)"));

        assert_eq!(lg_thinq_base_url("IT"), "https://api-eic.lgthinq.com");
        assert_eq!(lg_thinq_base_url("US"), "https://api-aic.lgthinq.com");
        assert_eq!(lg_thinq_base_url("KR"), "https://api-kic.lgthinq.com");

        let thinq_json = serde_json::json!({
            "response": [
                {
                    "deviceId": "lg-wash-1",
                    "deviceInfo": { "deviceType": "DEVICE_WASHER", "alias": "Lavatrice Casa" }
                },
                {
                    "deviceId": "lg-ac-2",
                    "deviceInfo": { "deviceType": "DEVICE_AIR_CONDITIONER", "alias": "Clima Studio" }
                }
            ]
        });
        let lg_devs = parse_lg_thinq_devices(&thinq_json, "https://api-eic.lgthinq.com");
        assert_eq!(lg_devs.len(), 2);
        assert_eq!(lg_devs[0].name, "Lavatrice Casa");
        assert!(lg_devs[1].controllable);

        let st_json = serde_json::json!({
            "response": {
                "runState": { "currentState": "RUNNING" },
                "timer": { "remainHour": 1, "remainMinute": 25 }
            }
        });
        let (st, remain, _, tgt) = extract_thinq_cycle_status(&st_json);
        assert_eq!(st, "on");
        assert_eq!(remain.as_deref(), Some("1h 25m"));
        assert_eq!(tgt, None);

        // Verifica target_temperature, alert fine ciclo LG ThinQ e mappatura Shelly LAN-First.
        let ac_json = serde_json::json!({
            "response": {
                "operation": { "airConOperationMode": "POWER_ON" },
                "temperature": { "currentTemperature": 24.0, "targetTemperature": 21.5 }
            }
        });
        let (ac_st, _, ac_curr, ac_tgt) = extract_thinq_cycle_status(&ac_json);
        assert_eq!((ac_st.as_str(), ac_curr, ac_tgt), ("on", Some(24.0), Some(21.5)));

        let st_cycle = temp_store("lg_cycle");
        let mut washer = SmartHomeDevice {
            id: "conn_lg_thinq_w1".into(),
            name: "Lavatrice Casa".into(),
            protocol: "lg_thinq".into(),
            state: "on".into(),
            unit: Some("0h 10m".into()),
            ..Default::default()
        };
        assert!(detect_lg_cycle_completion_alerts(&st_cycle, std::slice::from_ref(&washer)).is_empty());
        washer.state = "done".into();
        washer.unit = None;
        let done_alerts = detect_lg_cycle_completion_alerts(&st_cycle, &[washer]);
        assert_eq!(done_alerts.len(), 1);
        assert!(done_alerts[0].message.contains("ciclo terminato"));

        let st_lan = temp_store("shelly_lan");
        let mapped = record_shelly_lan_from_mdns(&st_lan, "shelly1pmg3-cc8da25a2640._http._tcp", "http://192.168.1.55");
        assert_eq!(mapped.as_deref(), Some("cc8da25a2640"));
        assert_eq!(resolve_shelly_lan_url(&st_lan, "CC8DA25A2640").as_deref(), Some("http://192.168.1.55"));

        // Verifica validazione HTTPS-only per snapshot EZVIZ.
        assert_eq!(
            parse_ezviz_snapshot_url(&serde_json::json!({"data":{"picUrl":"https://cdn.ezvizlife.com/pic.jpg"}})).as_deref(),
            Some("https://cdn.ezvizlife.com/pic.jpg")
        );
        assert_eq!(
            parse_ezviz_snapshot_url(&serde_json::json!({"data":{"picUrl":"http://insecure.local/x"}})),
            None
        );

        // Verifica generazione header obbligatori LG ThinQ Connect (`x-message-id` 22 char + `client_id` persistente).
        let mid = generate_lg_message_id();
        assert_eq!(mid.len(), 22, "x-message-id UUID base64url no-pad deve essere lungo 22 caratteri");
        assert_eq!(extract_lg_error_detail(r#"{"error":{"code":"1307","message":"Invalid country"}}"#), " [1307: Invalid country]");
        let st_lg = temp_store("lg_cid");
        let cid1 = get_or_create_lg_client_id(&st_lg);
        let cid2 = get_or_create_lg_client_id(&st_lg);
        assert_eq!(cid1, cid2, "x-client-id deve restare stabile tra chiamate successive");
    }

    #[test]
    fn test_tuya_hmac_signature_e_parser_smartthings() {
        assert_eq!(tuya_base_url("EU"), "https://openapi.tuyaeu.com");
        assert_eq!(tuya_base_url("US"), "https://openapi.tuyaus.com");
        let sig = tuya_sign_request("id1", "sec1", None, "1700000000000", "GET", "/v1.0/token?grant_type=1", "");
        assert_eq!(sig.len(), 64);
        assert!(sig.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_lowercase()));

        let tuya_json = serde_json::json!({
            "result": {
                "devices": [
                    {
                        "id": "tuy-1",
                        "name": "Presa TV",
                        "category": "cz",
                        "online": true,
                        "status": [{ "code": "switch_1", "value": true }]
                    }
                ]
            }
        });
        let td = parse_tuya_devices(&tuya_json, "https://openapi.tuyaeu.com");
        assert_eq!(td.len(), 1);
        assert_eq!(td[0].kind, "plug");
        assert_eq!(td[0].state, "on");

        let st_json = serde_json::json!({
            "items": [
                {
                    "deviceId": "st-lock-1",
                    "label": "Porta Ingresso",
                    "components": [{ "capabilities": [{ "id": "lock" }] }]
                },
                {
                    "deviceId": "st-light-2",
                    "label": "Lampada Sala",
                    "components": [{ "capabilities": [{ "id": "switch" }, { "id": "switchLevel" }] }]
                }
            ]
        });
        let sd = parse_smartthings_devices(&st_json);
        assert_eq!(sd.len(), 2);
        assert!(sd[0].is_critical, "le serrature SmartThings devono richiedere conferma");
        assert_eq!(sd[1].kind, "light");
    }

    #[test]
    fn test_switchbot_netatmo_e_deduplica_lan_cloud() {
        let (t, nonce, sign) = switchbot_sign_headers("TOK", "SEC");
        assert!(!t.is_empty() && !nonce.is_empty() && !sign.is_empty());

        let sb_json = serde_json::json!({
            "body": {
                "deviceList": [
                    { "deviceId": "sb-1", "deviceName": "Tenda Sala", "deviceType": "Curtain3" },
                    { "deviceId": "sb-2", "deviceName": "Serratura Porta", "deviceType": "Smart Lock" }
                ]
            }
        });
        let sb = parse_switchbot_devices(&sb_json);
        assert_eq!(sb.len(), 2);
        assert_eq!(sb[0].kind, "cover");
        assert!(sb[1].is_critical);

        let nt_json = serde_json::json!({
            "body": {
                "homes": [{
                    "name": "Casa",
                    "rooms": [{ "id": "r1", "name": "Cucina" }],
                    "modules": [
                        { "id": "m1", "name": "Luce Cucina", "type": "NLL", "room_id": "r1" },
                        { "id": "m2", "name": "Smarther", "type": "BNS", "room_id": "r1" }
                    ]
                }]
            }
        });
        let nt = parse_netatmo_homesdata(&nt_json);
        assert_eq!(nt.len(), 2);
        assert_eq!(nt[0].room, "Cucina");
        assert_eq!(nt[1].kind, "climate");

        let d_cloud = SmartHomeDevice {
            id: "conn_shelly_cloud_1".into(),
            name: "Presa Studio".into(),
            kind: "plug".into(),
            protocol: "shelly_cloud".into(),
            ..Default::default()
        };
        let d_lan = SmartHomeDevice {
            id: "local_1".into(),
            name: "Presa Studio".into(),
            kind: "plug".into(),
            protocol: "shelly".into(),
            ..Default::default()
        };
        let dedup = deduplicate_smarthome_devices(vec![d_cloud, d_lan]);
        assert_eq!(dedup.len(), 1);
        assert_eq!(dedup[0].protocol, "shelly", "la sorgente LAN deve avere priorità sul Cloud");
    }

    #[test]
    fn test_parse_ezviz_devices() {
        let json = serde_json::json!({
            "code": "200",
            "data": [
                { "deviceSerial": "G12345678", "deviceName": "Ingresso C6N", "deviceType": "CS-C6N", "status": 1 },
                { "deviceSerial": "H98765432", "deviceName": "Giardino", "deviceType": "CS-EB3", "status": 0 }
            ]
        });
        let devs = parse_ezviz_devices(&json);
        assert_eq!(devs.len(), 2);
        assert_eq!(devs[0].name, "Ingresso C6N");
        assert!(devs[0].online);
        assert_eq!(devs[1].state, "unavailable");
    }

