# ATLAS — Integrazione Dispositivi Wearable (Fase 34, `v6.8.0`)

Questa cartella documenta l'architettura multipiattaforma **100% gratuita** per smartwatch e fitness band.

## 1. Livello 1 — Universale (Attivo in `v6.8.0`)

- **Android (`MainActivity.kt`):** `showWearableNotification(title, body, tag)` pubblica notifiche con `Notification.WearableExtender()` e **3 azioni rapide** (`Briefing`, `Focus`, `Voce`) protette da `PendingIntent.FLAG_IMMUTABLE`.
- Funziona via mirroring standard su **Wear OS**, **Samsung Galaxy Watch**, **Garmin**, **Amazfit**, **Huawei**, **Xiaomi** e **Fitbit** senza app aggiuntive o abbonamenti.
- `getWearableStatus()` rileva automaticamente stato notifiche, companion Wear OS / Galaxy Wearable e disponibilità **Health Connect** (Android 14+ integrato o app dedicata).

## 2. Livello 2 — Wear OS & Health Connect (Estensione opzionale)

- Comunicazione telefono ↔ orologio tramite **Wearable Data Layer API** (`MessageClient` / `DataClient`) usando gli stessi trigger `widget_briefing`, `widget_focus` e `widget_voice`.
- Lettura locale **opt-in** e read-only da **Health Connect** (sonno, passi, frequenza cardiaca) elaborata esclusivamente sul dispositivo per arricchire Briefing e Routine.

## 3. Livello 3 — Apple Watch / watchOS (Estensione opzionale)

- Complicazione e notifiche azionabili (`UNNotificationCategory`) integrabili nel flusso gratuito `.ipa` compilato sui runner macOS CI.
- Lettura locale **opt-in** da **HealthKit** senza inviare dati sanitari a server esterni.
