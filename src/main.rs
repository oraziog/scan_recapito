mod config;
mod address;
mod scanner;
mod composer;
mod utils;
mod pdf_merge;
mod ocr;
  
use std::{
    env,
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio, Child},
    sync::atomic::{AtomicUsize, AtomicBool, Ordering},
    sync::{Arc, Mutex},
    time::Instant,
};

use crossterm::style::{Color, SetForegroundColor, ResetColor};
use crossterm::execute;
use once_cell::sync::Lazy;

use config::carica_configurazione_safe;
use utils::*;
use address::carica_dati_riferimento;
use scanner::{scan_all_pdfs, prepara_campi_compilati};
use composer::{genera_pdf_da_records, crea_pdf_blank, PipelineConfig};

pub static PROCESSO_ATTIVO: Lazy<Mutex<Option<Child>>> = Lazy::new(|| Mutex::new(None));
pub static CARTELLA_TEMP_ATTIVA: Lazy<Mutex<Option<PathBuf>>> = Lazy::new(|| Mutex::new(None));

fn main() -> io::Result<()> {
    let args: Vec<String> = env::args().collect();
    let mut stdout = io::stdout();
    
    if args.contains(&"--help".to_string()) || args.contains(&"-h".to_string()) {
        mostra_help_schermata();
        return Ok(());
    }
    
    let cronometro_totale = Instant::now();
    let documenti_elaborati = Arc::new(AtomicUsize::new(0));
    let necessita_rotazione = Arc::new(AtomicBool::new(false));

    let flags = parse_command_line_args(&args)?;

    if flags.flag_silent {
        SILENT.store(true, Ordering::Relaxed);
    }

    // Se flag test-lopdf-merge, esegui il test e termina
    if flags.flag_test_lopdf_merge {
        esegui_test_lopdf_merge(&args)?;
        return Ok(());
    }

    if !validate_dependencies() {
        std::process::exit(1);
    }

    let config = carica_configurazione_safe().unwrap_or_else(|_| std::process::exit(1));
    let log_path = PathBuf::from(&config.percorso_file_log);
    let log_dir = log_path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(log_dir)?;

    setup_ctrl_c_handler(&log_path);

    if !carica_riferimenti_geografici()? {
        std::process::exit(1);
    }

    let (files, total_files) = prepara_cartelle_e_file(&config)?;
    if total_files == 0 {
        sprintln!("\n[INFO] Nessun file PDF rilevato nella cartella d'input.");
        log_info(&log_path, "SESSIONE ANNULLATA: Nessun file PDF.");
        return Ok(());
    }

    mostra_intestazione(&stdout, &flags, total_files)?;

    log_info(&log_path, &format!("AVVIO SESSIONE == FILE NAME TIPO: {}", files[0].file_name().unwrap_or_default().to_string_lossy()));

    if !Path::new(utils::CONFIG_FILE).exists() {
        log_info(&log_path, &format!("MANCANTE: file configurazione '{}'", utils::CONFIG_FILE));
    }
    if !verifica_cpdf_disponibile() {
        log_info(&log_path, "MANCANTE: cpdf non trovato nel PATH");
    }
    #[cfg(target_os = "windows")]
    {
        if !Path::new("pdfium.dll").exists() {
            log_info(&log_path, "MANCANTE: pdfium.dll non presente nella cartella di lavoro");
        }
    }
    if !Path::new("CAP-CITTA-PROV_ITALIAne.csv").exists() {
        log_info(&log_path, "MANCANTE: dizionario 'CAP-CITTA-PROV_ITALIAne.csv'");
    }

    let temp_dir = env::temp_dir().join(format!(
        "ScanRecapito_tmp_{}",
        chrono::Local::now().format("%Y%m%d_%H%M%S_%f")
    ));
    fs::create_dir_all(&temp_dir)?;
    if let Ok(mut guard) = CARTELLA_TEMP_ATTIVA.lock() { *guard = Some(temp_dir.clone()); }

    let campi_compilati = prepara_campi_compilati(&config);
    let nomi_campi_attivi: Vec<String> = config.campi_aggiuntivi.iter()
        .filter(|c| c.attivo)
        .map(|c| c.nome_campo.clone())
        .collect();

    let ocr_exe = if flags.flag_ocr {
        match ocr::verifica_e_installa_ocr(&log_path, flags.flag_silent) {
            Some(exe) => {
                sprintln!("  OCR abilitato: Tesseract trovato in {}", exe.display());
                log_info(&log_path, &format!("OCR ABILITATO: {}", exe.display()));
                Some(exe)
            }
            None => {
                seprintln!("  Continuo senza OCR (Tesseract non disponibile).");
                log_info(&log_path, "OCR DISABILITATO: dipendenze non disponibili");
                None
            }
        }
    } else {
        None
    };

    sprintln!("[1/3] Scansione e estrazione anagrafiche...");
    let (records_fase1, file_falliti) = scan_all_pdfs(
        &files, 
        &config, 
        &campi_compilati, 
        total_files,
        &documenti_elaborati,
        &necessita_rotazione,
        ocr_exe.as_ref(),
    );
    
    if !file_falliti.is_empty() {
        for (f, err) in file_falliti {
            log_info(&log_path, &format!("FILE FALLITO: {} - {}", f, err));
        }
    }

    let recapiti_path = PathBuf::from(&config.cartella_input_pdf).join(RECAPITI_CSV);
    scrivi_csv_intermedio(&recapiti_path, &records_fase1, &flags, &nomi_campi_attivi)?;

    let output_dir = PathBuf::from(&config.cartella_output_pdf);

    let blank_path = temp_dir.join("blank.pdf");
    if flags.flag_fix_bianca {
        if let Err(e) = crea_pdf_blank(&blank_path) {
            log_info(&log_path, &format!("AVVISO: Blank PDF creation fallita: {}. Continuo senza pagine bianche.", e));
            seprintln!("  AVVISO: Blank PDF creation fallita: {}. Continuo senza pagine bianche.", e);
        }
    }
    let ha_campi_aggiuntivi = !nomi_campi_attivi.is_empty();
    let mut fogli_bianchi_totali = 0usize;
    let mut pdf_generati = 0usize;

    if flags.flag_unico_file {
        sprintln!("[2/3] Mappatura indici globali dei documenti...");
        sprintln!("[3/3] Generazione PDF unico...");

        let final_pdf_path = output_dir.join("UnicoPDF.pdf");
        let final_csv_path = output_dir.join("UnicoCSV.csv");
        for path in &[&final_pdf_path, &final_csv_path] {
            if path.exists() { let _ = fs::remove_file(path); }
        }

        let (_num_records, fogli_bianchi, _serve_bianca) = genera_pdf_da_records(
            &records_fase1,
            &PipelineConfig {
                temp_dir: &temp_dir,
                blank_path: &blank_path,
                final_pdf_path: &final_pdf_path,
                final_csv_path: &final_csv_path,
                nomi_campi_attivi: &nomi_campi_attivi,
                necessita_rotazione: &necessita_rotazione,
                log_path: &log_path,
                flag_fix_bianca: flags.flag_fix_bianca,
                flag_rotazione: flags.flag_rotazione,
                flag_compressione: flags.flag_compressione,
                flag_estero: flags.flag_estero,
                ha_campi_aggiuntivi,
            },
        )?;

        fogli_bianchi_totali = fogli_bianchi;

        if !SILENT.load(Ordering::Relaxed) { execute!(stdout, SetForegroundColor(Color::Green))?; }
        sprintln!("\n\u{221a} Pipeline completata con successo!");
        sprintln!(" -> PDF Unico:        {}", final_pdf_path.display());
        sprintln!(" -> Tracciato CSV:    {}", final_csv_path.display());
        if !SILENT.load(Ordering::Relaxed) { execute!(stdout, ResetColor)?; }
    } else {
        sprintln!("[2/3] Generazione segnalibri e CSV per ogni file...");
        sprintln!("[3/3] Scrittura PDF di output...");

        for rec in &records_fase1 {
            let stem = Path::new(&rec.filename)
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| rec.filename.clone());
            let final_pdf_path = output_dir.join(format!("{}.pdf", stem));
            let final_csv_path = output_dir.join(format!("{}.csv", stem));
            for path in &[&final_pdf_path, &final_csv_path] {
                if path.exists() { let _ = fs::remove_file(path); }
            }

            match genera_pdf_da_records(
                std::slice::from_ref(rec),
                &PipelineConfig {
                    temp_dir: &temp_dir,
                    blank_path: &blank_path,
                    final_pdf_path: &final_pdf_path,
                    final_csv_path: &final_csv_path,
                    nomi_campi_attivi: &nomi_campi_attivi,
                    necessita_rotazione: &necessita_rotazione,
                    log_path: &log_path,
                    flag_fix_bianca: flags.flag_fix_bianca,
                    flag_rotazione: flags.flag_rotazione,
                    flag_compressione: flags.flag_compressione,
                    flag_estero: flags.flag_estero,
                    ha_campi_aggiuntivi,
                },
            ) {
                Ok((_, fogli_bianchi, _)) => {
                    fogli_bianchi_totali += fogli_bianchi;
                    pdf_generati += 1;
                }
                Err(e) => {
                    log_info(&log_path, &format!("FILE OUTPUT FALLITO: {} - {}", rec.filename, e));
                    seprintln!("  AVVISO: Generazione output fallita per {}: {}", rec.filename, e);
                }
            }
        }

        if !SILENT.load(Ordering::Relaxed) { execute!(stdout, SetForegroundColor(Color::Green))?; }
        sprintln!("\n\u{221a} Pipeline completata con successo!");
        sprintln!(" -> Cartella output:  {}", output_dir.display());
        sprintln!(" -> PDF generati:     {}", pdf_generati);
        if !SILENT.load(Ordering::Relaxed) { execute!(stdout, ResetColor)?; }
    }

    let _ = fs::remove_dir_all(&temp_dir);
    if let Ok(mut guard) = CARTELLA_TEMP_ATTIVA.lock() { *guard = None; }

    let tempo_totale = cronometro_totale.elapsed().as_secs();
    let tt_ore = tempo_totale / 3600;
    let tt_minuti = (tempo_totale % 3600) / 60;
    let tt_sec = tempo_totale % 60;

    let doc_totali = documenti_elaborati.load(Ordering::SeqCst);

    log_info(&log_path, &format!("FINE SESSIONE == DOC.TOT. {} == FGL.BIANCHI {} == TEMPO {:02}:{:02}:{:02}", doc_totali, fogli_bianchi_totali, tt_ore, tt_minuti, tt_sec));

    if !SILENT.load(Ordering::Relaxed) { execute!(stdout, SetForegroundColor(Color::Green))?; }
    sprintln!(" -> Documenti totali: {}", doc_totali);
    if flags.flag_fix_bianca { sprintln!(" -> Fogli bianchi:    {}", fogli_bianchi_totali); }
    sprintln!(" -> Tempo:            {:02}:{:02}:{:02}", tt_ore, tt_minuti, tt_sec);
    if !SILENT.load(Ordering::Relaxed) { execute!(stdout, ResetColor)?; }

    Ok(())
}

