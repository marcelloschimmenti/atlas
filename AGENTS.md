# ATLAS — Standard di Sviluppo e Organizzazione del Codice

Questo file definisce le linee guida permanenti che ogni agente e collaboratore deve rispettare su questo repository.

## 1. Commenti e Documentazione (Standard Obbligatorio)

- **Stile richiesto (Best Practice Permanente):** ogni file sorgente, funzione, metodo, classe, tipo, blocco logico e ramo decisionale non ovvio deve essere commentato in **modo abbondante, chiaro ed esaustivo** in **italiano**, così da rendere il codice immediatamente comprensibile anche a chi non è programmatore o riprende il progetto dopo molto tempo.
- **Intestazione di modulo:** ogni file sorgente, script o configurazione deve aprirsi con un'intestazione dettagliata che descriva ruolo del file, architettura/flusso dati, componenti principali gestiti, dipendenze rilevanti ed eventuali vincoli di sicurezza o piattaforma.
- **Separatori di sezione uniformi:** organizzare i file in sezioni logiche numerate usando la sintassi nativa del linguaggio:
  - TypeScript / JavaScript / Java / Kotlin / Swift / C++ / Rust: `// ============================================================================` + `// N. Titolo Sezione`
  - CSS: `/* ========================================================================== */` + `/* N. Titolo Sezione */`
  - HTML / XML (`.wxs`): `<!-- === N. Titolo Sezione === -->`
  - Shell (`.sh`), PowerShell (`.ps1`), YAML (`.yml`): `# === N. Titolo Sezione ===`
  - Inno Setup (`.iss`): `; === N. Titolo Sezione ===`
  - Batch Windows (`.bat`): `:: === N. Titolo Sezione ===`
- **Docstring (`/** ... */`, `///`, `//!`):** documentare in modo completo ogni funzione esportata, comando IPC/RPC, endpoint, componente React, struct/enum/interfaccia pubblica e helper interno rilevante specificando:
  - scopo funzionale;
  - significato di parametri, campi e valori restituiti (con unità di misura o formati attesi);
  - effetti collaterali (I/O, SQLite, Vault, rete, DOM, notifiche, processi OS);
  - casi limite, errori gestiti, fallback e motivi delle scelte di sicurezza/performance.
- **Commenti inline sui blocchi logici:** spiegare il *perché* e il flusso passo passo dei blocchi non banali (state machine, parser, regex, calcoli matematici, guardia di sicurezza, fallback multipiattaforma, timeout, lock, hook React e regole CSS complesse).
- **Integrità del codice:** quando si aggiungono o aggiornano commenti su codice esistente, **non alterare mai la logica eseguibile**, le firme pubbliche o il comportamento runtime.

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
