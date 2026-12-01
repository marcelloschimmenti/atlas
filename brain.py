import asyncio
import ctypes
import datetime
import getpass
import html
import io
import json
import os
import re
import subprocess
import sys
import tempfile
import threading
import time
import urllib.parse
import uuid
import wave
import webbrowser
from html.parser import HTMLParser

import edge_tts
import psutil
import requests
from dotenv import load_dotenv

_HTTP_SESSION = requests.Session()

try:
    from piper import PiperVoice
except ImportError:
    PiperVoice = None

BASE_DIR = (
    os.path.dirname(sys.executable)
    if getattr(sys, "frozen", False)
    else os.path.dirname(os.path.abspath(__file__))
)
load_dotenv(os.path.join(BASE_DIR, ".env"))

ENV_GEMINI_API_KEY = os.getenv("GEMINI_API_KEY", "").strip()
ENV_GROQ_API_KEY = os.getenv("GROQ_API_KEY", "").strip()
ENV_OPENAI_API_KEY = os.getenv("OPENAI_API_KEY", "").strip()
ENV_ANTHROPIC_API_KEY = os.getenv("ANTHROPIC_API_KEY", "").strip()
DEFAULT_GEMINI_MODEL = "gemini-flash-latest"
DEFAULT_CITTA_METEO = "Palermo"

# Compatibilità con eventuali riferimenti diretti
GEMINI_API_KEY = ENV_GEMINI_API_KEY
GEMINI_MODEL = DEFAULT_GEMINI_MODEL
NOME_UTENTE = ""
CITTA_DEFAULT = DEFAULT_CITTA_METEO

# Voce neurale italiana predefinita
VOCE_ATLAS = "it-IT-IsabellaNeural"
FILE_MEMORIA = os.path.join(BASE_DIR, "memoria_atlas.json")
DIR_VOCI_LOCALI = os.path.join(BASE_DIR, "voices")
START_TIME = time.time()
ULTIMA_CITTA_GPS: str | None = None
_PIPER_CACHE: dict = {}


class _DuckDuckGoParser(HTMLParser):
    """Estrae titoli, link e snippet dai risultati HTML di DuckDuckGo."""

    def __init__(self) -> None:
        super().__init__()
        self.results: list[dict[str, str]] = []
        self._in_title = False
        self._in_snippet = False
        self._current_title: list[str] = []
        self._current_snippet: list[str] = []
        self._current_url = ""

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        attr_dict = dict(attrs)
        cls = attr_dict.get("class") or ""
        if tag == "a" and "result__a" in cls:
            self._in_title = True
            self._current_title = []
            self._current_url = attr_dict.get("href") or ""
        elif tag in ("a", "div", "span") and "result__snippet" in cls:
            self._in_snippet = True
            self._current_snippet = []

    def handle_endtag(self, tag: str) -> None:
        if self._in_title and tag == "a":
            self._in_title = False
        elif self._in_snippet and tag in ("a", "div", "span"):
            self._in_snippet = False
            title = html.unescape("".join(self._current_title)).strip()
            snippet = html.unescape("".join(self._current_snippet)).strip()
            if title and snippet:
                self.results.append(
                    {
                        "title": title,
                        "snippet": snippet,
                        "url": self._clean_url(self._current_url),
                    }
                )

    def handle_data(self, data: str) -> None:
        if self._in_title:
            self._current_title.append(data)
        elif self._in_snippet:
            self._current_snippet.append(data)

    @staticmethod
    def _clean_url(raw_url: str) -> str:
        if "uddg=" in raw_url:
            parsed = urllib.parse.urlparse(raw_url)
            qs = urllib.parse.parse_qs(parsed.query)
            if "uddg" in qs:
                return qs["uddg"][0]
        return raw_url


def _formatta_solo_nome(raw_name: str) -> str:
    """Estrae solo il primo nome da un eventuale 'Nome Cognome' rilevato dal sistema."""
    parti = (raw_name or "").strip().split()
    if not parti:
        return ""
    primo = parti[0]
    return primo.capitalize() if primo.islower() else primo


def ottieni_nome_utente_sistema() -> str:
    """Rileva il primo nome dell'utente attualmente loggato nel sistema operativo."""
    if sys.platform == "win32":
        try:
            secur32 = ctypes.windll.secur32
            size = ctypes.c_ulong(0)
            # NameDisplay = 3 (nome completo configurato su Windows)
            secur32.GetUserNameExW(3, None, ctypes.byref(size))
            if size.value > 1:
                buf = ctypes.create_unicode_buffer(size.value)
                if secur32.GetUserNameExW(3, buf, ctypes.byref(size)):
                    nome = _formatta_solo_nome(buf.value)
                    if nome:
                        return nome
        except Exception:
            pass

    for getter in (getpass.getuser, os.getlogin):
        try:
            nome = _formatta_solo_nome(getter() or "")
            if nome:
                return nome
        except Exception:
            pass

    for env_key in ("USERNAME", "USER"):
        nome = _formatta_solo_nome(os.environ.get(env_key, ""))
        if nome:
            return nome

    return ""


def carica_memoria() -> dict:
    """Carica la memoria persistente (fatti, conversazione e impostazioni)."""
    default_impostazioni = {
        "voce": VOCE_ATLAS,
        "voce_attiva": True,
        "ragionamento_rapido": True,
        "modo_tema": "scuro",
        "layout": "classic",
        "colore": "holo-cyan",
        "font": "holo-hud",
        "ai_provider": "gemini",
        "ai_model": "",
        "gemini_api_key": "",
        "gemini_model": "",
        "groq_api_key": "",
        "openai_api_key": "",
        "anthropic_api_key": "",
        "nome_utente": "",
        "citta_default": "",
        "meteo": {
            "modo": "auto",
            "citta": "",
            "lat": None,
            "lon": None,
            "nome": "",
        },
    }
    default = {
        "fatti": [],
        "conversazione": [],
        "chat_salvate": [],
        "chat_attiva_id": None,
        "impostazioni": default_impostazioni,
    }
    if not os.path.exists(FILE_MEMORIA):
        return default
    try:
        with open(FILE_MEMORIA, "r", encoding="utf-8") as f:
            data = json.load(f)
        if isinstance(data, list):
            fatti = [{"id": i + 1, "data": "", "testo": item} for i, item in enumerate(data)]
            return {
                "fatti": fatti,
                "conversazione": [],
                "chat_salvate": [],
                "chat_attiva_id": None,
                "impostazioni": default_impostazioni,
            }
        data.setdefault("fatti", [])
        data.setdefault("conversazione", [])
        data.setdefault("chat_salvate", [])
        data.setdefault("chat_attiva_id", None)
        imp = data.setdefault("impostazioni", {})
        if "voce" not in imp:
            imp["voce"] = data.get("voce") or VOCE_ATLAS
        imp.setdefault("voce_attiva", True)
        imp.setdefault("ragionamento_rapido", True)
        imp.setdefault("modo_tema", "scuro")
        imp.setdefault("layout", "classic")
        imp.setdefault("colore", imp.get("tema") or "holo-cyan")
        imp.setdefault("font", "holo-hud")
        if imp.get("colore") == "stark-cyan":
            imp["colore"] = "holo-cyan"
        if imp.get("font") == "stark-hud":
            imp["font"] = "holo-hud"
        imp.setdefault("ai_provider", "gemini")
        imp.setdefault("ai_model", imp.get("gemini_model") or "")
        imp.setdefault("gemini_api_key", "")
        imp.setdefault("gemini_model", "")
        imp.setdefault("groq_api_key", "")
        imp.setdefault("openai_api_key", "")
        imp.setdefault("anthropic_api_key", "")
        imp.setdefault("nome_utente", "")
        imp.setdefault("citta_default", "")
        meteo = imp.setdefault("meteo", {})
        meteo.setdefault("modo", "auto")
        meteo.setdefault("citta", "")
        meteo.setdefault("lat", None)
        meteo.setdefault("lon", None)
        meteo.setdefault("nome", "")
        return data
    except Exception:
        return default


def ottieni_impostazioni() -> dict:
    """Restituisce tutte le impostazioni salvate."""
    return carica_memoria()["impostazioni"]


def ottieni_gemini_api_key() -> str:
    """Restituisce la chiave API salvata nelle impostazioni o il fallback da .env."""
    salvata = (ottieni_impostazioni().get("gemini_api_key") or "").strip()
    return salvata or ENV_GEMINI_API_KEY


FALLBACK_MODELLI_GEMINI = [
    {"id": "gemini-flash-latest", "label": "Gemini Flash Latest"},
    {"id": "gemini-flash-lite-latest", "label": "Gemini Flash-Lite Latest"},
    {"id": "gemini-3.8-flash", "label": "Gemini 3.8 Flash"},
    {"id": "gemini-3.7-flash", "label": "Gemini 3.7 Flash"},
    {"id": "gemini-3.6-flash", "label": "Gemini 3.6 Flash"},
    {"id": "gemini-3.5-flash", "label": "Gemini 3.5 Flash"},
    {"id": "gemini-3.5-flash-lite", "label": "Gemini 3.5 Flash Lite"},
    {"id": "gemini-3.1-flash-lite", "label": "Gemini 3.1 Flash Lite"},
    {"id": "gemini-3-flash-preview", "label": "Gemini 3 Flash Preview"},
    {"id": "gemini-4-hydrogen", "label": "Gemini 4 Hydrogen"},
]

_MODELLI_NON_CHAT_KEYWORDS = (
    "tts",
    "image",
    "transcribe",
    "lyria",
    "robotics",
    "computer-use",
    "nano-banana",
    "deep-research",
    "antigravity",
    "omni",
    "gemma",
)

_MODELLI_DISMESSI_O_QUOTA_ZERO = (
    "gemini-1.",
    "gemini-2.0-",
    "gemini-2.5-",
    "gemini-pro-latest",
    "gemini-3.1-pro",
    "gemini-4-argon",
    "gemini-4-carbon",
    "gemini-4-neon",
)

_MODELLI_CACHE: dict = {"key": "", "ts": 0.0, "data": None}


def _modello_chat_valido(model_id: str) -> bool:
    mid = (model_id or "").lower().strip()
    if not mid or not mid.startswith("gemini-"):
        return False
    if any(k in mid for k in _MODELLI_NON_CHAT_KEYWORDS):
        return False
    if any(mid.startswith(pref) for pref in _MODELLI_DISMESSI_O_QUOTA_ZERO):
        return False
    return True


