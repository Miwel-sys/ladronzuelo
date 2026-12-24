//! El móvil: una página en la wifi de casa para pegar enlaces y llevarse los vídeos.
//!
//! Solo existe mientras está encendida. Para entrar hace falta la llave que va dentro del
//! QR, y desde el móvil solo se alcanza lo que se ha pedido desde un móvil: los ficheros
//! van por el número de su descarga, nunca por su ruta.
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    fs::File,
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write},
    net::{IpAddr, Ipv4Addr, Shutdown, TcpListener, TcpStream},
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};
use windows_sys::Win32::{
    NetworkManagement::{
        IpHelper::{
            GetAdaptersAddresses, GetIfEntry2, GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST,
            IF_TYPE_ETHERNET_CSMACD, IF_TYPE_IEEE80211, IP_ADAPTER_ADDRESSES_LH, MIB_IF_ROW2,
        },
        Ndis::IfOperStatusUp,
    },
    Networking::WinSock::{AF_INET, SOCKADDR_IN, SOCKET_ADDRESS},
    Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG},
};

use crate::{
    art, info,
    lang::{english, say},
    queue::{Job, Queue},
    store::Store,
};

/// Siempre el mismo, para que valga el acceso directo que se guarde en el móvil.
const PORT: u16 = 48620;
const MAX_VISITS: usize = 40;
/// Un navegador abre seis a la vez, más lo que se esté guardando. Así nadie las acapara todas.
const MAX_EACH: usize = 10;
const MAX_HEAD: u64 = 16 << 10;
const MAX_BODY: usize = 4 << 10;
/// Lo que se espera a que llegue una petición entera.
const PATIENCE: Duration = Duration::from_secs(10);
/// Sin l, o, 0 ni 1: si hay que leerla en voz alta, no se confunden.
const LETTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";
const KEY_LENGTH: usize = 24;

const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

// ---------------------------------------------------------------- encender y apagar

struct Door {
    port: u16,
    open: Arc<AtomicBool>,
    waiting: JoinHandle<()>,
}

pub struct Phone {
    app: AppHandle,
    door: Mutex<Option<Door>>,
    key: Mutex<String>,
    /// Ya ha entrado algún móvil desde que se encendió.
    inside: AtomicBool,
    visits: Visits,
}

#[derive(Clone, Serialize)]
pub struct PhoneState {
    pub on: bool,
    /// Lo que va en el QR. Sin red no hay.
    pub url: Option<String>,
    pub inside: bool,
}

impl Phone {
    pub fn new(app: AppHandle) -> Self {
        let key = app.state::<Store>().phone_key(new_key);
        Self { app, door: Mutex::default(), key: Mutex::new(key), inside: AtomicBool::new(false), visits: Visits::default() }
    }

    pub fn state(&self) -> PhoneState {
        let port = self.door.lock().unwrap().as_ref().map(|d| d.port);
        let url = port.and_then(|p| Some(format!("http://{}:{p}/{}/", home_address()?, self.key.lock().unwrap())));
        PhoneState { on: port.is_some(), url, inside: self.inside.load(Ordering::Relaxed) }
    }

    fn changed(&self) {
        let _ = self.app.emit("phone", self.state());
    }

    pub fn open(self: &Arc<Self>) -> Result<(), String> {
        {
            let mut door = self.door.lock().unwrap();
            if door.is_some() {
                return Ok(());
            }
            let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, PORT))
                .or_else(|_| TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)))
                .map_err(|e| say!("Windows no deja abrir la conexión: {e}", "Windows will not open the connection: {e}"))?;
            let port = listener.local_addr().map_err(|e| e.to_string())?.port();
            let open = Arc::new(AtomicBool::new(true));
            self.inside.store(false, Ordering::Relaxed);
            let (phone, still) = (self.clone(), open.clone());
            let waiting = thread::spawn(move || phone.wait(listener, still));
            *door = Some(Door { port, open, waiting });
        }
        self.changed();
        Ok(())
    }

    pub fn close(&self) {
        // Bloqueada hasta el final: quien encienda mientras tanto cogería otro puerto.
        let mut door = self.door.lock().unwrap();
        if let Some(d) = door.take() {
            d.open.store(false, Ordering::Relaxed);
            // Está esperando a que llame alguien: se le llama para que vea que ya ha cerrado.
            if TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, d.port).into(), Duration::from_secs(1)).is_ok() {
                let _ = d.waiting.join();
            }
        }
        drop(door);
        self.inside.store(false, Ordering::Relaxed);
        self.changed();
    }

    /// Cambia la cerradura: los móviles que tenían la llave de antes se quedan fuera.
    pub fn renew(&self) {
        {
            let mut key = self.key.lock().unwrap();
            *key = new_key();
            self.app.state::<Store>().set_phone_key(&key);
        }
        self.inside.store(false, Ordering::Relaxed);
        self.changed();
    }

    fn wait(self: Arc<Self>, listener: TcpListener, open: Arc<AtomicBool>) {
        for call in listener.incoming() {
            if !open.load(Ordering::Relaxed) {
                break;
            }
            let Ok(stream) = call else {
                // Sin descriptores libres fallaría sin parar.
                thread::sleep(Duration::from_millis(50));
                continue;
            };
            let Some(who) = stream.peer_addr().ok().map(|a| a.ip()).filter(|ip| from_home(*ip) && self.visits.enter(*ip)) else { continue };
            let (phone, open) = (self.clone(), open.clone());
            thread::spawn(move || {
                let leave = Leave(&phone.visits, who);
                let _ = phone.serve(&stream, &open);
                let _ = stream.shutdown(Shutdown::Write);
                drop(leave);
            });
        }
    }
}

