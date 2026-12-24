//! Los programas externos: yt-dlp, ffmpeg y un motor de JavaScript (YouTube lo exige).
//!
//! Se bajan de sus publicaciones oficiales de GitHub y se comprueba el SHA-256
//! que publica GitHub antes de usarlos.
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter};

use crate::{hidden, http, lang::say};

const MIN_NODE: u32 = 22;

/// Cómo se llama cada cosa en cada sistema.
#[cfg(windows)]
mod names {
    pub const NODE: &str = "node.exe";
    pub const DENO: &str = "deno.exe";
    pub const DENO_ZIP: &str = "deno-x86_64-pc-windows-msvc.zip";
    pub const YTDLP: &str = "yt-dlp.exe";
    pub const YTDLP_ZIP: &str = "yt-dlp_win.zip";
    pub const FFMPEG: &str = "ffmpeg.exe";
    pub const FFMPEG_FROM: (&str, &str) = ("eugeneware/ffmpeg-static", "ffmpeg-win32-x64.gz");
}
#[cfg(target_os = "linux")]
mod names {
    pub const NODE: &str = "node";
    pub const DENO: &str = "deno";
    pub const DENO_ZIP: &str = "deno-x86_64-unknown-linux-gnu.zip";
    pub const YTDLP: &str = "yt-dlp_linux";
    pub const YTDLP_ZIP: &str = "yt-dlp_linux.zip";
    pub const FFMPEG: &str = "ffmpeg";
    /// El de ffmpeg-static se cae en Linux al buscar la dirección de un sitio, y eso es lo que hace al recortar.
    pub const FFMPEG_FROM: (&str, &str) = ("yt-dlp/FFmpeg-Builds", "ffmpeg-master-latest-linux64-gpl.tar.xz");
}

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineState {
    pub ready: bool,
    pub busy: bool,
    /// Qué se está bajando ahora.
    pub step: Option<String>,
    pub done: u64,
    pub total: u64,
    pub error: Option<String>,
    pub version: Option<String>,
    pub js: Option<String>,
}

pub struct Engines {
    dir: PathBuf,
    app: AppHandle,
    state: Mutex<EngineState>,
    node: OnceLock<Option<PathBuf>>,
}

struct Asset {
    tag: String,
    url: String,
    size: u64,
    sha256: String,
}

fn latest(repo: &str, name: &str) -> Result<Asset, String> {
    let release: serde_json::Value = http()
        .get(&format!("https://api.github.com/repos/{repo}/releases/latest"))
        .call()
        .map_err(|e| say!("No se pudo consultar {repo}: {e}", "Could not check {repo}: {e}"))?
        .into_json()
        .map_err(|e| e.to_string())?;
    let asset = release["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|a| a["name"] == name))
        .ok_or_else(|| say!("La última versión de {repo} no trae {name}", "The latest version of {repo} does not include {name}"))?;
    let url = asset["browser_download_url"].as_str().unwrap_or_default();
    let sha256 = asset["digest"].as_str().and_then(|d| d.strip_prefix("sha256:"));
    match sha256 {
        Some(sha) if url.starts_with(&format!("https://github.com/{repo}/")) => Ok(Asset {
            tag: release["tag_name"].as_str().unwrap_or_default().to_string(),
            url: url.to_string(),
            size: asset["size"].as_u64().unwrap_or(0),
            sha256: sha.to_lowercase(),
        }),
        _ => Err(say!("{name} no trae un hash con el que comprobarlo", "{name} has no hash to check it against")),
    }
}

fn unzip(archive: &Path, dest: &Path) -> Result<(), String> {
    let file = fs::File::open(archive).map_err(|e| e.to_string())?;
    zip::ZipArchive::new(file)
        .and_then(|mut z| z.extract(dest))
        .map_err(|e| say!("No se pudo descomprimir: {e}", "Could not unzip it: {e}"))
}

/// Saca el programa de ffmpeg de como venga empaquetado.
#[cfg(windows)]
fn unpack_ffmpeg(archive: &Path, mut out: fs::File) -> io::Result<()> {
    io::copy(&mut flate2::read::GzDecoder::new(fs::File::open(archive)?), &mut out).map(|_| ())
}
#[cfg(target_os = "linux")]
fn unpack_ffmpeg(archive: &Path, out: fs::File) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    out.set_permissions(fs::Permissions::from_mode(0o755))?;
    let done = hidden(Command::new("tar")).arg("-xJOf").arg(archive).args(["--wildcards", "*/bin/ffmpeg"]).stdout(out).output()?;
    if done.status.success() { Ok(()) } else { Err(io::Error::other(String::from_utf8_lossy(&done.stderr).trim().to_string())) }
}

fn node_on_path() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let exe = std::env::split_paths(&path)
        .map(|p| p.join(names::NODE))
        .find(|p| p.is_file())?;
    let out = hidden(Command::new(&exe)).arg("--version").output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let major: u32 = text.trim().trim_start_matches('v').split('.').next()?.parse().ok()?;
    (major >= MIN_NODE).then_some(exe)
}

impl Engines {
    pub fn new(dir: PathBuf, app: AppHandle) -> Self {
        let _ = fs::create_dir_all(&dir);
        let engines = Self { dir, app, state: Mutex::default(), node: OnceLock::new() };
        engines.sweep();
        engines
    }

    fn version(&self) -> Option<String> {
        let v = fs::read_to_string(self.dir.join("yt-dlp.version")).ok()?;
        let v = v.trim().to_string();
        self.ytdlp_dir(&v).join(names::YTDLP).is_file().then_some(v)
    }

    fn ytdlp_dir(&self, version: &str) -> PathBuf {
        self.dir.join(format!("yt-dlp-{version}"))
    }

