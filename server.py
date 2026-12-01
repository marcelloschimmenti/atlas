import datetime
import glob
import json
import logging
from logging.handlers import RotatingFileHandler
import os
import socket
import subprocess
import sys
import threading
from flask import Flask, Response, jsonify, render_template, request, send_from_directory, stream_with_context

import brain

APP_DATA_DIR = (
    os.path.dirname(sys.executable)
    if getattr(sys, "frozen", False)
    else os.path.dirname(os.path.abspath(__file__))
)
BUNDLE_DIR = getattr(sys, "_MEIPASS", APP_DATA_DIR)

app = Flask(
    __name__,
    template_folder=os.path.join(BUNDLE_DIR, "templates"),
    static_folder=os.path.join(BUNDLE_DIR, "static"),
)
app.config["SEND_FILE_MAX_AGE_DEFAULT"] = 0


@app.after_request
def _disable_cache(response):
    if request.path == "/" or request.path.startswith("/static/"):
        response.headers["Cache-Control"] = "no-store, no-cache, must-revalidate, max-age=0"
        response.headers["Pragma"] = "no-cache"
    return response


def ottieni_ip_locale() -> str:
    """Trova l'indirizzo IP locale del PC sulla rete Wi-Fi per l'accesso da smartphone."""
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    try:
        s.connect(("8.8.8.8", 80))
        ip = s.getsockname()[0]
    except Exception:
        ip = "127.0.0.1"
    finally:
        s.close()
    return ip


@app.route("/")
def index():
    asset_v = int(
        max(
            os.path.getmtime(os.path.join(app.static_folder, "style.css")),
            os.path.getmtime(os.path.join(app.static_folder, "app.js")),
        )
    )
    return render_template("index.html", nome_utente=brain.ottieni_nome_utente() or "Signore", asset_v=asset_v)


@app.route("/manifest.json")
def pwa_manifest():
    return send_from_directory(app.static_folder, "manifest.json", mimetype="application/manifest+json")


@app.route("/sw.js")
def pwa_sw():
    resp = send_from_directory(app.static_folder, "sw.js", mimetype="application/javascript")
    resp.headers["Service-Worker-Allowed"] = "/"
    return resp


@app.route("/api/status")
def api_status():
    return jsonify(brain.ottieni_stato_pc())


@app.route("/api/weather")
def api_weather():
    citta = request.args.get("citta")
    lat = request.args.get("lat")
    lon = request.args.get("lon")
    nome = request.args.get("nome")
    return jsonify(brain.ottieni_meteo_dettagliato(citta=citta, lat=lat, lon=lon, nome_label=nome))


@app.route("/api/weather/suggest")
def api_weather_suggest():
    q = request.args.get("q", "")
    return jsonify(brain.suggerisci_localita(q))


@app.route("/api/memory", methods=["GET", "POST"])
def api_memory():
    if request.method == "POST":
        dati = request.get_json(silent=True) or {}
        testo = (dati.get("testo") or "").strip()
        if not testo:
            return jsonify({"errore": "Testo vuoto"}), 400
        voce = brain.aggiungi_fatto(testo)
        return jsonify(voce), 201

    memoria = brain.carica_memoria()
    return jsonify(memoria)


@app.route("/api/memory/<int:fatto_id>", methods=["DELETE"])
def api_delete_memory(fatto_id: int):
    ok = brain.elimina_fatto(fatto_id)
    return jsonify({"eliminato": ok})


@app.route("/api/chat", methods=["POST"])
def api_chat():
    dati = request.get_json(silent=True) or {}
    messaggio = (dati.get("message") or "").strip()
    if not messaggio:
        return jsonify({"errore": "Messaggio vuoto"}), 400
    risultato = brain.ragiona_e_rispondi(messaggio, weather_context=dati.get("weather_context"))
    return jsonify(risultato)


@app.route("/api/chat/stream", methods=["POST"])
def api_chat_stream():
    dati = request.get_json(silent=True) or {}
    messaggio = (dati.get("message") or "").strip()
    if not messaggio:
        return jsonify({"errore": "Messaggio vuoto"}), 400
    weather_ctx = dati.get("weather_context")

    def _generate():
        for evt in brain.ragiona_e_rispondi_stream(messaggio, weather_context=weather_ctx):
            yield f"data: {json.dumps(evt, ensure_ascii=False)}\n\n"

    return Response(
        stream_with_context(_generate()),
        mimetype="text/event-stream; charset=utf-8",
        headers={
            "Cache-Control": "no-cache",
            "X-Accel-Buffering": "no",
        },
    )


@app.route("/api/chat/clear", methods=["POST"])
def api_clear_chat():
    brain.cancella_conversazione()
    return jsonify({"ok": True})


