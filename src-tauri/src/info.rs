//! Lectura de un enlace sin descargar nada.
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::Path,
    process::{Command, Stdio},
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

use crate::{cookies, engines::Engines, hidden, http, kill_tree, lang::say, leash, short_hash, store::Settings};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoFormat {
    /// Como la llama todo el mundo: 1080 para 1920x1080, 1080x1920 y también 1920x804.
    name: u64,
    /// El lado corto de verdad, que es por lo que filtra yt-dlp.
    res: u64,
    bytes: Option<u64>,
}

#[derive(Serialize)]
pub struct Chapter {
    title: String,
    start: f64,
}

/// Hojas de fotogramas pequeños que algunos sitios publican para su barra de tiempo.
#[derive(Clone, Serialize)]
pub struct Board {
    width: u64,
    height: u64,
    cols: u64,
    rows: u64,
    fps: f64,
    /// Fotogramas en total. La última hoja viene recortada a los que quedan.
    count: u64,
    urls: Vec<String>,
}

#[derive(Serialize)]
pub struct Boards {
    strip: Board,
    scrub: Board,
}

/// Lo que se puede enseñar al momento, antes de que yt-dlp termine.
#[derive(Serialize)]
pub struct Peek {
    title: Option<String>,
    uploader: Option<String>,
    thumbnail: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    id: String,
    title: String,
    uploader: Option<String>,
    duration: Option<f64>,
    thumbnail: Option<String>,
    url: String,
    /// Su número, si son varios vídeos de una misma publicación.
    item: Option<usize>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Info {
    #[serde(rename_all = "camelCase")]
    Video {
        title: String,
        uploader: Option<String>,
        thumbnail: Option<String>,
        duration: Option<f64>,
        url: String,
        is_live: bool,
        formats: Vec<VideoFormat>,
        chapters: Vec<Chapter>,
        boards: Option<Boards>,
        in_playlist: bool,
        info_file: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Playlist { title: String, uploader: Option<String>, entries: Vec<Entry> },
}

fn text(v: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|k| v[*k].as_str()).filter(|s| !s.is_empty()).map(String::from)
}

fn thumb(v: &Value) -> Option<String> {
    text(v, &["thumbnail"]).or_else(|| v["thumbnails"].as_array()?.last()?["url"].as_str().map(String::from))
}

fn bytes(f: &Value) -> Option<u64> {
    f["filesize"].as_f64().or(f["filesize_approx"].as_f64()).map(|n| n as u64)
}

/// Una entrada por resolución, con lo que pesará de verdad: el formato que elige
/// la cola (más fotogramas y, a igualdad, H.264) más su audio.
pub fn formats(data: &Value) -> Vec<VideoFormat> {
    let empty = vec![];
    let all = data["formats"].as_array().unwrap_or(&empty);
    let audio = all
        .iter()
        .filter(|f| f["vcodec"] == "none" && f["acodec"].as_str().is_some_and(|a| a.starts_with("mp4a")))
        .filter_map(bytes)
        .max()
        .unwrap_or(0);
    let mut best: BTreeMap<u64, ((u64, bool, u64), u64, Option<u64>)> = BTreeMap::new();
    for f in all {
        // Los clips de Twitch traen altura pero no códec: basta con la altura.
        let Some(height) = f["height"].as_u64() else { continue };
        let width = f["width"].as_u64().unwrap_or(height);
        let res = width.min(height);
        // Una panorámica es más baja que 16:9: cuenta lo ancha que es.
        let name = res.max((width.max(height) as f64 * 9.0 / 16.0).round() as u64);
        if f["vcodec"] == "none" || res < 144 {
            continue;
        }
        let fps = f["fps"].as_f64().unwrap_or(0.0).round() as u64;
        let h264 = f["vcodec"].as_str().is_some_and(|v| v.starts_with("avc") || v.starts_with("h264"));
        let size = bytes(f).map(|b| b + if f["acodec"] == "none" { audio } else { 0 });
        let rank = (fps, h264, size.unwrap_or(0));
        if best.get(&res).is_none_or(|(r, ..)| rank > *r) {
            best.insert(res, (rank, name, size));
        }
    }
    best.into_iter().rev().map(|(res, (_, name, bytes))| VideoFormat { name, res, bytes }).collect()
}

fn chapters(data: &Value) -> Vec<Chapter> {
    let list = data["chapters"].as_array().map_or(&[][..], |v| v);
    list.iter()
        .filter_map(|c| Some(Chapter { title: text(c, &["title"])?, start: c["start_time"].as_f64()? }))
        .collect()
}

fn boards(data: &Value) -> Option<Boards> {
    let mut all: Vec<Board> = data["formats"]
        .as_array()?
        .iter()
        .filter(|f| f["format_note"] == "storyboard")
        .filter_map(|f| {
            let n = |k: &str| f[k].as_u64().filter(|n| *n > 0);
            let urls: Vec<String> = f["fragments"]
                .as_array()?
                .iter()
                .filter_map(|x| x["url"].as_str().filter(|u| u.starts_with("https://")).map(String::from))
                .collect();
            let (cols, rows, fps) = (n("columns")?, n("rows")?, f["fps"].as_f64()?);
            let full = cols * rows * urls.len() as u64;
            let count = data["duration"].as_f64().map_or(full, |d| (fps * d).round() as u64).min(full);
            (count > 0).then_some(Board { width: n("width")?, height: n("height")?, cols, rows, fps, count, urls })
        })
        .collect();
    all.sort_by_key(|b| b.height);
    let scrub = all.last()?.clone();
    let strip = all.into_iter().find(|b| b.height >= 80).unwrap_or_else(|| scrub.clone());
    Some(Boards { strip, scrub })
}

/// Título y foto por oEmbed. Tarda décimas; yt-dlp, varios segundos.
pub fn peek(url: &str) -> Option<Peek> {
    if !valid(url) {
        return None;
    }
    let h = cookies::host(url);
    let api = match h.as_str() {
        "youtu.be" => "https://www.youtube.com/oembed",
        _ if h.ends_with("youtube.com") => "https://www.youtube.com/oembed",
        _ if h.ends_with("vimeo.com") => "https://vimeo.com/api/oembed.json",
        _ if h.ends_with("soundcloud.com") => "https://soundcloud.com/oembed",
        _ => return None,
    };
    let v: Value = http().get(api).query("format", "json").query("url", url).call().ok()?.into_json().ok()?;
    let peek = Peek {
        title: text(&v, &["title"]),
        uploader: text(&v, &["author_name"]),
        thumbnail: text(&v, &["thumbnail_url"]),
    };
    (peek.title.is_some() || peek.thumbnail.is_some()).then_some(peek)
}

/// ¿El enlace lleva a una lista, canal o perfil entero?
pub fn is_collection(url: &str) -> bool {
    let host = cookies::host(url);
    let rest = url.split_once("://").map_or(url, |x| x.1);
    let path = rest.split_once('/').map_or("", |x| x.1);
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    let parts: Vec<&str> = path.split('#').next().unwrap_or("").split('/').filter(|s| !s.is_empty()).collect();
    let first = parts.first().copied().unwrap_or("");

    if host.ends_with("youtube.com") {
        return first == "playlist" || first.starts_with('@') || matches!(first, "c" | "channel" | "user");
    }
    if host.ends_with("tiktok.com") {
        return parts.len() == 1 && first.starts_with('@');
    }
    if host.ends_with("soundcloud.com") {
        return parts.get(1) == Some(&"sets") || (parts.len() == 1 && host != "on.soundcloud.com");
    }
    let _ = query;
    false
}

fn has_list(url: &str) -> bool {
    let h = cookies::host(url);
    (h.ends_with("youtube.com") || h == "youtu.be") && (url.contains("?list=") || url.contains("&list="))
}

pub fn valid(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://")) && !url.chars().any(char::is_whitespace)
}

/// La lectura en curso. Solo interesa la última: las demás se matan.
static READING: Mutex<Option<u32>> = Mutex::new(None);

pub fn cancel() {
    let pid = READING.lock().unwrap().take();
    if let Some(pid) = pid {
        kill_tree(pid);
    }
}

/// Lanza yt-dlp y devuelve su JSON. Lo mata si se pasa de tiempo.
fn run_json(exe: &Path, args: &[String], limit: Duration) -> Result<Vec<u8>, String> {
    let mut child = hidden(Command::new(exe))
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| say!("No se pudo abrir yt-dlp: {e}", "Could not open yt-dlp: {e}"))?;
    let _leash = leash::tie(&child);
    let pid = child.id();
    *READING.lock().unwrap() = Some(pid);
    let mut stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let out = thread::spawn(move || {
        let mut b = vec![];
        let _ = stdout.read_to_end(&mut b);
        b
    });
    let err = thread::spawn(move || {
        let mut b = vec![];
        let _ = stderr.read_to_end(&mut b);
        b
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(s) => break s,
            None if start.elapsed() > limit => {
                kill_tree(pid);
                let _ = child.wait();
                READING.lock().unwrap().take_if(|p| *p == pid);
                return Err(say!("El sitio tarda demasiado en responder. Reintenta en un rato.", "The site is taking too long to answer. Try again in a while."));
            }
            None => thread::sleep(Duration::from_millis(25)),
        }
    };
    {
        // Ya ha muerto: que nadie mate a otro proceso que herede su número.
        let mut reading = READING.lock().unwrap();
        if *reading == Some(pid) {
            *reading = None;
        }
    }
    let out = out.join().unwrap_or_default();
    let err = err.join().unwrap_or_default();
    // En una publicación con varios vídeos puede fallar alguno: vale lo que haya llegado.
    if status.success() || out.starts_with(b"{") {
        Ok(out)
    } else {
        Err(clean_error(&String::from_utf8_lossy(&err)))
    }
}

