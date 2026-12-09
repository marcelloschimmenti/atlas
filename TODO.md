# ATLAS — Spunti e idee per espandere/migliorare

# 1. Nuove funzionalità

- [x] (Completato in `v3.9.0` — Fase 7) Controllo multimediale e di sistema avanzato, come regolare volume, luminosità o gestire file e screenshot locali su comando _(controlli media/volume/luminosità, blocco/sospensione con conferma, cattura screenshot + analisi Vision AI e ricerca/lettura/riassunto/rinomina/spostamento file locali in whitelist protetta)_
- [x] (Completato in `v3.8.0` — Fase 6) Briefing mattutino proattivo che incroci meteo, impegni del giorno ed email urgenti _(con classificazione locale email urgenti, mittenti prioritari, incrocio meteo × agenda, "Ascolta Briefing" e refresh periodico configurabile)_
- [x] (Completato in `v3.11.0` — Fase 9) Integrazione con la domotica per controllare luci e dispositivi di casa _(modulo `smarthome.rs` + parità Node/Express, Home Assistant REST API con token nel Vault, connettori LAN Shelly/Philips Hue/WLED/Tasmota/Webhook, scene multi-step, widget HUD "Casa & Domotica" con schedulazione periodica configurabile, conferma esplicita per serrature/allarmi e tag `[AZIONE:DOMOTICA]` / `[AZIONE:DOMOTICA_SCENA]`)_
- [x] (Completato in `v3.10.0` — Fase 8) Accesso diretto a Google Drive e OneDrive per cercare, leggere e riassumere documenti al volo _(ricerca e lettura documenti `.docx`/`.pdf`/Google Docs/Sheets, tab Documenti in Workspace, riassunto AI, salvataggio negli Appunti e tag `[AZIONE:CLOUD_CERCA]`/`[AZIONE:CLOUD_LEGGI]`)_
- Interazione vocale fluida con attivazione a parola chiave, così da non dover necessariamente usare la tastiera per interpellare ATLAS.
- Integrazione con la messaggistica istantanea, come WhatsApp o Telegram, per consentire ad ATLAS di leggere e inviare risposte rapide.
- Aggiunta di routine automatiche basate su orari o posizione.
- Possibilità di analizzare documenti cartacei o oggetti tramite la webcam del PC o la fotocamera dello smartphone

# 2. Miglioramenti

- [x] (Completato in `v3.8.0` — Fase 6) Scheduling della sincronizzazione automatica periodica sui cloud connessi _(frequenza configurabile, backup giornaliero, pausa batteria scarica, background/tray, sync multi-provider su `"auto"` e storico ultimi 10 sync)_
- Aumentare la fluidità dell'App su dispositivi mobili: funziona bene ma si potrebbe migliorare l'esperienza rendendo l'interfaccia un po' più reattiva e meno "scattosa" specialmente nella visualizzazione delle modali più o meno complesse
- Il bnner relativo al brefing del giorno posizionato in alto nel widget chat risulta troppo invadente sopratutto su mobile dove occupa una porzione considerevole dell'area visibile. Potrebbe esere traasformto in una notitifica pop-up che scompare dopo qualche secondo o che può essere chiusa con un click che apre la modale del briefing. Quando si chiude la modale la notifica del briefing può rimanere visibile nell'apposito menu da dedicargli.
- Il banner relativo al "Continua da..." un altro dispsitivo posizionato in alto nel widget chat risulta troppo invadente e in ogni caso non c'è, secondo me necessità di intervento da parte dell'utente: allienamento, sincronizzaizone, ripresa e continuità delle attività devono avvenire automaticamente ed in modo assolutamente trasparente per l'utente.

# 3. Bugfix

- [x] (Risolto in `v3.7.1`) Su dispositivo mobile (Android) l'accesso con Google o Microsoft non funziona: cliccando su Accedi con Google e su Accedi con Microsoft si apre il pop-up per l'inserimento delle credenziali ma il processo di login si interrompe prima della scelta dei servizi da collegare mostrando pagina nera vuota. _(Risolto aprendo OAuth nel browser di sistema Android tramite `AtlasAndroid.openExternalUrl` con `Intent.ACTION_VIEW` + `BROWSABLE` e pagina callback mobile-friendly)._
- [x] (Risolto in `v3.8.0`) L'auto-sync in modalità `Automatico` saltava Google Drive quando OneDrive risultava il provider attivo; inoltre il banner cross-device e il banner Briefing su mobile sforavano lateralmente i bordi della chat. _(Risolto sincronizzando in `"auto"` tutti i provider connessi e applicando wrapping/vincoli `max-width`/`min-width: 0` su mobile per `.handoff-banner` e `.proactive-banner`)._

# 4. Modifiche

- La modale "Sistema & Dispositivo" deve essere rinominata in "Sistema"
- La modale "Workspace & Account" deve essere rinominata in "Workspace"
- Il menu "Casa & Domotica" e la relativa modale devono essere rinominati in "Domotica"
- Il menu "Memoria & Backup" e la relativa modale devono essere rinominati in "Backup"
- Il menu "Briefing" e la relativa modale devono essere rinominati in "Attività"
