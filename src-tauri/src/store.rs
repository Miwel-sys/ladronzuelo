//! Ajustes, historial y cola en JSON plano, con escritura atómica.
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};

use crate::{lang, queue::Job};

const HISTORY_LIMIT: usize = 500;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub output_dir: Option<String>,
    pub concurrency: usize,
    pub format: String,
    pub video_quality: String,
    pub audio_quality: String,
    pub organize_by_playlist: bool,
    pub clipboard_watch: bool,
    pub notifications: bool,
    pub auto_update: bool,
    pub hotkey: bool,
    /// KB/s; 0 es sin límite.
    pub speed_limit: u32,
    pub skip_downloaded: bool,
    /// off | embed | file
    pub subtitles: String,
    pub subtitle_langs: String,
    pub cookies_browser: String,
    /// auth (solo donde hace falta) | all
    pub cookies_scope: String,
    /// system | light | dark
    pub theme: String,
    /// system | es | en
    pub language: String,
    /// Dejar entrar al móvil nada más abrir la aplicación.
    pub phone: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            output_dir: None,
            concurrency: 2,
            format: "mp4".into(),
            video_quality: "best".into(),
            audio_quality: "320".into(),
            organize_by_playlist: true,
            clipboard_watch: true,
            notifications: true,
            auto_update: true,
            hotkey: true,
            speed_limit: 0,
            skip_downloaded: true,
            subtitles: "off".into(),
            subtitle_langs: if lang::windows_in_english() { "en" } else { "es,en" }.into(),
            cookies_browser: "off".into(),
            cookies_scope: "auth".into(),
            theme: "system".into(),
            language: "system".into(),
            phone: false,
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HistoryEntry {
    pub id: String,
    pub title: String,
    pub uploader: Option<String>,
    pub thumbnail: Option<String>,
    pub url: String,
    pub format: String,
    pub quality: String,
    pub duration: Option<f64>,
    pub file: Option<String>,
    pub bytes: Option<u64>,
    pub completed_at: u64,
}

/// Cómo quedó la ventana la última vez, en píxeles lógicos.
#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct WindowShape {
    pub width: f64,
    pub height: f64,
    pub maximized: bool,
}

pub struct Store {
    dir: PathBuf,
    settings: Mutex<Settings>,
    history: Mutex<Vec<HistoryEntry>>,
    queue_file: Mutex<()>,
}

fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn write<T: Serialize>(path: &Path, data: &T) {
    let tmp = path.with_extension("tmp");
    let result = serde_json::to_vec_pretty(data)
        .map_err(std::io::Error::from)
        .and_then(|bytes| fs::write(&tmp, bytes))
        .and_then(|_| fs::rename(&tmp, path));
    if let Err(e) = result {
        eprintln!("No se pudo escribir {}: {e}", path.display());
    }
}

/// El idioma elegido, sin esperar a que Tauri esté en marcha: el cartel de carga ya lo necesita.
pub fn language(identifier: &str) -> String {
    let dir = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default().join(identifier);
    read::<Settings>(&dir.join("settings.json")).unwrap_or_default().language
}

/// Trae ajustes e historial de la versión 1 (Electron). Solo copia, y una vez.
fn import_v1(dir: &Path) {
    if dir.join("settings.json").exists() {
        return;
    }
    let Some(old) = dir.parent().map(|p| p.join("Ladronzuelo")) else { return };
    if let Some(s) = read::<Settings>(&old.join("settings.json")) {
        write(&dir.join("settings.json"), &s);
    }
    if let Some(h) = read::<Vec<HistoryEntry>>(&old.join("history.json")) {
        write(&dir.join("history.json"), &h);
    }
}

impl Store {
    pub fn new(dir: PathBuf) -> Self {
        let _ = fs::create_dir_all(dir.join("thumbs"));
        import_v1(&dir);
        Self {
            settings: Mutex::new(read(&dir.join("settings.json")).unwrap_or_default()),
            history: Mutex::new(read(&dir.join("history.json")).unwrap_or_default()),
            queue_file: Mutex::new(()),
            dir,
        }
    }

    pub fn thumbs(&self) -> PathBuf {
        self.dir.join("thumbs")
    }

    pub fn window(&self) -> Option<WindowShape> {
        read(&self.dir.join("window.json"))
    }

    pub fn set_window(&self, shape: WindowShape) {
        write(&self.dir.join("window.json"), &shape)
    }

    /// La llave de los móviles. Siempre la misma, para no tener que escanear cada vez.
    pub fn phone_key(&self, new: impl FnOnce() -> String) -> String {
        read(&self.dir.join("phone.json")).filter(|k: &String| k.len() >= 20 && k.bytes().all(|b| b.is_ascii_alphanumeric())).unwrap_or_else(|| {
            let key = new();
            self.set_phone_key(&key);
            key
        })
    }

    pub fn set_phone_key(&self, key: &str) {
        write(&self.dir.join("phone.json"), &key)
    }

    pub fn settings(&self) -> Settings {
        self.settings.lock().unwrap().clone()
    }

    pub fn set_settings(&self, mut next: Settings) -> Settings {
        next.concurrency = next.concurrency.clamp(1, 6);
        let mut current = self.settings.lock().unwrap();
        *current = next.clone();
        write(&self.dir.join("settings.json"), &*current);
        next
    }

    pub fn history(&self) -> Vec<HistoryEntry> {
        self.history.lock().unwrap().clone()
    }

    pub fn edit_history(&self, f: impl FnOnce(&mut Vec<HistoryEntry>)) -> Vec<HistoryEntry> {
        let mut h = self.history.lock().unwrap();
        f(&mut h);
        h.truncate(HISTORY_LIMIT);
        write(&self.dir.join("history.json"), &*h);
        h.clone()
    }

    /// Lo que estaba en marcha vuelve en pausa: yt-dlp retoma desde el `.part`.
    pub fn load_queue(&self) -> Vec<Job> {
        let mut jobs: Vec<Job> = read(&self.dir.join("queue.json")).unwrap_or_default();
        for j in &mut jobs {
            if matches!(j.status.as_str(), "running" | "retrying" | "queued") {
                j.status = "paused".into();
                j.speed = None;
                j.eta = None;
            }
        }
        jobs
    }

    pub fn save_queue(&self, jobs: &[Job]) {
        let _guard = self.queue_file.lock().unwrap();
        write(&self.dir.join("queue.json"), &jobs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Los ajustes guardados antes de que hubiera idiomas tienen que seguir valiendo.
    #[test]
    fn los_ajustes_de_antes_siguen_al_de_windows() {
        let s: Settings = serde_json::from_str(r#"{"concurrency": 4, "theme": "dark", "subtitleLangs": "fr"}"#).unwrap();
        assert_eq!((s.concurrency, s.theme.as_str(), s.subtitle_langs.as_str(), s.language.as_str()), (4, "dark", "fr", "system"));
        assert!(!s.phone);
    }

    #[test]
    fn la_llave_del_movil_se_queda() {
        let dir = std::env::temp_dir().join(format!("lz-llave-{}", std::process::id()));
        let key = || "a".repeat(24);
        assert_eq!(Store::new(dir.clone()).phone_key(key), key());
        let store = Store::new(dir.clone());
        assert_eq!(store.phone_key(|| "otra".into()), key());
        // Una a medio escribir no vale de puerta.
        store.set_phone_key("");
        assert_eq!(store.phone_key(key), key());
        fs::remove_dir_all(&dir).unwrap();
    }
}
