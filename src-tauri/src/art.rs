//! Miniaturas: se guardan reducidas en disco y se les saca el color que manda.
//!
//! Tener copia propia evita que el historial se quede sin fotos: las direcciones
//! de TikTok o Instagram caducan a los pocos días.
use image::{codecs::jpeg::JpegEncoder, imageops, RgbImage};
use serde::Serialize;
use std::{
    collections::HashSet,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

use crate::{http, short_hash};

const MAX_WIDTH: u32 = 640;
const MAX_DOWNLOAD: u64 = 12 << 20;

#[derive(Serialize)]
pub struct Art {
    pub file: String,
    /// Tono en grados y croma, en OKLCH.
    pub h: f32,
    pub c: f32,
}

fn file_for(dir: &Path, url: &str) -> PathBuf {
    dir.join(format!("{}.jpg", short_hash(url)))
}

pub fn get(dir: &Path, url: &str) -> Result<Art, String> {
    if !url.starts_with("https://") {
        return Err("Miniatura sin dirección segura".into());
    }
    let path = file_for(dir, url);
    let img = match image::open(&path) {
        Ok(img) => img.to_rgb8(),
        Err(_) => {
            let img = download(url)?;
            save(&img, &path)?;
            img
        }
    };
    let (h, c) = colour(&img);
    Ok(Art { file: path.to_string_lossy().to_string(), h, c })
}

fn download(url: &str) -> Result<RgbImage, String> {
    let mut bytes = vec![];
    http()
        .get(url)
        .call()
        .map_err(|e| e.to_string())?
        .into_reader()
        .take(MAX_DOWNLOAD)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    let img = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
    let img = if img.width() > MAX_WIDTH {
        img.resize(MAX_WIDTH, u32::MAX, imageops::FilterType::Triangle)
    } else {
        img
    };
    Ok(img.to_rgb8())
}

fn save(img: &RgbImage, path: &Path) -> Result<(), String> {
    let mut out = vec![];
    JpegEncoder::new_with_quality(&mut out, 86).encode_image(img).map_err(|e| e.to_string())?;
    let tmp = path.with_extension(format!("{:?}.tmp", std::thread::current().id()));
    fs::write(&tmp, out).and_then(|_| fs::rename(&tmp, path)).map_err(|e| e.to_string())
}

/// Borra las que ya no usa nadie.
pub fn sweep<'a>(dir: &Path, used: impl Iterator<Item = &'a str>) {
    let keep: HashSet<PathBuf> = used.map(|u| file_for(dir, u)).collect();
    for f in fs::read_dir(dir).into_iter().flatten().flatten() {
        if !keep.contains(&f.path()) {
            let _ = fs::remove_file(f.path());
        }
    }
}

fn oklab([r, g, b]: [u8; 3]) -> (f32, f32, f32) {
    let lin = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    let (r, g, b) = (lin(r), lin(g), lin(b));
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    (
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    )
}

/// El tono con más presencia, contando más cuanto más vivo. Devuelve (tono, croma).
fn colour(img: &RgbImage) -> (f32, f32) {
    const BINS: usize = 24;
    let small = imageops::resize(img, 64, 36, imageops::FilterType::Triangle);
    let mut bins = [[0f32; 3]; BINS];
    for p in small.pixels() {
        let (l, a, b) = oklab(p.0);
        let c = a.hypot(b);
        // Ni las franjas negras ni los blancos dicen nada del vídeo.
        if !(0.14..0.97).contains(&l) || c < 0.02 {
            continue;
        }
        let hue = b.atan2(a).to_degrees().rem_euclid(360.0);
        let bin = &mut bins[(hue / 360.0 * BINS as f32) as usize % BINS];
        let weight = c.powf(1.4);
        bin[0] += weight;
        bin[1] += a * weight;
        bin[2] += b * weight;
    }
    // Con los vecinos, para que un tono a caballo entre dos casillas no pierda.
    let window = |i: usize| {
        let mut sum = [0f32; 3];
        for j in [i + BINS - 1, i, i + 1] {
            for (s, v) in sum.iter_mut().zip(bins[j % BINS]) {
                *s += v;
            }
        }
        sum
    };
    let best = (0..BINS).map(window).max_by(|x, y| x[0].total_cmp(&y[0])).unwrap_or_default();
    if best[0] <= f32::EPSILON {
        return (0.0, 0.0);
    }
    let (a, b) = (best[1] / best[0], best[2] / best[0]);
    (b.atan2(a).to_degrees().rem_euclid(360.0), a.hypot(b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn el_color_manda_sobre_las_franjas_negras() {
        let img = RgbImage::from_fn(160, 120, |_, y| if (20..100).contains(&y) { Rgb([30, 90, 220]) } else { Rgb([0, 0, 0]) });
        let (h, c) = colour(&img);
        assert!((250.0..275.0).contains(&h) && c > 0.15, "{h} {c}");
    }

    #[test]
    fn una_foto_gris_no_inventa_color() {
        assert_eq!(colour(&RgbImage::from_pixel(64, 36, Rgb([128, 128, 128]))), (0.0, 0.0));
    }

    #[test]
    fn se_borran_las_miniaturas_que_nadie_usa() {
        let dir = std::env::temp_dir().join(format!("lz-art-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        for u in ["https://a/1.jpg", "https://a/2.jpg"] {
            save(&RgbImage::new(4, 4), &file_for(&dir, u)).unwrap();
        }
        sweep(&dir, ["https://a/1.jpg"].into_iter());
        assert!(file_for(&dir, "https://a/1.jpg").exists());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }
}
