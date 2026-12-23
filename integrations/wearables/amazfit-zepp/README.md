# ATLAS — Supporto Amazfit (Zepp OS & Gadgetbridge)

ATLAS supporta gli smartwatch e le fitness band **Amazfit** in modo **100% gratuito** su due livelli:

## 1. Livello immediato — Notifiche & Azioni Rapide (Zepp / Gadgetbridge)
- `MainActivity.kt::getWearableStatus()` rileva automaticamente sia l'app ufficiale **Zepp** (`com.huami.watch.hmwatchmanager`) sia **Gadgetbridge** (`nodomain.freeyourgadget.gadgetbridge`, open-source e senza cloud).
- Abilita le notifiche di **ATLAS** dentro l'app Zepp (*Profilo → Dispositivo → Notifiche e promemoria → Notifiche app → ATLAS*) o in Gadgetbridge per ricevere **Briefing**, **Focus**, **alert domotica / EZVIZ** e **test wearable** direttamente al polso.

## 2. Livello avanzato opzionale — Mini-App Zepp OS v3+ (`@zos/notification`)
Per pulsanti dedicati direttamente sul quadrante Amazfit verso il **Web Bridge LAN** di ATLAS:

```javascript
// Esempio rapido per Side Service Zepp OS v3+ (gratuito con Zepp CLI)
export async function sendAtlasPrompt(baseUrl, token, text) {
  const res = await fetch(`${baseUrl}/api/rpc/quick_ask`, {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      "X-Atlas-Token": token,
    },
    body: JSON.stringify({ prompt: text }),
  });
  return res.json();
}
```

> **Sicurezza:** abilita il Web Companion LAN in `Info` solo sulla tua rete domestica Wi-Fi protetta e usa sempre il token `X-Atlas-Token`.