def ottieni_modelli_gemini(api_key: str | None = None, force_refresh: bool = False) -> dict:
    """Interroga l'API Google Gemini e restituisce solo i modelli chat funzionanti."""
    chiave = (api_key or "").strip() or ottieni_gemini_api_key()
    if not chiave or chiave == "INCOLLA_QUI_LA_TUA_CHIAVE_API":
        return {
            "models": FALLBACK_MODELLI_GEMINI,
            "source": "fallback",
            "error": "Chiave API non configurata",
        }

    ora = time.time()
    if (
        not force_refresh
        and _MODELLI_CACHE["data"] is not None
        and _MODELLI_CACHE["key"] == chiave
        and (ora - _MODELLI_CACHE["ts"]) < 300
    ):
        return _MODELLI_CACHE["data"]

    try:
        modelli: list[dict[str, str]] = []
        page_token = ""
        while True:
            url = f"https://generativelanguage.googleapis.com/v1beta/models?key={urllib.parse.quote(chiave)}&pageSize=100"
            if page_token:
                url += f"&pageToken={urllib.parse.quote(page_token)}"
            resp = requests.get(url, timeout=10)
            dati = resp.json()
            if resp.status_code != 200:
                msg = dati.get("error", {}).get("message", resp.text)
                return {
                    "models": FALLBACK_MODELLI_GEMINI,
                    "source": "fallback",
                    "error": msg,
                }

            for m in dati.get("models", []):
                metodi = m.get("supportedGenerationMethods") or []
                if "generateContent" not in metodi:
                    continue
                raw_name = m.get("name", "")
                model_id = raw_name.removeprefix("models/").strip()
                if not _modello_chat_valido(model_id):
                    continue
                display = (m.get("displayName") or model_id).strip()
                modelli.append({"id": model_id, "label": display})

            page_token = dati.get("nextPageToken") or ""
            if not page_token:
                break

        if not modelli:
            return {
                "models": FALLBACK_MODELLI_GEMINI,
                "source": "fallback",
                "error": "Nessun modello chat compatibile disponibile per questa chiave",
            }

        modelli.sort(
            key=lambda item: (0 if item["id"] == DEFAULT_GEMINI_MODEL else 1, item["id"]),
            reverse=False,
        )
        risultato = {"models": modelli, "source": "api", "error": None}
        _MODELLI_CACHE.update({"key": chiave, "ts": ora, "data": risultato})
        return risultato
    except Exception as e:
        return {
            "models": FALLBACK_MODELLI_GEMINI,
            "source": "fallback",
            "error": str(e),
        }


def _chiave_valida(val: str) -> bool:
    v = (val or "").strip()
    return bool(v and not v.startswith("INCOLLA_QUI"))


def ottieni_groq_api_key() -> str:
    """Restituisce la chiave API Groq salvata o il fallback da .env."""
    salvata = (ottieni_impostazioni().get("groq_api_key") or "").strip()
    return salvata or ENV_GROQ_API_KEY


def ottieni_openai_api_key() -> str:
    """Restituisce la chiave API OpenAI (ChatGPT) salvata o il fallback da .env."""
    salvata = (ottieni_impostazioni().get("openai_api_key") or "").strip()
    return salvata or ENV_OPENAI_API_KEY


def ottieni_anthropic_api_key() -> str:
    """Restituisce la chiave API Anthropic (Claude) salvata o il fallback da .env."""
    salvata = (ottieni_impostazioni().get("anthropic_api_key") or "").strip()
    return salvata or ENV_ANTHROPIC_API_KEY


_MULTI_MODELLI_CACHE: dict = {"sig": "", "ts": 0.0, "data": None}
_PROVIDER_LABELS = {
    "gemini": "Google Gemini",
    "groq": "Groq (Gratuito)",
    "openai": "ChatGPT (OpenAI)",
    "anthropic": "Claude (Anthropic)",
}


def _ottieni_modelli_groq(api_key: str) -> tuple[list[dict], str | None]:
    if not _chiave_valida(api_key):
        return [], "Chiave Groq non configurata"
    try:
        resp = requests.get(
            "https://api.groq.com/openai/v1/models",
            headers={"Authorization": f"Bearer {api_key}"},
            timeout=8,
        )
        dati = resp.json()
        if resp.status_code != 200:
            return [], dati.get("error", {}).get("message", resp.text)
        skip = (
            "whisper",
            "tts",
            "guard",
            "playai",
            "safeguard",
            "distil-whisper",
            "compound",
            "qwen3.6",
            "llama3-",
        )
        modelli = []
        for m in dati.get("data", []):
            mid = (m.get("id") or "").strip()
            if not mid or any(k in mid.lower() for k in skip):
                continue
            modelli.append(
                {
                    "uid": f"groq::{mid}",
                    "provider": "groq",
                    "provider_label": _PROVIDER_LABELS["groq"],
                    "id": mid,
                    "label": mid,
                }
            )
        modelli.sort(key=lambda x: x["id"])
        return modelli, None
    except Exception as e:
        return [], str(e)


def _ottieni_modelli_openai(api_key: str) -> tuple[list[dict], str | None]:
    if not _chiave_valida(api_key):
        return [], "Chiave OpenAI non configurata"
    try:
        resp = requests.get(
            "https://api.openai.com/v1/models",
            headers={"Authorization": f"Bearer {api_key}"},
            timeout=8,
        )
        dati = resp.json()
        if resp.status_code != 200:
            return [], dati.get("error", {}).get("message", resp.text)
        skip = (
            "audio",
            "realtime",
            "transcribe",
            "tts",
            "image",
            "dall-e",
            "whisper",
            "embedding",
            "moderation",
            "sora",
            "search-api",
            "codex",
        )
        deprecated_prefixes = ("gpt-3.5", "gpt-4-", "gpt-4o", "gpt-4.1", "o1", "o3-mini", "o4-mini")
        modelli = []
        for m in dati.get("data", []):
            mid = (m.get("id") or "").strip()
            low = mid.lower()
            if not mid or any(k in low for k in skip):
                continue
            if low.startswith(deprecated_prefixes):
                continue
            if not low.startswith(("gpt-", "o3", "chatgpt-")):
                continue
            modelli.append(
                {
                    "uid": f"openai::{mid}",
                    "provider": "openai",
                    "provider_label": _PROVIDER_LABELS["openai"],
                    "id": mid,
                    "label": mid,
                }
            )
        modelli.sort(key=lambda x: x["id"])
        return modelli, None
    except Exception as e:
        return [], str(e)


_FALLBACK_MODELLI_CLAUDE = [
    {"id": "claude-sonnet-5-5", "label": "Claude Sonnet 5.5"},
    {"id": "claude-haiku-5-5", "label": "Claude Haiku 5.5"},
    {"id": "claude-opus-5-5", "label": "Claude Opus 5.5"},
    {"id": "claude-fable-5-2", "label": "Claude Fable 5.2"},
]


def _ottieni_modelli_anthropic(api_key: str) -> tuple[list[dict], str | None]:
    if not _chiave_valida(api_key):
        return [], "Chiave Anthropic non configurata"
    try:
        resp = requests.get(
            "https://api.anthropic.com/v1/models",
            headers={
                "x-api-key": api_key,
                "anthropic-version": "2023-06-01",
            },
            timeout=8,
        )
        dati = resp.json()
        if resp.status_code != 200:
            fb = [
                {
                    "uid": f"anthropic::{m['id']}",
                    "provider": "anthropic",
                    "provider_label": _PROVIDER_LABELS["anthropic"],
                    "id": m["id"],
                    "label": m["label"],
                }
                for m in _FALLBACK_MODELLI_CLAUDE
            ]
            return fb, dati.get("error", {}).get("message", resp.text)
        modelli = []
        deprecated_claude = ("claude-3-", "claude-sonnet-4", "claude-opus-4", "claude-haiku-4")
        for m in dati.get("data", []):
            mid = (m.get("id") or "").strip()
            if not mid or mid.lower().startswith(deprecated_claude):
                continue
            label = (m.get("display_name") or mid).strip()
            modelli.append(
                {
                    "uid": f"anthropic::{mid}",
                    "provider": "anthropic",
                    "provider_label": _PROVIDER_LABELS["anthropic"],
                    "id": mid,
                    "label": label,
                }
            )
        modelli.sort(key=lambda x: x["id"])
        return modelli, None
    except Exception as e:
        fb = [
            {
                "uid": f"anthropic::{m['id']}",
                "provider": "anthropic",
                "provider_label": _PROVIDER_LABELS["anthropic"],
                "id": m["id"],
                "label": m["label"],
            }
            for m in _FALLBACK_MODELLI_CLAUDE
        ]
        return fb, str(e)


def ottieni_tutti_modelli_ai(
    custom_keys: dict | None = None,
    force_refresh: bool = False,
) -> dict:
    """Raccoglie dinamicamente i modelli utilizzabili da Gemini, Groq, ChatGPT e Claude."""
    ck = custom_keys or {}
    g_key = (ck.get("gemini_api_key") if "gemini_api_key" in ck else None)
    if g_key is None:
        g_key = ottieni_gemini_api_key()
    gr_key = (ck.get("groq_api_key") if "groq_api_key" in ck else None)
    if gr_key is None:
        gr_key = ottieni_groq_api_key()
    oa_key = (ck.get("openai_api_key") if "openai_api_key" in ck else None)
    if oa_key is None:
        oa_key = ottieni_openai_api_key()
    an_key = (ck.get("anthropic_api_key") if "anthropic_api_key" in ck else None)
    if an_key is None:
        an_key = ottieni_anthropic_api_key()

    sig = f"{g_key}|{gr_key}|{oa_key}|{an_key}"
    ora = time.time()
    if (
        not force_refresh
        and _MULTI_MODELLI_CACHE["data"] is not None
        and _MULTI_MODELLI_CACHE["sig"] == sig
        and (ora - _MULTI_MODELLI_CACHE["ts"]) < 180
    ):
        return _MULTI_MODELLI_CACHE["data"]

    tutti: list[dict] = []
    providers_status: dict[str, dict] = {}

    # 1. Google Gemini
    if _chiave_valida(g_key):
        gem_res = ottieni_modelli_gemini(api_key=g_key, force_refresh=force_refresh)
        gem_models = [
            {
                "uid": f"gemini::{m['id']}",
                "provider": "gemini",
                "provider_label": _PROVIDER_LABELS["gemini"],
                "id": m["id"],
                "label": m["label"],
            }
            for m in gem_res.get("models", [])
        ]
        tutti.extend(gem_models)
        providers_status["gemini"] = {
            "configured": True,
            "source": gem_res.get("source"),
            "count": len(gem_models),
            "error": gem_res.get("error"),
        }
    else:
        providers_status["gemini"] = {"configured": False, "count": 0, "error": "Chiave non configurata"}

    # 2. Groq
    if _chiave_valida(gr_key):
        gr_models, gr_err = _ottieni_modelli_groq(gr_key)
        tutti.extend(gr_models)
        providers_status["groq"] = {
            "configured": True,
            "source": "api" if not gr_err else "error",
            "count": len(gr_models),
            "error": gr_err,
        }
    else:
        providers_status["groq"] = {"configured": False, "count": 0, "error": "Chiave non configurata"}

    # 3. ChatGPT (OpenAI)
    if _chiave_valida(oa_key):
        oa_models, oa_err = _ottieni_modelli_openai(oa_key)
        tutti.extend(oa_models)
        providers_status["openai"] = {
            "configured": True,
            "source": "api" if not oa_err else "error",
            "count": len(oa_models),
            "error": oa_err,
        }
    else:
        providers_status["openai"] = {"configured": False, "count": 0, "error": "Chiave non configurata"}

    # 4. Claude (Anthropic)
    if _chiave_valida(an_key):
        an_models, an_err = _ottieni_modelli_anthropic(an_key)
        tutti.extend(an_models)
        providers_status["anthropic"] = {
            "configured": True,
            "source": "api" if not an_err else "fallback",
            "count": len(an_models),
            "error": an_err,
        }
    else:
        providers_status["anthropic"] = {"configured": False, "count": 0, "error": "Chiave non configurata"}

    # Se nessun provider ha modelli disponibili, mostra la lista fallback Gemini
    source = "api"
    if not tutti:
        source = "fallback"
        tutti = [
            {
                "uid": f"gemini::{m['id']}",
                "provider": "gemini",
                "provider_label": _PROVIDER_LABELS["gemini"],
                "id": m["id"],
                "label": m["label"],
            }
            for m in FALLBACK_MODELLI_GEMINI
        ]

    risultato = {
        "models": tutti,
        "providers_status": providers_status,
        "source": source,
    }
    _MULTI_MODELLI_CACHE.update({"sig": sig, "ts": ora, "data": risultato})
    return risultato