/// Quién está dentro ahora mismo, una vez por cada conexión.
#[derive(Default)]
struct Visits(Mutex<Vec<IpAddr>>);
impl Visits {
    fn enter(&self, who: IpAddr) -> bool {
        let mut all = self.0.lock().unwrap();
        let room = all.len() < MAX_VISITS && all.iter().filter(|x| **x == who).count() < MAX_EACH;
        if room {
            all.push(who);
        }
        room
    }
}

/// Descuenta la visita pase lo que pase con ella.
struct Leave<'a>(&'a Visits, IpAddr);
impl Drop for Leave<'_> {
    fn drop(&mut self) {
        let mut all = self.0.0.lock().unwrap();
        if let Some(i) = all.iter().position(|x| *x == self.1) {
            all.swap_remove(i);
        }
    }
}

fn new_key() -> String {
    let mut bytes = [0u8; KEY_LENGTH];
    let status = unsafe { BCryptGenRandom(std::ptr::null_mut(), bytes.as_mut_ptr(), bytes.len() as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    // Con una llave adivinable, mejor que no haya puerta.
    assert_eq!(status, 0, "Windows no da números al azar");
    bytes.iter().map(|b| LETTERS[(b & 31) as usize] as char).collect()
}

/// Tarda lo mismo acierte o no la primera letra.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |diff, (x, y)| diff | (x ^ y)) == 0
}

// ---------------------------------------------------------------- la red de casa

fn from_home(ip: IpAddr) -> bool {
    matches!(ip, IpAddr::V4(v4) if v4.is_private() || v4.is_loopback() || v4.is_link_local())
}

unsafe fn v4(address: &SOCKET_ADDRESS) -> Option<Ipv4Addr> {
    let a = address.lpSockaddr as *const SOCKADDR_IN;
    if a.is_null() || (*a).sin_family != AF_INET {
        return None;
    }
    Some(Ipv4Addr::from((*a).sin_addr.S_un.S_addr.to_ne_bytes()))
}

/// ¿Es una tarjeta que se puede tocar, o la finge un programa?
fn real(index: u32) -> bool {
    let mut row = MIB_IF_ROW2 { InterfaceIndex: index, ..Default::default() };
    // El primer bit es `HardwareInterface`.
    unsafe { GetIfEntry2(&mut row) == 0 && row.InterfaceAndOperStatusFlags._bitfield & 1 == 1 }
}

struct Way {
    real: bool,
    metric: u32,
    ip: Ipv4Addr,
}

/// Una VPN de empresa se presenta como un cable más, con su puerta de enlace y con preferencia,
/// pero el móvil no llega hasta ella. Entre dos de verdad, la que Windows prefiere.
fn best(ways: Vec<Way>) -> Option<Ipv4Addr> {
    ways.into_iter().min_by_key(|w| (!w.real, w.metric)).map(|w| w.ip)
}

/// La dirección de este PC en la wifi o el cable. Docker y WSL también tienen adaptadores,
/// pero no salida propia a un router.
fn home_address() -> Option<Ipv4Addr> {
    let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size = 32 << 10;
    for _ in 0..4 {
        // De ocho en ocho bytes, que es como tiene que estar alineada la lista.
        let mut room = vec![0u64; size as usize / 8 + 1];
        let first = room.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH;
        // Si no cabe, deja en `size` lo que hace falta.
        if unsafe { GetAdaptersAddresses(AF_INET as u32, flags, std::ptr::null(), first, &mut size) } != 0 {
            continue;
        }
        let mut ways = vec![];
        let mut next = first;
        while let Some(a) = unsafe { next.as_ref() } {
            next = a.Next;
            if a.OperStatus != IfOperStatusUp || !matches!(a.IfType, IF_TYPE_ETHERNET_CSMACD | IF_TYPE_IEEE80211) || a.FirstGatewayAddress.is_null() {
                continue;
            }
            let mut one = a.FirstUnicastAddress;
            while let Some(u) = unsafe { one.as_ref() } {
                one = u.Next;
                if let Some(ip) = unsafe { v4(&u.Address) }.filter(Ipv4Addr::is_private) {
                    ways.push(Way { real: real(unsafe { a.Anonymous1.Anonymous.IfIndex }), metric: a.Ipv4Metric, ip });
                }
            }
        }
        return best(ways);
    }
    None
}

// ---------------------------------------------------------------- lo que se pide

#[derive(Debug, Default, PartialEq)]
struct Request {
    method: String,
    path: String,
    range: Option<String>,
    if_range: Option<String>,
    body: Vec<u8>,
}

/// Corta a quien va soltando la petición letra a letra para tenernos ocupados.
struct Hurry<R>(R, Instant);
impl<R: Read> Read for Hurry<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if Instant::now() > self.1 { Err(io::ErrorKind::TimedOut.into()) } else { self.0.read(buf) }
    }
}

