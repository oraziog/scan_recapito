use pdfium_render::prelude::*;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::utils::log_info;
use crate::sprintln;

const TESSERACT_PORTABLE_URL: &str = "https://digi.bib.uni-mannheim.de/tesseract/tesseract-ocr-w64-setup-5.4.0.20240606.exe";

fn cartella_tesseract_locale() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("tesseract")
}

fn eseguibile_tesseract_locale() -> PathBuf {
    cartella_tesseract_locale().join("tesseract.exe")
}

fn tessdata_locale() -> PathBuf {
    cartella_tesseract_locale().join("tessdata")
}

fn cerca_in_percorsi(candidates: &[PathBuf]) -> Option<PathBuf> {
    candidates.iter().find(|p| p.exists()).cloned()
}

fn cerca_nella_cartella_downloads(nome_file: &str) -> Option<PathBuf> {
    let home = std::env::var("USERPROFILE").ok()?;
    let downloads = PathBuf::from(home).join("Downloads");
    let entries = fs::read_dir(&downloads).ok()?;
    for entry in entries.flatten() {
        if entry.path().is_dir() {
            let name_str = entry.file_name().to_string_lossy().to_string();
            if name_str.starts_with("tesseract") {
                let target = entry.path().join(nome_file);
                if target.exists() {
                    return Some(target);
                }
            }
        }
    }
    None
}

pub fn trova_tesseract() -> Option<PathBuf> {
    if Command::new("tesseract")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
    {
        return Some(PathBuf::from("tesseract"));
    }

    let locale = eseguibile_tesseract_locale();
    if locale.exists() {
        return Some(locale);
    }

    let candidates = [
        PathBuf::from("C:\\Program Files\\Tesseract-OCR\\tesseract.exe"),
        PathBuf::from("C:\\Program Files (x86)\\Tesseract-OCR\\tesseract.exe"),
    ];
    if let Some(p) = cerca_in_percorsi(&candidates) {
        return Some(p);
    }

    cerca_nella_cartella_downloads("tesseract.exe")
}

pub fn trova_tessdata() -> Option<PathBuf> {
    let locale = tessdata_locale();
    if locale.exists() {
        return Some(locale);
    }

    let candidates = [
        PathBuf::from("C:\\Program Files\\Tesseract-OCR\\tessdata"),
        PathBuf::from("C:\\Program Files (x86)\\Tesseract-OCR\\tessdata"),
    ];
    if let Some(p) = cerca_in_percorsi(&candidates) {
        return Some(p);
    }

    cerca_nella_cartella_downloads("tessdata")
}

fn download_file(url: &str, dest: &Path, log_path: &Path) -> bool {
    log_info(log_path, &format!("DOWNLOAD: {} -> {}", url, dest.display()));

    let dest_str = dest.to_string_lossy().to_string();

    let curl_paths = [
        "curl.exe",
        "C:\\Windows\\System32\\curl.exe",
        "C:\\Windows\\SysWOW64\\curl.exe",
    ];

    for curl_cmd in &curl_paths {
        let result = Command::new(curl_cmd)
            .args(["-L", "-s", "-o", &dest_str, "--create-dirs", url])
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output();

        match result {
            Ok(out) if out.status.success() && dest.exists() => {
                let size = fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
                log_info(log_path, &format!("DOWNLOAD completato via {} ({} bytes)", curl_cmd, size));
                return true;
            }
            Ok(out) => {
                let stderr = String::from_utf8_lossy(&out.stderr);
                log_info(log_path, &format!("DOWNLOAD curl {} exit={:?} stderr={}", curl_cmd, out.status.code(), stderr.trim()));
            }
            Err(e) => {
                log_info(log_path, &format!("DOWNLOAD curl {} errore: {}", curl_cmd, e));
            }
        }
    }

    log_info(log_path, "DOWNLOAD: curl non disponibile, provo PowerShell...");

    let dest_ps = dest.to_string_lossy().replace('\'', "''");
    let url_ps = url.replace('\'', "''");

    let ps_cmd = format!(
        "[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12 -bor [Net.SecurityProtocolType]::Tls13; (New-Object Net.WebClient).DownloadFile('{}', '{}')",
        url_ps, dest_ps
    );

    let status = Command::new("powershell")
        .args(["-ExecutionPolicy", "Bypass", "-Command", &ps_cmd])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();

    match status {
        Ok(s) if s.success() && dest.exists() => {
            log_info(log_path, &format!("DOWNLOAD completato via PowerShell: {} bytes", fs::metadata(dest).map(|m| m.len()).unwrap_or(0)));
            true
        }
        Ok(s) => {
            log_info(log_path, &format!("DOWNLOAD PowerShell fallito (exit code: {:?})", s.code()));
            false
        }
        Err(e) => {
            log_info(log_path, &format!("DOWNLOAD PowerShell errore: {}", e));
            false
        }
    }
}

