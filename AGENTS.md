# ATLAS — Standard di Sviluppo e Organizzazione del Codice

Questo file definisce le linee guida permanenti che ogni agente e collaboratore deve rispettare su questo repository.

## 1. Commenti e Documentazione (Standard Obbligatorio)

- **Lingua:** tutti i commenti nel codice e nelle intestazioni devono essere scritti in **italiano**, chiari e sintetici.
- **Intestazione di modulo:** ogni file sorgente, script o configurazione deve aprirsi con un breve commento che descriva il ruolo del file e i componenti principali gestiti.
- **Separatori di sezione uniformi:** organizzare i file lunghi in sezioni logiche numerate usando la sintassi nativa del linguaggio:
  - TypeScript / JavaScript / Java: `// ============================================================================` + `// N. Titolo Sezione`
  - CSS: `/* ========================================================================== */` + `/* N. Titolo Sezione */`
  - HTML / XML (`.wxs`): `<!-- === N. Titolo Sezione === -->`
  - Shell (`.sh`), PowerShell (`.ps1`), YAML (`.yml`): `# === N. Titolo Sezione ===`
  - Inno Setup (`.iss`): `; === N. Titolo Sezione ===`
  - Batch Windows (`.bat`): `:: === N. Titolo Sezione ===`
- **JSDoc / Javadoc:** aggiungere un commento `/** ... */` conciso sopra le funzioni esportate, le classi e gli helper principali (scopo, parametri non ovvi ed eventuali effetti collaterali).
- **Qualità dei commenti:** spiegare *perché* e *cosa fa un blocco/funzione*, evitando commenti banali riga per riga su istruzioni autoevidenti.

## 2. Ordine Strutturale dei File

Mantenere sempre questa sequenza logica dall'alto verso il basso:

1. Intestazione del file e importazioni.
2. Costanti di configurazione e variabili d'ambiente.
3. Tipi, interfacce o riferimenti DOM.
4. Stato globale e cache in memoria.
5. Funzioni helper pure e utilità.
6. Logica di dominio / endpoint / handler UI.
7. Bootstrap / avvio applicazione.

## 3. Vincoli Specifici del Progetto ATLAS

- **100% gratuito:** utilizzare esclusivamente API, SDK e strumenti senza costi.
- **Build multipiattaforma:** non generare pacchetti locali in `dists/` dopo le modifiche al codice; le distribuzioni ufficiali vengono compilate su GitHub Actions al push di un nuovo tag SemVer (`vX.Y.Z`).
- **Line ending:** mantenere `LF` (`\n`) su tutti gli script `.sh` / `.mjs` e `CRLF` su eventuali script Windows (`.bat`, `.ps1`).
- **Segreti e dati utente:** le chiavi API, i token OAuth e le preferenze sono salvati localmente in `atlas.db` (SQLite) e `vault.enc` (Vault cifrato AES-256-GCM) tramite le modali UI dedicate (`☰ → Chiavi`, `☰ → Memoria & Backup`), senza file `.env`; non committare mai `atlas.db*`, `vault.enc`, `.atlas_device.key`, `memoria_atlas.json*`, `.env`, `node_modules/`, `*.jks`, `*.keystore`, `keystore.properties` o `src-tauri/android-keystore/`.
- **Frontend condiviso multipiattaforma:** il frontend React 19 + Vite (`frontend/`) viene compilato direttamente in `frontend/dist/` per tutte le piattaforme Tauri 2 (Desktop, Android/Fire TV, iOS) e per Amazon Vega OS, senza template HTML server-side o layer standalone legacy.