@app.route("/api/chat/truncate", methods=["POST"])
def api_truncate_chat():
    dati = request.get_json(silent=True) or {}
    keep_count = int(dati.get("keep_count", 0) or 0)
    msgs = brain.tronca_conversazione(keep_count)
    return jsonify({"ok": True, "count": len(msgs)})


@app.route("/api/chat/fork", methods=["POST"])
def api_fork_chat():
    dati = request.get_json(silent=True) or {}
    keep_count = int(dati.get("keep_count", 0) or 0)
    msgs = brain.biforca_chat(keep_count)
    return jsonify({"ok": True, "messaggi": msgs})


@app.route("/api/chats", methods=["GET"])
def api_chats():
    return jsonify(brain.ottieni_chat_salvate())


@app.route("/api/chats/new", methods=["POST"])
def api_chats_new():
    salvata = brain.salva_e_nuova_chat()
    return jsonify({"ok": True, "salvata": salvata})


@app.route("/api/chats/<chat_id>/open", methods=["POST"])
def api_chats_open(chat_id: str):
    chat = brain.apri_chat_salvata(chat_id)
    if not chat:
        return jsonify({"errore": "Chat non trovata"}), 404
    return jsonify({"ok": True, "chat": chat})


@app.route("/api/chats/<chat_id>", methods=["DELETE"])
def api_chats_delete(chat_id: str):
    ok = brain.elimina_chat_salvata(chat_id)
    return jsonify({"eliminata": ok})


@app.route("/api/shutdown", methods=["POST"])
def api_shutdown():
    """Spegne il server Flask e fa terminare avvia_atlas.bat."""
    logging.getLogger("atlas").info("Spegnimento richiesto dall'interfaccia utente.")
    threading.Timer(0.6, os._exit, args=[0]).start()
    return jsonify({"ok": True})


@app.route("/api/restart", methods=["POST"])
def api_restart():
    """Riavvia il server (o l'app desktop) attendendo il rilascio della porta."""
    logging.getLogger("atlas").info("Riavvio richiesto dall'interfaccia utente.")
    cmd = [sys.executable] if getattr(sys, "frozen", False) else [sys.executable, *sys.argv]

    def _riavvia() -> None:
        kwargs: dict = {"close_fds": True}
        if os.name == "nt":
            kwargs["creationflags"] = subprocess.CREATE_NEW_PROCESS_GROUP | subprocess.DETACHED_PROCESS
        if getattr(sys, "frozen", False):
            if os.name == "nt":
                subprocess.Popen(
                    ["cmd", "/c", "timeout /t 1 /nobreak >nul && start \"\" \"" + cmd[0] + "\""],
                    **kwargs,
                )
            else:
                subprocess.Popen(["sh", "-c", f'sleep 1 && "{cmd[0]}" &'], **kwargs)
        else:
            launcher_code = "import sys, time, subprocess; time.sleep(0.9); subprocess.Popen(sys.argv[1:])"
            subprocess.Popen([sys.executable, "-c", launcher_code, *cmd], **kwargs)
        os._exit(0)

    threading.Timer(0.25, _riavvia).start()
    return jsonify({"ok": True})


@app.route("/api/settings", methods=["GET", "POST"])
def api_settings():
    if request.method == "POST":
        dati = request.get_json(silent=True) or {}
        brain.aggiorna_impostazioni(dati)
        return jsonify(brain.ottieni_impostazioni_complete())
    return jsonify(brain.ottieni_impostazioni_complete())


@app.route("/api/ai/models", methods=["GET", "POST"])
@app.route("/api/gemini/models", methods=["GET", "POST"])
def api_ai_models():
    """Restituisce i modelli utilizzabili per tutti i provider configurati (Gemini, Groq, ChatGPT, Claude)."""
    custom_keys = None
    force_refresh = False
    if request.method == "POST":
        dati = request.get_json(silent=True) or {}
        force_refresh = bool(dati.get("force_refresh"))
        custom_keys = {}
        for k in (
            "gemini_api_key",
            "groq_api_key",
            "openai_api_key",
            "anthropic_api_key",
        ):
            if k in dati and dati[k] is not None:
                custom_keys[k] = str(dati[k]).strip()
        if "api_key" in dati and dati["api_key"]:
            custom_keys["gemini_api_key"] = str(dati["api_key"]).strip()
    return jsonify(brain.ottieni_tutti_modelli_ai(custom_keys=custom_keys, force_refresh=force_refresh))


@app.route("/api/voices", methods=["GET"])
def api_voices():
    return jsonify(
        {
            "voices": brain.ottieni_voci_disponibili(),
            "current": brain.ottieni_voce_corrente(),
        }
    )


@app.route("/api/voices/select", methods=["POST"])
def api_voices_select():
    dati = request.get_json(silent=True) or {}
    voce = (dati.get("voice") or "").strip()
    if not voce:
        return jsonify({"errore": "Voce non valida"}), 400
    brain.imposta_voce_corrente(voce)
    return jsonify({"ok": True, "current": voce})


