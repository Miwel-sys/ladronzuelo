//! La correa: lo que lanza Ladronzuelo (yt-dlp y, por debajo, ffmpeg) se cierra con él.
//! Se encarga Windows, así que vale igual si se cierra bien, a la fuerza o por un fallo.
use std::{
    mem::{size_of, zeroed},
    os::windows::io::AsRawHandle,
    process::Child,
    ptr::null,
    sync::OnceLock,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};

/// No se suelta nunca a mano: Windows la suelta cuando muere el programa, y con ella todo lo atado.
/// Solo se ata lo que se lanza para descargar. El reproductor que abre un vídeo no es suyo.
pub fn tie(child: &Child) {
    static LEASH: OnceLock<usize> = OnceLock::new();
    hold(*LEASH.get_or_init(leash), child);
}

fn leash() -> usize {
    unsafe {
        let job = CreateJobObjectW(null(), null());
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(job, JobObjectExtendedLimitInformation, &limits as *const _ as _, size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32);
        job as usize
    }
}

fn hold(leash: usize, child: &Child) {
    unsafe { AssignProcessToJobObject(leash as _, child.as_raw_handle() as _) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        process::{Command, Stdio},
        time::{Duration, Instant},
    };

    #[test]
    fn al_soltar_la_correa_se_cierra_todo_lo_atado() {
        let job = leash();
        // Dura medio minuto si nadie lo cierra.
        let mut child = Command::new("ping").args(["-n", "30", "127.0.0.1"]).stdout(Stdio::null()).spawn().unwrap();
        hold(job, &child);
        assert!(child.try_wait().unwrap().is_none());
        // Es lo que hace Windows cuando muere el programa.
        unsafe { windows_sys::Win32::Foundation::CloseHandle(job as _) };
        let start = Instant::now();
        child.wait().unwrap();
        assert!(start.elapsed() < Duration::from_secs(10));
    }
}