struct CommandFlags {
    flag_unico_file: bool,
    flag_fix_bianca: bool,
    flag_rotazione: bool,
    flag_compressione: bool,
    flag_estero: bool,
    flag_test_lopdf_merge: bool,
    flag_silent: bool,
    flag_ocr: bool,
}

fn parse_command_line_args(args: &[String]) -> io::Result<CommandFlags> {
    let mut flags = CommandFlags {
        flag_unico_file: false,
        flag_fix_bianca: false,
        flag_rotazione: false,
        flag_compressione: false,
        flag_estero: false,
        flag_test_lopdf_merge: false,
        flag_silent: false,
        flag_ocr: false,
    };

    // Controlla subito se c'Ã¨ --test-lopdf-merge
    if args.len() > 1 && (args[1] == "--test-lopdf-merge" || args[1] == "-test-lopdf-merge") {
        flags.flag_test_lopdf_merge = true;
        return Ok(flags);
    }

    for arg in args.iter().skip(1) {
        let arg_norm = if arg.starts_with("--") {
            &arg[2..]
        } else if arg.starts_with("-") {
            &arg[1..]
        } else {
            arg.as_str()
        };
        match arg_norm {
            "UNICOFILE" => flags.flag_unico_file = true,
            "FIXBIANCA" => flags.flag_fix_bianca = true,
            "ROTAZIONE" => flags.flag_rotazione = true,
            "COMPRESSIONE" => flags.flag_compressione = true,
            "ESTERO" => flags.flag_estero = true,
            "SILENT" => flags.flag_silent = true,
            "OCR" => flags.flag_ocr = true,
            _ => {
                stampa_box_errore("ARGOMENTO NON VALIDO", &format!("L'argomento '{}' non Ã¨ riconosciuto.", arg));
                mostra_help_schermata();
                std::process::exit(1);
            }
        }
    }

    Ok(flags)
}

