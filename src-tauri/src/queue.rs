//! Cola de descargas. Cada trabajo es un proceso de yt-dlp vigilado por un hilo.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;

use crate::{
    cookies,
    engines::Engines,
    hidden,
    info::{clean_error, valid},
    kill_tree,
    lang::say,
    leash,
    store::{HistoryEntry, Settings, Store},
};

const MAX_ATTEMPTS: u32 = 3;
const RETRY_SECS: [u64; 2] = [4, 12];
/// Las direcciones que devuelve YouTube caducan; pasado esto se vuelve a preguntar.
const INFO_FRESH: Duration = Duration::from_secs(30 * 60);

const PROGRESS: &str = "@@LZP@@";
const META: &str = "@@LZM@@";
const FILE: &str = "@@LZF@@";

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Job {
    pub id: String,
    pub url: String,
    pub title: String,
    pub uploader: Option<String>,
    pub thumbnail: Option<String>,
    pub duration: Option<f64>,
    pub format: String,
    pub video_quality: String,
    /// Lado corto de la calidad elegida, si se conoce: en una panorámica «1080» son 804.
    pub res: Option<u32>,
    pub audio_quality: String,
    pub trim_start: Option<u64>,
    pub trim_end: Option<u64>,
    pub is_live: bool,
    pub playlist_title: Option<String>,
    pub playlist_index: Option<u32>,
    pub info_file: Option<String>,
    /// Qué vídeo, si la publicación lleva varios.
    pub item: Option<u32>,
    /// Su código va en el nombre: hay otro vídeo distinto que se llama igual.
    pub tagged: bool,
    /// Dirección oficial, según el sitio. `url` es la que se pegó.
    pub page: Option<String>,
    /// La ha pedido un móvil, y se la va a llevar.
    pub phone: bool,
    /// queued | running | retrying | paused | done | error
    pub status: String,
    /// read | download | convert
    pub stage: String,
    pub percent: Option<f64>,
    pub downloaded: Option<u64>,
    pub total: Option<u64>,
    pub speed: Option<f64>,
    pub eta: Option<f64>,
    pub attempts: u32,
    pub file: Option<String>,
    pub bytes: Option<u64>,
    /// El fichero ya estaba en la carpeta y no se ha bajado nada.
    pub existed: bool,
    pub error: Option<String>,
    /// Cambia en cada arranque: distingue el proceso vigente de uno ya matado.
    #[serde(skip)]
    pub(crate) run: u64,
    /// Bytes de las pistas ya terminadas (vídeo y audio llegan por separado).
    #[serde(skip)]
    pub(crate) base: u64,
}