@app.route("/api/tts", methods=["POST"])
def api_tts():
    dati = request.get_json(silent=True) or {}
    testo = (dati.get("text") or "").strip()
    voce = (dati.get("voice") or "").strip() or None
    if not testo:
        return jsonify({"errore": "Testo vuoto"}), 400
    try:
        audio_bytes, mimetype = brain.genera_audio(testo, voce=voce)
        return Response(audio_bytes, mimetype=mimetype)
    except Exception as e:
        return jsonify({"errore": str(e)}), 500


@app.route("/api/tts/local", methods=["POST"])
def api_tts_local():
    """Riproduce l'audio direttamente sul PC locale quando il browser blocca l'autoplay."""
    if request.remote_addr not in ("127.0.0.1", "::1"):
        return jsonify({"errore": "Consentito solo in locale"}), 403
    audio_bytes = request.get_data()
    if not audio_bytes:
        return jsonify({"errore": "Audio vuoto"}), 400
    mimetype = request.content_type or "audio/mpeg"
    try:
        brain.riproduci_audio_locale(audio_bytes, mimetype=mimetype)
        return jsonify({"ok": True})
    except Exception as e:
        return jsonify({"errore": str(e)}), 500


class _StreamLogger:
    """Reindirizza stdout/stderr verso un logger con rotazione automatica."""

    def __init__(self, logger: logging.Logger, level: int) -> None:
        self._logger = logger
        self._level = level
        self._buffer = ""

    def write(self, message: str) -> None:
        self._buffer += message
        while "\n" in self._buffer:
            line, self._buffer = self._buffer.split("\n", 1)
            if line.strip():
                self._logger.log(self._level, line)

    def flush(self) -> None:
        if self._buffer.strip():
            self._logger.log(self._level, self._buffer.strip())
            self._buffer = ""


def configura_log_rotante(base_dir: str, max_files: int = 15, max_bytes: int = 5 * 1024 * 1024) -> str:
    """Crea la cartella logs/, ruota/pulisce i vecchi file e restituisce il percorso del log corrente."""
    log_dir = os.path.join(base_dir, "logs")
    os.makedirs(log_dir, exist_ok=True)

    # Mantiene al massimo gli ultimi (max_files - 1) file di log nella cartella logs/
    vecchi_log = sorted(glob.glob(os.path.join(log_dir, "atlas_*.log*")), key=os.path.getmtime)
    da_rimuovere = len(vecchi_log) - (max_files - 1)
    if da_rimuovere > 0:
        for vecchio in vecchi_log[:da_rimuovere]:
            try:
                os.remove(vecchio)
            except OSError:
                pass

    timestamp = datetime.datetime.now().strftime("%Y-%m-%d_%H-%M-%S")
    log_path = os.path.join(log_dir, f"atlas_{timestamp}.log")

    handler = RotatingFileHandler(
        log_path,
        maxBytes=max_bytes,
        backupCount=3,
        encoding="utf-8",
    )
    handler.setFormatter(logging.Formatter("%(asctime)s [%(levelname)s] %(message)s", "%Y-%m-%d %H:%M:%S"))

    atlas_logger = logging.getLogger("atlas")
    atlas_logger.setLevel(logging.INFO)
    atlas_logger.handlers.clear()
    atlas_logger.addHandler(handler)
    atlas_logger.propagate = False

    werkzeug_logger = logging.getLogger("werkzeug")
    werkzeug_logger.setLevel(logging.INFO)
    werkzeug_logger.handlers.clear()
    werkzeug_logger.addHandler(handler)
    werkzeug_logger.propagate = False

    return log_path


if __name__ == "__main__":
    brain.salva_e_nuova_chat()
    ip_locale = ottieni_ip_locale()
    porta = 5000
    log_path = configura_log_rotante(APP_DATA_DIR)

    print("=" * 60)
    print("       ATLAS - Interfaccia Olografica Attiva")
    print("=" * 60)
    print(f"  PC:          http://localhost:{porta}")
    print(f"  Smartphone:  http://{ip_locale}:{porta}  (stesso Wi-Fi)")
    print(f"  File di log: {log_path}")
    print("=" * 60)
    print("Press CTRL+C to quit", flush=True)

    # Reindirizza tutto l'output successivo sul logger rotante lasciando visibile il prompt CTRL+C
    atlas_logger = logging.getLogger("atlas")
    atlas_logger.info("Avvio sessione ATLAS (PC: localhost:%s, LAN: %s:%s)", porta, ip_locale, porta)
    sys.stdout = _StreamLogger(atlas_logger, logging.INFO)
    sys.stderr = _StreamLogger(atlas_logger, logging.ERROR)

    app.run(host="0.0.0.0", port=porta, debug=False)
