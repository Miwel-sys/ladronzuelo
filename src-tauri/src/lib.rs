mod art;
mod cookies;
mod engines;
mod info;
mod lang;
#[cfg_attr(target_os = "linux", path = "linux/leash.rs")]
mod leash;
mod queue;
#[cfg_attr(target_os = "linux", path = "linux/splash.rs")]
mod splash;
mod store;

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, OnceLock},
    thread,
    time::Duration,
};
use tauri::{AppHandle, Manager, PhysicalSize, RunEvent, State, WebviewWindow, Window, WindowEvent};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_opener::OpenerExt;

use art::Art;
use engines::{EngineState, Engines};
use lang::say;
use queue::{Job, Queue};
use sha2::{Digest, Sha256};
use store::{HistoryEntry, Settings, Store, WindowShape};

const HOTKEY: &str = "Ctrl+Shift+D";

/// Que no asome una consola negra con cada proceso.
#[cfg(windows)]
pub(crate) fn hidden(mut c: Command) -> Command {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::os::windows::process::CommandExt::creation_flags(&mut c, CREATE_NO_WINDOW);
    c
}

/// Cada proceso, en un grupo propio: así se cierra junto con todo lo que lance.
#[cfg(target_os = "linux")]
pub(crate) fn hidden(mut c: Command) -> Command {
    std::os::unix::process::CommandExt::process_group(&mut c, 0);
    // La AppImage pone por delante sus bibliotecas y sus programas, y no son para los de fuera.
    if let Some(ours) = std::env::var("APPDIR").ok().filter(|d| !d.is_empty()) {
        for (name, value) in std::env::vars_os() {
            match value.to_str().map(|v| (v, without(&ours, v))) {
                Some((all, rest)) if rest == all => continue,
                Some((_, rest)) if !rest.is_empty() => c.env(name, rest),
                Some(_) => c.env_remove(name),
                None => continue,
            };
        }
    }
    c
}

/// Una lista de carpetas, sin las que están dentro de `ours`.
#[cfg(target_os = "linux")]
fn without(ours: &str, list: &str) -> String {
    if !list.contains(ours) {
        return list.to_string();
    }
    list.split(':').filter(|p| !p.is_empty() && !p.starts_with(ours)).collect::<Vec<_>>().join(":")
}

/// Mata también a los hijos: yt-dlp lanza ffmpeg por su cuenta.
pub(crate) fn kill_tree(pid: u32) {
    #[cfg(windows)]
    let (exe, args) = ("taskkill", ["/pid", &pid.to_string(), "/t", "/f"]);
    #[cfg(target_os = "linux")]
    let (exe, args) = ("sh", ["-c", &format!("kill -s KILL -- -{pid}")]);
    let _ = hidden(Command::new(exe)).args(args).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

/// Un solo agente: reutiliza las conexiones ya abiertas.
pub(crate) fn http() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(15))
            .timeout_read(Duration::from_secs(30))
            .user_agent("Ladronzuelo")
            .build()
    })
}