/// Se queda con lo útil del stderr: ni avisos ni el progreso de ffmpeg.
pub fn clean_error(stderr: &str) -> String {
    let mut lines: Vec<&str> = vec![];
    for l in stderr.split(['\r', '\n']).map(str::trim) {
        let noise = ["WARNING:", "frame=", "size=", "[debug]"].iter().any(|p| l.starts_with(p));
        if !l.is_empty() && !noise && !lines.contains(&l) {
            lines.push(l);
        }
    }
    let errors: Vec<&str> = lines.iter().filter_map(|l| l.strip_prefix("ERROR:")).map(str::trim).collect();
    match errors.last().or(lines.last()) {
        Some(l) => l.to_string(),
        None => say!("yt-dlp se cerró sin decir por qué.", "yt-dlp closed without saying why."),
    }
}

pub fn fetch(e: &Engines, s: &Settings, cache: &Path, url: &str, as_list: bool) -> Result<Info, String> {
    if !valid(url) {
        return Err(say!("Eso no parece un enlace. Tiene que empezar por http.", "That does not look like a link. It has to start with http."));
    }
    cancel();
    let exe = e.ytdlp().ok_or_else(|| say!("Todavía se está preparando yt-dlp.", "yt-dlp is still getting ready."))?;
    let list = as_list || is_collection(url);
    let mut args: Vec<String> = ["--ignore-config", "--skip-download", "--dump-single-json", "--no-warnings"]
        .map(String::from)
        .to_vec();
    args.extend(e.js_args());
    args.extend(cookies::args(s, url));
    if list {
        args.extend(["--yes-playlist".into(), "--flat-playlist".into()]);
    } else {
        args.push("--no-playlist".into());
    }
    args.extend(["--".into(), url.to_string()]);

    let limit = Duration::from_secs(if list { 120 } else { 60 });
    let raw = run_json(&exe, &args, limit).map_err(|m| cookies::explain(&m, s, url))?;
    let data: Value = serde_json::from_slice(&raw).map_err(|_| say!("yt-dlp devolvió algo ilegible.", "yt-dlp returned something unreadable."))?;

    if let Some(items) = data["entries"].as_array() {
        let entries: Vec<Entry> = items
            .iter()
            .enumerate()
            .filter_map(|(i, x)| {
                // Sin ser una lista, es una publicación con varios: todos comparten dirección.
                let keys: &[&str] = if list { &["url", "webpage_url"] } else { &["webpage_url"] };
                let link = text(x, keys).filter(|u| valid(u))?;
                Some(Entry {
                    id: text(x, &["id"]).unwrap_or_else(|| link.clone()),
                    title: text(x, &["title"]).unwrap_or_else(|| link.clone()),
                    uploader: text(x, &["uploader", "channel"]),
                    duration: x["duration"].as_f64(),
                    thumbnail: thumb(x),
                    url: link,
                    item: (!list).then_some(i + 1),
                })
            })
            .collect();
        if entries.is_empty() {
            return Err(say!("No hay vídeos accesibles en esa lista.", "There are no videos you can access in that playlist."));
        }
        return Ok(Info::Playlist {
            title: text(&data, &["title"]).unwrap_or_else(|| say!("Lista sin nombre", "Untitled playlist")),
            uploader: text(&data, &["uploader", "channel"]),
            entries,
        });
    }

    // Se guarda para que la descarga no tenga que volver a preguntar lo mismo.
    let file = cache.join(format!("{}.info.json", short_hash(url)));
    let info_file = fs::write(&file, &raw).ok().map(|_| file.to_string_lossy().to_string());
    Ok(Info::Video {
        title: text(&data, &["title"]).unwrap_or_else(|| url.into()),
        uploader: text(&data, &["uploader", "channel", "creator", "uploader_id"]),
        thumbnail: thumb(&data),
        duration: data["duration"].as_f64(),
        url: text(&data, &["webpage_url"]).filter(|u| valid(u)).unwrap_or_else(|| url.into()),
        is_live: data["is_live"].as_bool().unwrap_or(false),
        formats: formats(&data),
        chapters: chapters(&data),
        boards: boards(&data),
        in_playlist: has_list(url),
        info_file,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn distingue_listas_de_videos() {
        for u in [
            "https://www.youtube.com/playlist?list=PL1",
            "https://youtube.com/@canal",
            "https://www.tiktok.com/@alguien",
            "https://soundcloud.com/a/sets/b",
        ] {
            assert!(is_collection(u), "{u}");
        }
        for u in [
            "https://www.youtube.com/watch?v=x&list=PL1",
            "https://youtu.be/x",
            "https://www.tiktok.com/@alguien/video/123",
            "https://x.com/a/status/1",
            "https://soundcloud.com/a/b",
        ] {
            assert!(!is_collection(u), "{u}");
        }
        assert!(has_list("https://www.youtube.com/watch?v=x&list=PL1"));
    }

    #[test]
    fn resume_formatos_con_lo_que_se_descargara() {
        let d = json!({"formats":[
            {"vcodec":"none","acodec":"opus","filesize":99},
            {"vcodec":"none","acodec":"mp4a.40.2","filesize":10},
            {"width":1920,"height":1080,"fps":30,"vcodec":"avc1","acodec":"none","filesize":100},
            {"width":1920,"height":1080,"fps":30,"vcodec":"vp9","acodec":"none","filesize":800},
            {"width":720,"height":1280,"filesize":50},
            {"height":90,"vcodec":"none","acodec":"none"}
        ]});
        let f = formats(&d);
        assert_eq!(f.iter().map(|f| (f.res, f.bytes)).collect::<Vec<_>>(), [(1080, Some(110)), (720, Some(50))]);
        let named = |w: u64, h: u64| formats(&json!({"formats":[{"width":w,"height":h}]}))[0].name;
        assert_eq!([named(1920, 804), named(1080, 1920), named(640, 480), named(854, 358)], [1080, 1080, 480, 480]);
    }

    #[test]
    fn elige_hojas_de_fotogramas_para_tira_y_vista() {
        let sb = |h: u64| json!({"format_note":"storyboard","width":h*16/9,"height":h,"columns":5,"rows":5,"fps":0.5,
            "fragments":[{"url":"https://i/0.jpg"},{"url":"http://inseguro"}]});
        let b = boards(&json!({"duration":14.0,"formats":[sb(180), sb(27), sb(90), sb(45)]})).unwrap();
        assert_eq!((b.strip.height, b.scrub.height, b.scrub.urls.len(), b.scrub.count), (90, 180, 1, 7));
        assert!(boards(&json!({"formats":[{"height":720}]})).is_none());
    }

    #[test]
    fn error_sin_ruido() {
        assert_eq!(clean_error("WARNING: x\nframe= 1\rframe= 2\nERROR: [a] Private video\n"), "[a] Private video");
    }

    #[test]
    fn rechaza_lo_que_no_es_enlace() {
        assert!(!valid("--exec calc"));
        assert!(!valid("https://a.com/ b"));
        assert!(valid("https://a.com/b"));
    }
}
