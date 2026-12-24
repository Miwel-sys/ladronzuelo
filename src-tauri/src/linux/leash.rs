//! La correa en Linux: lo que lanza Ladronzuelo (yt-dlp y, por debajo, ffmpeg) se cierra con él.
//! Cada proceso lleva al lado un vigilante que solo espera. Si Ladronzuelo muere, aunque sea a la
//! fuerza, al vigilante se le corta la entrada y cierra el grupo entero.
use std::process::{Child, Command, Stdio};

use crate::hidden;

/// Hay que guardarla hasta que el proceso acabe: al soltarla se retira el vigilante.
pub struct Leash(Option<Child>);

pub fn tie(child: &Child) -> Leash {
    let watch = format!("read line; kill -s KILL -- -{}", child.id());
    let guard = hidden(Command::new("sh")).args(["-c", &watch]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    Leash(guard.ok())
}

impl Drop for Leash {
    fn drop(&mut self) {
        if let Some(guard) = &mut self.0 {
            let _ = guard.kill();
            let _ = guard.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        os::unix::process::ExitStatusExt,
        thread,
        time::{Duration, Instant},
    };

    /// Dura medio minuto si nadie lo cierra, y lanza a otro por su cuenta, como yt-dlp con ffmpeg.
    fn family() -> Child {
        hidden(Command::new("sh")).args(["-c", "sleep 30 & wait"]).spawn().unwrap()
    }

    fn alive(group: u32) -> bool {
        Command::new("sh").args(["-c", &format!("kill -s 0 -- -{group}")]).stderr(Stdio::null()).status().unwrap().success()
    }

    #[test]
    fn al_soltar_la_correa_se_cierra_todo_lo_atado() {
        let mut child = family();
        let mut leash = tie(&child);
        assert!(child.try_wait().unwrap().is_none());
        // Es lo que pasa cuando muere el programa.
        drop(leash.0.as_mut().unwrap().stdin.take());
        let start = Instant::now();
        assert_eq!(child.wait().unwrap().signal(), Some(9));
        assert!(start.elapsed() < Duration::from_secs(10));
        while alive(child.id()) {
            assert!(start.elapsed() < Duration::from_secs(10), "queda un hijo suelto");
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn retirar_al_vigilante_no_cierra_nada() {
        let mut child = family();
        drop(tie(&child));
        thread::sleep(Duration::from_millis(200));
        assert!(child.try_wait().unwrap().is_none());
        crate::kill_tree(child.id());
        child.wait().unwrap();
    }
}
