//! Sesión del navegador para los sitios que exigen identificarse.
use serde::Serialize;
use std::{env, fs, path::PathBuf};

use crate::store::Settings;

/// (id, nombre, variable de entorno, carpeta de datos)
const BROWSERS: &[(&str, &str, &str, &str)] = &[
    ("firefox", "Firefox", "APPDATA", r"Mozilla\Firefox\Profiles"),
    ("chrome", "Chrome", "LOCALAPPDATA", r"Google\Chrome\User Data"),
    ("edge", "Edge", "LOCALAPPDATA", r"Microsoft\Edge\User Data"),
    ("brave", "Brave", "LOCALAPPDATA", r"BraveSoftware\Brave-Browser\User Data"),
    ("vivaldi", "Vivaldi", "LOCALAPPDATA", r"Vivaldi\User Data"),
    ("opera", "Opera", "APPDATA", r"Opera Software\Opera Stable"),
];

const NEED_LOGIN: &[&str] = &["instagram.com", "facebook.com", "fb.watch"];

#[derive(Serialize)]
pub struct Browser {
    id: &'static str,
    label: &'static str,
}

pub fn installed() -> Vec<Browser> {
    BROWSERS
        .iter()
        .filter(|(_, _, var, dir)| {
            env::var_os(var).is_some_and(|base| fs::metadata(PathBuf::from(base).join(dir)).is_ok())
        })
        .map(|&(id, label, _, _)| Browser { id, label })
        .collect()
}

pub fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |x| x.1);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let h = authority.rsplit('@').next().unwrap_or_default();
    let h = h.split(':').next().unwrap_or_default().to_lowercase();
    h.strip_prefix("www.").unwrap_or(&h).to_string()
}

pub fn args(s: &Settings, url: &str) -> Vec<String> {
    if !BROWSERS.iter().any(|b| b.0 == s.cookies_browser) {
        return vec![];
    }
    let h = host(url);
    let needed = NEED_LOGIN.iter().any(|d| h == *d || h.ends_with(&format!(".{d}")));
    if s.cookies_scope != "all" && !needed {
        return vec![];
    }
    vec!["--cookies-from-browser".into(), s.cookies_browser.clone()]
}

/// Fallos conocidos y cómo contarlos. Gana el primero que encaje.
const KNOWN: &[(&[&str], &str)] = &[
    (&["no space left"], "No queda espacio en el disco."),
    (
        &["getaddrinfo", "failed to resolve", "timed out", "connection reset", "connection refused", "network is unreachable"],
        "No hay conexión con el sitio. Comprueba internet y reintenta.",
    ),
    (&["private video", "video is private", "is private"], "El vídeo es privado."),
    (&["members-only", "join this channel"], "Es solo para miembros del canal."),
    (&["will begin in", "premieres in", "has not started"], "Todavía no ha empezado."),
    (&["not currently live", "is offline"], "Ese canal no está emitiendo ahora."),
    (&["in your country", "geo restrict", "geo-restrict", "from your location", "in your region"], "No se puede ver desde tu país."),
    (&["drm"], "Está protegido con DRM y no se puede descargar."),
    (&["requires payment", "requires purchase"], "Es de pago."),
    (&["ip address is blocked"], "El sitio no deja ver esa publicación desde tu conexión."),
    (&["http error 429", "too many requests"], "El sitio ha recibido demasiadas peticiones tuyas. Espera un rato y reintenta."),
];

const LOGIN: &[&str] = &[
    "login required", "log in", "sign in", "logged in", "logged-in", "authentication", "empty media response", "rate-limit reached",
];

const AFTER_LOGIN: &[(&[&str], &str)] = &[
    (
        &["unavailable", "not available", "no longer available", "has been removed", "removed by the uploader", "http error 404", "http error 410", "does not exist"],
        "El enlace no lleva a nada: lo han quitado o no existe.",
    ),
    (
        &["unsupported url", "no video could be found", "there is no video", "no media found", "no video formats found", "no formats found"],
        "En ese enlace no hay ningún vídeo.",
    ),
    (&["http error 5"], "El sitio está fallando. Reintenta en un rato."),
    (&["http error 403"], "El sitio ha rechazado la descarga. Reintenta en un rato."),
    (&["unable to extract", "please report this issue"], "El sitio ha cambiado y yt-dlp no lo entiende. Busca una versión nueva en Ajustes."),
];