fn installa_tesseract_portable(log_path: &Path) -> bool {
    let tesseract_dir = cartella_tesseract_locale();
    if tesseract_dir.exists() && eseguibile_tesseract_locale().exists() {
        return true;
    }

    sprintln!("  Download Tesseract OCR (~48 MB)...");
    sprintln!("  (potrebbe richiedere qualche minuto)");

    let setup_path = tesseract_dir.parent().unwrap_or(Path::new(".")).join("tesseract_setup.exe");

    if !download_file(TESSERACT_PORTABLE_URL, &setup_path, log_path) {
        sprintln!("  \u{26a0}\u{fe0f}  Download fallito. Verifica la connessione Internet.");
        return false;
    }

    sprintln!("  Installazione Tesseract...");
    let _ = fs::create_dir_all(&tesseract_dir);

    let d_arg = format!("/D={}", tesseract_dir.to_string_lossy());
    let status = Command::new(&setup_path)
        .args(["/S", &d_arg])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();

    let _ = fs::remove_file(&setup_path);

    match status {
        Ok(s) if s.success() && eseguibile_tesseract_locale().exists() => {
            sprintln!("  Tesseract installato in: {}", tesseract_dir.display());
            log_info(log_path, &format!("INSTALLAZIONE TESSERACT: successo in {}", tesseract_dir.display()));
            true
        }
        Ok(_) => {
            if let Some(found) = trova_tesseract() {
                sprintln!("  Tesseract installato in: {}", found.display());
                log_info(log_path, &format!("INSTALLAZIONE TESSERACT: trovato in {}", found.display()));
                true
            } else {
                sprintln!("  \u{26a0}\u{fe0f}  Installazione fallita.");
                log_info(log_path, "INSTALLAZIONE TESSERACT: fallita");
                false
            }
        }
        Err(e) => {
            sprintln!("  \u{26a0}\u{fe0f}  Errore installazione: {}", e);
            log_info(log_path, &format!("INSTALLAZIONE TESSERACT: errore: {}", e));
            false
        }
    }
}

fn valida_percorso_tesseract(path_str: &str) -> Option<PathBuf> {
    let p = PathBuf::from(path_str.trim().trim_matches('"').trim_matches('\''));
    if p.exists() && p.extension().map_or(false, |e| e.eq_ignore_ascii_case("exe")) {
        return Some(p);
    }
    None
}

pub fn verifica_e_installa_ocr(log_path: &Path, silent: bool) -> Option<PathBuf> {
    if let Some(exe) = trova_tesseract() {
        return Some(exe);
    }

    if silent {
        log_info(log_path, "OCR: Tesseract non trovato, skip installazione");
        return None;
    }

    let sep = "\u{2500}".repeat(50);
    sprintln!();
    sprintln!("\u{2550}\u{2550} DIPENDENZE OCR \u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}");
    sprintln!("  [\u{2717}] Tesseract OCR non trovato");
    sprintln!("  (la lingua inglese \u{2018}eng\u{2019} e' inclusa)");
    sprintln!("{}", sep);
    sprintln!("  Cosa vuoi fare?");
    sprintln!("    [1] Installa Tesseract automaticamente (~48 MB, serve Internet)");
    sprintln!("    [2] Indica il percorso di tesseract.exe manualmente");
    sprintln!("    [3] Annulla OCR");
    sprintln!("{}", sep);
    sprintln!("  Scegli (1/2/3): ");

    let mut input = String::new();
    if io::stdin().read_line(&mut input).is_err() {
        log_info(log_path, "OCR: lettura input fallita");
        return None;
    }

    match input.trim() {
        "1" => {
            if installa_tesseract_portable(log_path) {
                if let Some(exe) = trova_tesseract() {
                    sprintln!("\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}");
                    return Some(exe);
                }
            }
            sprintln!("  Installazione non riuscita. Puoi riprovare con l'opzione 2.");
        }
        "2" => {
            loop {
                sprintln!("  Incolla il percorso completo di tesseract.exe:");
                sprintln!("  (es. C:\\Program Files\\Tesseract-OCR\\tesseract.exe)");
                let mut path_input = String::new();
                if io::stdin().read_line(&mut path_input).is_err() {
                    break;
                }
                match valida_percorso_tesseract(&path_input) {
                    Some(exe) => {
                        log_info(log_path, &format!("OCR: percorso manuale validato: {}", exe.display()));
                        sprintln!("\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}");
                        return Some(exe);
                    }
                    None => {
                        sprintln!("  Percorso non valido o file inesistente. Riprova (o scrivi 'q' per annullare).");
                        if path_input.trim().eq_ignore_ascii_case("q") {
                            break;
                        }
                    }
                }
            }
        }
        _ => {
            sprintln!("  OCR annullato.");
        }
    }

    sprintln!("\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}\u{2550}");
    log_info(log_path, "OCR: Tesseract non disponibile dopo interazione utente");
    None
}