fn validate_dependencies() -> bool {
    let mut errori = false;

    if !Path::new(utils::CONFIG_FILE).exists() {
        stampa_box_errore("FILE DI CONFIGURAZIONE MANCANTE", &format!("Impossibile trovare '{}'.", utils::CONFIG_FILE));
        errori = true;
    }

    // cpdf non Ã¨ piÃ¹ obbligatorio per il merge, ma Ã¨ ancora usato per compressione e blank
    // Verifichiamo solo se Ã¨ disponibile per le funzioni opzionali
    let cpdf_disponibile = verifica_cpdf_disponibile();
    if !cpdf_disponibile {
        seprintln!("  ⚠️  AVVISO: cpdf non trovato. La compressione e la creazione pagine bianche potrebbero non funzionare.");
    }

    #[cfg(target_os = "windows")]
    {
        if !Path::new("pdfium.dll").exists() {
            stampa_box_errore("LIBRERIA MANCANTE", "Errore: 'pdfium.dll' non presente.");
            errori = true;
        }
    }

    !errori
}

fn carica_riferimenti_geografici() -> io::Result<bool> {
    let ref_file = "CAP-CITTA-PROV_ITALIAne.csv";
    if !Path::new(ref_file).exists() {
        stampa_box_errore("DIZIONARIO MANCANTE", &format!("File di riferimento '{}' non trovato.", ref_file));
        return Ok(false);
    }
    if let Err(e) = carica_dati_riferimento(ref_file) {
        stampa_box_errore("ERRORE DIZIONARIO", &format!("Impossibile caricare: {}", e));
        return Ok(false);
    }
    Ok(true)
}

