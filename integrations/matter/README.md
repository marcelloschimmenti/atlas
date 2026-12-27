# ATLAS — Guida Matter Multi-Admin (Fase 41, `v7.7.0`)

Matter Multi-Admin è il modo **aperto, 100% gratuito e locale** per condividere in ATLAS dispositivi smart home già abbinati in **Google Home**, **Amazon Alexa** o **Apple Home** — senza password cloud, senza `Client ID`/`Secret` e senza accordi B2B.

## Come funziona per l'utente

1. Apri **Google Home**, **Alexa** o **Apple Home** e seleziona un dispositivo compatibile **Matter** (es. Shelly Gen3/Gen4, TP-Link Tapo Matter, Philips Hue Bridge, Aqara, IKEA Dirigera).
2. Tocca **Impostazioni → Condividi / Collega un'altra app (Multi-Admin)**.
3. Copia il **codice numerico di 11 cifre** (oppure la stringa QR `MT:...`).
4. In ATLAS apri **Domotica → Dispositivi & Hub → 4. Matter Multi-Admin**, incolla il codice e premi **Collega Matter**.

## Sicurezza & Validazione (`atlas-core/src/matter.rs`)

- **Controllo Verhoeff** (CSA Matter Core Spec): blocca subito errori di digitazione o cifre invertite.
- **Esclusione PIN vietati**: rifiuta `00000000`, sequenze ripetute (`11111111`..`99999999`), `12345678` e `87654321`.
- **Mascheramento**: il codice grezzo non viene mai salvato in chiaro in UI/log (`••••-•••-XXXX` o `MT:••••••XXXX`).

## Stato Piattaforme

| Piattaforma | Meccanismo | Stato |
| :--- | :--- | :--- |
| **Android (con Google Play Services)** | Intent nativo `Commissioning API` (`com.google.android.gms.home.matter.ACTION_COMMISSION_DEVICE`) via `MainActivity.kt::startMatterCommissioning`. | Attivo |
| **Fire TV / Android senza GMS** | Validazione locale + fallback sicuro senza crash (`isMatterCommissioningSupported() == false`). | Attivo |
| **Desktop / Linux / macOS / Windows** | Validazione, mascheramento e coda locale pronta per bridge **Home Assistant Matter Server** o futura integrazione controller Rust puro (`rs-matter` / `matter-rust`, zero C++ SDK pesante). | Predisposto |