def ottieni_modello_ai_attivo() -> tuple[str, str]:
    """Restituisce (provider, model_id) attivo da memoria_atlas.json, con validazione e fallback."""
    imp = ottieni_impostazioni()
    provider = (imp.get("ai_provider") or "gemini").strip().lower()
    if provider not in _PROVIDER_LABELS:
        provider = "gemini"
    modello = (imp.get("ai_model") or "").strip()
    if not modello and provider == "gemini":
        modello = (imp.get("gemini_model") or "").strip()

    tutti = ottieni_tutti_modelli_ai().get("models") or []
    uid_atteso = f"{provider}::{modello}" if modello else ""
    if uid_atteso and any(m["uid"] == uid_atteso for m in tutti):
        return provider, modello

    # Se il provider scelto ha modelli disponibili, prendi il primo
    for m in tutti:
        if m["provider"] == provider:
            return m["provider"], m["id"]

    # Altrimenti fallback su gemini-flash-latest o primo modello disponibile
    for m in tutti:
        if m["uid"] == f"gemini::{DEFAULT_GEMINI_MODEL}":
            return "gemini", DEFAULT_GEMINI_MODEL
    if tutti:
        return tutti[0]["provider"], tutti[0]["id"]
    return "gemini", DEFAULT_GEMINI_MODEL


def ottieni_gemini_model() -> str:
    """Legge gemini_model da memoria_atlas.json; se valido lo usa, altrimenti fallback su gemini-flash-latest."""
    salvato = (ottieni_impostazioni().get("gemini_model") or "").strip()
    if not salvato or not _modello_chat_valido(salvato):
        return DEFAULT_GEMINI_MODEL
    modelli_disponibili = ottieni_modelli_gemini().get("models") or []
    id_validi = {m["id"] for m in modelli_disponibili}
    if salvato in id_validi:
        return salvato
    return DEFAULT_GEMINI_MODEL


def ottieni_nome_utente() -> str:
    """Priorità: utente loggato nel SO -> nome_utente salvato in memoria_atlas.json -> '' (da chiedere)."""
    nome_sistema = ottieni_nome_utente_sistema()
    if nome_sistema:
        return nome_sistema
    salvato = (ottieni_impostazioni().get("nome_utente") or "").strip()
    if salvato:
        return salvato
    return ""


def valida_nodo_meteo(meteo_raw) -> dict | None:
    """Verifica che il nodo 'meteo' di memoria_atlas.json abbia chiavi e valori validi."""
    if not isinstance(meteo_raw, dict):
        return None
    modo = str(meteo_raw.get("modo") or "").strip().lower()
    if modo not in ("auto", "manuale"):
        return None

    citta = str(meteo_raw.get("citta") or "").strip()
    nome = str(meteo_raw.get("nome") or "").strip()
    lat = meteo_raw.get("lat")
    lon = meteo_raw.get("lon")

    lat_val = None
    lon_val = None
    if lat is not None and lon is not None and not isinstance(lat, bool) and not isinstance(lon, bool):
        try:
            lat_val = float(lat)
            lon_val = float(lon)
        except (TypeError, ValueError):
            lat_val = None
            lon_val = None

    if modo == "manuale" and not citta and (lat_val is None or lon_val is None):
        return None

    return {
        "modo": modo,
        "citta": citta,
        "lat": lat_val,
        "lon": lon_val,
        "nome": nome,
    }


def ottieni_citta_default() -> str:
    """Restituisce la città dal nodo 'meteo' di memoria_atlas.json o il fallback Palermo."""
    meteo_valido = valida_nodo_meteo(ottieni_impostazioni().get("meteo"))
    if meteo_valido and meteo_valido["modo"] == "manuale":
        return meteo_valido["nome"] or meteo_valido["citta"] or DEFAULT_CITTA_METEO
    return DEFAULT_CITTA_METEO


def ottieni_impostazioni_complete() -> dict:
    """Restituisce impostazioni salvate più i valori effettivi risolti e i fallback .env."""
    imp = dict(ottieni_impostazioni())
    meteo_valido = valida_nodo_meteo(imp.get("meteo"))
    active_provider, active_model = ottieni_modello_ai_attivo()
    imp["resolved"] = {
        "nome_utente": ottieni_nome_utente(),
        "nome_sistema": ottieni_nome_utente_sistema(),
        "nome_richiesto": not bool(ottieni_nome_utente()),
        "ai_provider": active_provider,
        "ai_model": active_model,
        "ai_uid": f"{active_provider}::{active_model}",
        "gemini_model": active_model if active_provider == "gemini" else ottieni_gemini_model(),
        "citta_default": ottieni_citta_default(),
        "meteo_valido": meteo_valido is not None,
        "has_api_key": any(
            (
                _chiave_valida(ottieni_gemini_api_key()),
                _chiave_valida(ottieni_groq_api_key()),
                _chiave_valida(ottieni_openai_api_key()),
                _chiave_valida(ottieni_anthropic_api_key()),
            )
        ),
        "providers": {
            "gemini": _chiave_valida(ottieni_gemini_api_key()),
            "groq": _chiave_valida(ottieni_groq_api_key()),
            "openai": _chiave_valida(ottieni_openai_api_key()),
            "anthropic": _chiave_valida(ottieni_anthropic_api_key()),
        },
    }
    imp["env_fallback"] = {
        "has_env_api_key": _chiave_valida(ENV_GEMINI_API_KEY),
        "has_env_groq_key": _chiave_valida(ENV_GROQ_API_KEY),
        "has_env_openai_key": _chiave_valida(ENV_OPENAI_API_KEY),
        "has_env_anthropic_key": _chiave_valida(ENV_ANTHROPIC_API_KEY),
    }
    return imp


def aggiorna_impostazioni(nuove: dict) -> dict:
    """Aggiorna e salva su disco le impostazioni dell'utente."""
    memoria = carica_memoria()
    imp = memoria["impostazioni"]
    if "voce" in nuove and nuove["voce"]:
        imp["voce"] = str(nuove["voce"]).strip()
        memoria["voce"] = imp["voce"]
    if "voce_attiva" in nuove:
        imp["voce_attiva"] = bool(nuove["voce_attiva"])
    if "ragionamento_rapido" in nuove:
        imp["ragionamento_rapido"] = bool(nuove["ragionamento_rapido"])
    if "modo_tema" in nuove and nuove["modo_tema"]:
        imp["modo_tema"] = str(nuove["modo_tema"]).strip()
    if "layout" in nuove and nuove["layout"]:
        imp["layout"] = str(nuove["layout"]).strip()
    if "colore" in nuove and nuove["colore"]:
        imp["colore"] = str(nuove["colore"]).strip()
    if "font" in nuove and nuove["font"]:
        imp["font"] = str(nuove["font"]).strip()
    for campo in (
        "ai_provider",
        "ai_model",
        "gemini_api_key",
        "gemini_model",
        "groq_api_key",
        "openai_api_key",
        "anthropic_api_key",
        "nome_utente",
        "citta_default",
    ):
        if campo in nuove and nuove[campo] is not None:
            imp[campo] = str(nuove[campo]).strip()
    if "ai_model" in nuove and imp.get("ai_provider", "gemini") == "gemini":
        imp["gemini_model"] = imp["ai_model"]
    elif "gemini_model" in nuove and "ai_model" not in nuove:
        imp["ai_provider"] = "gemini"
        imp["ai_model"] = imp["gemini_model"]
    if "meteo" in nuove and isinstance(nuove["meteo"], dict):
        m = imp["meteo"]
        for k in ("modo", "citta", "lat", "lon", "nome"):
            if k in nuove["meteo"]:
                m[k] = nuove["meteo"][k]
    if any(k in nuove for k in ("gemini_api_key", "groq_api_key", "openai_api_key", "anthropic_api_key")):
        _MODELLI_CACHE["ts"] = 0.0
        _MULTI_MODELLI_CACHE["ts"] = 0.0
    salva_memoria(memoria)
    sincronizza_variabili_modulo()
    return imp


def sincronizza_variabili_modulo() -> None:
    """Mantiene allineate le variabili di modulo con memoria_atlas.json / fallback .env."""
    global GEMINI_API_KEY, GEMINI_MODEL, NOME_UTENTE, CITTA_DEFAULT
    GEMINI_API_KEY = ottieni_gemini_api_key()
    GEMINI_MODEL = ottieni_gemini_model()
    NOME_UTENTE = ottieni_nome_utente()
    CITTA_DEFAULT = ottieni_citta_default()


def salva_memoria(memoria: dict) -> None:
    """Salva la memoria persistente su disco."""
    with open(FILE_MEMORIA, "w", encoding="utf-8") as f:
        json.dump(memoria, f, ensure_ascii=False, indent=2)


def aggiungi_fatto(testo: str) -> dict:
    """Salva un nuovo fatto/appunto nella memoria a lungo termine."""
    memoria = carica_memoria()
    nuovo_id = max((f.get("id", 0) for f in memoria["fatti"]), default=0) + 1
    voce = {
        "id": nuovo_id,
        "data": datetime.datetime.now().strftime("%d/%m/%Y %H:%M"),
        "testo": testo.strip(),
    }
    memoria["fatti"].append(voce)
    salva_memoria(memoria)
    return voce


def elimina_fatto(fatto_id: int) -> bool:
    """Elimina un fatto dalla memoria dato il suo ID."""
    memoria = carica_memoria()
    prima = len(memoria["fatti"])
    memoria["fatti"] = [f for f in memoria["fatti"] if f.get("id") != fatto_id]
    if len(memoria["fatti"]) < prima:
        salva_memoria(memoria)
        return True
    return False


def cancella_conversazione() -> None:
    """Pulisce la cronologia chat mantenendo i fatti a lungo termine."""
    memoria = carica_memoria()
    memoria["conversazione"] = []
    memoria["chat_attiva_id"] = None
    salva_memoria(memoria)


def tronca_conversazione(keep_count: int) -> list[dict]:
    """Mantiene solo i primi `keep_count` messaggi della conversazione corrente."""
    memoria = carica_memoria()
    n = max(0, int(keep_count))
    memoria["conversazione"] = list((memoria.get("conversazione") or [])[:n])
    salva_memoria(memoria)
    return memoria["conversazione"]


def biforca_chat(keep_count: int) -> list[dict]:
    """Salva la chat corrente e ne avvia una nuova mantenendo i messaggi fino a `keep_count`."""
    memoria = carica_memoria()
    conv = list(memoria.get("conversazione") or [])
    _salva_chat_corrente_in_memoria(memoria)
    n = max(0, int(keep_count))
    memoria["conversazione"] = conv[:n]
    memoria["chat_attiva_id"] = None
    salva_memoria(memoria)
    return memoria["conversazione"]


def _titolo_fallback(messaggi: list[dict]) -> str:
    """Genera un titolo sintetico locale dal primo messaggio utente."""
    for msg in messaggi:
        if msg.get("role") == "user" and (msg.get("text") or "").strip():
            testo = " ".join(msg["text"].split())
            if len(testo) <= 45:
                return testo
            taglio = testo[:45].rsplit(" ", 1)[0].strip()
            return f"{taglio or testo[:45]}..."
    return "Nuova conversazione"