fn prepara_cartelle_e_file(config: &config::AppConfig) -> io::Result<(Vec<PathBuf>, usize)> {
    let folder_input = PathBuf::from(&config.cartella_input_pdf);
    let folder_output = PathBuf::from(&config.cartella_output_pdf);
    let recapiti_path = folder_input.join(RECAPITI_CSV);

    fs::create_dir_all(&folder_input)?;
    fs::create_dir_all(&folder_output)?;

    if recapiti_path.exists() { let _ = fs::remove_file(&recapiti_path); }

    let mut files: Vec<PathBuf> = fs::read_dir(&folder_input)?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().map_or(false, |ext| ext.eq_ignore_ascii_case("pdf")))
        .collect();
    files.sort();

    let total = files.len();
    Ok((files, total))
}

fn scrivi_csv_intermedio(
    recapiti_path: &Path,
    records_fase1: &[scanner::ScanRecord],
    flags: &CommandFlags,
    nomi_campi_attivi: &[String],
) -> io::Result<()> {
    let mut csv_writer = BufWriter::new(File::create(recapiti_path)?);
    let _ = csv_writer.write_all(b"\xEF\xBB\xBF");
    
    let mut intestazione = "nome_file;Destinatario;Indirizzo;Cap-Loc-Prv;CAP_E;LOCALITA_E;PROV_E;Da_Pag;A_Pag;TotPag;Bollettino".to_string();
    if flags.flag_estero { intestazione.push_str(";Estero"); }
    if !nomi_campi_attivi.is_empty() {
        for nome in nomi_campi_attivi { intestazione.push_str(&format!(";{}", nome)); }
    }
    writeln!(csv_writer, "{}", intestazione)?;
    
    for rec in records_fase1 {
        for anag in &rec.records_anagrafici {
            let start = anag.pagine_locali.first().map(|p| p + 1).unwrap_or(0);
            let end = anag.pagine_locali.last().map(|p| p + 1).unwrap_or(0);
            let tot = anag.pagine_locali.len();
            let boll = anag.indici_bollettino.iter()
                .map(|&idx| format!("B{}B", anag.pagine_locali[idx] + 1))
                .collect::<Vec<_>>()
                .join(",");
                
            let mut riga = format!("{};{};{};{};{}", rec.filename, anag.testo_ancora, start, end, tot);
            riga.push_str(&format!(";{}", boll));
            
            if flags.flag_estero {
                let esito = address::estrai_estero_da_csv_blocco(&anag.testo_ancora);
                riga.push_str(&format!(";\"{}\"", esito));
            }

            if !nomi_campi_attivi.is_empty() {
                for k in nomi_campi_attivi {
                    let val = anag.mappa_campi.get(k).map(|s| s.as_str()).unwrap_or("");
                    riga.push_str(&format!(";\"{}\"", val.replace('"', "\"\"")));
                }
            }
            writeln!(csv_writer, "{}", riga)?;
        }
    }
    csv_writer.flush()?;
    Ok(())
}