fn line(input: &mut impl BufRead) -> Option<String> {
    let mut l = vec![];
    input.read_until(b'\n', &mut l).ok()?;
    l.ends_with(b"\n").then(|| String::from_utf8_lossy(&l).trim_end().to_string())
}

/// Lee una petición. Nada de lo que llegue puede pedir más memoria ni más tiempo de la cuenta.
fn read_request(input: impl Read, until: Instant) -> Option<Request> {
    let mut input = BufReader::new(Hurry(input, until).take(MAX_HEAD + MAX_BODY as u64));
    let first = line(&mut input)?;
    let mut parts = first.split(' ');
    let mut r = Request { method: parts.next()?.into(), path: parts.next()?.into(), ..Default::default() };
    if !parts.next()?.starts_with("HTTP/1.") {
        return None;
    }
    let mut length = 0;
    loop {
        let l = line(&mut input)?;
        if l.is_empty() {
            break;
        }
        let (name, value) = l.split_once(':')?;
        match name.to_ascii_lowercase().as_str() {
            "content-length" => length = value.trim().parse().ok().filter(|n| *n <= MAX_BODY)?,
            "transfer-encoding" => return None,
            "range" => r.range = Some(value.trim().into()),
            "if-range" => r.if_range = Some(value.trim().into()),
            _ => {}
        }
    }
    r.body = vec![0; length];
    input.read_exact(&mut r.body).ok()?;
    Some(r)
}