def genera_titolo_chat(messaggi: list[dict]) -> str:
    """Genera automaticamente un titolo sintetico in base al contenuto della chat."""
    if not messaggi:
        return "Nuova conversazione"
    api_key = ottieni_gemini_api_key()
    if not api_key or "INCOLLA_QUI" in api_key:
        return _titolo_fallback(messaggi)

    estratto = "\n".join(
        f"{'Utente' if m.get('role') == 'user' else 'ATLAS'}: {' '.join((m.get('text') or '').split())[:220]}"
        for m in messaggi[:6]
        if (m.get("text") or "").strip()
    )
    if not estratto:
        return "Nuova conversazione"

    istruzione = (
        "Genera un titolo sintetico in italiano (massimo 5-6 parole, senza virgolette, "
        "senza punto finale e senza emoji) che riassuma l'argomento principale della conversazione."
    )
    try:
        titolo = _chiama_gemini(
            istruzione,
            [{"role": "user", "parts": [{"text": estratto}]}],
        )
        titolo = " ".join(titolo.splitlines()).strip(" \"'«»“”.,:;!?-")
        if not titolo:
            return _titolo_fallback(messaggi)
        return titolo[:60]
    except Exception:
        return _titolo_fallback(messaggi)


def _salva_chat_corrente_in_memoria(memoria: dict) -> dict | None:
    """Salva o aggiorna la conversazione corrente in chat_salvate, se non è vuota."""
    conversazione = memoria.get("conversazione") or []
    if not conversazione:
        return None

    ora_str = datetime.datetime.now().strftime("%Y-%m-%d %H:%M")
    attiva_id = memoria.get("chat_attiva_id")
    messaggi_copia = list(conversazione)
    salvate = memoria.setdefault("chat_salvate", [])

    if attiva_id:
        for item in salvate:
            if item.get("id") == attiva_id:
                item["messaggi"] = messaggi_copia
                item["aggiornata_il"] = ora_str
                if not item.get("titolo"):
                    item["titolo"] = genera_titolo_chat(messaggi_copia)
                return item

    nuova = {
        "id": uuid.uuid4().hex[:12],
        "titolo": genera_titolo_chat(messaggi_copia),
        "creata_il": ora_str,
        "aggiornata_il": ora_str,
        "messaggi": messaggi_copia,
    }
    salvate.insert(0, nuova)
    return nuova


def _riassunto_chat(chat: dict) -> dict:
    return {
        "id": chat["id"],
        "titolo": chat.get("titolo") or "Conversazione",
        "creata_il": chat.get("creata_il", ""),
        "aggiornata_il": chat.get("aggiornata_il", ""),
        "count": len(chat.get("messaggi") or []),
    }


def salva_e_nuova_chat() -> dict | None:
    """Salva la chat corrente (se contiene messaggi) e avvia una nuova chat vuota."""
    memoria = carica_memoria()
    salvata = _salva_chat_corrente_in_memoria(memoria)
    if salvata is None and not memoria.get("conversazione") and memoria.get("chat_attiva_id") is None:
        return None
    memoria["conversazione"] = []
    memoria["chat_attiva_id"] = None
    salva_memoria(memoria)
    return _riassunto_chat(salvata) if salvata else None


def ottieni_chat_salvate() -> dict:
    """Restituisce l'elenco delle chat salvate ordinate dalla più recente."""
    memoria = carica_memoria()
    chats = sorted(
        memoria.get("chat_salvate") or [],
        key=lambda c: c.get("aggiornata_il", ""),
        reverse=True,
    )
    return {
        "chats": [_riassunto_chat(c) for c in chats],
        "active_id": memoria.get("chat_attiva_id"),
    }


def apri_chat_salvata(chat_id: str) -> dict | None:
    """Salva la chat corrente e apre la chat salvata selezionata."""
    memoria = carica_memoria()
    salvate = memoria.get("chat_salvate") or []
    target = next((c for c in salvate if c.get("id") == chat_id), None)
    if not target:
        return None

    if memoria.get("chat_attiva_id") != chat_id:
        _salva_chat_corrente_in_memoria(memoria)
        memoria["conversazione"] = list(target.get("messaggi") or [])
        memoria["chat_attiva_id"] = target["id"]
        salva_memoria(memoria)

    return target


def elimina_chat_salvata(chat_id: str) -> bool:
    """Elimina una chat salvata dato il suo ID."""
    memoria = carica_memoria()
    salvate = memoria.get("chat_salvate") or []
    prima = len(salvate)
    memoria["chat_salvate"] = [c for c in salvate if c.get("id") != chat_id]
    if len(memoria["chat_salvate"]) < prima:
        if memoria.get("chat_attiva_id") == chat_id:
            memoria["chat_attiva_id"] = None
        salva_memoria(memoria)
        return True
    return False


def cerca_online(query: str, max_results: int = 4) -> list[dict[str, str]]:
    """Esegue una ricerca web gratuita su DuckDuckGo (con fallback Wikipedia)."""
    risultati: list[dict[str, str]] = []
    headers = {
        "User-Agent": (
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) "
            "AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36"
        )
    }
    try:
        resp = requests.post(
            "https://html.duckduckgo.com/html/",
            data={"q": query, "kl": "it-it"},
            headers=headers,
            timeout=10,
        )
        if resp.status_code == 200:
            parser = _DuckDuckGoParser()
            parser.feed(resp.text)
            risultati = parser.results[:max_results]
    except Exception:
        pass

    if not risultati:
        # Fallback gratuito: Wikipedia Italia API
        try:
            wiki_url = f"https://it.wikipedia.org/api/rest_v1/page/summary/{urllib.parse.quote(query)}"
            r = requests.get(wiki_url, headers=headers, timeout=6)
            if r.status_code == 200:
                data = r.json()
                if data.get("extract"):
                    risultati.append(
                        {
                            "title": data.get("title", query),
                            "snippet": data["extract"][:400],
                            "url": data.get("content_urls", {}).get("desktop", {}).get("page", ""),
                        }
                    )
        except Exception:
            pass

    return risultati


def ottieni_stato_pc() -> dict:
    """Restituisce statistiche dettagliate del PC."""
    cpu = psutil.cpu_percent(interval=0.2)
    ram = psutil.virtual_memory()
    disk = psutil.disk_usage(os.path.abspath(os.sep))
    batteria = psutil.sensors_battery()
    return {
        "cpu": round(cpu, 1),
        "ram_percent": round(ram.percent, 1),
        "ram_used_gb": round(ram.used / (1024**3), 1),
        "ram_total_gb": round(ram.total / (1024**3), 1),
        "disk_percent": round(disk.percent, 1),
        "disk_used_gb": round(disk.used / (1024**3), 1),
        "disk_total_gb": round(disk.total / (1024**3), 1),
        "battery_percent": round(batteria.percent) if batteria else None,
        "battery_plugged": batteria.power_plugged if batteria else None,
        "uptime_seconds": int(time.time() - START_TIME),
    }


def suggerisci_localita(query: str) -> list[dict]:
    """Restituisce suggerimenti di località full-text tramite Open-Meteo Geocoding (gratuito, senza API key)."""
    q = query.strip()
    if len(q) < 2:
        return []
    try:
        url = (
            f"https://geocoding-api.open-meteo.com/v1/search"
            f"?name={urllib.parse.quote(q)}&count=6&language=it&format=json"
        )
        r = requests.get(url, timeout=5)
        if r.status_code == 200:
            risultati = r.json().get("results") or []
            return [
                {
                    "name": item.get("name", ""),
                    "admin1": item.get("admin1", ""),
                    "country": item.get("country", ""),
                    "lat": item.get("latitude"),
                    "lon": item.get("longitude"),
                }
                for item in risultati
                if item.get("name")
            ]
    except Exception:
        pass
    return []


_REVERSE_GEO_CACHE: dict[tuple[str, str], str] = {}


def _reverse_geocode_nome(lat: str, lon: str) -> str:
    """Risolve lat/lon nel nome reale della località (Nominatim + fallback BigDataCloud)."""
    try:
        key = (f"{float(lat):.3f}", f"{float(lon):.3f}")
    except Exception:
        key = (lat.strip(), lon.strip())
    if key in _REVERSE_GEO_CACHE:
        return _REVERSE_GEO_CACHE[key]

    nome = ""
    try:
        r = requests.get(
            "https://nominatim.openstreetmap.org/reverse",
            params={"format": "jsonv2", "lat": lat, "lon": lon, "accept-language": "it"},
            headers={"User-Agent": "ATLAS-Assistant/1.1"},
            timeout=4,
        )
        if r.status_code == 200:
            addr = r.json().get("address") or {}
            nome = (
                addr.get("village")
                or addr.get("hamlet")
                or addr.get("suburb")
                or addr.get("town")
                or addr.get("city")
                or addr.get("municipality")
                or ""
            ).strip()
    except Exception:
        pass

    if not nome:
        try:
            r = requests.get(
                "https://api.bigdatacloud.net/data/reverse-geocode-client",
                params={"latitude": lat, "longitude": lon, "localityLanguage": "it"},
                timeout=4,
            )
            if r.status_code == 200:
                d = r.json()
                nome = (d.get("locality") or d.get("city") or d.get("principalSubdivision") or "").strip()
        except Exception:
            pass

    if nome:
        _REVERSE_GEO_CACHE[key] = nome
    return nome


def _wmo_to_info(code) -> tuple[str, str]:
    """Converte il codice WMO di Open-Meteo in (descrizione_it, codice_wwo)."""
    try:
        c = int(code)
    except (TypeError, ValueError):
        return ("Variabile", "116")
    if c == 0:
        return ("Sereno", "113")
    if c == 1:
        return ("Prevalentemente sereno", "116")
    if c == 2:
        return ("Parzialmente nuvoloso", "116")
    if c == 3:
        return ("Nuvoloso", "122")
    if c in (45, 48):
        return ("Nebbia", "248")
    if c in (51, 53, 55, 56, 57):
        return ("Pioviggine", "266")
    if c in (61, 63, 65, 66, 67, 80, 81, 82):
        return ("Pioggia", "296")
    if c in (71, 73, 75, 77, 85, 86):
        return ("Neve", "332")
    if c >= 95:
        return ("Temporale", "200")
    return ("Variabile", "116")


def _geocode_citta_open_meteo(query: str) -> tuple[float, float, str] | None:
    """Risolve il nome di una città in (lat, lon, nome) tramite Open-Meteo Geocoding."""
    q = (query or "").strip()
    if not q:
        return None
    try:
        r = requests.get(
            "https://geocoding-api.open-meteo.com/v1/search",
            params={"name": q, "count": 1, "language": "it", "format": "json"},
            timeout=5,
        )
        if r.status_code == 200:
            risultati = r.json().get("results") or []
            if risultati:
                item = risultati[0]
                return (
                    float(item["latitude"]),
                    float(item["longitude"]),
                    str(item.get("name") or q).strip(),
                )
    except Exception:
        pass
    return None