pub struct Queue {
    app: AppHandle,
    jobs: Mutex<Vec<Job>>,
    pids: Mutex<HashMap<String, u32>>,
    runs: Mutex<u64>,
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn transient(msg: &str) -> bool {
    let m = msg.to_lowercase();
    let any = |l: &[&str]| l.iter().any(|x| m.contains(x));
    !any(&["private", "unavailable", "not available", "no longer", "sign in", "log in", "unsupported url",
        "copyright", "age-restricted", "requested format", "no space left"])
        && any(&["timed out", "timeout", "connection", "network", "unable to download", "http error 5",
            "http error 403", "http error 429", "incomplete", "ssl", "getaddrinfo", "unable to rename", "winerror 32"])
}

fn clock(total: u64) -> String {
    format!("{:02}:{:02}:{:02}", total / 3600, total % 3600 / 60, total % 60)
}

fn folder_name(name: &str) -> String {
    let clean: String = name.chars().filter(|c| !c.is_control() && !r#"<>:"/\|?*"#.contains(*c)).take(100).collect();
    let clean = clean.trim().trim_end_matches(['.', ' ']);
    if clean.is_empty() { say!("Lista", "Playlist") } else { clean.into() }
}

/// Instagram llama «Video by fulano» a todo lo de fulano; Facebook hace algo parecido.
fn same_titles(url: &str) -> bool {
    let h = cookies::host(url);
    ["instagram.com", "facebook.com", "fb.watch", "threads.net", "threads.com"].iter().any(|d| h == *d || h.ends_with(&format!(".{d}")))
}

fn template(job: &Job, s: &Settings, base: &Path) -> PathBuf {
    let mut dir = base.to_path_buf();
    if let (Some(list), true) = (&job.playlist_title, s.organize_by_playlist) {
        dir.push(folder_name(list));
    }
    // Los % de la carpeta se doblan: para yt-dlp todo esto es una plantilla.
    let dir = PathBuf::from(dir.to_string_lossy().replace('%', "%%"));
    // Sin número propio, el que ponga yt-dlp si resulta que había varios vídeos.
    let index = match job.playlist_index {
        Some(i) => format!("{i:02} - "),
        None if job.phone => String::new(),
        None => "%(playlist_index&{} - |)s".into(),
    };
    // Dos versiones del mismo vídeo no pueden pisarse el nombre.
    let mut tag = String::new();
    if job.tagged || same_titles(&job.url) {
        tag += " [%(id)s]";
    }
    if job.format != "mp3" && job.video_quality != "best" {
        tag += &format!(" ({}p)", job.video_quality);
    }
    if job.trim_start.is_some() || job.trim_end.is_some() {
        let end = job.trim_end.map_or_else(|| say!("final", "end"), |e| clock(e).replace(':', "."));
        let start = clock(job.trim_start.unwrap_or(0)).replace(':', ".");
        tag += &say!(" [{start} a {end}]", " [{start} to {end}]");
    }
    dir.join(format!("{index}%(title).150B{tag}.%(ext)s"))
}

pub fn build_args(job: &Job, s: &Settings, out: &Path, ffmpeg: &Path, info: Option<&str>) -> Vec<String> {
    let mut a: Vec<String> = ["--ignore-config", "--no-playlist", "--no-mtime", "--newline", "--no-color",
        "--no-simulate", "--no-quiet", "--progress", "--concurrent-fragments", "4", "--progress-template"]
        .map(String::from)
        .to_vec();
    a.push(format!("download:{PROGRESS}%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s|%(progress.eta)s"));
    let mut add = |items: &[&str]| a.extend(items.iter().map(|x| x.to_string()));

    add(&["--print", &format!("before_dl:{META}%(.{{title,uploader,channel,thumbnail,duration,filesize_approx,webpage_url}})j")]);
    add(&["--print", &format!("after_move:{FILE}%(filepath)j")]);
    add(&["--ffmpeg-location", &ffmpeg.to_string_lossy()]);
    add(&["-o", &template(job, s, out).to_string_lossy()]);

    if let Some(n) = job.item {
        add(&["--playlist-items", &n.to_string()]);
    }
    if job.phone {
        // Nadie ha leído antes el enlace: de un perfil o un carrusel, solo el primer vídeo que se
        // pueda bajar, y nada de directos, que no acabarían nunca.
        add(&["--max-downloads", "1", "--match-filters", "!is_live"]);
    }
    if job.is_live {
        add(&["--hls-use-mpegts"]);
    } else if job.trim_start.is_some() || job.trim_end.is_some() {
        let end = job.trim_end.map_or("inf".into(), clock);
        add(&["--download-sections", &format!("*{}-{end}", clock(job.trim_start.unwrap_or(0))), "--force-keyframes-at-cuts"]);
    }
    if s.speed_limit > 0 {
        add(&["--limit-rate", &format!("{}K", s.speed_limit)]);
    }

    if job.format == "mp3" {
        let q = if ["320", "256", "192", "128"].contains(&job.audio_quality.as_str()) { &job.audio_quality } else { "320" };
        add(&["-f", "ba/b", "-x", "--audio-format", "mp3", "--audio-quality", &format!("{q}K"), "--embed-metadata", "--embed-thumbnail", "--convert-thumbnails", "jpg"]);
    } else {
        // Sin la copia con marca de agua de TikTok, salvo que no haya otra.
        let clean = "[format_note!*=watermark]";
        add(&["-f", &format!("bv*{clean}+ba/b{clean}/bv*+ba/b")]);
        // Para yt-dlp «res:1080» es «lo mejor que no pase de 1080», por el lado corto.
        // A igual resolución, H.264 y AAC: se abren en cualquier parte.
        let cap = job.video_quality.parse::<u32>().ok().map(|q| job.res.unwrap_or(q));
        let res = cap.map_or("res".into(), |r| format!("res:{r}"));
        // En un móvil, antes que nada, que se abra: un iPhone no guarda en Fotos otra cosa que H.264.
        let order = if job.phone { format!("vcodec:h264,{res},fps,acodec:aac") } else { format!("{res},fps,vcodec:h264,acodec:aac") };
        add(&["-S", &order, "--merge-output-format", "mp4", "--embed-metadata"]);
        if s.subtitles != "off" && !job.is_live {
            // Si el sitio niega los subtítulos (YouTube lo hace a menudo), el vídeo se baja igual.
            add(&["--ignore-errors"]);
            add(&["--write-subs", "--write-auto-subs", "--sub-langs", &s.subtitle_langs]);
            if s.subtitles == "embed" {
                add(&["--embed-subs"]);
            } else {
                add(&["--convert-subs", "srt"]);
            }
        }
    }
    add(&cookies::args(s, &job.url).iter().map(String::as_str).collect::<Vec<_>>());
    match info {
        Some(file) => add(&["--load-info-json", file]),
        None => add(&["--", &job.url]),
    }
    a
}

fn number(s: Option<&str>) -> Option<f64> {
    s?.trim().parse::<f64>().ok().filter(|n| n.is_finite())
}

/// Aplica una línea de yt-dlp al trabajo. Devuelve si conviene avisar ya.
fn apply_line(job: &mut Job, line: &str) -> bool {
    if let Some(rest) = line.strip_prefix(PROGRESS) {
        let f: Vec<&str> = rest.split('|').collect();
        let field = |i: usize| number(f.get(i).copied());
        let done = field(0).unwrap_or(0.0) as u64;
        let size = field(1).or(field(2));
        job.speed = field(3);
        job.eta = field(4);
        job.downloaded = Some(job.base + done);
        // El total anunciado abarca todas las pistas; nunca menos que lo visible.
        let total = job.total.unwrap_or(0).max(job.base + size.unwrap_or(0.0) as u64);
        if total > 0 && !job.is_live {
            job.total = Some(total);
            let pct = ((job.base + done) as f64 / total as f64 * 100.0).min(100.0);
            job.percent = Some(pct.max(job.percent.unwrap_or(0.0)));
        }
        return false;
    }
    if let Some(rest) = line.strip_prefix(META) {
        if let Ok(v) = serde_json::from_str::<Value>(rest) {
            let s = |k: &str| v[k].as_str().map(String::from);
            job.title = s("title").unwrap_or_else(|| job.title.clone());
            job.uploader = s("uploader").or(s("channel")).or(job.uploader.take());
            job.thumbnail = job.thumbnail.take().or(s("thumbnail"));
            job.duration = v["duration"].as_f64().or(job.duration);
            job.page = s("webpage_url").filter(|u| valid(u));
            // Con recorte, el peso del vídeo entero engañaría.
            if job.trim_start.is_none() && job.trim_end.is_none() {
                job.total = v["filesize_approx"].as_f64().map(|n| n as u64);
            }
        }
        job.stage = "download".into();
        return true;
    }
    if let Some(rest) = line.strip_prefix(FILE) {
        job.file = serde_json::from_str(rest).ok();
        return false;
    }
    if line.starts_with("[download] Destination:") {
        job.base = job.downloaded.unwrap_or(0);
        job.stage = "download".into();
        return true;
    }
    if line.starts_with("[download]") && line.contains("has already been downloaded") {
        job.existed = true;
        return false;
    }
    if ["[Merger]", "[ExtractAudio]", "[EmbedThumbnail]", "[Metadata]", "[Fixup"].iter().any(|p| line.starts_with(p)) {
        let changed = job.stage != "convert";
        job.stage = "convert".into();
        job.speed = None;
        job.eta = None;
        return changed;
    }
    false
}

/// Cómo ha acabado yt-dlp. Con `--max-downloads` sale con 101 al llegar al tope, que es ir bien;
/// y si se salta el vídeo (un directo, un perfil vacío), dice que ha ido bien sin bajar nada.
fn outcome(job: &Job, code: Option<i32>, saved: bool, stderr: &str) -> Result<(), String> {
    match code {
        Some(0 | 101) if job.phone && !saved => Err(say!(
            "Ahí no hay un vídeo que se pueda guardar en el móvil. Si es un directo, pídelo en el ordenador.",
            "There is no video there that can be saved on the phone. If it is a live stream, ask for it on the computer."
        )),
        Some(0) => Ok(()),
        Some(101) if job.phone => Ok(()),
        _ => Err(clean_error(stderr)),
    }
}

impl Queue {
    pub fn new(app: AppHandle, jobs: Vec<Job>) -> Self {
        Self { app, jobs: Mutex::new(jobs), pids: Mutex::default(), runs: Mutex::new(0) }
    }

    pub fn list(&self) -> Vec<Job> {
        self.jobs.lock().unwrap().clone()
    }

    fn changed(&self) {
        let jobs = self.list();
        let _ = self.app.emit("queue", &jobs);
        self.app.state::<Store>().save_queue(&jobs);
    }

    fn kill(&self, id: &str) {
        let pid = self.pids.lock().unwrap().remove(id);
        if let Some(pid) = pid {
            kill_tree(pid);
        }
    }

    pub fn add(self: &Arc<Self>, items: Vec<Job>) {
        {
            let mut jobs = self.jobs.lock().unwrap();
            for item in items.into_iter().filter(|i| valid(&i.url)) {
                let mut runs = self.runs.lock().unwrap();
                *runs += 1;
                let title = if item.title.is_empty() { item.url.clone() } else { item.title };
                jobs.push(Job { id: format!("{}-{runs}", now()), title, status: "queued".into(), stage: "read".into(), ..item });
            }
        }
        self.pump();
    }

    pub fn pause(self: &Arc<Self>, id: &str) {
        if let Some(j) = self.jobs.lock().unwrap().iter_mut().find(|j| j.id == id) {
            if matches!(j.status.as_str(), "running" | "queued" | "retrying") {
                j.status = "paused".into();
                j.speed = None;
                j.eta = None;
                j.run = 0;
            }
        }
        self.kill(id);
        self.pump();
    }

    pub fn resume(self: &Arc<Self>, id: &str) {
        if let Some(j) = self.jobs.lock().unwrap().iter_mut().find(|j| j.id == id) {
            if matches!(j.status.as_str(), "paused" | "error" | "retrying") {
                j.status = "queued".into();
                j.error = None;
                j.attempts = 0;
            }
        }
        self.pump();
    }

    pub fn remove(self: &Arc<Self>, id: &str) {
        self.jobs.lock().unwrap().retain(|j| j.id != id);
        self.kill(id);
        self.pump();
    }

    pub fn clear_done(self: &Arc<Self>) {
        self.jobs.lock().unwrap().retain(|j| j.status != "done");
        self.changed();
    }

    /// Al cerrar: guarda por dónde iba. Lo que esté bajando muere con la aplicación.
    pub fn shutdown(&self) {
        for j in self.jobs.lock().unwrap().iter_mut() {
            j.run = 0;
        }
        self.app.state::<Store>().save_queue(&self.list());
    }

    /// Arranca lo pendiente hasta llenar el cupo.
    pub fn pump(self: &Arc<Self>) {
        let limit = self.app.state::<Store>().settings().concurrency;
        if self.app.state::<Engines>().state().ready {
            let mut jobs = self.jobs.lock().unwrap();
            let mut running = jobs.iter().filter(|j| j.status == "running").count();
            for j in jobs.iter_mut().filter(|j| j.status == "queued") {
                if running >= limit {
                    break;
                }
                running += 1;
                let mut runs = self.runs.lock().unwrap();
                *runs += 1;
                j.run = *runs;
                j.status = "running".into();
                j.stage = "read".into();
                j.attempts += 1;
                j.base = 0;
                j.percent = None;
                j.downloaded = None;
                j.total = None;
                j.file = None;
                j.existed = false;
                let (queue, job) = (self.clone(), j.clone());
                thread::spawn(move || queue.run(job));
            }
        }
        self.changed();
    }

    /// Modifica el trabajo solo si este proceso sigue siendo el vigente.
    fn with<T>(&self, id: &str, run: u64, f: impl FnOnce(&mut Job) -> T) -> Option<T> {
        self.jobs.lock().unwrap().iter_mut().find(|j| j.id == id && j.run == run).map(f)
    }

    fn run(self: Arc<Self>, job: Job) {
        let result = self.execute(&job);
        let settings = self.app.state::<Store>().settings();
        let (id, run) = (job.id.clone(), job.run);

        let finished = self.with(&id, run, |j| {
            j.speed = None;
            j.eta = None;
            match result {
                Ok(()) => {
                    j.status = "done".into();
                    j.percent = Some(100.0);
                    j.bytes = j.file.as_ref().and_then(|f| fs::metadata(f).ok()).map(|m| m.len());
                }
                Err(raw) => {
                    let retry = j.attempts < MAX_ATTEMPTS && transient(&raw);
                    j.status = if retry { "retrying" } else { "error" }.into();
                    j.error = Some(cookies::explain(&raw, &settings, &j.url));
                }
            }
            j.clone()
        });
        let Some(j) = finished else { return }; // pausado o quitado
        self.pids.lock().unwrap().remove(&id);

        if j.status == "done" && j.existed && !j.tagged && self.taken(&j) {
            self.with(&id, run, |j| {
                j.tagged = true;
                j.attempts = 0;
                j.status = "queued".into();
            });
            return self.pump();
        }
        if j.status == "done" {
            self.record(&j, &settings);
        } else if j.status == "retrying" {
            let queue = self.clone();
            let wait = RETRY_SECS[(j.attempts as usize - 1).min(1)];
            thread::spawn(move || {
                thread::sleep(Duration::from_secs(wait));
                let again = queue.with(&id, run, |j| {
                    let waiting = j.status == "retrying";
                    if waiting {
                        j.status = "queued".into();
                        j.error = None;
                    }
                    waiting
                });
                if again == Some(true) {
                    queue.pump();
                }
            });
        }
        self.pump();
    }

    /// ¿El fichero que ya estaba es de otro vídeo que se llama igual?
    fn taken(&self, j: &Job) -> bool {
        let page = j.page.as_ref().unwrap_or(&j.url);
        j.file.is_some() && self.app.state::<Store>().history().iter().any(|h| h.file == j.file && h.url != *page)
    }

    fn record(&self, j: &Job, s: &Settings) {
        let entry = HistoryEntry {
            id: j.id.clone(),
            title: j.title.clone(),
            uploader: j.uploader.clone(),
            thumbnail: j.thumbnail.clone(),
            url: j.page.clone().unwrap_or_else(|| j.url.clone()),
            format: j.format.clone(),
            quality: if j.format == "mp3" { j.audio_quality.clone() } else { j.video_quality.clone() },
            duration: j.duration,
            file: j.file.clone(),
            bytes: j.bytes,
            completed_at: now(),
        };
        let history = self.app.state::<Store>().edit_history(|h| h.insert(0, entry));
        let _ = self.app.emit("history", history);
        let focused = self.app.get_webview_window("main").is_some_and(|w| w.is_focused().unwrap_or(false));
        if s.notifications && !focused {
            let _ = self.app.notification().builder().title(say!("Descarga terminada", "Download finished")).body(&j.title).show();
        }
    }

    fn execute(&self, job: &Job) -> Result<(), String> {
        let engines = self.app.state::<Engines>();
        let settings = self.app.state::<Store>().settings();
        let exe = engines.ytdlp().ok_or_else(|| say!("Falta yt-dlp", "yt-dlp is missing"))?;
        let out = crate::output_dir(&self.app, &settings);

        // Lo que ya se leyó al pegar el enlace vale para el primer intento.
        let info = job.info_file.as_deref().filter(|f| {
            job.attempts <= 1
                && fs::metadata(f)
                    .and_then(|m| m.modified())
                    .is_ok_and(|t| t.elapsed().is_ok_and(|e| e < INFO_FRESH))
        });
        let mut args = engines.js_args();
        args.extend(build_args(job, &settings, &out, &engines.ffmpeg(), info));

        let mut child = hidden(Command::new(exe))
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| say!("No se pudo abrir yt-dlp: {e}", "Could not open yt-dlp: {e}"))?;
        leash::tie(&child);
        // Se apunta con la cola bloqueada: si acaban de pausarlo, muere aquí.
        let alive = self.with(&job.id, job.run, |_| {
            self.pids.lock().unwrap().insert(job.id.clone(), child.id());
        });
        if alive.is_none() {
            kill_tree(child.id());
        }

        let mut stderr = child.stderr.take().unwrap();
        let errors = thread::spawn(move || {
            let mut b = vec![];
            let _ = stderr.read_to_end(&mut b);
            String::from_utf8_lossy(&b).to_string()
        });

        let mut reader = BufReader::new(child.stdout.take().unwrap());
        let mut buf = vec![];
        let mut last = Instant::now();
        while reader.read_until(b'\n', &mut buf).is_ok_and(|n| n > 0) {
            let line = String::from_utf8_lossy(&buf).trim_end().to_string();
            buf.clear();
            let Some((now, snapshot)) = self.with(&job.id, job.run, |j| (apply_line(j, &line), j.clone())) else { continue };
            // Muchas líneas por segundo; pantalla solo necesita unas pocas.
            if now || last.elapsed() > Duration::from_millis(200) {
                last = Instant::now();
                let _ = self.app.emit("job", snapshot);
            }
        }
        let status = child.wait().map_err(|e| e.to_string())?;
        let stderr = errors.join().unwrap_or_default();
        let saved = self.with(&job.id, job.run, |j| j.file.is_some()).unwrap_or(false);
        outcome(job, status.code(), saved, &stderr)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job() -> Job {
        Job { url: "https://a.com/v".into(), format: "mp4".into(), video_quality: "best".into(), ..Default::default() }
    }

    fn args(j: &Job, info: Option<&str>) -> Vec<String> {
        build_args(j, &Settings::default(), Path::new(r"C:\50% off"), Path::new("ff.exe"), info)
    }

    #[test]
    fn la_url_va_siempre_tras_el_separador() {
        let a = args(&job(), None);
        assert_eq!(a[a.len() - 2..], ["--".to_string(), "https://a.com/v".to_string()]);
        assert!(!args(&job(), Some("x.json")).contains(&"https://a.com/v".to_string()));
    }

    #[test]
    fn sin_subtitulos_tambien_hay_video() {
        let s = Settings { subtitles: "embed".into(), ..Default::default() };
        let con = build_args(&job(), &s, Path::new("C:/x"), Path::new("C:/f"), None);
        assert!(con.contains(&"--ignore-errors".to_string()));
        assert!(!args(&job(), None).contains(&"--ignore-errors".to_string()));
    }

    #[test]
    fn la_calidad_es_un_tope() {
        let mut j = job();
        assert!(args(&j, None).contains(&"res,fps,vcodec:h264,acodec:aac".to_string()));
        j.video_quality = "720".into();
        assert!(args(&j, None).contains(&"res:720,fps,vcodec:h264,acodec:aac".to_string()));
        j.res = Some(536);
        assert!(args(&j, None).contains(&"res:536,fps,vcodec:h264,acodec:aac".to_string()));
        j.phone = true;
        assert!(args(&j, None).contains(&"vcodec:h264,res:536,fps,acodec:aac".to_string()));
    }

    #[test]
    fn desde_el_movil_un_solo_video_y_nada_de_directos() {
        let movil = Job { phone: true, tagged: true, ..job() };
        for x in ["--max-downloads", "!is_live"] {
            assert!(args(&movil, None).contains(&x.to_string()) && !args(&job(), None).contains(&x.to_string()), "{x}");
        }
        assert!(template(&movil, &Settings::default(), Path::new(r"C:\a")).to_string_lossy().ends_with(r"\%(title).150B [%(id)s].%(ext)s"));
        assert_eq!(outcome(&movil, Some(101), true, ""), Ok(()));
        assert_eq!(outcome(&movil, Some(0), true, ""), Ok(()));
        assert!(outcome(&movil, Some(0), false, "").unwrap_err().contains("directo"));
        assert!(outcome(&movil, Some(1), true, "ERROR: x").is_err());
        assert_eq!(outcome(&job(), Some(0), false, ""), Ok(()));
        assert!(outcome(&job(), Some(101), true, "ERROR: x").is_err());
    }

    #[test]
    fn nombres_distintos_para_versiones_distintas() {
        let s = Settings::default();
        let mut j = job();
        let entero = template(&j, &s, Path::new(r"C:\50% off"));
        assert!(entero.to_string_lossy().starts_with(r"C:\50%% off\"));
        j.video_quality = "720".into();
        j.trim_start = Some(65);
        let otro = template(&j, &s, Path::new(r"C:\50% off"));
        assert!(otro.to_string_lossy().ends_with("(720p) [00.01.05 a final].%(ext)s"));
        crate::lang::set("en");
        assert!(template(&j, &s, Path::new("C:")).to_string_lossy().ends_with("(720p) [00.01.05 to end].%(ext)s"));
        j = Job { url: "https://www.instagram.com/p/x/".into(), playlist_index: Some(2), ..job() };
        assert!(template(&j, &s, Path::new("C:")).to_string_lossy().ends_with("02 - %(title).150B [%(id)s].%(ext)s"));
    }

    #[test]
    fn el_progreso_no_retrocede_entre_pistas() {
        let mut j = job();
        apply_line(&mut j, r#"@@LZM@@{"title": "T\u00edtulo", "filesize_approx": 1000}"#);
        assert_eq!(j.title, "Título");
        apply_line(&mut j, "[download] Destination: a.f1.mp4");
        apply_line(&mut j, "@@LZP@@900|900|NA|5.5|2");
        assert_eq!((j.percent, j.speed, j.eta), (Some(90.0), Some(5.5), Some(2.0)));
        apply_line(&mut j, "[download] Destination: a.f2.m4a");
        apply_line(&mut j, "@@LZP@@50|NA|100|NA|NA");
        assert_eq!((j.percent, j.speed), (Some(95.0), None));
        apply_line(&mut j, r#"@@LZF@@"C:\\a\\\u00f1.mp4""#);
        assert_eq!(j.file.as_deref(), Some(r"C:\a\ñ.mp4"));
    }

    #[test]
    fn solo_reintenta_lo_pasajero() {
        assert!(transient("Read timed out"));
        assert!(!transient("Unable to download: Private video"));
    }
}
