use crossterm::style::{Color, SetForegroundColor, ResetColor};
use crossterm::execute;
use chrono::Local;
use once_cell::sync::Lazy;
use regex::Regex;
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, Ordering};
 
 
pub const TITOLO: &str = "ScanRecapito v6.2.0";
pub const CONFIG_FILE: &str = "app.json";
pub const RECAPITI_CSV: &str = "recapiti_estratti.csv";
pub const PROGRESS_BAR_WIDTH: usize = 35;
pub const BOX_WIDTH: usize = 50;

pub static SILENT: AtomicBool = AtomicBool::new(false);

pub static RE_PUNTEGGIATURA_CODA: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"[.\-]$").unwrap()
});

#[macro_export]
macro_rules! sprintln {
    () => { if !$crate::utils::SILENT.load(std::sync::atomic::Ordering::Relaxed) { println!(); } };
    ($($arg:tt)*) => { if !$crate::utils::SILENT.load(std::sync::atomic::Ordering::Relaxed) { println!($($arg)*); } };
}

#[macro_export]
macro_rules! seprintln {
    () => { if !$crate::utils::SILENT.load(std::sync::atomic::Ordering::Relaxed) { eprintln!(); } };
    ($($arg:tt)*) => { if !$crate::utils::SILENT.load(std::sync::atomic::Ordering::Relaxed) { eprintln!($($arg)*); } };
}

pub fn stampa_box_errore(titolo: &str, messaggio: &str) {
    if SILENT.load(Ordering::Relaxed) { return; }
    let mut stderr = io::stderr();
    let _ = execute!(stderr, SetForegroundColor(Color::Red));
    eprintln!("\n\u{2554}{}\u{2557}", "\u{2550}".repeat(BOX_WIDTH));
    let lung_t = titolo.chars().count();
    let spazi_t = if lung_t < (BOX_WIDTH - 4) { BOX_WIDTH - 4 - lung_t } else { 0 };
    eprintln!("\u{2551}  {}{:spazi$}  \u{2551}", titolo, "", spazi = spazi_t);
    eprintln!("\u{255F}{}\u{2562}", "\u{2500}".repeat(BOX_WIDTH));
    for linea in messaggio.lines() {
        let lung_l = linea.chars().count();
        let spazi_l = if lung_l < (BOX_WIDTH - 4) { BOX_WIDTH - 4 - lung_l } else { 0 };
        eprintln!("\u{2551}  {}{:spazi$}  \u{2551}", linea, "", spazi = spazi_l);
    }
    eprintln!("\u{255A}{}\u{255D}\n", "\u{2550}".repeat(BOX_WIDTH));
    let _ = execute!(stderr, ResetColor);
}

pub fn print_box_line(testo: &str) {
    if SILENT.load(Ordering::Relaxed) { return; }
    let lung = testo.chars().count();
    let spazi = if lung < (BOX_WIDTH - 4) { BOX_WIDTH - 4 - lung } else { 0 };
    sprintln!("\u{2551}  {}{:spazi$}  \u{2551}", testo, "", spazi = spazi);
}

