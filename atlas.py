import asyncio
import ctypes
import datetime
import io
import json
import os
import re
import subprocess
import tempfile
import urllib.parse
import wave
import webbrowser

import edge_tts
import numpy as np
import psutil
import requests
import sounddevice as sd
import speech_recognition as sr
from dotenv import load_dotenv

# Carica le impostazioni dal file .env
load_dotenv()

GEMINI_API_KEY = os.getenv("GEMINI_API_KEY", "").strip()
GEMINI_MODEL = os.getenv("GEMINI_MODEL", "gemini-2.5-flash").strip()
NOME_UTENTE = os.getenv("NOME_UTENTE", "Signore").strip()

# Voce neurale italiana gratuita di Microsoft Edge (Diego ha un tono adatto a ATLAS)
VOCE_ATLAS = "it-IT-DiegoNeural"
FILE_MEMORIA = os.path.join(os.path.dirname(os.path.abspath(__file__)), "memoria_atlas.json")

# Cronologia della conversazione (ultimi messaggi per mantenere il contesto)
cronologia_chat = []


def carica_memoria() -> list[str]:
    """Carica gli appunti salvati da ATLAS."""
    if not os.path.exists(FILE_MEMORIA):
        return []
    try:
        with open(FILE_MEMORIA, "r", encoding="utf-8") as f:
            return json.load(f)
    except Exception:
        return []


def salva_in_memoria(nota: str) -> None:
    """Salva un nuovo appunto nel file memoria_atlas.json."""
    note = carica_memoria()
    data_ora = datetime.datetime.now().strftime("%d/%m/%Y %H:%M")
    note.append(f"[{data_ora}] {nota}")
    with open(FILE_MEMORIA, "w", encoding="utf-8") as f:
        json.dump(note, f, ensure_ascii=False, indent=2)


async def _genera_audio(testo: str, percorso_file: str) -> None:
    """Genera il file audio MP3 usando edge-tts."""
    comunicazione = edge_tts.Communicate(testo, VOCE_ATLAS)
    await comunicazione.save(percorso_file)


def _riproduci_mp3_windows(percorso_file: str) -> None:
    """Riproduce un file MP3 usando il sistema audio integrato di Windows (winmm.dll)."""
    winmm = ctypes.windll.winmm
    alias = "atlas_voce"
    winmm.mciSendStringW(f'open "{percorso_file}" type mpegvideo alias {alias}', None, 0, None)
    winmm.mciSendStringW(f"play {alias} wait", None, 0, None)
    winmm.mciSendStringW(f"close {alias}", None, 0, None)


def parla(testo: str) -> None:
    """Stampa la risposta di ATLAS e la legge ad alta voce."""
    print(f"\n🤖 ATLAS: {testo}\n")
    if not testo.strip():
        return

    percorso_temp = None
    try:
        with tempfile.NamedTemporaryFile(delete=False, suffix=".mp3") as f:
            percorso_temp = f.name

        asyncio.run(_genera_audio(testo, percorso_temp))
        _riproduci_mp3_windows(percorso_temp)
    except Exception as e:
        print(f"[Avviso audio: impossibile riprodurre la voce ({e})]")
    finally:
        if percorso_temp and os.path.exists(percorso_temp):
            try:
                os.remove(percorso_temp)
            except OSError:
                pass


def ascolta_microfono() -> str | None:
    """Ascolta dal microfono usando sounddevice e trascrive in italiano."""
    frequenza = 16000
    durata_secondi = 6
    riconoscitore = sr.Recognizer()
    try:
        print(f"🎙️  In ascolto... (parla ora, {durata_secondi} secondi)")
        audio_np = sd.rec(
            int(durata_secondi * frequenza),
            samplerate=frequenza,
            channels=1,
            dtype="int16",
        )
        sd.wait()

        # Converte la registrazione in WAV in memoria
        buffer_wav = io.BytesIO()
        with wave.open(buffer_wav, "wb") as wf:
            wf.setnchannels(1)
            wf.setsampwidth(2)
            wf.setframerate(frequenza)
            wf.writeframes(audio_np.tobytes())
        buffer_wav.seek(0)

        with sr.AudioFile(buffer_wav) as sorgente:
            audio = riconoscitore.record(sorgente)

        print("⏳ Elaborazione voce...")
        testo = riconoscitore.recognize_google(audio, language="it-IT")
        print(f"👤 Tu: {testo}")
        return testo
    except sr.UnknownValueError:
        print("❓ Non ho capito bene, puoi ripetere?")
        return None
    except Exception as e:
        print(f"[Errore microfono: {e}]")
        return None


