//! Sesión del navegador para los sitios que exigen identificarse.
use serde::Serialize;
use std::{env, fs, path::PathBuf};

use crate::{
    lang::{english, say},
    store::Settings,
};

/// (id, nombre, variable de entorno, carpetas de datos posibles)
type Place = (&'static str, &'static str, &'static str, &'static [&'static str]);

#[cfg(windows)]
const BROWSERS: &[Place] = &[
    ("firefox", "Firefox", "APPDATA", &[r"Mozilla\Firefox\Profiles"]),
    ("chrome", "Chrome", "LOCALAPPDATA", &[r"Google\Chrome\User Data"]),
    ("edge", "Edge", "LOCALAPPDATA", &[r"Microsoft\Edge\User Data"]),
    ("brave", "Brave", "LOCALAPPDATA", &[r"BraveSoftware\Brave-Browser\User Data"]),
    ("vivaldi", "Vivaldi", "LOCALAPPDATA", &[r"Vivaldi\User Data"]),
    ("opera", "Opera", "APPDATA", &[r"Opera Software\Opera Stable"]),
];
/// Las mismas carpetas en las que mira yt-dlp.
#[cfg(target_os = "linux")]
const BROWSERS: &[Place] = &[
    ("firefox", "Firefox", "HOME", &[".mozilla/firefox", ".config/mozilla/firefox", "snap/firefox/common/.mozilla/firefox", ".var/app/org.mozilla.firefox/.mozilla/firefox"]),
    ("chrome", "Chrome", "HOME", &[".config/google-chrome"]),
    ("chromium", "Chromium", "HOME", &[".config/chromium"]),
    ("edge", "Edge", "HOME", &[".config/microsoft-edge"]),
    ("brave", "Brave", "HOME", &[".config/BraveSoftware/Brave-Browser"]),
    ("vivaldi", "Vivaldi", "HOME", &[".config/vivaldi"]),
    ("opera", "Opera", "HOME", &[".config/opera"]),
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
        .filter(|(_, _, var, dirs)| {
            env::var_os(var).map(PathBuf::from).is_some_and(|base| dirs.iter().any(|dir| fs::metadata(base.join(dir)).is_ok()))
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

/// Lo que dice yt-dlp y cómo contarlo, en español y en inglés.
type Told = (&'static [&'static str], &'static str, &'static str);

/// Fallos conocidos. Gana el primero que encaje.
const KNOWN: &[Told] = &[
    (&["no space left"], "No queda espacio en el disco.", "There is no space left on the disk."),
    (
        &["getaddrinfo", "failed to resolve", "timed out", "connection reset", "connection refused", "network is unreachable"],
        "No hay conexión con el sitio. Comprueba internet y reintenta.",
        "Could not reach the site. Check your internet connection and try again.",
    ),
    (&["private video", "video is private", "is private"], "El vídeo es privado.", "The video is private."),
    (&["members-only", "join this channel"], "Es solo para miembros del canal.", "It is only for members of the channel."),
    (&["will begin in", "premieres in", "has not started"], "Todavía no ha empezado.", "It has not started yet."),
    (&["not currently live", "is offline"], "Ese canal no está emitiendo ahora.", "That channel is not live right now."),
    (
        &["in your country", "geo restrict", "geo-restrict", "from your location", "in your region"],
        "No se puede ver desde tu país.",
        "It cannot be watched from your country.",
    ),
    (&["drm"], "Está protegido con DRM y no se puede descargar.", "It is protected with DRM and cannot be downloaded."),
    (&["requires payment", "requires purchase"], "Es de pago.", "You have to pay for it."),
    (
        &["ip address is blocked"],
        "El sitio no deja ver esa publicación desde tu conexión.",
        "The site does not allow that post to be seen from your connection.",
    ),
    (
        &["http error 429", "too many requests"],
        "El sitio ha recibido demasiadas peticiones tuyas. Espera un rato y reintenta.",
        "The site has had too many requests from you. Wait a while and try again.",
    ),
];

const LOGIN: &[&str] = &[
    "login required", "log in", "sign in", "logged in", "logged-in", "authentication", "empty media response", "rate-limit reached",
];

const AFTER_LOGIN: &[Told] = &[
    (
        &["unavailable", "not available", "no longer available", "has been removed", "removed by the uploader", "http error 404", "http error 410", "does not exist"],
        "El enlace no lleva a nada: lo han quitado o no existe.",
        "The link leads nowhere: it has been removed or never existed.",
    ),
    (
        &["unsupported url", "no video could be found", "there is no video", "no media found", "no video formats found", "no formats found"],
        "En ese enlace no hay ningún vídeo.",
        "There is no video in that link.",
    ),
    (&["http error 5"], "El sitio está fallando. Reintenta en un rato.", "The site is having trouble. Try again in a while."),
    (
        &["http error 403"],
        "El sitio ha rechazado la descarga. Reintenta en un rato.",
        "The site has refused the download. Try again in a while.",
    ),
    (
        &["unable to extract", "please report this issue"],
        "El sitio ha cambiado y yt-dlp no lo entiende. Busca una versión nueva en Ajustes.",
        "The site has changed and yt-dlp does not understand it. Check for updates in Settings.",
    ),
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

/// Cuenta los fallos más habituales como algo que se pueda arreglar.
pub fn explain(raw: &str, s: &Settings, url: &str) -> String {
    let m = raw.to_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| m.contains(n));
    let find = |list: &[Told]| list.iter().find(|x| has(x.0)).map(|x| if english() { x.2 } else { x.1 }.to_string());
    let name = BROWSERS.iter().find(|b| b.0 == s.cookies_browser).map(|b| b.1);
    let used = !args(s, url).is_empty();

    if let Some(name) = name.filter(|_| used) {
        if m.contains("cookie") && has(&["could not copy", "database is locked"]) {
            return say!(
                "{name} no deja leer tu sesión mientras está abierto. Ciérralo del todo y reintenta.",
                "{name} does not let anyone read your session while it is open. Close it completely and try again."
            );
        }
        if has(&["failed to decrypt", "dpapi"]) {
            return say!("No se pudo descifrar la sesión de {name}. Prueba con Firefox en Ajustes.", "Could not decrypt the {name} session. Try Firefox in Settings.");
        }
        if m.contains("could not find") && m.contains("cookies") {
            return say!("No hay ninguna sesión guardada en {name}.", "There is no session saved in {name}.");
        }
    }
    if let Some(known) = find(KNOWN) {
        return known;
    }
    if has(LOGIN) {
        let why = if m.contains("not a bot") {
            say!("El sitio cree que eres un robot", "The site thinks you are a robot")
        } else if has(&["your age", "nsfw", "age-restricted"]) {
            say!("Es solo para mayores de edad", "It is for adults only")
        } else {
            say!("El sitio pide iniciar sesión", "The site asks you to log in")
        };
        return match name {
            Some(n) if used => say!("{why}. Comprueba que tienes la sesión abierta en {n}.", "{why}. Check that you are logged in on {n}."),
            Some(n) => say!("{why}. En Ajustes, usa la sesión de {n} en todos los sitios.", "{why}. In Settings, use your {n} session on all sites."),
            None => say!("{why}. En Ajustes puedes usar la sesión de tu navegador.", "{why}. In Settings you can use the session from your browser."),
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

        crate::lang::set("en");
        assert_eq!(explain("[youtube] x: Private video", &s, yt), "The video is private.");
        assert_eq!(explain("[x] 1: Unable to extract title", &s, yt), "The site has changed and yt-dlp does not understand it. Check for updates in Settings.");
        assert_eq!(explain("Sign in", &s, yt), "The site asks you to log in. In Settings, use your Firefox session on all sites.");
    }
}