/// Nombre de fichero estable para una dirección.
pub(crate) fn short_hash(text: &str) -> String {
    Sha256::digest(text).iter().take(12).map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn output_dir(app: &AppHandle, s: &Settings) -> PathBuf {
    match &s.output_dir {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        // En Linux puede no haber carpeta de descargas: entonces, la del usuario.
        _ => app.path().download_dir().or_else(|_| app.path().home_dir()).unwrap_or_default(),
    }
}

fn cache_dir(app: &AppHandle) -> PathBuf {
    let dir = app.path().app_cache_dir().unwrap_or_else(|_| std::env::temp_dir()).join("info");
    let _ = fs::create_dir_all(&dir);
    dir
}

type Q<'a> = State<'a, Arc<Queue>>;

// (async) saca cada orden del hilo de la ventana: nada de esto puede congelarla.

#[tauri::command(async)]
fn read_link(app: AppHandle, url: String, as_list: bool) -> Result<info::Info, String> {
    let settings = app.state::<Store>().settings();
    info::fetch(&app.state::<Engines>(), &settings, &cache_dir(&app), url.trim(), as_list)
}

/// Las listas hay que leerlas antes de bajar nada: se elige qué vídeos.
#[tauri::command]
fn is_list(url: String) -> bool {
    info::is_collection(url.trim())
}
#[tauri::command(async)]
fn cancel_read() {
    info::cancel()
}
#[tauri::command(async)]
fn peek_link(url: String) -> Option<info::Peek> {
    info::peek(url.trim())
}
#[tauri::command(async)]
fn art_get(store: State<Store>, url: String) -> Result<Art, String> {
    art::get(&store.thumbs(), &url)
}

#[tauri::command(async)]
fn queue_get(q: Q) -> Vec<Job> {
    q.list()
}
#[tauri::command(async)]
fn queue_add(q: Q, items: Vec<Job>) {
    q.add(items)
}
#[tauri::command(async)]
fn queue_pause(q: Q, id: String) {
    q.pause(&id)
}
#[tauri::command(async)]
fn queue_resume(q: Q, id: String) {
    q.resume(&id)
}
#[tauri::command(async)]
fn queue_remove(q: Q, id: String) {
    q.remove(&id)
}
#[tauri::command(async)]
fn queue_clear_done(q: Q) {
    q.clear_done()
}

#[tauri::command(async)]
fn settings_get(store: State<Store>) -> Settings {
    store.settings()
}
#[tauri::command(async)]
fn settings_set(app: AppHandle, q: Q, settings: Settings) -> Settings {
    let next = app.state::<Store>().set_settings(settings);
    lang::set(&next.language);
    register_hotkey(&app, next.hotkey);
    q.pump();
    next
}
/// El que toca de verdad, con «system» ya resuelto.
#[tauri::command]
fn language() -> &'static str {
    if lang::english() { "en" } else { "es" }
}
/// Wayland no deja que una aplicación escuche el teclado cuando no está delante.
#[tauri::command]
fn hotkey_works() -> bool {
    cfg!(windows) || std::env::var_os("WAYLAND_DISPLAY").is_none()
}
#[tauri::command(async)]
fn output_folder(app: AppHandle) -> String {
    output_dir(&app, &app.state::<Store>().settings()).to_string_lossy().to_string()
}
#[tauri::command(async)]
fn pick_folder(app: AppHandle) -> Option<String> {
    let start = output_dir(&app, &app.state::<Store>().settings());
    let picked = app.dialog().file().set_title(say!("Carpeta de descargas", "Downloads folder")).set_directory(start).blocking_pick_folder()?;
    Some(picked.into_path().ok()?.to_string_lossy().to_string())
}

#[tauri::command(async)]
fn history_get(store: State<Store>) -> Vec<HistoryEntry> {
    store.history()
}
#[tauri::command(async)]
fn history_remove(store: State<Store>, id: String) -> Vec<HistoryEntry> {
    store.edit_history(|h| h.retain(|e| e.id != id))
}
#[tauri::command(async)]
fn history_clear(store: State<Store>) -> Vec<HistoryEntry> {
    store.edit_history(Vec::clear)
}

fn gone() -> String {
    say!("El archivo ya no está ahí: se ha movido o borrado.", "The file is no longer there: it has been moved or deleted.")
}

/// Abre un archivo o una carpeta con el programa que tenga puesto cada uno.
#[cfg(windows)]
fn open_outside(app: &AppHandle, path: &Path) -> Result<(), String> {
    app.opener().open_path(path.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())
}
#[cfg(target_os = "linux")]
fn open_outside(_: &AppHandle, path: &Path) -> Result<(), String> {
    let folder = if path.is_dir() { path } else { path.parent().unwrap_or(path) };
    let mut child = hidden(Command::new("xdg-open"))
        .arg(path)
        .current_dir(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| say!("No se pudo abrir: {e}", "Could not open it: {e}"))?;
    // Puede durar lo mismo que el programa que abre.
    thread::spawn(move || child.wait());
    Ok(())
}