fn mostra_intestazione(stdout: &std::io::Stdout, flags: &CommandFlags, total: usize) -> io::Result<()> {
    if SILENT.load(Ordering::Relaxed) { return Ok(()); }
    let mut stdout = stdout.lock();
    execute!(stdout, SetForegroundColor(Color::Cyan))?;
    sprintln!("\u{2554}{}\u{2557}", "\u{2550}".repeat(BOX_WIDTH));
    print_box_line(TITOLO);
    sprintln!("\u{255F}{}\u{2562}", "\u{2500}".repeat(BOX_WIDTH));
    print_box_line(&format!("Documenti: {} | Modalit\u{00e0}: {}", total, if flags.flag_unico_file { "UNICO FILE" } else { "FILE SINGOLI" }));
    sprintln!("\u{255A}{}\u{255D}", "\u{2550}".repeat(BOX_WIDTH));
    execute!(stdout, ResetColor)?;
    sprintln!();
    Ok(())
}

fn setup_ctrl_c_handler(log_path: &PathBuf) {
    let log_path = log_path.clone();
    let _ = ctrlc::set_handler(move || {
        log_info(&log_path, "SESSIONE INTERROTTA CTRL-C DALL UTENTE");
        if !SILENT.load(Ordering::Relaxed) {
            execute!(io::stderr(), SetForegroundColor(Color::Red)).unwrap();
        }
        seprintln!("\n\n[AVVISO] Ctrl+C rilevato. Arresto in corso...");
        
        if let Ok(mut guard) = PROCESSO_ATTIVO.lock() {
            if let Some(mut child) = guard.take() {
                let _ = child.kill();
                seprintln!(" -> Processo cpdf terminato.");
            }
        }
        if let Ok(guard) = CARTELLA_TEMP_ATTIVA.lock() {
            if let Some(ref path) = *guard {
                let _ = fs::remove_dir_all(path);
                seprintln!(" -> Cartella temporanea rimossa.");
            }
        }
        if !SILENT.load(Ordering::Relaxed) {
            execute!(io::stderr(), ResetColor).unwrap();
        }
        std::process::exit(130); 
    });
}

fn verifica_cpdf_disponibile() -> bool {
    Command::new("cpdf")
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn esegui_test_lopdf_merge(args: &[String]) -> io::Result<()> {
    if args.len() < 4 {
        seprintln!("Uso: scan_recapito --test-lopdf-merge <file1.pdf> <file2.pdf> <output.pdf>");
        seprintln!("Esegue un merge di test con lopdf (nessuna alternanza, merge sequenziale)");
        std::process::exit(1);
    }

    let file1 = &args[2];
    let file2 = &args[3];
    let output = &args[4];

    sprintln!("Test merge lopdf:");
    sprintln!("  File 1: {}", file1);
    sprintln!("  File 2: {}", file2);
    sprintln!("  Output: {}", output);

    let start = std::time::Instant::now();
    
    // Crea una sequenza di test
    let sequenza_test = vec![
        composer::VoceSequenza { path: PathBuf::from(file1), pagina: 0 },
        composer::VoceSequenza { path: PathBuf::from(file2), pagina: 0 },
    ];
    
    match composer::esegui_merge_lopdf_da_sequenza(&sequenza_test, Path::new(output)) {
        Ok(()) => {
            let elapsed = start.elapsed().as_secs_f64();
            sprintln!("\n✔ Merge lopdf completato con successo!");
            sprintln!("  Tempo: {:.2} secondi", elapsed);
            
            if Path::new(output).exists() {
                let size = fs::metadata(output)?.len();
                sprintln!("  Output size: {} bytes ({:.2} MB)", size, size as f64 / (1024.0 * 1024.0));
            }
            Ok(())
        }
        Err(e) => {
            seprintln!("\n✗ Merge lopdf FALLITO: {}", e);
            std::process::exit(1);
        }
    }
}