def stato_pc() -> str:
    """Restituisce CPU, RAM e batteria del PC."""
    cpu = psutil.cpu_percent(interval=0.5)
    ram = psutil.virtual_memory()
    info = f"Utilizzo CPU al {cpu}%. Memoria RAM occupata al {ram.percent}% ({ram.used // (1024**3)} GB su {ram.total // (1024**3)} GB)."
    batteria = psutil.sensors_battery()
    if batteria:
        stato = "in carica" if batteria.power_plugged else "a batteria"
        info += f" Batteria al {batteria.percent}%, attualmente {stato}."
    return info


def ottieni_meteo(citta: str) -> str:
    """Ottiene il meteo attuale gratuitamente da wttr.in senza API key."""
    try:
        url = f"https://wttr.in/{urllib.parse.quote(citta)}?format=3&lang=it"
        risposta = requests.get(url, timeout=6)
        if risposta.status_code == 200:
            return risposta.text.strip()
        return f"Non riesco a recuperare il meteo per {citta} al momento."
    except Exception:
        return "Servizio meteo temporaneamente non raggiungibile."


def apri_applicazione(nome_app: str) -> str:
    """Apre applicazioni comuni di Windows in sicurezza."""
    app = nome_app.strip().lower()
    mappa_app = {
        "notepad": "notepad.exe",
        "blocco note": "notepad.exe",
        "calc": "calc.exe",
        "calcolatrice": "calc.exe",
        "explorer": "explorer.exe",
        "esplora file": "explorer.exe",
        "chrome": "chrome.exe",
        "edge": "msedge.exe",
        "cmd": "cmd.exe",
        "paint": "mspaint.exe",
    }
    comando = mappa_app.get(app)
    if not comando:
        return f"Non ho il percorso configurato per aprire '{nome_app}'."
    try:
        subprocess.Popen(comando, shell=True)
        return f"Ho aperto {nome_app}."
    except Exception as e:
        return f"Errore nell'aprire {nome_app}: {e}"


def esegui_azione(tag_azione: str) -> str | None:
    """Esegue un'azione richiesta da ATLAS tramite tag [AZIONE:...]."""
    parti = tag_azione.split(":", 2)
    tipo = parti[0].strip().upper()
    argomento = parti[1].strip() if len(parti) > 1 else ""
    if len(parti) == 3:
        argomento = f"{parti[1]}:{parti[2]}".strip()

    if tipo == "APRI_APP":
        return apri_applicazione(argomento)
    elif tipo == "CERCA_WEB":
        url = f"https://www.google.com/search?q={urllib.parse.quote(argomento)}"
        webbrowser.open(url)
        return f"Ho aperto la ricerca Google per '{argomento}'."
    elif tipo == "APRI_URL":
        if argomento.startswith(("http://", "https://")):
            webbrowser.open(argomento)
            return f"Ho aperto il sito {argomento}."
    elif tipo == "STATO_PC":
        return stato_pc()
    elif tipo == "METEO":
        return ottieni_meteo(argomento or "Roma")
    elif tipo == "MEMORIZZA":
        salva_in_memoria(argomento)
        return f"Ho salvato questo appunto: {argomento}"
    return None


