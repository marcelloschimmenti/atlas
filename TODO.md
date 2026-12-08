# ATLAS — Spunti e idee per espandere/migliorare 

# 1. Nuove funzionalità
 - [x] (Completato in `v3.9.0` — Fase 7) Controllo multimediale e di sistema avanzato, come regolare volume, luminosità o gestire file e screenshot locali su comando *(controlli media/volume/luminosità, blocco/sospensione con conferma, cattura screenshot + analisi Vision AI e ricerca/lettura/riassunto/rinomina/spostamento file locali in whitelist protetta)*
 - [x] (Completato in `v3.8.0` — Fase 6) Briefing mattutino proattivo che incroci meteo, impegni del giorno ed email urgenti *(con classificazione locale email urgenti, mittenti prioritari, incrocio meteo × agenda, "Ascolta Briefing" e refresh periodico configurabile)*
 - [x] (Completato in `v3.11.0` — Fase 9) Integrazione con la domotica per controllare luci e dispositivi di casa *(modulo `smarthome.rs` + parità Node/Express, Home Assistant REST API con token nel Vault, connettori LAN Shelly/Philips Hue/WLED/Tasmota/Webhook, scene multi-step, widget HUD "Casa & Domotica" con schedulazione periodica configurabile, conferma esplicita per serrature/allarmi e tag `[AZIONE:DOMOTICA]` / `[AZIONE:DOMOTICA_SCENA]`)*
 - [x] (Completato in `v3.10.0` — Fase 8) Accesso diretto a Google Drive e OneDrive per cercare, leggere e riassumere documenti al volo *(ricerca e lettura documenti `.docx`/`.pdf`/Google Docs/Sheets, tab Documenti in Workspace, riassunto AI, salvataggio negli Appunti e tag `[AZIONE:CLOUD_CERCA]`/`[AZIONE:CLOUD_LEGGI]`)*

# 2. Miglioramenti
- [x] (Completato in `v3.8.0` — Fase 6) Scheduling della sincronizzazione automatica periodica sui cloud connessi *(frequenza configurabile, backup giornaliero, pausa batteria scarica, background/tray, sync multi-provider su `"auto"` e storico ultimi 10 sync)*

# 3. Bugfix
- [x] (Risolto in `v3.7.1`) Su dispositivo mobile (Android) l'accesso con Google o Microsoft non funziona: cliccando su Accedi con Google e su Accedi con Microsoft si apre il pop-up per l'inserimento delle credenziali ma il processo di login si interrompe prima della scelta dei servizi da collegare mostrando pagina nera vuota. *(Risolto aprendo OAuth nel browser di sistema Android tramite `AtlasAndroid.openExternalUrl` con `Intent.ACTION_VIEW` + `BROWSABLE` e pagina callback mobile-friendly).*
- [x] (Risolto in `v3.8.0`) L'auto-sync in modalità `Automatico` saltava Google Drive quando OneDrive risultava il provider attivo; inoltre il banner cross-device e il banner Briefing su mobile sforavano lateralmente i bordi della chat. *(Risolto sincronizzando in `"auto"` tutti i provider connessi e applicando wrapping/vincoli `max-width`/`min-width: 0` su mobile per `.handoff-banner` e `.proactive-banner`).*

# 4. Pipelines
