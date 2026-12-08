# ATLAS — Spunti e idee per espandere/migliorare 

# 1. Nuove funzionalità
 - Controllo multimediale e di sistema avanzato, come regolare volume, luminosità o gestire file e screenshot locali su comando
 - Briefing mattutino proattivo che incroci meteo, impegni del giorno ed email urgenti
 - Integrazione con la domotica per controllare luci e dispositivi di casa
 - Accesso diretto a Google Drive e OneDrive per cercare, leggere e riassumere documenti al volo

# 2. Miglioramenti
- Scheduling della sincronizzazione automatica periodica sui cloud connessi

# 3. Bugfix
- [x] (Risolto in `v3.7.1`) Su dispositivo mobile (Android) l'accesso con Google o Microsoft non funziona: cliccando su Accedi con Google e su Accedi con Microsoft si apre il pop-up per l'inserimento delle credenziali ma il processo di login si interrompe prima della scelta dei servizi da collegare mostrando pagina nera vuota. *(Risolto aprendo OAuth nel browser di sistema Android tramite `AtlasAndroid.openExternalUrl` con `Intent.ACTION_VIEW` + `BROWSABLE` e pagina callback mobile-friendly).*

# 4. Pipelines