pub fn mostra_help_schermata() {
    if SILENT.load(Ordering::Relaxed) { return; }
    sprintln!("{}", "\u{2550}".repeat(BOX_WIDTH));
    sprintln!("  GUIDA ALL'UTILIZZO - ScanRecapito");
    sprintln!("{}", "\u{2550}".repeat(BOX_WIDTH));
    sprintln!(" Utilizzo standard da terminale: scan_recapito.exe [opzioni]");
    sprintln!();
    sprintln!(" Esempi pratici di lancio:");
    sprintln!("   scan_recapito.exe");
    sprintln!("   -> Genera un PDF con segnalibri e un CSV per ogni file in input_pdf,");
    sprintln!("      dentro la cartella output_pdf.");
    sprintln!();
    sprintln!("   scan_recapito.exe --UNICOFILE");
    sprintln!("   -> Pipeline Standard: unisce tutti i PDF in un unico grande file di output.");
    sprintln!();
    sprintln!("   scan_recapito.exe --FIXBIANCA");
    sprintln!("   -> Applica il padding geometrico delle pagine bianche/retro per mantenere");
    sprintln!("      il fronte-retro sincronizzato, su ciascun PDF generato.");
    sprintln!();
    sprintln!(" OPZIONI ACCETTATE:");
    sprintln!("   --ESTERO         : Abilita il controllo validit\u{00e0} indirizzi esteri, aggiungendo colonna SI/NO.");
    sprintln!("   --UNICOFILE      : Unisce tutti i documenti in un unico PDF (UnicoPDF.pdf/UnicoCSV.csv)");
    sprintln!("                      invece di un PDF per ogni file di input.");
    sprintln!("   --FIXBIANCA      : Abilita il calcolo e l'inserimento delle pagine bianche.");
    sprintln!("   --ROTAZIONE      : Forza la rotazione dei fogli in modalit\u{00e0} landscape.");
    sprintln!("   --COMPRESSIONE   : Esegue lo squeeze hardware del PDF tramite cpdf.");
    sprintln!("   --SILENT         : Nasconde completamente qualsiasi tipo di output a console.");
    sprintln!("   --OCR            : Abilita il pre-processing OCR per i PDF raster (solo immagini).");
    sprintln!("                      Richiede Tesseract + language pack italiano.");
    sprintln!("                      L'applicazione verifica e aiuta ad installare le dipendenze.");
    sprintln!("                      I PDF OCRizzati vengono salvati in input_pdf/ocr/.");
    sprintln!("   --help, -h       : Mostra questa schermata di spiegazione.");
    sprintln!("{}", "\u{2550}".repeat(BOX_WIDTH));
}

pub fn log_info(log_path: &std::path::Path, messaggio: &str) {
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(log_path) {
        let timestamp = Local::now().format("%Y-%m-%d %H:%M:%S");
        let _ = writeln!(file, "[{}] {}", timestamp, messaggio);
    }
}

pub fn print_progress_bar(corrente: usize, totale: usize, completato: bool, doc_elab: Option<usize>) {
    if totale == 0 || SILENT.load(Ordering::Relaxed) { return; }
    let riempiti = ((corrente as f64 / totale as f64) * PROGRESS_BAR_WIDTH as f64) as usize;
    let vuoti = PROGRESS_BAR_WIDTH.saturating_sub(riempiti);
    let barra = format!("{}{}", "\u{2588}".repeat(riempiti), "\u{2591}".repeat(vuoti));
    let doc_str = doc_elab.map(|d| format!("  doc.elab. {}", d)).unwrap_or_default();
    if completato {
        print!("\r [{}] {}/{} {}\n", barra, corrente, totale, doc_str);
    } else {
        print!("\r [{}] {}/{} {}", barra, corrente, totale, doc_str);
    }
    let _ = io::stdout().flush();
}

#[inline]
pub fn clean_string(s: &str) -> String {
    let trimmed = s.trim();
    if trimmed.is_empty() { return String::new(); }
    
    let mut out = String::with_capacity(trimmed.len());
    for c in trimmed.chars() {
        match c {
            '"' => out.push_str("\"\""),
            ';' => out.push(','),
            c if (32..=126).contains(&(c as u32)) || "\u{00e0}\u{00e8}\u{00ec}\u{00f2}\u{00f9}\u{00c0}\u{00c8}\u{00cc}\u{00d2}\u{00d9}".contains(c) => out.push(c),
            _ => out.push(' '),
        }
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_string_trim_e_escape() {
        assert_eq!(clean_string("  Mario Rossi  "), "Mario Rossi");
        assert_eq!(clean_string(""), "");
        assert_eq!(clean_string("   "), "");
        // virgolette doppie raddoppiate (escape CSV)
        assert_eq!(clean_string("O\"Brien"), "O\"\"Brien");
        // punto e virgola → virgola
        assert_eq!(clean_string("Via;Roma"), "Via,Roma");
        // caratteri non stampabili → spazio
        assert_eq!(clean_string("Via\x07Roma"), "Via Roma");
        // caratteri accentati mantenuti
        assert_eq!(clean_string("Via Garibaldi àèìòù"), "Via Garibaldi àèìòù");
    }

    #[test]
    fn punteggiatura_coda() {
        assert!(RE_PUNTEGGIATURA_CODA.is_match("Via Roma."));
        assert!(RE_PUNTEGGIATURA_CODA.is_match("Via Roma-"));
        assert!(!RE_PUNTEGGIATURA_CODA.is_match("Via Roma"));
        // la sostituzione rimuove solo la punteggiatura finale
        assert_eq!(RE_PUNTEGGIATURA_CODA.replace_all("Via Roma.", ""), "Via Roma");
    }
}