/// Quita el «[sitio] código:» de delante y la coletilla de yt-dlp.
fn bare(raw: &str) -> &str {
    let text = raw.strip_prefix('[').and_then(|r| r.split_once("] ")).map_or(raw, |x| x.1);
    let text = match text.split_once(": ") {
        Some((id, rest)) if !id.contains(' ') => rest,
        _ => text,
    };
    text.split("; please report").next().unwrap_or(text).trim()
}

/// Traduce los fallos más habituales a algo que se pueda arreglar.
pub fn explain(raw: &str, s: &Settings, url: &str) -> String {
    let m = raw.to_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| m.contains(n));
    let find = |list: &[(&[&str], &str)]| list.iter().find(|(needles, _)| has(needles)).map(|x| x.1.to_string());
    let name = BROWSERS.iter().find(|b| b.0 == s.cookies_browser).map(|b| b.1);
    let used = !args(s, url).is_empty();

    if let Some(name) = name.filter(|_| used) {
        if m.contains("cookie") && has(&["could not copy", "database is locked"]) {
            return format!("{name} no deja leer tu sesión mientras está abierto. Ciérralo del todo y reintenta.");
        }
        if has(&["failed to decrypt", "dpapi"]) {
            return format!("No se pudo descifrar la sesión de {name}. Prueba con Firefox en Ajustes.");
        }
        if m.contains("could not find") && m.contains("cookies") {
            return format!("No hay ninguna sesión guardada en {name}.");
        }
    }
    if let Some(known) = find(KNOWN) {
        return known;
    }
    if has(LOGIN) {
        let why = if m.contains("not a bot") {
            "El sitio cree que eres un robot"
        } else if has(&["your age", "nsfw", "age-restricted"]) {
            "Es solo para mayores de edad"
        } else {
            "El sitio pide iniciar sesión"
        };
        return match name {
            Some(n) if used => format!("{why}. Comprueba que tienes la sesión abierta en {n}."),
            Some(n) => format!("{why}. En Ajustes, usa la sesión de {n} en todos los sitios."),
            None => format!("{why}. En Ajustes puedes usar la sesión de tu navegador."),
        };
    }
    find(AFTER_LOGIN).unwrap_or_else(|| bare(raw).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuenta_los_fallos_en_cristiano() {
        let mut s = Settings { cookies_browser: "off".into(), ..Default::default() };
        let yt = "https://youtu.be/x";
        for (raw, start) in [
            ("[youtube] aaaaaaaaaaa: This video is unavailable", "El enlace no lleva a nada"),
            ("[youtube:tab] x: YouTube said: The playlist does not exist.", "El enlace no lleva a nada"),
            ("[Reddit] x: Account authentication is required. Use --cookies", "El sitio pide iniciar sesión"),
            ("[twitter:amplify] x: Unable to download webpage: HTTP Error 500: Domain Not Found", "El sitio está fallando"),
            ("[youtube] x: Private video. Sign in if you've been granted access to this video", "El vídeo es privado"),
            ("[youtube] x: Join this channel to get access to members-only content like this video", "Es solo para miembros"),
            ("[youtube] x: Premieres in 20 hours", "Todavía no ha empezado"),
            ("[youtube] x: The uploader has not made this video available in your country", "No se puede ver desde tu país"),
            ("[youtube] x: Sign in to confirm your age. This video may be inappropriate", "Es solo para mayores de edad. En Ajustes puedes"),
            ("[youtube] x: Sign in to confirm you’re not a bot. Use --cookies-from-browser", "El sitio cree que eres un robot"),
            ("[twitter] 1: No video could be found in this tweet", "En ese enlace no hay"),
            ("[generic] Unsupported URL: https://a.com/", "En ese enlace no hay"),
            ("Unable to download webpage: <urlopen error [Errno 11001] getaddrinfo failed>", "No hay conexión"),
            ("[x] 1: Unable to extract title; please report this issue on https://github.com/", "El sitio ha cambiado"),
            ("[x] 1: Algo rarísimo; please report nothing", "Algo rarísimo"),
        ] {
            let said = explain(raw, &s, yt);
            assert!(said.starts_with(start), "{raw} -> {said}");
        }
        // Con la sesión reservada a Instagram, en YouTube no se ha llegado a usar.
        s.cookies_browser = "firefox".into();
        s.cookies_scope = "auth".into();
        assert!(explain("Sign in", &s, yt).ends_with("usa la sesión de Firefox en todos los sitios."));
        assert!(explain("Login required", &s, "https://instagram.com/p/x").ends_with("abierta en Firefox."));
    }
}