def ottieni_meteo_dettagliato(
    citta: str | None = None,
    lat: str | None = None,
    lon: str | None = None,
    nome_label: str | None = None,
) -> dict:
    """Recupera meteo dettagliato gratuito da Open-Meteo usando GPS (lat/lon) o località configurata."""
    global ULTIMA_CITTA_GPS

    target_lat: float | None = None
    target_lon: float | None = None
    fallback_label = "Posizione GPS"

    if lat and lon:
        try:
            target_lat = float(str(lat).strip())
            target_lon = float(str(lon).strip())
        except ValueError:
            target_lat = None
            target_lon = None
        fallback_label = nome_label or "Posizione GPS"
    else:
        citta_default = ottieni_citta_default()
        meteo_salvato = valida_nodo_meteo(ottieni_impostazioni().get("meteo"))
        if not citta and meteo_salvato and meteo_salvato["modo"] == "manuale":
            if meteo_salvato["lat"] is not None and meteo_salvato["lon"] is not None:
                target_lat = float(meteo_salvato["lat"])
                target_lon = float(meteo_salvato["lon"])
                fallback_label = meteo_salvato["nome"] or meteo_salvato["citta"] or citta_default
            else:
                query_target = (meteo_salvato["citta"] or ULTIMA_CITTA_GPS or citta_default).strip()
                fallback_label = query_target
                geo = _geocode_citta_open_meteo(query_target)
                if geo:
                    target_lat, target_lon, fallback_label = geo
        else:
            query_target = (citta or ULTIMA_CITTA_GPS or citta_default).strip()
            fallback_label = query_target
            geo = _geocode_citta_open_meteo(query_target)
            if geo:
                target_lat, target_lon, fallback_label = geo

    if target_lat is not None and target_lon is not None:
        try:
            r = requests.get(
                "https://api.open-meteo.com/v1/forecast",
                params={
                    "latitude": target_lat,
                    "longitude": target_lon,
                    "current": "temperature_2m,apparent_temperature,relative_humidity_2m,wind_speed_10m,weather_code",
                    "daily": "weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,wind_speed_10m_max",
                    "timezone": "auto",
                    "forecast_days": 4,
                },
                timeout=8,
            )
            if r.status_code == 200:
                data = r.json()
                curr = data.get("current") or {}
                if nome_label:
                    nome_citta = nome_label
                elif lat and lon:
                    nome_citta = _reverse_geocode_nome(str(target_lat), str(target_lon)) or fallback_label
                else:
                    nome_citta = fallback_label

                if lat and lon and nome_citta:
                    ULTIMA_CITTA_GPS = nome_citta

                desc, wwo_code = _wmo_to_info(curr.get("weather_code"))
                daily = data.get("daily") or {}
                times = daily.get("time") or []
                t_min = daily.get("temperature_2m_min") or []
                t_max = daily.get("temperature_2m_max") or []
                d_codes = daily.get("weather_code") or []
                d_rain = daily.get("precipitation_probability_max") or []
                d_wind = daily.get("wind_speed_10m_max") or []

                previsioni = []
                for i, d_str in enumerate(times[:3]):
                    d_desc, d_wwo = _wmo_to_info(d_codes[i] if i < len(d_codes) else None)
                    previsioni.append({
                        "date": d_str,
                        "min_c": round(t_min[i]) if i < len(t_min) and t_min[i] is not None else "--",
                        "max_c": round(t_max[i]) if i < len(t_max) and t_max[i] is not None else "--",
                        "desc": d_desc,
                        "weather_code": d_wwo,
                        "rain_chance": round(d_rain[i]) if i < len(d_rain) and d_rain[i] is not None else 0,
                        "wind_kmph": round(d_wind[i]) if i < len(d_wind) and d_wind[i] is not None else "--",
                    })

                temp_val = curr.get("temperature_2m")
                feels_val = curr.get("apparent_temperature")
                hum_val = curr.get("relative_humidity_2m")
                wind_val = curr.get("wind_speed_10m")

                return {
                    "citta": nome_citta,
                    "temp_c": round(temp_val) if temp_val is not None else "--",
                    "feels_like_c": round(feels_val) if feels_val is not None else (round(temp_val) if temp_val is not None else "--"),
                    "humidity": round(hum_val) if hum_val is not None else "--",
                    "wind_kmph": round(wind_val) if wind_val is not None else "--",
                    "desc": desc,
                    "weather_code": wwo_code,
                    "gps": bool(lat and lon),
                    "forecast": previsioni,
                    "ok": True,
                }
        except Exception:
            pass

    # Se fallisce con GPS, riprova con la città predefinita
    if lat and lon:
        return ottieni_meteo_dettagliato(citta=ottieni_citta_default())

    return {
        "citta": fallback_label,
        "temp_c": "--",
        "feels_like_c": "--",
        "humidity": "--",
        "wind_kmph": "--",
        "desc": "Non disponibile",
        "gps": False,
        "forecast": [],
        "ok": False,
    }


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
    """Esegue un'azione locale richiesta da ATLAS."""
    parti = tag_azione.split(":", 2)
    tipo = parti[0].strip().upper()
    argomento = parti[1].strip() if len(parti) > 1 else ""
    if len(parti) == 3:
        argomento = f"{parti[1]}:{parti[2]}".strip()

    if tipo == "APRI_APP":
        return apri_applicazione(argomento)
    elif tipo == "APRI_URL":
        if argomento.startswith(("http://", "https://")):
            webbrowser.open(argomento)
            return f"Ho aperto il collegamento."
    elif tipo == "STATO_PC":
        st = ottieni_stato_pc()
        return f"CPU al {st['cpu']}%, RAM al {st['ram_percent']}% ({st['ram_used_gb']}/{st['ram_total_gb']} GB)."
    elif tipo == "METEO":
        m = ottieni_meteo_dettagliato(argomento or ottieni_citta_default())
        if m["ok"]:
            return f"A {m['citta']} ci sono {m['temp_c']}°C, {m['desc']}."
        return "Servizio meteo temporaneamente non raggiungibile."
    elif tipo == "MEMORIZZA" and argomento:
        aggiungi_fatto(argomento)
        return None
    elif tipo == "IMPOSTA_NOME" and argomento:
        aggiorna_impostazioni({"nome_utente": argomento.strip()})
        return None
    return None


def _chiama_openai_compatible(
    base_url: str,
    api_key: str,
    model_id: str,
    system_instruction: str,
    contents: list[dict],
    extra_headers: dict[str, str] | None = None,
    timeout: int = 25,
) -> str:
    """Connettore standard OpenAI-compatible per Groq e ChatGPT (OpenAI)."""
    messages = [{"role": "system", "content": system_instruction}]
    for item in contents:
        role = "assistant" if item.get("role") == "model" else "user"
        parts = item.get("parts") or []
        text = "\n".join(p.get("text", "") for p in parts if p.get("text"))
        if text:
            messages.append({"role": role, "content": text})

    headers = {"Content-Type": "application/json"}
    if api_key:
        headers["Authorization"] = f"Bearer {api_key}"
    if extra_headers:
        headers.update(extra_headers)

    url = f"{base_url.rstrip('/')}/chat/completions"
    risposta = _HTTP_SESSION.post(
        url,
        headers=headers,
        json={"model": model_id, "messages": messages},
        timeout=timeout,
    )
    dati = risposta.json()
    if risposta.status_code != 200:
        errore = dati.get("error", {}).get("message", risposta.text)
        raise RuntimeError(f"[{risposta.status_code}] {errore}")
    return dati["choices"][0]["message"]["content"].strip()


def ottieni_ragionamento_rapido() -> bool:
    """Restituisce True se è attiva la modalità rapida (thinkingBudget=0 per Gemini)."""
    return bool(ottieni_impostazioni().get("ragionamento_rapido", True))


_NO_THINKING_BUDGET_MODELS: set[str] = set()


def _chiama_gemini_modello(
    modello: str,
    api_key: str,
    system_instruction: str,
    contents: list[dict],
    fast_mode: bool = True,
) -> str:
    """Esegue una singola chiamata HTTP a Google Gemini (con thinkingBudget=0 in modalità rapida)."""
    url = f"https://generativelanguage.googleapis.com/v1beta/models/{modello}:generateContent?key={api_key}"
    payload: dict = {
        "system_instruction": {"parts": [{"text": system_instruction}]},
        "contents": contents,
    }
    use_fast = fast_mode and modello not in _NO_THINKING_BUDGET_MODELS
    if use_fast:
        payload["generationConfig"] = {"thinkingConfig": {"thinkingBudget": 0}}

    risposta = _HTTP_SESSION.post(url, json=payload, timeout=25)
    dati = risposta.json()
    if risposta.status_code != 200:
        errore = dati.get("error", {}).get("message", risposta.text)
        if use_fast and risposta.status_code == 400:
            _NO_THINKING_BUDGET_MODELS.add(modello)
            payload.pop("generationConfig", None)
            risposta = _HTTP_SESSION.post(url, json=payload, timeout=25)
            dati = risposta.json()
            if risposta.status_code == 200:
                return dati["candidates"][0]["content"]["parts"][0]["text"].strip()
            errore = dati.get("error", {}).get("message", risposta.text)
        raise RuntimeError(f"[{risposta.status_code}] {errore}")
    return dati["candidates"][0]["content"]["parts"][0]["text"].strip()


def _chiama_anthropic(
    api_key: str,
    model_id: str,
    system_instruction: str,
    contents: list[dict],
    timeout: int = 25,
) -> str:
    """Connettore nativo Anthropic Messages API per Claude."""
    messages = []
    for item in contents:
        role = "assistant" if item.get("role") == "model" else "user"
        parts = item.get("parts") or []
        text = "\n".join(p.get("text", "") for p in parts if p.get("text"))
        if text:
            messages.append({"role": role, "content": text})

    risposta = _HTTP_SESSION.post(
        "https://api.anthropic.com/v1/messages",
        headers={
            "x-api-key": api_key,
            "anthropic-version": "2023-06-01",
            "Content-Type": "application/json",
        },
        json={
            "model": model_id,
            "max_tokens": 2048,
            "system": system_instruction,
            "messages": messages,
        },
        timeout=timeout,
    )
    dati = risposta.json()
    if risposta.status_code != 200:
        errore = dati.get("error", {}).get("message", risposta.text)
        raise RuntimeError(f"[{risposta.status_code}] {errore}")
    blocks = dati.get("content") or []
    return "".join(b.get("text", "") for b in blocks if b.get("type") == "text").strip()