#[derive(Debug, PartialEq)]
enum Ask<'a> {
    Page,
    Asset(&'a str),
    List,
    Add,
    Colour(&'a str),
    Photo(&'a str),
    File(&'a str),
    Retry(&'a str),
    Remove(&'a str),
}

/// Qué se pide, si la llave es la buena.
fn ask<'a>(method: &str, path: &'a str, key: &str) -> Option<Ask<'a>> {
    let path = path.split(['?', '#']).next()?;
    let mut parts = path.strip_prefix('/')?.split('/');
    if !same(parts.next()?, key) {
        return None;
    }
    let parts: Vec<&str> = parts.collect();
    let plain = |s: &str| !s.is_empty() && !s.starts_with('.') && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    if parts.len() > 1 && !parts.iter().all(|p| plain(p)) {
        return None;
    }
    Some(match (method, parts.as_slice()) {
        ("GET", [""]) => Ask::Page,
        ("GET", ["assets", name]) => Ask::Asset(name),
        ("GET", ["jobs"]) => Ask::List,
        ("POST", ["jobs"]) => Ask::Add,
        ("GET", ["jobs", id, "colour"]) => Ask::Colour(id),
        ("GET", ["jobs", id, "photo"]) => Ask::Photo(id),
        ("GET", ["jobs", id, "file"]) => Ask::File(id),
        ("POST", ["jobs", id, "retry"]) => Ask::Retry(id),
        ("POST", ["jobs", id, "remove"]) => Ask::Remove(id),
        _ => return None,
    })
}

fn kind(name: &str) -> Option<&'static str> {
    Some(match name.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "otf" => "font/otf",
        "woff2" => "font/woff2",
        "png" => "image/png",
        "mp4" | "m4v" => "video/mp4",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "mov" => "video/quicktime",
        "ts" => "video/mp2t",
        _ => return None,
    })
}

/// Del primer byte al último, los dos incluidos. `None` si hay que mandarlo entero.
fn slice(range: Option<&str>, size: u64) -> Option<Result<(u64, u64), ()>> {
    let (from, to) = range?.strip_prefix("bytes=")?.split_once('-')?;
    let number = |s: &str| s.trim().parse::<u64>().ok();
    let (start, end) = match (from.trim(), to.trim()) {
        ("", last) => (size.saturating_sub(number(last)?), size.checked_sub(1)?),
        (first, "") => (number(first)?, size.checked_sub(1)?),
        (first, last) => (number(first)?, number(last)?.min(size.checked_sub(1)?)),
    };
    Some(if start <= end { Ok((start, end)) } else { Err(()) })
}

/// En el PC llevan su código y su calidad, para que dos vídeos no se confundan. En el móvil sobra.
fn plain_name(file: &str) -> String {
    let (stem, ext) = file.rsplit_once('.').unwrap_or((file, ""));
    let stem = stem.strip_suffix(" (1080p)").unwrap_or(stem);
    let title = stem.strip_suffix(']').and_then(|s| s.rfind(" [").map(|i| &s[..i])).filter(|t| !t.is_empty()).unwrap_or(stem);
    format!("{title}.{ext}")
}

/// Con el nombre en dos formas: sin tildes para quien no entienda otra cosa, y el de verdad.
/// Corto: con uno muy largo, Safari abre el vídeo en lugar de guardarlo.
fn attachment(name: &str) -> String {
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    let stem: String = stem.chars().take(80).collect();
    let name = format!("{}.{ext}", stem.trim_end());
    let plain: String = name.chars().map(|c| if c.is_ascii_graphic() && !r#""\%;"#.contains(c) || c == ' ' { c } else { '_' }).collect();
    let full: String = name.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    format!("attachment; filename=\"{plain}\"; filename*=UTF-8''{full}")
}

// ---------------------------------------------------------------- lo que se contesta

struct Answer {
    status: &'static str,
    kind: &'static str,
    body: Vec<u8>,
    /// Los trozos de la página llevan en el nombre su contenido: no cambian nunca.
    keep: bool,
}

impl Answer {
    fn new(kind: &'static str, body: Vec<u8>) -> Self {
        Self { status: "200 OK", kind, body, keep: false }
    }
    fn json(v: Value) -> Self {
        Self::new("application/json", v.to_string().into_bytes())
    }
    fn error(status: &'static str, why: String) -> Self {
        Self { status, ..Self::json(json!({ "error": why })) }
    }
    fn empty(status: &'static str) -> Self {
        Self { status, kind: "text/plain; charset=utf-8", body: vec![], keep: false }
    }
    /// Sin la llave buena, todo contesta esto.
    fn missing() -> Self {
        Self::empty("404 Not Found")
    }
    /// Con ella, lo que ya no está. Distinto, para no decirle al móvil que su código no vale.
    fn gone() -> Self {
        Self::empty("410 Gone")
    }
}

/// `length` va aparte porque un fichero no se carga entero en memoria.
fn head(status: &str, kind: &str, length: u64, extra: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {length}\r\nConnection: close\r\n\
         X-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: {POLICY}\r\n{extra}\r\n"
    )
}

/// Lo que se le cuenta al móvil de una descarga. Las rutas de este PC, no.
fn tell(j: &Job) -> Value {
    let error = j.error.as_ref().map(|e| {
        if e.contains('\\') { say!("El ordenador no ha podido guardarlo. Mira allí qué ha pasado.", "The computer could not save it. Check there what happened.") } else { e.clone() }
    });
    json!({
        "id": j.id, "title": j.title, "format": j.format, "status": j.status, "stage": j.stage, "percent": j.percent,
        "total": j.total, "speed": j.speed, "eta": j.eta, "bytes": j.bytes, "isLive": j.is_live, "error": error,
        "photo": j.thumbnail.as_deref().is_some_and(|t| t.starts_with("https://")),
        "ready": j.status == "done" && j.file.as_ref().is_some_and(|f| Path::new(f).is_file()),
    })
}

/// Solo las que se pidieron desde un móvil: de lo demás no se sabe ni que existe.
fn theirs(jobs: Vec<Job>) -> impl Iterator<Item = Job> {
    jobs.into_iter().filter(|j| j.phone)
}

impl Phone {
    fn serve(&self, stream: &TcpStream, open: &AtomicBool) -> io::Result<()> {
        stream.set_read_timeout(Some(PATIENCE))?;
        stream.set_write_timeout(Some(Duration::from_secs(30)))?;
        let Some(r) = read_request(stream, Instant::now() + PATIENCE) else { return Ok(()) };
        let key = self.key.lock().unwrap().clone();
        let asked = ask(&r.method, &r.path, &key);
        if let Some(Ask::File(id)) = asked {
            if let Some(path) = self.job(id).filter(|j| j.status == "done").and_then(|j| j.file) {
                // Si se apaga o se cambia la llave, lo que esté a medias también se corta.
                return send_file(stream, Path::new(&path), &r, || open.load(Ordering::Relaxed) && *self.key.lock().unwrap() == key);
            }
        }
        let a = asked.map_or_else(Answer::missing, |asked| self.answer(asked, &r.body));
        let cache = if a.keep { "Cache-Control: private, max-age=31536000, immutable\r\n" } else { "Cache-Control: no-store\r\n" };
        let mut out = stream;
        out.write_all(head(a.status, a.kind, a.body.len() as u64, cache).as_bytes())?;
        out.write_all(&a.body)
    }

    fn job(&self, id: &str) -> Option<Job> {
        theirs(self.app.state::<Arc<Queue>>().list()).find(|j| j.id == id)
    }

    fn asset(&self, name: &str) -> Option<Vec<u8>> {
        // Si no lo encuentra, Tauri da la página de la ventana.
        self.app.asset_resolver().get(name.into()).map(|a| a.bytes).filter(|b| name.ends_with(".html") || !b.starts_with(b"<!"))
    }

    fn answer(&self, asked: Ask, body: &[u8]) -> Answer {
        let queue = self.app.state::<Arc<Queue>>();
        match asked {
            Ask::Page => {
                if !self.inside.swap(true, Ordering::Relaxed) {
                    self.changed();
                }
                let Some(page) = self.asset("phone.html") else { return Answer::missing() };
                let lang = if english() { "<html lang=\"en\"" } else { "<html lang=\"es\"" };
                Answer::new("text/html; charset=utf-8", String::from_utf8_lossy(&page).replacen("<html lang=\"es\"", lang, 1).into_bytes())
            }
            Ask::Asset(name) => match (kind(name), self.asset(&format!("assets/{name}"))) {
                (Some(kind), Some(bytes)) => Answer { keep: true, ..Answer::new(kind, bytes) },
                _ => Answer::missing(),
            },
            Ask::List => Answer::json(theirs(queue.list()).map(|j| tell(&j)).collect()),
            Ask::Add => match wanted(body) {
                Ok(job) => {
                    queue.add(vec![job]);
                    Answer::json(json!({}))
                }
                Err(why) => Answer::error("400 Bad Request", why),
            },
            Ask::Colour(id) | Ask::Photo(id) => {
                let thumbs = self.app.state::<Store>().thumbs();
                let Some(found) = self.job(id).and_then(|j| art::get(&thumbs, &j.thumbnail?).ok()) else { return Answer::gone() };
                if matches!(asked, Ask::Colour(_)) {
                    return Answer::json(json!({ "h": found.h, "c": found.c }));
                }
                std::fs::read(&found.file).map_or_else(|_| Answer::gone(), |b| Answer::new("image/jpeg", b))
            }
            Ask::Retry(id) | Ask::Remove(id) => {
                let Some(j) = self.job(id) else { return Answer::gone() };
                if matches!(asked, Ask::Retry(_)) { queue.resume(&j.id) } else { queue.remove(&j.id) }
                Answer::json(json!({}))
            }
            // Aquí solo llega si no ha terminado de bajar o si ya no está.
            Ask::File(_) => Answer::gone(),
        }
    }
}

/// La descarga que pide el móvil: en algo que cualquier teléfono sepa abrir.
fn wanted(body: &[u8]) -> Result<Job, String> {
    let v: Value = serde_json::from_slice(body).unwrap_or_default();
    let url = v["url"].as_str().unwrap_or_default().trim();
    if !info::valid(url) {
        return Err(say!("Eso no parece un enlace. Tiene que empezar por http.", "That does not look like a link. It has to start with http."));
    }
    if info::is_collection(url) {
        return Err(say!("Es una lista entera. Pégala en el ordenador para elegir qué vídeos quieres.", "That is a whole playlist. Paste it on the computer to choose which videos you want."));
    }
    let format = if v["format"] == "mp3" { "mp3" } else { "mp4" };
    // Con su código en el nombre no puede acabar en un fichero que ya estuviera en la carpeta.
    Ok(Job { url: url.into(), format: format.into(), video_quality: "1080".into(), audio_quality: "320".into(), phone: true, tagged: true, ..Default::default() })
}

fn send_file(mut out: impl Write, path: &Path, r: &Request, open: impl Fn() -> bool) -> io::Result<()> {
    let name = plain_name(&path.file_name().unwrap_or_default().to_string_lossy());
    let kind = kind(&name).unwrap_or("application/octet-stream");
    let Ok(mut file) = File::open(path) else {
        return out.write_all(head("410 Gone", "text/plain; charset=utf-8", 0, "Cache-Control: no-store\r\n").as_bytes());
    };
    let meta = file.metadata()?;
    let size = meta.len();
    let stamp = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis());
    let tag = format!("\"{size:x}-{stamp:x}\"");
    // Si el fichero ya no es el mismo, seguir por donde iba lo dejaría roto.
    let range = r.range.as_deref().filter(|_| r.if_range.as_ref().is_none_or(|t| *t == tag));
    let mut extra = format!("Accept-Ranges: bytes\r\nETag: {tag}\r\nCache-Control: no-store\r\nContent-Disposition: {}\r\n", attachment(&name));
    let (status, start, length) = match slice(range, size) {
        None => ("200 OK", 0, size),
        Some(Ok((from, to))) => {
            extra += &format!("Content-Range: bytes {from}-{to}/{size}\r\n");
            ("206 Partial Content", from, to - from + 1)
        }
        Some(Err(())) => {
            let extra = format!("Content-Range: bytes */{size}\r\n");
            return out.write_all(head("416 Range Not Satisfiable", kind, 0, &extra).as_bytes());
        }
    };
    out.write_all(head(status, kind, length, &extra).as_bytes())?;
    file.seek(SeekFrom::Start(start))?;
    let mut left = file.take(length);
    let mut chunk = vec![0; 256 << 10];
    while open() {
        let n = left.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        out.write_all(&chunk[..n])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "abcdefghijkmnpqrstuvwxyz";

    fn read(raw: &str) -> Option<Request> {
        read_request(raw.as_bytes(), Instant::now() + PATIENCE)
    }

    #[test]
    fn sin_la_llave_no_se_entra() {
        let key = new_key();
        assert_eq!(key.len(), KEY_LENGTH);
        assert_ne!(key, new_key());
        for path in ["/", "", "/jobs", "/abc/jobs", "/abcdefghijkmnpqrstuvwxy2/jobs", "//jobs", "/ABCDEFGHIJKMNPQRSTUVWXYZ/jobs"] {
            assert_eq!(ask("GET", path, KEY), None, "{path}");
        }
        assert_eq!(ask("GET", &format!("/{KEY}/"), KEY), Some(Ask::Page));
        assert_eq!(ask("GET", &format!("/{KEY}/jobs?x=1"), KEY), Some(Ask::List));
        assert_eq!(ask("POST", &format!("/{KEY}/jobs"), KEY), Some(Ask::Add));
        assert_eq!(ask("GET", &format!("/{KEY}/jobs/17-2/file"), KEY), Some(Ask::File("17-2")));
    }

    #[test]
    fn no_se_puede_pedir_una_ruta() {
        for rest in ["assets/../index.html", "assets/..", "assets/a%2f..%2fb.js", r"assets/..\x.js", "jobs/../../file", "assets/", "jobs/C:/file", "", "jobs/1/file/x"] {
            assert_eq!(ask("GET", &format!("/{KEY}/{rest}"), KEY).filter(|a| *a != Ask::Page), None, "{rest}");
        }
        // Borrar o reintentar cambia cosas: con un simple enlace no vale.
        assert_eq!(ask("GET", &format!("/{KEY}/jobs/1/remove"), KEY), None);
    }

    #[test]
    fn lee_peticiones_y_tira_las_raras() {
        let r = read("POST /k/jobs HTTP/1.1\r\nHost: x\r\ncontent-length: 4\r\nRange: bytes=0-1\r\n\r\nholaSOBRA").unwrap();
        assert_eq!((r.method.as_str(), r.path.as_str(), r.body.as_slice(), r.range.as_deref()), ("POST", "/k/jobs", &b"hola"[..], Some("bytes=0-1")));
        assert_eq!(read("GET / HTTP/1.1\r\n\r\n").unwrap().body.len(), 0);
        for raw in [
            "",
            "GET /",
            "GET / HTTP/1.1\r\nHost: x\r\n",
            "GET / HTTP/2\r\n\r\n",
            "GET /\r\n\r\n",
            "POST / HTTP/1.1\r\nContent-Length: -1\r\n\r\n",
            "POST / HTTP/1.1\r\nContent-Length: 9\r\n\r\ncorto",
            "POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
        ] {
            assert_eq!(read(raw), None, "{raw:?}");
        }
        let body = |n: usize| read(&format!("POST / HTTP/1.1\r\nContent-Length: {n}\r\n\r\n{}", "a".repeat(n))).map(|r| r.body.len());
        assert_eq!((body(MAX_BODY), body(MAX_BODY + 1)), (Some(MAX_BODY), None));
        assert_eq!(read(&format!("GET / HTTP/1.1\r\nX: {}\r\n\r\n", "a".repeat(64 << 10))), None);
        assert_eq!(read_request("GET / HTTP/1.1\r\n\r\n".as_bytes(), Instant::now() - Duration::from_secs(1)), None);
    }

    #[test]
    fn trozos_de_un_fichero() {
        assert_eq!(slice(None, 100), None);
        assert_eq!(slice(Some("items=0-1"), 100), None);
        assert_eq!(slice(Some("bytes=0-1"), 100), Some(Ok((0, 1))));
        assert_eq!(slice(Some("bytes=10-"), 100), Some(Ok((10, 99))));
        assert_eq!(slice(Some("bytes=-10"), 100), Some(Ok((90, 99))));
        assert_eq!(slice(Some("bytes=-500"), 100), Some(Ok((0, 99))));
        assert_eq!(slice(Some("bytes=90-500"), 100), Some(Ok((90, 99))));
        assert_eq!(slice(Some("bytes=100-"), 100), Some(Err(())));
        assert_eq!(slice(Some("bytes=5-2"), 100), Some(Err(())));
        assert_eq!(slice(Some("bytes=0-1,4-5"), 100), None);
        assert_eq!(slice(Some("bytes=0-"), 0), None);
    }

    #[test]
    fn el_nombre_llega_entero_y_no_rompe_la_cabecera() {
        assert_eq!(attachment("Año 1.mp4"), "attachment; filename=\"A_o 1.mp4\"; filename*=UTF-8''A%C3%B1o%201.mp4");
        let raro = attachment("a\"b\r\nSet-Cookie: x;.mp4");
        assert!(!raro.contains(['\r', '\n']) && raro.matches('"').count() == 2, "{raro}");
        let largo = attachment(&format!("{}.mp4", "ñ".repeat(150)));
        assert!(largo.ends_with("%B1.mp4") && largo.matches("%C3%B1").count() == 80, "{largo}");
    }

    #[test]
    fn en_el_movil_el_nombre_va_limpio() {
        for (file, name) in [
            ("Canción [Vídeo oficial] [dQw4w9WgXcQ] (1080p).mp4", "Canción [Vídeo oficial].mp4"),
            ("Canción [dQw4w9WgXcQ].mp3", "Canción.mp3"),
            ("Canción.mp3", "Canción.mp3"),
            (" [x] (1080p).mp4", " [x].mp4"),
        ] {
            assert_eq!(plain_name(file), name);
        }
    }

    #[test]
    fn una_sola_visita_no_deja_fuera_a_los_demas() {
        let (visits, pesado, bueno) = (Visits::default(), IpAddr::from([192, 168, 1, 66]), IpAddr::from([192, 168, 1, 5]));
        assert_eq!((0..99).filter(|_| visits.enter(pesado)).count(), MAX_EACH);
        assert!(visits.enter(bueno));
        drop(Leave(&visits, pesado));
        assert!(visits.enter(pesado) && !visits.enter(pesado));
        let otros = (0..99u8).filter(|i| visits.enter(IpAddr::from([10, 0, 0, *i]))).count();
        assert_eq!(otros, MAX_VISITS - MAX_EACH - 1);
    }

    #[test]
    fn lo_pedido_en_el_ordenador_no_existe_para_el_movil() {
        let jobs = vec![Job { id: "pc".into(), ..Default::default() }, Job { id: "movil".into(), phone: true, ..Default::default() }];
        assert_eq!(theirs(jobs).map(|j| j.id).collect::<Vec<_>>(), ["movil"]);
    }

    #[test]
    fn manda_el_fichero_entero_o_a_trozos() {
        let path = std::env::temp_dir().join(format!("lz-movil-{}.mp4", std::process::id()));
        std::fs::write(&path, b"0123456789").unwrap();
        let send = |r: Request, open: bool| {
            let mut out = vec![];
            send_file(&mut out, &path, &r, || open).unwrap();
            let text = String::from_utf8(out).unwrap();
            let (head, body) = text.split_once("\r\n\r\n").unwrap();
            (head.to_string(), body.to_string())
        };
        let (head, body) = send(Request::default(), true);
        assert!(head.starts_with("HTTP/1.1 200 OK") && head.contains("Content-Length: 10") && head.contains("Content-Type: video/mp4"), "{head}");
        assert_eq!(body, "0123456789");
        let tag = head.lines().find_map(|l| l.strip_prefix("ETag: ")).unwrap().to_string();
        let part = |if_range: &str| Request { range: Some("bytes=7-".into()), if_range: Some(if_range.into()), ..Default::default() };
        let (head, body) = send(part(&tag), true);
        assert!(head.starts_with("HTTP/1.1 206") && head.contains("Content-Range: bytes 7-9/10"), "{head}");
        assert_eq!(body, "789");
        // Ha cambiado desde que empezó: otra vez desde el principio.
        assert_eq!(send(part("\"otro\""), true).1, "0123456789");
        assert_eq!(send(Request::default(), false).1, "");
        std::fs::remove_file(&path).unwrap();
        assert!(send(Request::default(), true).0.starts_with("HTTP/1.1 410"));
    }

    #[test]
    fn lo_que_se_ofrece_se_manda() {
        // yt-dlp puede dejar formatos raros: que no salga «Guardar» para luego decir que no.
        let path = std::env::temp_dir().join(format!("lz-movil-{}.avi", std::process::id()));
        std::fs::write(&path, b"RIFF").unwrap();
        let j = Job { status: "done".into(), file: Some(path.to_string_lossy().into()), phone: true, ..Default::default() };
        let mut out = vec![];
        send_file(&mut out, &path, &Request::default(), || true).unwrap();
        assert!(tell(&j)["ready"] == true && out.starts_with(b"HTTP/1.1 200") && out.ends_with(b"RIFF"));
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn lo_que_pide_el_movil() {
        let j = wanted(br#"{"url":" https://youtu.be/x ","format":"mp4"}"#).unwrap();
        assert_eq!((j.url.as_str(), j.format.as_str(), j.video_quality.as_str(), j.phone, j.tagged), ("https://youtu.be/x", "mp4", "1080", true, true));
        assert_eq!(wanted(br#"{"url":"https://youtu.be/x","format":"mp3"}"#).unwrap().format, "mp3");
        for raro in ["", "{}", r#"{"url":"--exec calc"}"#, r#"{"url":"file:///C:/x"}"#, r#"{"url":"https://www.youtube.com/playlist?list=PL1"}"#] {
            assert!(wanted(raro.as_bytes()).is_err(), "{raro}");
        }
    }

    #[test]
    fn al_movil_no_se_le_cuentan_las_rutas() {
        let here = std::env::current_exe().unwrap().to_string_lossy().to_string();
        let j = Job { id: "1".into(), file: Some(here), status: "done".into(), url: "https://a/b".into(), ..Default::default() };
        let v = tell(&j);
        assert_eq!(v["ready"], true);
        assert!(!v.to_string().contains("ladronzuelo"), "{v}");
        let failed = Job { error: Some(r"unable to open for writing: 'C:\\Users\\Ana\\x.mp4'".into()), ..j.clone() };
        assert!(!tell(&failed).to_string().contains("Ana"));
        let known = Job { error: Some("El vídeo es privado.".into()), ..j.clone() };
        assert_eq!(tell(&known)["error"], "El vídeo es privado.");
        let gone = Job { file: Some(r"C:\no\esta.mp4".into()), ..j };
        assert_eq!(tell(&gone)["ready"], false);
    }

    #[test]
    fn con_la_vpn_puesta_el_qr_lleva_la_wifi() {
        let way = |real, metric, last| Way { real, metric, ip: Ipv4Addr::new(192, 168, 1, last) };
        let (vpn, wifi, cable) = (|| way(false, 1, 1), || way(true, 30, 2), || way(true, 25, 3));
        assert_eq!(best(vec![vpn(), wifi()]), Some(wifi().ip));
        assert_eq!(best(vec![wifi(), vpn(), cable()]), Some(cable().ip));
        // Con un puente de máquinas virtuales, la dirección la tiene el puente y no la tarjeta.
        assert_eq!(best(vec![vpn()]), Some(vpn().ip));
        assert_eq!(best(vec![]), None);
    }

    #[test]
    fn solo_desde_casa() {
        for (ip, home) in [("192.168.1.4", true), ("10.0.0.2", true), ("172.20.1.1", true), ("127.0.0.1", true), ("8.8.8.8", false), ("::1", false)] {
            assert_eq!(from_home(ip.parse().unwrap()), home, "{ip}");
        }
        // En la máquina que pasa las pruebas puede no haber red, pero no se puede caer.
        assert!(home_address().is_none_or(|ip| ip.is_private()));
    }
}
