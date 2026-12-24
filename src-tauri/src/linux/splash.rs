//! En Linux no hay cartel de carga: el de Windows lo pinta el propio Windows.
use tauri::WebviewWindow;

pub fn open(_identifier: &str) {}
pub fn close() {}
/// El icono de la ventana ya lo pone Tauri.
pub fn dress(_window: &WebviewWindow) {}
