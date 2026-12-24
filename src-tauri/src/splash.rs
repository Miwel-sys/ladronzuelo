//! El cartel de carga. Lo pinta Windows sin pasar por el navegador, que es justo lo que
//! tarda en abrir. Los fotogramas salen de `tools/icono.mjs`.

use std::{
    io::Read,
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
    sync::{Condvar, Mutex},
    thread,
    time::{Duration, Instant},
};
use tauri::WebviewWindow;
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND, POINT, RECT, SIZE},
    Graphics::Gdi::*,
    System::{
        LibraryLoader::GetModuleHandleW,
        Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE},
    },
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

const HEAD: usize = 4 + 7 * 3;
/// Si la interfaz no llega a avisar, el cartel no se queda para siempre.
const PATIENCE: Duration = Duration::from_secs(20);

static OVER: Mutex<bool> = Mutex::new(false);
static BELL: Condvar = Condvar::new();

/// Saca el cartel, salvo que Ladronzuelo ya esté abierto: entonces solo se enfoca su ventana.
pub fn open(identifier: &str) {
    // El nombre es el que usa tauri-plugin-single-instance.
    let name = wide(&format!("{identifier}-sim"));
    unsafe {
        let other = OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, name.as_ptr());
        if !other.is_null() {
            CloseHandle(other);
            return;
        }
        // Tauri pide lo mismo un poco después; sin ello, Windows estiraría el dibujo.
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    thread::spawn(|| unsafe { run() });
}

pub fn close() {
    *OVER.lock().unwrap() = true;
    BELL.notify_all();
}

/// Espera al siguiente fotograma. Cierto si ya toca irse.
fn over(wait: Duration) -> bool {
    *BELL.wait_timeout_while(OVER.lock().unwrap(), wait, |over| !*over).unwrap().0
}

struct Reel {
    w: usize,
    h: usize,
    rise: usize,
    count: usize,
    ink: [u32; 8],
    tones: Vec<u8>,
}

fn reel() -> Option<Reel> {
    let mut all = vec![];
    let packed: &[u8] = if crate::lang::english() { include_bytes!("../loading.bin") } else { include_bytes!("../cargando.bin") };
    flate2::read::ZlibDecoder::new(packed).read_to_end(&mut all).ok()?;
    let head = all.get(..HEAD)?;
    let (w, h, rise, spin) = (head[0] as usize, head[1] as usize, head[2] as usize, head[3] as usize);
    // El 7 se queda a cero: transparente.
    let mut ink = [0; 8];
    for (to, bgr) in ink.iter_mut().zip(head[4..].chunks(3)) {
        *to = 0xFF00_0000 | (bgr[2] as u32) << 16 | (bgr[1] as u32) << 8 | bgr[0] as u32;
    }
    let tones = all.split_off(HEAD);
    let count = rise + spin;
    (spin > 0 && tones.len() == w * h * count).then_some(Reel { w, h, rise, count, ink, tones })
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

unsafe fn run() {
    let Some(reel) = reel() else { return };
    let module = GetModuleHandleW(null());
    let class = wide("LadronzueloCargando");
    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(DefWindowProcW),
        hInstance: module,
        hCursor: LoadCursorW(null_mut(), IDC_APPSTARTING),
        lpszClassName: class.as_ptr(),
        ..zeroed()
    });

    // Cada punto del dibujo ocupa píxeles enteros de pantalla.
    let k = (2.4 * GetDpiForSystem() as f32 / 96.0).round().max(1.0) as usize;
    let (w, h) = (reel.w * k, reel.h * k);
    let mut room: RECT = zeroed();
    SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut room as *mut _ as _, 0);
    let at = POINT { x: (room.left + room.right - w as i32) / 2, y: (room.top + room.bottom - h as i32) / 2 };

    // Ni coge el foco, ni sale en la barra de tareas, ni estorba al ratón.
    let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    let window: HWND = CreateWindowExW(style, class.as_ptr(), class.as_ptr(), WS_POPUP, at.x, at.y, w as i32, h as i32, null_mut(), null_mut(), module, null());
    if window.is_null() {
        return;
    }
    let screen = GetDC(null_mut());
    let canvas = CreateCompatibleDC(screen);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32),
            biPlanes: 1,
            biBitCount: 32,
            ..zeroed()
        },
        ..zeroed()
    };
    let mut bits = null_mut();
    let bitmap = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if !bitmap.is_null() && !bits.is_null() {
        let before = SelectObject(canvas, bitmap);
        play(&reel, window, canvas, at, std::slice::from_raw_parts_mut(bits as *mut u32, w * h), k);
        SelectObject(canvas, before);
        DeleteObject(bitmap);
    }
    DeleteDC(canvas);
    ReleaseDC(null_mut(), screen);
    DestroyWindow(window);
}

unsafe fn play(reel: &Reel, window: HWND, canvas: HDC, at: POINT, bits: &mut [u32], k: usize) {
    let mut moves = 1;
    SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut moves as *mut i32 as _, 0);
    let still = moves == 0;
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
    let row = reel.w * k;
    let size = SIZE { cx: row as i32, cy: (reel.h * k) as i32 };
    let start = Instant::now();
    let mut n = if still { reel.rise } else { 0 };
    while start.elapsed() < PATIENCE {
        let tones = &reel.tones[n * reel.w * reel.h..][..reel.w * reel.h];
        for (y, line) in tones.chunks(reel.w).enumerate() {
            let (first, rest) = bits[y * k * row..][..k * row].split_at_mut(row);
            for (x, &t) in line.iter().enumerate() {
                first[x * k..][..k].fill(reel.ink[t as usize & 7]);
            }
            rest.chunks_mut(row).for_each(|r| r.copy_from_slice(first));
        }
        UpdateLayeredWindow(window, null_mut(), &at, &size, canvas, &POINT { x: 0, y: 0 }, 0, &blend, ULW_ALPHA);
        SetWindowPos(window, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        let mut msg: MSG = zeroed();
        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
            DispatchMessageW(&msg);
        }
        if over(Duration::from_millis(if n < reel.rise { 40 } else { 110 })) {
            return;
        }
        if !still {
            n = if n + 1 < reel.count { n + 1 } else { reel.rise };
        }
    }
}

/// El icono de la ventana, sacado del propio programa: así Windows coge la capa de cada
/// tamaño y la barra de tareas, la miniatura y Alt+Tab enseñan lo mismo.
pub fn dress(w: &WebviewWindow) {
    let Ok(window) = w.hwnd() else { return };
    let window = window.0 as HWND;
    unsafe {
        let dpi = GetDpiForWindow(window);
        for (kind, cx) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
            let side = GetSystemMetricsForDpi(cx, dpi);
            // 32512 es el número con el que tauri-build guarda el icono en el programa.
            let icon = LoadImageW(GetModuleHandleW(null()), 32512 as _, IMAGE_ICON, side, side, 0);
            if !icon.is_null() {
                SendMessageW(window, WM_SETICON, kind as usize, icon as isize);
            }
        }
    }
}