def _chiama_ai(system_instruction: str, contents: list[dict]) -> str:
    """Instrada la richiesta al provider/modello attivo con fallback lazy automatico."""
    provider, modello = ottieni_modello_ai_attivo()
    fast_mode = ottieni_ragionamento_rapido()
    g_key = ottieni_gemini_api_key()
    gr_key = ottieni_groq_api_key()
    oa_key = ottieni_openai_api_key()
    an_key = ottieni_anthropic_api_key()

    tentativi: list[tuple[str, str]] = [(provider, modello)]
    if provider == "gemini":
        for fb in ("gemini-flash-latest", "gemini-3.8-flash", "gemini-3.7-flash", "gemini-flash-lite-latest"):
            if ("gemini", fb) not in tentativi:
                tentativi.append(("gemini", fb))

    def _esegui_tentativo(prov: str, mod: str) -> str | None:
        if prov == "gemini":
            if not _chiave_valida(g_key):
                return None
            return _chiama_gemini_modello(mod, g_key, system_instruction, contents, fast_mode=fast_mode)
        if prov == "groq":
            if not _chiave_valida(gr_key):
                return None
            return _chiama_openai_compatible(
                "https://api.groq.com/openai/v1", gr_key, mod, system_instruction, contents
            )
        if prov == "openai":
            if not _chiave_valida(oa_key):
                return None
            return _chiama_openai_compatible(
                "https://api.openai.com/v1", oa_key, mod, system_instruction, contents
            )
        if prov == "anthropic":
            if not _chiave_valida(an_key):
                return None
            return _chiama_anthropic(an_key, mod, system_instruction, contents)
        return None

    ultimo_errore = "Nessun provider AI disponibile"
    for prov, mod in tentativi:
        try:
            res = _esegui_tentativo(prov, mod)
            if res is not None:
                return res
        except Exception as exc:
            ultimo_errore = str(exc)
            continue

    # Fallback cross-provider lazy: eseguito solo se i tentativi primari falliscono
    tutti_modelli = ottieni_tutti_modelli_ai().get("models") or []
    for m in tutti_modelli:
        pair = (m["provider"], m["id"])
        if m["provider"] != provider and pair not in tentativi:
            try:
                res = _esegui_tentativo(pair[0], pair[1])
                if res is not None:
                    return res
            except Exception as exc:
                ultimo_errore = str(exc)
            break

    raise RuntimeError(ultimo_errore)


def _stream_gemini_modello(
    modello: str,
    api_key: str,
    system_instruction: str,
    contents: list[dict],
    fast_mode: bool = True,
):
    """Stream SSE da Google Gemini (yield chunk di testo)."""
    url = f"https://generativelanguage.googleapis.com/v1beta/models/{modello}:streamGenerateContent?alt=sse&key={api_key}"
    payload: dict = {
        "system_instruction": {"parts": [{"text": system_instruction}]},
        "contents": contents,
    }
    use_fast = fast_mode and modello not in _NO_THINKING_BUDGET_MODELS
    if use_fast:
        payload["generationConfig"] = {"thinkingConfig": {"thinkingBudget": 0}}

    risposta = _HTTP_SESSION.post(url, json=payload, stream=True, timeout=30)
    if risposta.status_code != 200:
        try:
            errore = risposta.json().get("error", {}).get("message", risposta.text)
        except Exception:
            errore = risposta.text
        if use_fast and risposta.status_code == 400:
            _NO_THINKING_BUDGET_MODELS.add(modello)
            payload.pop("generationConfig", None)
            risposta = _HTTP_SESSION.post(url, json=payload, stream=True, timeout=30)
            if risposta.status_code != 200:
                try:
                    errore = risposta.json().get("error", {}).get("message", risposta.text)
                except Exception:
                    errore = risposta.text
                raise RuntimeError(f"[{risposta.status_code}] {errore}")
        else:
            raise RuntimeError(f"[{risposta.status_code}] {errore}")

    risposta.encoding = "utf-8"
    for raw_line in risposta.iter_lines(decode_unicode=True):
        if not raw_line or not raw_line.startswith("data:"):
            continue
        data_str = raw_line[5:].strip()
        if not data_str or data_str == "[DONE]":
            continue
        try:
            obj = json.loads(data_str)
            parts = obj.get("candidates", [{}])[0].get("content", {}).get("parts", [])
            for p in parts:
                txt = p.get("text")
                if txt:
                    yield txt
        except Exception:
            continue


def _stream_openai_compatible(
    base_url: str,
    api_key: str,
    model_id: str,
    system_instruction: str,
    contents: list[dict],
    timeout: int = 30,
):
    """Stream SSE da endpoint OpenAI-compatible (Groq, OpenAI)."""
    messages = [{"role": "system", "content": system_instruction}]
    for item in contents:
        role = "assistant" if item.get("role") == "model" else "user"
        parts = item.get("parts") or []
        text = "\n".join(p.get("text", "") for p in parts if p.get("text"))
        if text:
            messages.append({"role": role, "content": text})

    headers = {"Content-Type": "application/json"}
    if api_key:
        headers["Authorization"] = f"Bearer {api_key}"

    url = f"{base_url.rstrip('/')}/chat/completions"
    risposta = _HTTP_SESSION.post(
        url,
        headers=headers,
        json={"model": model_id, "messages": messages, "stream": True},
        stream=True,
        timeout=timeout,
    )
    if risposta.status_code != 200:
        try:
            errore = risposta.json().get("error", {}).get("message", risposta.text)
        except Exception:
            errore = risposta.text
        raise RuntimeError(f"[{risposta.status_code}] {errore}")

    risposta.encoding = "utf-8"
    for raw_line in risposta.iter_lines(decode_unicode=True):
        if not raw_line or not raw_line.startswith("data:"):
            continue
        data_str = raw_line[5:].strip()
        if not data_str or data_str == "[DONE]":
            continue
        try:
            obj = json.loads(data_str)
            delta = obj.get("choices", [{}])[0].get("delta", {}).get("content")
            if delta:
                yield delta
        except Exception:
            continue


def _stream_anthropic(
    api_key: str,
    model_id: str,
    system_instruction: str,
    contents: list[dict],
    timeout: int = 30,
):
    """Stream SSE da Anthropic Messages API."""
    messages = []
    for item in contents:
        role = "assistant" if item.get("role") == "model" else "user"
        parts = item.get("parts") or []
        text = "\n".join(p.get("text", "") for p in parts if p.get("text"))
        if text:
            messages.append({"role": role, "content": text})

    risposta = _HTTP_SESSION.post(
        "https://api.anthropic.com/v1/messages",
        headers={
            "x-api-key": api_key,
            "anthropic-version": "2023-06-01",
            "Content-Type": "application/json",
        },
        json={
            "model": model_id,
            "max_tokens": 2048,
            "system": system_instruction,
            "messages": messages,
            "stream": True,
        },
        stream=True,
        timeout=timeout,
    )
    if risposta.status_code != 200:
        try:
            errore = risposta.json().get("error", {}).get("message", risposta.text)
        except Exception:
            errore = risposta.text
        raise RuntimeError(f"[{risposta.status_code}] {errore}")

    risposta.encoding = "utf-8"
    for raw_line in risposta.iter_lines(decode_unicode=True):
        if not raw_line or not raw_line.startswith("data:"):
            continue
        data_str = raw_line[5:].strip()
        if not data_str:
            continue
        try:
            obj = json.loads(data_str)
            if obj.get("type") == "content_block_delta":
                txt = obj.get("delta", {}).get("text")
                if txt:
                    yield txt
        except Exception:
            continue


def _stream_ai(system_instruction: str, contents: list[dict]):
    """Instrada la richiesta in streaming con fallback lazy se il primario fallisce prima di emettere."""
    provider, modello = ottieni_modello_ai_attivo()
    fast_mode = ottieni_ragionamento_rapido()
    g_key = ottieni_gemini_api_key()
    gr_key = ottieni_groq_api_key()
    oa_key = ottieni_openai_api_key()
    an_key = ottieni_anthropic_api_key()

    tentativi: list[tuple[str, str]] = [(provider, modello)]
    if provider == "gemini":
        for fb in ("gemini-flash-latest", "gemini-3.8-flash", "gemini-3.7-flash", "gemini-flash-lite-latest"):
            if ("gemini", fb) not in tentativi:
                tentativi.append(("gemini", fb))

    def _apri_stream(prov: str, mod: str):
        if prov == "gemini" and _chiave_valida(g_key):
            return _stream_gemini_modello(mod, g_key, system_instruction, contents, fast_mode=fast_mode)
        if prov == "groq" and _chiave_valida(gr_key):
            return _stream_openai_compatible("https://api.groq.com/openai/v1", gr_key, mod, system_instruction, contents)
        if prov == "openai" and _chiave_valida(oa_key):
            return _stream_openai_compatible("https://api.openai.com/v1", oa_key, mod, system_instruction, contents)
        if prov == "anthropic" and _chiave_valida(an_key):
            return _stream_anthropic(an_key, mod, system_instruction, contents)
        return None

    ultimo_errore = "Nessun provider AI disponibile"
    for prov, mod in tentativi:
        emitted = False
        try:
            gen = _apri_stream(prov, mod)
            if gen is None:
                continue
            for chunk in gen:
                emitted = True
                yield chunk
            if emitted:
                return
        except Exception as exc:
            ultimo_errore = str(exc)
            if emitted:
                raise
            continue

    tutti_modelli = ottieni_tutti_modelli_ai().get("models") or []
    for m in tutti_modelli:
        pair = (m["provider"], m["id"])
        if m["provider"] != provider and pair not in tentativi:
            emitted = False
            try:
                gen = _apri_stream(pair[0], pair[1])
                if gen is None:
                    continue
                for chunk in gen:
                    emitted = True
                    yield chunk
                if emitted:
                    return
            except Exception as exc:
                ultimo_errore = str(exc)
                if emitted:
                    raise
            break

    raise RuntimeError(ultimo_errore)


def _chiama_gemini(system_instruction: str, contents: list[dict]) -> str:
    """Compatibilità retroattiva: delega al router multi-provider _chiama_ai."""
    return _chiama_ai(system_instruction, contents)


def _formatta_contesto_meteo(weather_context: dict | None) -> str:
    """Formatta i dati meteo GPS/manuali correnti per il system prompt di ATLAS."""
    if not isinstance(weather_context, dict) or not weather_context.get("ok"):
        return "Località GPS non disponibile al momento."
    if not (weather_context.get("gps") or weather_context.get("manual")):
        return "Località GPS non ancora rilevata."
    citta = weather_context.get("citta") or "Località attuale"
    origine = "GPS" if weather_context.get("gps") else "impostazione manuale"
    righe = [
        f"Località attuale ({origine}): {citta}.",
        f"Meteo attuale: {weather_context.get('temp_c', '--')}°C (percepita {weather_context.get('feels_like_c', '--')}°C), "
        f"{weather_context.get('desc', '--')}, umidità {weather_context.get('humidity', '--')}%, "
        f"vento {weather_context.get('wind_kmph', '--')} km/h.",
    ]
    forecast = weather_context.get("forecast") or []
    if forecast:
        prev = [
            f"{d.get('date', '')}: {d.get('desc', '--')} ({d.get('min_c', '--')}°/{d.get('max_c', '--')}°C, "
            f"pioggia {d.get('rain_chance', 0)}%, vento {d.get('wind_kmph', '--')} km/h)"
            for d in forecast[:3]
        ]
        righe.append("Previsioni prossimi giorni: " + "; ".join(prev))
    return "\n".join(righe)