pub const DPI_BOLLETTINO: u32 = 150;
pub const DPI_INDIRIZZO: u32 = 300;
pub const OCR_TIMEOUT_SECS_PER_WORKER: u64 = 15;

/// Timeout OCR scalato con il numero di worker paralleli
/// (piu' worker = piu' attesa reale prima di dichiarare il blocco).
pub fn timeout_scalato(worker_count: usize) -> Duration {
    Duration::from_secs(OCR_TIMEOUT_SECS_PER_WORKER.saturating_mul(worker_count.max(1) as u64))
}

/// Converte un [PdfBitmap] di pdfium in una [image::DynamicImage] RGBA
fn bitmap_a_dynamic_image(bitmap: &PdfBitmap) -> Option<image::DynamicImage> {
    let w = bitmap.width();
    let h = bitmap.height();
    if w <= 0 || h <= 0 {
        return None;
    }
    let rgba = bitmap.as_rgba_bytes();
    image::RgbaImage::from_raw(w as u32, h as u32, rgba).map(image::DynamicImage::ImageRgba8)
}

/// Estrae l'immagine embedded della pagina (quella piu' grande, tipicamente lo scan),
/// altrimenti rende la pagina intera al DPI di fallback.
/// Evita il ri-rendering quando l'immagine e' gia' presente dentro il PDF.
fn immagine_pagina(doc: &PdfDocument, page: &PdfPage, fallback_dpi: u32) -> Option<image::DynamicImage> {
    let mut migliore: Option<image::DynamicImage> = None;
    let mut area_massima: u64 = 0;
    for object in page.objects().iter() {
        if let Some(img_obj) = object.as_image_object() {
            if let Ok(img) = img_obj.get_processed_image(doc) {
                let area = img.width() as u64 * img.height() as u64;
                if area > area_massima {
                    area_massima = area;
                    migliore = Some(img);
                }
            }
        }
    }
    if let Some(img) = migliore {
        return Some(img);
    }

    let scale = fallback_dpi as f32 / 72.0;
    let config = PdfRenderConfig::new()
        .scale_page_by_factor(scale)
        .use_print_quality(true);
    let bitmap = page.render_with_config(&config).ok()?;
    bitmap_a_dynamic_image(&bitmap)
}

/// Salva l'immagine come TIFF grayscale 8-bit
fn save_tiff_gray(img: &image::DynamicImage, path: &Path) -> io::Result<()> {
    img.to_luma8()
        .save_with_format(path, image::ImageFormat::Tiff)
        .map_err(|e| io::Error::new(io::ErrorKind::Other, format!("Salvataggio TIFF: {}", e)))
}