def chiedi_a_gemini(messaggio_utente: str) -> str:
    """Invia il messaggio a Google Gemini (API gratuita) e restituisce la risposta."""
    if not GEMINI_API_KEY or GEMINI_API_KEY == "INCOLLA_QUI_LA_TUA_CHIAVE_API":
        return (
            "Chiave API mancante. Apri il file .env nella cartella di ATLAS "
            "e incolla la tua chiave gratuita di Google AI Studio."
        )

    ora_attuale = datetime.datetime.now().strftime("%d/%m/%Y %H:%M")
    note_salvate = carica_memoria()
    riepilogo_note = "\n".join(note_salvate[-5:]) if note_salvate else "Nessuna nota salvata."

    istruzioni_sistema = (
        f"Sei ATLAS, un assistente personale intelligente elegante e preciso. "
        f"Parli sempre in italiano, con tono cortese, brillante, preciso e leggermente ironico ma professionale. "
        f"L'utente si chiama '{NOME_UTENTE}'. Non pronunciare né scrivere mai il suo nome nelle risposte, a meno che non te lo chieda esplicitamente. "
        f"Data e ora attuali: {ora_attuale}. "
        f"Ultime note in memoria:\n{riepilogo_note}\n\n"
        f"Rispondi in modo conciso (massimo 2-4 frasi) adatto alla lettura vocale, senza usare simboli markdown come ** o #. "
        f"Se l'utente ti chiede di eseguire un'azione sul PC, aggiungi ALLA FINE della risposta uno solo di questi tag esatti:\n"
        f"- [AZIONE:APRI_APP:nome] (nomi validi: notepad, calc, explorer, chrome, edge, paint)\n"
        f"- [AZIONE:CERCA_WEB:testo da cercare]\n"
        f"- [AZIONE:APRI_URL:https://...]\n"
        f"- [AZIONE:STATO_PC]\n"
        f"- [AZIONE:METEO:nome_citta]\n"
        f"- [AZIONE:MEMORIZZA:testo da ricordare]\n"
    )

    cronologia_chat.append({"role": "user", "parts": [{"text": messaggio_utente}]})
    # Mantiene solo gli ultimi 10 scambi per non appesantire la richiesta
    if len(cronologia_chat) > 10:
        del cronologia_chat[:-10]

    url = f"https://generativelanguage.googleapis.com/v1beta/models/{GEMINI_MODEL}:generateContent?key={GEMINI_API_KEY}"
    payload = {
        "system_instruction": {"parts": [{"text": istruzioni_sistema}]},
        "contents": cronologia_chat,
    }

    try:
        risposta = requests.post(url, json=payload, timeout=15)
        dati = risposta.json()
        if risposta.status_code != 200:
            errore = dati.get("error", {}).get("message", risposta.text)
            return f"Mi dispiace, c'è stato un problema con l'API: {errore}"

        testo_risposta = dati["candidates"][0]["content"]["parts"][0]["text"].strip()
        cronologia_chat.append({"role": "model", "parts": [{"text": testo_risposta}]})

        # Cerca eventuale tag [AZIONE:...]
        match = re.search(r"\[AZIONE:([^\]]+)\]", testo_risposta)
        testo_pulito = re.sub(r"\[AZIONE:[^\]]+\]", "", testo_risposta).strip()

        if match:
            risultato_azione = esegui_azione(match.group(1))
            if risultato_azione:
                testo_pulito = f"{testo_pulito} {risultato_azione}".strip()

        return testo_pulito
    except Exception as e:
        return f"Errore di connessione: {e}"


def main() -> None:
    print("=" * 55)
    print("         ATLAS - Assistente Personale")
    print("=" * 55)
    print("Scegli la modalità:")
    print("  1 - Voce (parli al microfono e ATLAS risponde a voce)")
    print("  2 - Testo (scrivi da tastiera e ATLAS risponde a voce)")
    scelta = input("\nInserisci 1 o 2 e premi Invio: ").strip()
    modalita_voce = scelta == "1"

    parla("Ciao, sono Atlas, il tuo assistente digitale personale! Come posso aiutarti?")

    while True:
        if modalita_voce:
            domanda = ascolta_microfono()
            if not domanda:
                continue
        else:
            domanda = input("👤 Tu: ").strip()
            if not domanda:
                continue

        if domanda.lower() in {"esci", "stop", "chiudi", "arrivederci atlas", "atlas esci"}:
            parla("Arrivederci!")
            break

        risposta = chiedi_a_gemini(domanda)
        parla(risposta)


if __name__ == "__main__":
    main()
