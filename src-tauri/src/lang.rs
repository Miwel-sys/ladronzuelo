//! En qué idioma habla Ladronzuelo. Los textos van por parejas: en español y en inglés.
//! Los de la ventana están en `src/i18n.ts`.
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

#[cfg(not(test))]
mod now {
    use std::sync::atomic::{AtomicBool, Ordering};
    static ENGLISH: AtomicBool = AtomicBool::new(false);

    pub fn set(on: bool) {
        ENGLISH.store(on, Ordering::Relaxed);
    }
    pub fn get() -> bool {
        ENGLISH.load(Ordering::Relaxed)
    }
}

/// Las pruebas corren a la vez: cada una con su idioma.
#[cfg(test)]
mod now {
    use std::cell::Cell;
    thread_local!(static ENGLISH: Cell<bool> = const { Cell::new(false) });

    pub fn set(on: bool) {
        ENGLISH.set(on);
    }
    pub fn get() -> bool {
        ENGLISH.get()
    }
}

/// ¿Está Windows en algo que no sea una lengua de España?
pub fn windows_in_english() -> bool {
    // Los diez bits de abajo son la lengua; los demás, el país.
    spoken_abroad(unsafe { GetUserDefaultUILanguage() })
}

fn spoken_abroad(id: u16) -> bool {
    // Castellano, catalán, euskera y gallego.
    !matches!(id & 0x3ff, 0x0a | 0x03 | 0x2d | 0x56)
}

/// system | es | en
pub fn set(choice: &str) {
    now::set(match choice {
        "es" => false,
        "en" => true,
        _ => windows_in_english(),
    });
}

pub fn english() -> bool {
    now::get()
}

/// El texto que toca de los dos. Entre llaves admite lo mismo que `format!`.
macro_rules! say {
    ($es:literal, $en:literal) => {
        if $crate::lang::english() { format!($en) } else { format!($es) }
    };
}
pub(crate) use say;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cada_uno_en_su_idioma() {
        let n = 3;
        set("es");
        assert_eq!(say!("{n} vídeos", "{n} videos"), "3 vídeos");
        set("en");
        assert_eq!(say!("{n} vídeos", "{n} videos"), "3 videos");
        // España, México, catalán y gallego; Reino Unido, Estados Unidos, Francia y Portugal.
        for (id, abroad) in [(0x0c0a, false), (0x080a, false), (0x0403, false), (0x0456, false), (0x0809, true), (0x0409, true), (0x040c, true), (0x0816, true)] {
            assert_eq!(spoken_abroad(id), abroad, "{id:#x}");
        }
    }
}