/// Esegue tesseract su un TIFF (stdout mode) con OMP_THREAD_LIMIT=1 e timeout con kill.
/// Il risultato e' il testo grezzo, senza normalizzazione.
fn run_tesseract_tiff(
    tess_exe: &Path,
    tiff_path: &Path,
    dpi: u32,
    tessdata: Option<&Path>,
    timeout: Duration,
) -> Option<String> {
    let mut cmd = Command::new(tess_exe);
    cmd.arg(tiff_path.to_str()?)
        .arg("stdout")
        .arg("-l")
        .arg("eng")
        .arg("--dpi")
        .arg(dpi.to_string())
        .arg("--oem")
        .arg("3")
        .arg("--psm")
        .arg("3")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .env("OMP_THREAD_LIMIT", "1");

    if let Some(td) = tessdata {
        cmd.env("TESSDATA_PREFIX", td.to_string_lossy().to_string());
    }

    let mut child = cmd.spawn().ok()?;
    let inizio = Instant::now();

    loop {
        match child.try_wait().ok()? {
            Some(status) => {
                if !status.success() {
                    return None;
                }
                let mut out = Vec::new();
                if let Some(mut stdout) = child.stdout.take() {
                    let _ = stdout.read_to_end(&mut out);
                }
                return String::from_utf8(out).ok();
            }
            None => {
                if inizio.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

/// Ritaglia un'immagine con clamp sui bordi (crop "safe")
fn crop_safe(img: &image::DynamicImage, x: u32, y: u32, w: u32, h: u32) -> image::DynamicImage {
    let iw = img.width();
    let ih = img.height();
    if iw == 0 || ih == 0 || w == 0 || h == 0 {
        return image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            1,
            1,
            image::Rgb([255, 255, 255]),
        ));
    }
    let x = x.min(iw - 1);
    let y = y.min(ih - 1);
    let w = w.min(iw - x).max(1);
    let h = h.min(ih - y).max(1);
    img.crop_imm(x, y, w, h)
}

/// OCR bollettino: un solo pass sulla pagina intera ridimensionata a `dpi`
/// (default 150) con Lanczos3. Ritorna il testo grezzo (senza normalizzazione).
pub fn ocr_bollettino_pagina(
    doc: &PdfDocument,
    page: &PdfPage,
    page_idx: u16,
    dpi: u32,
    tess_exe: &Path,
    temp_dir: &Path,
    timeout: Duration,
) -> Option<String> {
    let img = immagine_pagina(doc, page, dpi)?;

    let page_w_pt = page.width().value;
    let target_w = ((page_w_pt * dpi as f32) / 72.0) as u32;
    let img = if target_w > 0 && img.width() > target_w {
        let ratio = target_w as f64 / img.width() as f64;
        let new_h = ((img.height() as f64) * ratio) as u32;
        img.resize_exact(target_w.max(1), new_h.max(1), image::imageops::FilterType::Lanczos3)
    } else {
        img
    };

    let tiff_path = temp_dir.join(format!("boll_{}.tiff", page_idx));
    save_tiff_gray(&img, &tiff_path).ok()?;
    let testo = run_tesseract_tiff(tess_exe, &tiff_path, dpi, trova_tessdata().as_deref(), timeout);
    let _ = fs::remove_file(&tiff_path);
    testo
}

/// OCR della regione indirizzo: un solo pass, crop della pagina con flip verticale
/// (origine PDF basso-sinistra) usando il DPI effettivo dell'immagine estratta.
pub fn ocr_regione_indirizzo(
    doc: &PdfDocument,
    page: &PdfPage,
    page_idx: u16,
    x_pt: f32,
    y_pt: f32,
    w_pt: f32,
    h_pt: f32,
    tess_exe: &Path,
    temp_dir: &Path,
    timeout: Duration,
) -> Option<String> {
    let img = immagine_pagina(doc, page, DPI_INDIRIZZO)?;

    let page_w_pt = page.width().value;
    let page_h_pt = page.height().value;
    let scale = if page_w_pt > 0.0 {
        img.width() as f64 / page_w_pt as f64
    } else {
        DPI_INDIRIZZO as f64 / 72.0
    };

    let x = (x_pt as f64 * scale).round() as u32;
    let w = (w_pt as f64 * scale).round() as u32;
    let h = (h_pt as f64 * scale).round() as u32;
    let page_h_px = (page_h_pt as f64 * scale).round() as u32;
    let y = page_h_px
        .saturating_sub((y_pt as f64 * scale).round() as u32)
        .saturating_sub(h);

    let crop = crop_safe(&img, x, y, w, h);

    let tiff_path = temp_dir.join(format!("addr_{}.tiff", page_idx));
    save_tiff_gray(&crop, &tiff_path).ok()?;
    let testo = run_tesseract_tiff(tess_exe, &tiff_path, DPI_INDIRIZZO, trova_tessdata().as_deref(), timeout);
    let _ = fs::remove_file(&tiff_path);
    testo
}