#[tauri::command(async)]
fn reveal(app: AppHandle, path: String) -> Result<(), String> {
    if !Path::new(&path).is_file() {
        return Err(gone());
    }
    let shown = app.opener().reveal_item_in_dir(&path).map_err(|e| e.to_string());
    // En Linux no todos los gestores de archivos saben señalar uno: entonces, la carpeta y ya.
    #[cfg(target_os = "linux")]
    let shown = shown.or_else(|_| open_outside(&app, Path::new(&path).parent().unwrap_or(Path::new("/"))));
    shown
}
#[tauri::command(async)]
fn play(app: AppHandle, path: String) -> Result<(), String> {
    let p = Path::new(&path);
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    // Solo se abre lo que esta app descarga, nunca un ejecutable.
    if !["mp4", "mp3", "mkv", "webm", "m4a", "ts", "mov"].contains(&ext.as_str()) {
        return Err(say!("Ese archivo no es un vídeo ni un audio.", "That file is neither a video nor audio."));
    }
    if !p.is_file() {
        return Err(gone());
    }
    open_outside(&app, p)
}
#[tauri::command(async)]
fn open_folder(app: AppHandle) -> Result<(), String> {
    open_outside(&app, Path::new(&output_folder(app.clone())))
}

#[tauri::command(async)]
fn browsers() -> Vec<cookies::Browser> {
    cookies::installed()
}
#[tauri::command(async)]
fn clipboard_link(app: AppHandle) -> Option<String> {
    let text = app.clipboard().read_text().ok()?;
    let text = text.trim();
    info::valid(text).then(|| text.to_string())
}
#[tauri::command(async)]
fn engines_get(e: State<Engines>) -> EngineState {
    e.state()
}
#[tauri::command(async)]
fn engines_update(app: AppHandle) {
    prepare(&app, true);
}

fn prepare(app: &AppHandle, check_updates: bool) {
    app.state::<Engines>().prepare(check_updates);
    app.state::<Arc<Queue>>().pump();
}

fn register_hotkey(app: &AppHandle, on: bool) {
    let shortcuts = app.global_shortcut();
    let _ = shortcuts.unregister_all();
    if !on {
        return;
    }
    // Si otra aplicación ya usa la combinación, no pasa nada.
    let _ = shortcuts.on_shortcut(HOTKEY, |app, _, event| {
        if event.state != ShortcutState::Pressed {
            return;
        }
        let app = app.clone();
        thread::spawn(move || {
            let notify = |title: String, body: String| {
                let _ = app.notification().builder().title(title).body(body).show();
            };
            match clipboard_link(app.clone()) {
                Some(url) if info::is_collection(&url) => notify(
                    say!("Es una lista entera", "That is a whole playlist"),
                    say!("Pégala en la ventana para elegir qué vídeos quieres.", "Paste it in the window to choose which videos you want."),
                ),
                Some(url) => {
                    let s = app.state::<Store>().settings();
                    notify(say!("Añadido a la cola", "Added to the queue"), url.clone());
                    app.state::<Arc<Queue>>().add(vec![Job {
                        url,
                        format: s.format,
                        video_quality: s.video_quality,
                        audio_quality: s.audio_quality,
                        ..Default::default()
                    }]);
                }
                None => notify(
                    say!("No hay ningún enlace copiado", "There is no copied link"),
                    say!("Copia primero la dirección del vídeo.", "Copy the address of the video first."),
                ),
            }
        });
    });
}

/// Deja la ventana como la última vez, sin pasarse de la pantalla que haya ahora.
fn fit(w: &WebviewWindow, last: Option<WindowShape>) {
    // En Wayland no hay pantalla principal: vale la primera.
    let screen = w.primary_monitor().ok().flatten().or_else(|| w.available_monitors().ok()?.into_iter().next());
    let (Some(screen), Ok(size), Ok(scale)) = (screen, w.inner_size(), w.scale_factor()) else { return };
    let room = screen.work_area().size;
    let gap = (24.0 * scale) as u32;
    let (width, height) = last.map_or((size.width, size.height), |s| ((s.width * scale) as u32, (s.height * scale) as u32));
    let size = PhysicalSize::new(width.min(room.width.saturating_sub(gap)), height.min(room.height.saturating_sub(gap)));
    let _ = w.set_size(size);
    #[cfg(windows)]
    let _ = w.center();
    // En Linux, una ventana que aún no ha salido dice que mide cero, y `center` la pondría fuera de sitio.
    #[cfg(target_os = "linux")]
    {
        let corner = screen.work_area().position;
        let half = |room: u32, size: u32| (room.saturating_sub(size) / 2) as i32;
        let _ = w.set_position(tauri::PhysicalPosition::new(corner.x + half(room.width, size.width), corner.y + half(room.height, size.height)));
    }
}

