import os
import shutil
import socket
import sys
import threading
import time
import urllib.request

import webview

import server


def _porta_disponibile(porta_preferita: int = 5000) -> int:
    """Restituisce porta_preferita se libera, altrimenti una porta locale libera."""
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        if s.connect_ex(("127.0.0.1", porta_preferita)) != 0:
            return porta_preferita
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return int(s.getsockname()[1])


def _prepara_env() -> None:
    """Crea .env da .env.example se mancante nella cartella dell'app."""
    env_path = os.path.join(server.APP_DATA_DIR, ".env")
    if os.path.exists(env_path):
        return
    for candidate_dir in (server.APP_DATA_DIR, server.BUNDLE_DIR):
        example_path = os.path.join(candidate_dir, ".env.example")
        if os.path.exists(example_path):
            shutil.copyfile(example_path, env_path)
            break


def _attendi_server(url: str, timeout: float = 10.0) -> None:
    """Attende che il server Flask risponda prima di aprire la finestra."""
    scadenza = time.time() + timeout
    while time.time() < scadenza:
        try:
            with urllib.request.urlopen(url, timeout=1.0) as resp:
                if resp.status == 200:
                    return
        except Exception:
            time.sleep(0.15)


def main() -> None:
    _prepara_env()
    server.configura_log_rotante(server.APP_DATA_DIR)
    server.brain.salva_e_nuova_chat()
    porta = _porta_disponibile(5000)

    thread_server = threading.Thread(
        target=lambda: server.app.run(host="0.0.0.0", port=porta, debug=False, use_reloader=False),
        daemon=True,
    )
    thread_server.start()

    url_locale = f"http://127.0.0.1:{porta}"
    _attendi_server(f"{url_locale}/api/settings")

    finestra = webview.create_window(
        "ATLAS — HUD",
        url_locale,
        width=1280,
        height=820,
        min_size=(900, 620),
        background_color="#04090f",
    )
    finestra.events.closed += lambda: os._exit(0)
    webview.start()


if __name__ == "__main__":
    main()
