//! ATLAS Core — Modulo Ricerca Web & Sanitizzazione HTML (estratto da `ai/mod.rs`)
//!
//! Raggruppa gli helper puri e le regex statiche per l'estrazione dei risultati
//! HTML di DuckDuckGo (`kl=it-it`) e la pulizia dei redirect `uddg=`.

use regex::Regex;
use std::sync::OnceLock;

/// Compila e memorizza la regex che rimuove qualunque tag HTML.
pub(super) fn re_html_tags() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"<[^>]+>").expect("regex html tags valida"))
}

/// Compila e memorizza la regex che estrae `href` e titolo dai risultati HTML di DuckDuckGo.
pub(super) fn re_ddg_title() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?is)class="result__a"[^>]*href="([^"]+)"[^>]*>(.*?)</a>"#)
            .expect("regex ddg title valida")
    })
}

/// Compila e memorizza la regex che estrae lo snippet descrittivo dai risultati HTML di DuckDuckGo.
pub(super) fn re_ddg_snippet() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?is)class="result__snippet"[^>]*>(.*?)</(?:a|div|span)>"#)
            .expect("regex ddg snippet valida")
    })
}

/// Rimuove i tag HTML, decodifica le entità più comuni e normalizza gli spazi multipli.
pub(super) fn decode_html_entities(input: &str) -> String {
    let no_tags = re_html_tags().replace_all(input, "");
    let replaced = no_tags
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&nbsp;", " ");
    replaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Estrae l'URL reale di destinazione dai link di redirect DuckDuckGo contenenti `uddg=<percent-encoded>`.
pub(super) fn clean_ddg_url(raw_url: &str) -> String {
    if let Some(pos) = raw_url.find("uddg=") {
        let rest = &raw_url[pos + 5..];
        let enc = rest.split('&').next().unwrap_or("");
        if let Ok(dec) = urlencoding::decode(enc) {
            if !dec.is_empty() {
                return dec.to_string();
            }
        }
    }
    raw_url.to_string()
}