def ragiona_e_rispondi(messaggio_utente: str, weather_context: dict | None = None) -> dict:
    """
    Cervello di ATLAS:
    1. Carica memoria a lungo termine e cronologia.
    2. Ragiona se serve una ricerca web ([RICERCA:...]) o un'azione ([AZIONE:...]).
    3. Se serve ricerca web, la esegue e formula la risposta finale con le fonti.
    4. Salva la conversazione in memoria.
    """
    nome_utente = ottieni_nome_utente()
    nome_per_prompt = nome_utente or "utente"
    has_provider = any(
        _chiave_valida(k)
        for k in (
            ottieni_gemini_api_key(),
            ottieni_groq_api_key(),
            ottieni_openai_api_key(),
            ottieni_anthropic_api_key(),
        )
    )
    if not has_provider:
        return {
            "risposta": (
                "Mi dispiace, non risulta configurata nessuna API Key (Gemini, Groq, OpenAI, Claude). Puoi inserirle in Chiavi (🔑) o nel file .env."
            ),
            "fonti": [],
            "azione": None,
        }

    memoria = carica_memoria()
    ora_attuale = datetime.datetime.now().strftime("%d/%m/%Y %H:%M")
    fatti_testo = (
        "\n".join(f"- {f['testo']}" for f in memoria["fatti"][-20:])
        if memoria["fatti"]
        else "Nessun fatto memorizzato al momento."
    )

    istruzione_nome = (
        f"L'utente si chiama '{nome_utente}'. Conosci il suo nome, ma NON pronunciare né scrivere mai il suo nome "
        f"nelle risposte (nemmeno nei saluti), a meno che non te lo chieda esplicitamente."
        if nome_utente
        else (
            "Non conosci ancora il nome dell'utente. Se l'utente si presenta o ti dice come chiamarlo, "
            "rispondi chiamandolo con quel nome e aggiungi alla fine della risposta: [AZIONE:IMPOSTA_NOME:NomeUtente]"
        )
    )

    contesto_meteo = _formatta_contesto_meteo(weather_context)

    istruzioni_sistema = (
        f"Sei ATLAS, un assistente personale AI elegante, brillante e preciso. "
        f"Parli sempre in italiano con tono chiaro, sicuro, leggermente ironico ma sempre utile. "
        f"{istruzione_nome} Data e ora attuali: {ora_attuale}.\n\n"
        f"POSIZIONE E METEO LOCALE:\n{contesto_meteo}\n\n"
        f"MEMORIA A LUNGO TERMINE (fatti e preferenze dell'utente):\n{fatti_testo}\n\n"
        f"REGOLE DI RAGIONAMENTO:\n"
        f"- Rispondi in modo chiaro e naturale (2-4 frasi per risposte vocali, senza markdown pesante come ** o #).\n"
        f"- Se l'utente chiede che tempo fa o le previsioni senza specificare una città: se in POSIZIONE E METEO LOCALE hai i dati della località attuale, usali direttamente per rispondere; se invece la località GPS non è disponibile, chiedi gentilmente di quale località desidera le previsioni.\n"
        f"- Se la domanda richiede altre informazioni aggiornate, notizie, meteo di una città diversa o dati reali dal web che non conosci con certezza, "
        f"rispondi SOLO con: [RICERCA:query ottimizzata per Google/DuckDuckGo]\n"
        f"- Se l'utente ti chiede di ricordare qualcosa di personale, preferenze o appunti, aggiungi alla fine: [AZIONE:MEMORIZZA:fatto sintetico]\n"
        f"- Se l'utente chiede di eseguire un comando sul PC, aggiungi alla fine uno di questi tag:\n"
        f"  [AZIONE:APRI_APP:nome] (notepad, calc, explorer, chrome, edge, paint)\n"
        f"  [AZIONE:APRI_URL:https://...]\n"
        f"  [AZIONE:STATO_PC]\n"
        f"  [AZIONE:METEO:citta]\n"
    )

    contents = [
        {"role": msg["role"], "parts": [{"text": msg["text"]}]}
        for msg in memoria["conversazione"][-14:]
    ]
    contents.append({"role": "user", "parts": [{"text": messaggio_utente}]})

    fonti: list[dict[str, str]] = []
    azione_eseguita: str | None = None

    try:
        prima_risposta = _chiama_gemini(istruzioni_sistema, contents)

        # Fase di ragionamento: verifica se ATLAS vuole cercare online
        match_ricerca = re.search(r"\[RICERCA:([^\]]+)\]", prima_risposta)
        if match_ricerca:
            query = match_ricerca.group(1).strip()
            risultati_web = cerca_online(query)
            fonti = [{"title": r["title"], "url": r["url"]} for r in risultati_web if r.get("url")]

            contesto_web = (
                "\n".join(
                    f"- {r['title']}: {r['snippet']} (Fonte: {r['url']})"
                    for r in risultati_web
                )
                if risultati_web
                else "Nessun risultato trovato online."
            )

            contents.append({"role": "model", "parts": [{"text": prima_risposta}]})
            contents.append(
                {
                    "role": "user",
                    "parts": [
                        {
                            "text": (
                                f"Ecco i risultati della ricerca online per '{query}':\n{contesto_web}\n\n"
                                f"Ora rispondi all'utente sintetizzando questi dati in stile ATLAS, "
                                f"senza usare il tag [RICERCA:...]."
                            )
                        }
                    ],
                }
            )
            risposta_finale = _chiama_gemini(istruzioni_sistema, contents)
        else:
            risposta_finale = prima_risposta

        # Esecuzione eventuali azioni sul PC o salvataggio memoria
        match_azione = re.search(r"\[AZIONE:([^\]]+)\]", risposta_finale)
        testo_pulito = re.sub(r"\[AZIONE:[^\]]+\]", "", risposta_finale).strip()
        testo_pulito = re.sub(r"\[RICERCA:[^\]]+\]", "", testo_pulito).strip()

        if match_azione:
            azione_eseguita = match_azione.group(1)
            esito = esegui_azione(azione_eseguita)
            if esito:
                testo_pulito = f"{testo_pulito} {esito}".strip()

        # Aggiorna la memoria della conversazione
        memoria = carica_memoria()
        ora_msg = datetime.datetime.now().strftime("%H:%M")
        memoria["conversazione"].append({"role": "user", "text": messaggio_utente, "time": ora_msg})
        memoria["conversazione"].append({"role": "model", "text": testo_pulito, "time": ora_msg})
        memoria["conversazione"] = memoria["conversazione"][-60:]
        salva_memoria(memoria)

        return {
            "risposta": testo_pulito,
            "fonti": fonti,
            "azione": azione_eseguita,
            "nome_utente": ottieni_nome_utente(),
        }
    except Exception as e:
        return {
            "risposta": f"Mi dispiace, si è verificato un errore nei sistemi: {e}",
            "fonti": [],
            "azione": None,
        }


def _safe_visible_len(buf: str, check_ricerca: bool = True) -> int:
    """Restituisce l'indice fino a cui è sicuro mostrare il testo senza esporre tag [RICERCA:...] o [AZIONE:...]."""
    stripped = buf.lstrip()
    if check_ricerca:
        up = stripped.upper()
        if len(up) < 10 and "[RICERCA:".startswith(up):
            return 0
        if up.startswith("[RICERCA:"):
            return 0
    idx = buf.rfind("[")
    if idx != -1 and "]" not in buf[idx:]:
        tail = buf[idx:].upper()
        if (
            "[AZIONE:".startswith(tail)
            or tail.startswith("[AZIONE:")
            or "[RICERCA:".startswith(tail)
            or tail.startswith("[RICERCA:")
        ):
            return idx
    return len(buf)


def ragiona_e_rispondi_stream(messaggio_utente: str, weather_context: dict | None = None):
    """Generatore SSE per risposte in tempo reale con supporto a ricerca web e azioni."""
    has_provider = any(
        _chiave_valida(k)
        for k in (
            ottieni_gemini_api_key(),
            ottieni_groq_api_key(),
            ottieni_openai_api_key(),
            ottieni_anthropic_api_key(),
        )
    )
    if not has_provider:
        yield {
            "type": "done",
            "risposta": "Mi dispiace, non risulta configurata nessuna API Key (Gemini, Groq, OpenAI, Claude). Puoi inserirle in Chiavi (🔑) o nel file .env.",
            "fonti": [],
            "azione": None,
            "nome_utente": ottieni_nome_utente(),
        }
        return

    memoria = carica_memoria()
    nome_utente = ottieni_nome_utente()
    ora_attuale = datetime.datetime.now().strftime("%d/%m/%Y %H:%M")
    fatti_testo = (
        "\n".join(f"- {f['testo']}" for f in memoria["fatti"][-20:])
        if memoria["fatti"]
        else "Nessun fatto memorizzato al momento."
    )
    istruzione_nome = (
        f"L'utente si chiama '{nome_utente}'. Conosci il suo nome, ma NON pronunciarlo né scrivere mai il suo nome "
        f"nelle risposte (nemmeno nei saluti), a meno che non te lo chieda esplicitamente."
        if nome_utente
        else (
            "Non conosci ancora il nome dell'utente. Se l'utente si presenta o dice come chiamarlo, "
            "rispondi chiamandolo con quel nome e aggiungi alla fine della risposta: [AZIONE:IMPOSTA_NOME:NomeUtente]"
        )
    )
    contesto_meteo = _formatta_contesto_meteo(weather_context)
    istruzioni_sistema = (
        f"Sei ATLAS, un assistente personale AI elegante, brillante e preciso. "
        f"Parli sempre in italiano con tono chiaro, sicuro, leggermente ironico ma sempre utile. "
        f"{istruzione_nome} Data e ora attuali: {ora_attuale}.\n\n"
        f"POSIZIONE E METEO LOCALE:\n{contesto_meteo}\n\n"
        f"MEMORIA A LUNGO TERMINE (fatti e preferenze dell'utente):\n{fatti_testo}\n\n"
        f"REGOLE DI RAGIONAMENTO:\n"
        f"- Rispondi in modo chiaro e naturale (2-4 frasi per risposte vocali, senza markdown pesante come ** o #).\n"
        f"- Se l'utente chiede che tempo fa o le previsioni senza specificare una città: se in POSIZIONE E METEO LOCALE hai i dati della località attuale, usali direttamente per rispondere; se invece la località GPS non è disponibile, chiedi gentilmente di quale località desidera le previsioni.\n"
        f"- Se la domanda richiede altre informazioni aggiornate, notizie, meteo di una città diversa o dati reali dal web che non conosci con certezza, "
        f"rispondi SOLO con: [RICERCA:query ottimizzata per Google/DuckDuckGo]\n"
        f"- Se l'utente ti chiede di ricordare qualcosa di personale, preferenze o appunti, aggiungi alla fine: [AZIONE:MEMORIZZA:fatto sintetico]\n"
        f"- Se l'utente chiede di eseguire un comando sul PC, aggiungi alla fine uno di questi tag:\n"
        f"  [AZIONE:APRI_APP:nome] (notepad, calc, explorer, chrome, edge, paint)\n"
        f"  [AZIONE:APRI_URL:https://...]\n"
        f"  [AZIONE:STATO_PC]\n"
        f"  [AZIONE:METEO:citta]\n"
    )
    contents = [
        {"role": msg["role"], "parts": [{"text": msg["text"]}]}
        for msg in memoria["conversazione"][-14:]
    ]
    contents.append({"role": "user", "parts": [{"text": messaggio_utente}]})

    fonti: list[dict[str, str]] = []
    azione_eseguita: str | None = None

    try:
        raw_buf = ""
        emitted_len = 0
        is_search = False

        for chunk in _stream_ai(istruzioni_sistema, contents):
            raw_buf += chunk
            if not is_search and raw_buf.lstrip().upper().startswith("[RICERCA:"):
                is_search = True
            if is_search:
                continue
            clean_now = re.sub(r"\[AZIONE:[^\]]*\]", "", raw_buf)
            safe_end = _safe_visible_len(clean_now, check_ricerca=True)
            if safe_end > emitted_len:
                delta = clean_now[emitted_len:safe_end]
                emitted_len = safe_end
                if delta:
                    yield {"type": "delta", "text": delta}

        match_ricerca = re.search(r"\[RICERCA:([^\]]+)\]", raw_buf)
        if match_ricerca:
            query = match_ricerca.group(1).strip()
            yield {"type": "status", "text": "Ricerca sul web in corso..."}
            risultati_web = cerca_online(query)
            fonti = [{"title": r["title"], "url": r["url"]} for r in risultati_web if r.get("url")]
            contesto_web = (
                "\n".join(
                    f"- {r['title']}: {r['snippet']} (Fonte: {r['url']})"
                    for r in risultati_web
                )
                if risultati_web
                else "Nessun risultato trovato online."
            )
            contents.append({"role": "model", "parts": [{"text": raw_buf}]})
            contents.append({
                "role": "user",
                "parts": [{
                    "text": (
                        f"Ecco i risultati della ricerca online per '{query}':\n{contesto_web}\n\n"
                        f"Ora rispondi all'utente sintetizzando questi dati in stile ATLAS, "
                        f"senza usare il tag [RICERCA:...]."
                    )
                }],
            })
            raw_buf = ""
            emitted_len = 0
            yield {"type": "status", "text": "Sintesi della risposta..."}
            for chunk in _stream_ai(istruzioni_sistema, contents):
                raw_buf += chunk
                clean_now = re.sub(r"\[AZIONE:[^\]]*\]", "", raw_buf)
                clean_now = re.sub(r"\[RICERCA:[^\]]*\]", "", clean_now)
                safe_end = _safe_visible_len(clean_now, check_ricerca=False)
                if safe_end > emitted_len:
                    delta = clean_now[emitted_len:safe_end]
                    emitted_len = safe_end
                    if delta:
                        yield {"type": "delta", "text": delta}

        match_azione = re.search(r"\[AZIONE:([^\]]+)\]", raw_buf)
        testo_pulito = re.sub(r"\[AZIONE:[^\]]+\]", "", raw_buf).strip()
        testo_pulito = re.sub(r"\[RICERCA:[^\]]+\]", "", testo_pulito).strip()

        if match_azione:
            azione_eseguita = match_azione.group(1)
            esito = esegui_azione(azione_eseguita)
            if esito:
                testo_pulito = f"{testo_pulito} {esito}".strip()

        memoria = carica_memoria()
        ora_msg = datetime.datetime.now().strftime("%H:%M")
        memoria["conversazione"].append({"role": "user", "text": messaggio_utente, "time": ora_msg})
        memoria["conversazione"].append({"role": "model", "text": testo_pulito, "time": ora_msg})
        memoria["conversazione"] = memoria["conversazione"][-60:]
        salva_memoria(memoria)

        yield {
            "type": "done",
            "risposta": testo_pulito,
            "fonti": fonti,
            "azione": azione_eseguita,
            "nome_utente": ottieni_nome_utente(),
        }
    except Exception as e:
        yield {
            "type": "done",
            "risposta": f"Mi dispiace, si è verificato un errore nei sistemi: {e}",
            "fonti": [],
            "azione": None,
            "nome_utente": ottieni_nome_utente(),
        }