fn remember(w: &Window) {
    let store = w.state::<Store>();
    let (Ok(maximized), Ok(size), Ok(scale)) = (w.is_maximized(), w.inner_size(), w.scale_factor()) else { return };
    if w.is_minimized().unwrap_or(false) {
        return;
    }
    let shape = match store.window() {
        // Maximizada no dice qué tamaño tendrá al restaurarla: vale el de antes.
        Some(before) if maximized => WindowShape { maximized, ..before },
        None if maximized => WindowShape { width: 1080.0, height: 744.0, maximized },
        _ => WindowShape { width: size.width as f64 / scale, height: size.height as f64 / scale, maximized },
    };
    store.set_window(shape);
}

/// La interfaz ya está pintada.
#[tauri::command]
fn ready(w: WebviewWindow, store: State<Store>) {
    if store.window().is_some_and(|s| s.maximized) {
        let _ = w.maximize();
    }
    let _ = w.show();
    let _ = w.set_focus();
    splash::close();
}

pub fn run() {
    let context = tauri::generate_context!();
    let id = &context.config().identifier;
    lang::set(&store::language(id));
    // Lo primero de todo: abrir la ventana tarda un segundo, y más con el PC recién encendido.
    splash::open(id);
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let app = app.handle().clone();
            let data = app.path().app_data_dir()?;
            let store = Store::new(data);
            let settings = store.settings();
            let jobs = store.load_queue();
            let past = store.history();
            let used = past.iter().map(|h| &h.thumbnail).chain(jobs.iter().map(|j| &j.thumbnail));
            art::sweep(&store.thumbs(), used.filter_map(|t| t.as_deref()));
            let last = store.window();
            app.manage(store);
            app.manage(Engines::new(app.path().app_local_data_dir()?.join("bin"), app.clone()));
            app.manage(Arc::new(Queue::new(app.clone(), jobs)));
            register_hotkey(&app, settings.hotkey);
            // La interfaz enseña la ventana cuando ya está pintada. Si algo le pasara, sale igual.
            let window = app.get_webview_window("main");
            if let Some(w) = &window {
                fit(w, last);
                splash::dress(w);
            }
            thread::spawn(move || {
                thread::sleep(Duration::from_secs(10));
                window.map(|w| w.show());
                splash::close();
            });
            thread::spawn(move || {
                // Lo leído en sesiones anteriores ya ha caducado.
                for f in fs::read_dir(cache_dir(&app)).into_iter().flatten().flatten() {
                    let _ = fs::remove_file(f.path());
                }
                prepare(&app, settings.auto_update);
            });
            Ok(())
        })
        .on_window_event(|w, event| {
            if let WindowEvent::CloseRequested { .. } = event {
                remember(w);
            }
        })
        .invoke_handler(tauri::generate_handler![
            ready, is_list, read_link, cancel_read, peek_link, art_get, queue_get, queue_add, queue_pause, queue_resume, queue_remove, queue_clear_done,
            settings_get, settings_set, language, hotkey_works, output_folder, pick_folder, history_get, history_remove, history_clear,
            reveal, play, open_folder, browsers, clipboard_link, engines_get, engines_update
        ])
        .build(context)
        .expect("no se pudo iniciar Ladronzuelo")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                app.state::<Arc<Queue>>().shutdown();
            }
        });
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn lo_de_la_appimage_no_sale_de_ella() {
        let ours = "/tmp/.mount_Ladron";
        assert_eq!(without(ours, "/tmp/.mount_Ladron/usr/bin:/usr/bin:/bin"), "/usr/bin:/bin");
        assert_eq!(without(ours, "/tmp/.mount_Ladron/usr/lib/:/tmp/.mount_Ladron/lib/:"), "");
        // Lo que no es suyo se queda tal cual, aunque tenga huecos.
        assert_eq!(without(ours, "a::b"), "a::b");
        assert_eq!(without(ours, ""), "");
    }
}