    pub fn ytdlp(&self) -> Option<PathBuf> {
        self.version().map(|v| self.ytdlp_dir(&v).join(names::YTDLP))
    }

    pub fn ffmpeg(&self) -> PathBuf {
        self.dir.join(names::FFMPEG)
    }

    fn js(&self) -> Option<(&'static str, PathBuf)> {
        if let Some(node) = self.node.get_or_init(node_on_path) {
            return Some(("node", node.clone()));
        }
        let deno = self.dir.join(names::DENO);
        deno.is_file().then_some(("deno", deno))
    }

    pub fn js_args(&self) -> Vec<String> {
        match self.js() {
            Some((name, path)) => vec![
                "--no-js-runtimes".into(),
                "--js-runtimes".into(),
                format!("{name}:{}", path.display()),
            ],
            None => vec![],
        }
    }

    pub fn state(&self) -> EngineState {
        self.state.lock().unwrap().clone()
    }

    fn update(&self, f: impl FnOnce(&mut EngineState)) {
        let mut s = self.state.lock().unwrap();
        f(&mut s);
        let _ = self.app.emit("engines", s.clone());
    }

    /// Restos de versiones viejas. Solo al arrancar, cuando nadie las usa.
    fn sweep(&self) {
        let Some(current) = self.version() else { return };
        let keep = format!("yt-dlp-{current}");
        for entry in fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with("yt-dlp-") && name != keep {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }

    /// Deja todo listo. Con `check_updates`, además busca un yt-dlp más nuevo.
    pub fn prepare(&self, check_updates: bool) {
        {
            let mut s = self.state.lock().unwrap();
            if s.busy {
                return;
            }
            s.busy = true;
            s.error = None;
        }
        self.refresh();
        let result = self.install(check_updates);
        self.refresh();
        self.update(|s| {
            s.busy = false;
            s.step = None;
            s.error = result.err();
        });
    }

    fn refresh(&self) {
        let version = self.version();
        let js = self.js().map(|(n, _)| n.to_string());
        let ready = version.is_some() && js.is_some() && self.ffmpeg().is_file();
        self.update(|s| {
            s.ready = ready;
            s.version = version;
            s.js = js;
        });
    }

    fn install(&self, check_updates: bool) -> Result<(), String> {
        if !self.ffmpeg().is_file() {
            let (repo, name) = names::FFMPEG_FROM;
            let packed = self.download("ffmpeg", &latest(repo, name)?)?;
            let part = self.dir.join("ffmpeg.part");
            let out = fs::File::create(&part).map_err(|e| e.to_string())?;
            unpack_ffmpeg(&packed, out).map_err(|e| say!("No se pudo descomprimir: {e}", "Could not unzip it: {e}"))?;
            fs::rename(&part, self.ffmpeg()).map_err(|e| e.to_string())?;
            let _ = fs::remove_file(packed);
        }
        if self.js().is_none() {
            let a = latest("denoland/deno", names::DENO_ZIP)?;
            let zip = self.download("Deno", &a)?;
            unzip(&zip, &self.dir)?;
            let _ = fs::remove_file(zip);
        }
        let current = self.version();
        if current.is_none() || check_updates {
            let a = latest("yt-dlp/yt-dlp", names::YTDLP_ZIP)?;
            if a.tag.is_empty() || !a.tag.chars().all(|c| c.is_ascii_digit() || c == '.') {
                return Err(say!("yt-dlp ha publicado una versión con un nombre inesperado", "yt-dlp has published a version with an unexpected name"));
            }
            if current.as_deref() != Some(a.tag.as_str()) {
                let zip = self.download("yt-dlp", &a)?;
                let dest = self.ytdlp_dir(&a.tag);
                let _ = fs::remove_dir_all(&dest);
                unzip(&zip, &dest)?;
                let _ = fs::remove_file(zip);
                let ok = hidden(Command::new(dest.join(names::YTDLP)))
                    .arg("--version")
                    .stdout(Stdio::null())
                    .status()
                    .is_ok_and(|s| s.success());
                if !ok {
                    let _ = fs::remove_dir_all(&dest);
                    return Err(say!("El yt-dlp descargado no arranca; se conserva el anterior", "The downloaded yt-dlp does not start; keeping the previous one"));
                }
                fs::write(self.dir.join("yt-dlp.version"), &a.tag).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }

    fn download(&self, label: &str, asset: &Asset) -> Result<PathBuf, String> {
        self.update(|s| {
            s.step = Some(label.into());
            s.done = 0;
            s.total = asset.size;
        });
        let path = self.dir.join(format!("{label}.download"));
        let fail = |e: io::Error| say!("Se cortó la descarga de {label}: {e}", "The {label} download was cut off: {e}");
        let mut body = http()
            .get(&asset.url)
            .call()
            .map_err(|e| say!("No se pudo descargar {label}: {e}", "Could not download {label}: {e}"))?
            .into_reader();
        let mut file = fs::File::create(&path).map_err(fail)?;
        let mut hash = Sha256::new();
        let mut buf = vec![0u8; 128 * 1024];
        let (mut done, mut last) = (0u64, Instant::now());
        loop {
            let n = body.read(&mut buf).map_err(fail)?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
            file.write_all(&buf[..n]).map_err(fail)?;
            done += n as u64;
            if last.elapsed() > Duration::from_millis(150) {
                last = Instant::now();
                self.update(|s| s.done = done);
            }
        }
        if format!("{:x}", hash.finalize()) != asset.sha256 {
            let _ = fs::remove_file(&path);
            return Err(say!("{label} ha llegado dañado: el hash no coincide", "{label} arrived damaged: the hash does not match"));
        }
        self.update(|s| s.done = done);
        Ok(path)
    }
}