async def _genera_audio_bytes_async(testo: str, voce: str) -> bytes:
    if voce in ("it-IT-DiegoNeural", "it-IT-GiuseppeMultilingualNeural"):
        comunicazione = edge_tts.Communicate(testo, voce, pitch="-6Hz", rate="-4%")
    else:
        comunicazione = edge_tts.Communicate(testo, voce)
    buffer = io.BytesIO()
    async for chunk in comunicazione.stream():
        if chunk["type"] == "audio":
            buffer.write(chunk["data"])
    return buffer.getvalue()


def ottieni_voce_corrente() -> str:
    """Restituisce la voce salvata nelle impostazioni o quella predefinita."""
    imp = ottieni_impostazioni()
    voce = imp.get("voce") or VOCE_ATLAS
    if voce in VOCI_ESCLUSE:
        return VOCE_ATLAS
    return voce


def imposta_voce_corrente(voce_id: str) -> None:
    """Salva la voce scelta nelle impostazioni persistenti."""
    aggiorna_impostazioni({"voce": voce_id.strip()})


VOCI_LOCALI_PIPER = {
    "piper:it_IT-riccardo-x_low": {
        "label": "Riccardo — Uomo (Locale Offline, Italiano puro)",
        "model": "it_IT-riccardo-x_low.onnx",
        "onnx_url": "https://huggingface.co/rhasspy/piper-voices/resolve/main/it/it_IT/riccardo/x_low/it_IT-riccardo-x_low.onnx",
        "json_url": "https://huggingface.co/rhasspy/piper-voices/resolve/main/it/it_IT/riccardo/x_low/it_IT-riccardo-x_low.onnx.json",
    },
    "piper:it_IT-paola-medium": {
        "label": "Paola — Donna (Locale Offline, Italiano puro)",
        "model": "it_IT-paola-medium.onnx",
        "onnx_url": "https://huggingface.co/rhasspy/piper-voices/resolve/main/it/it_IT/paola/medium/it_IT-paola-medium.onnx",
        "json_url": "https://huggingface.co/rhasspy/piper-voices/resolve/main/it/it_IT/paola/medium/it_IT-paola-medium.onnx.json",
    },
}

VOCI_ESCLUSE = {
    "en-US-AndrewMultilingualNeural",
    "en-US-BrianMultilingualNeural",
    "fr-FR-RemyMultilingualNeural",
    "fr-FR-VivienneMultilingualNeural",
    "en-US-EmmaMultilingualNeural",
    "en-US-AvaMultilingualNeural",
    "en-GB-RyanNeural",
}

VOCI_CONSIGLIATE = {
    "it-IT-IsabellaNeural": "Isabella — Donna (Dolce, Edge Online)",
    "it-IT-ElsaNeural": "Elsa — Donna (Classica, Edge Online)",
    "it-IT-DiegoNeural": "Diego — Uomo (Tono caldo, Edge Online)",
    "it-IT-GiuseppeMultilingualNeural": "Giuseppe — Uomo (Tono caldo, Edge Online)",
    "de-DE-FlorianMultilingualNeural": "Florian — Uomo (Multilingua, Edge Online)",
    "de-DE-SeraphinaMultilingualNeural": "Seraphina — Donna (Multilingua, Edge Online)",
}


def _carica_voce_piper(voce_id: str):
    """Scarica (se manca) e carica in cache un modello vocale locale Piper TTS."""
    if PiperVoice is None:
        raise RuntimeError("Libreria piper-tts non installata.")
    if voce_id in _PIPER_CACHE:
        return _PIPER_CACHE[voce_id]

    info = VOCI_LOCALI_PIPER.get(voce_id)
    if not info:
        raise ValueError(f"Voce locale sconosciuta: {voce_id}")

    os.makedirs(DIR_VOCI_LOCALI, exist_ok=True)
    onnx_path = os.path.join(DIR_VOCI_LOCALI, info["model"])
    json_path = f"{onnx_path}.json"

    for url, dest in ((info["onnx_url"], onnx_path), (info["json_url"], json_path)):
        if not os.path.exists(dest):
            r = requests.get(url, timeout=120)
            r.raise_for_status()
            with open(dest, "wb") as f:
                f.write(r.content)

    voce_caricata = PiperVoice.load(onnx_path)
    _PIPER_CACHE[voce_id] = voce_caricata
    return voce_caricata


def _genera_wav_piper(testo: str, voce_id: str) -> bytes:
    """Genera audio WAV locale tramite Piper TTS."""
    voce = _carica_voce_piper(voce_id)
    buffer = io.BytesIO()
    with wave.open(buffer, "wb") as wf:
        voce.synthesize_wav(testo, wf)
    return buffer.getvalue()


async def _lista_voci_async() -> list[dict]:
    risultato = []
    # Aggiunge prima le voci locali offline se piper-tts è disponibile
    if PiperVoice is not None:
        for voice_id, info in VOCI_LOCALI_PIPER.items():
            risultato.append({"id": voice_id, "label": info["label"]})

    voci = await edge_tts.list_voices()
    disponibili_ids = {v.get("ShortName", "") for v in voci}

    # Aggiunge le voci naturali Edge TTS presenti sul server
    for voice_id, label in VOCI_CONSIGLIATE.items():
        if voice_id in disponibili_ids:
            risultato.append({"id": voice_id, "label": label})

    # Aggiunge eventuali altre voci it-IT presenti sul server (escludendo quelle rimosse)
    for v in voci:
        short_name = v.get("ShortName", "")
        if (
            v.get("Locale") == "it-IT"
            and short_name not in VOCI_CONSIGLIATE
            and short_name not in VOCI_ESCLUSE
        ):
            nome_breve = short_name.replace("it-IT-", "").replace("Neural", "")
            genere = "Uomo" if v.get("Gender") == "Male" else "Donna"
            risultato.append({"id": short_name, "label": f"{nome_breve} — {genere} (Edge Online)"})

    return risultato


def ottieni_voci_disponibili() -> list[dict]:
    """Restituisce l'elenco completo (locali Piper + online Edge TTS)."""
    try:
        voci = asyncio.run(_lista_voci_async())
        if voci:
            return voci
    except Exception:
        pass
    fallback = []
    if PiperVoice is not None:
        fallback.extend({"id": vid, "label": info["label"]} for vid, info in VOCI_LOCALI_PIPER.items())
    fallback.extend({"id": vid, "label": lbl} for vid, lbl in VOCI_CONSIGLIATE.items())
    return fallback


def genera_audio(testo: str, voce: str | None = None) -> tuple[bytes, str]:
    """Genera audio usando Piper (locale WAV) oppure Edge TTS (online MP3)."""
    voce_scelta = (voce or ottieni_voce_corrente()).strip()
    if voce_scelta.startswith("piper:"):
        return _genera_wav_piper(testo, voce_scelta), "audio/wav"
    return asyncio.run(_genera_audio_bytes_async(testo, voce_scelta)), "audio/mpeg"


def genera_audio_mp3(testo: str, voce: str | None = None) -> bytes:
    """Compatibilità retroattiva: restituisce solo i byte audio."""
    dati, _ = genera_audio(testo, voce=voce)
    return dati


sincronizza_variabili_modulo()


_AUDIO_LOCALE_LOCK = threading.Lock()


def riproduci_audio_locale(audio_bytes: bytes, mimetype: str = "audio/mpeg") -> None:
    """Riproduce byte audio (MP3 o WAV) direttamente dagli altoparlanti locali su Windows."""
    if sys.platform != "win32" or not audio_bytes:
        return

    is_wav = "wav" in (mimetype or "").lower()
    suffix = ".wav" if is_wav else ".mp3"
    percorso_temp = None

    with _AUDIO_LOCALE_LOCK:
        try:
            with tempfile.NamedTemporaryFile(delete=False, suffix=suffix) as f:
                f.write(audio_bytes)
                percorso_temp = f.name

            if is_wav:
                import winsound

                winsound.PlaySound(percorso_temp, winsound.SND_FILENAME)
            else:
                winmm = ctypes.windll.winmm
                alias = "atlas_startup_voce"
                winmm.mciSendStringW(f"close {alias}", None, 0, None)
                winmm.mciSendStringW(f'open "{percorso_temp}" type mpegvideo alias {alias}', None, 0, None)
                winmm.mciSendStringW(f"play {alias} wait", None, 0, None)
                winmm.mciSendStringW(f"close {alias}", None, 0, None)
        finally:
            if percorso_temp and os.path.exists(percorso_temp):
                try:
                    os.remove(percorso_temp)
                except OSError:
                    pass
