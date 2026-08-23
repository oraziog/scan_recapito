use pdfium_render::prelude::*;
use regex::Regex;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc, atomic::{AtomicUsize, AtomicBool, Ordering}};
use std::time::Instant;
 
use crate::config::AppConfig;
use crate::ocr;
use crate::utils::{print_progress_bar, RE_PUNTEGGIATURA_CODA};
use crate::sprintln;

#[derive(Debug, Clone)]
pub struct CampoCompilato {
    pub nome_campo: String,
    pub strategia_idx: u8,
    pub regex: Arc<Regex>,
    pub line_offset: i32,
}

#[derive(Debug, Clone)]
pub struct RecordEstratto {
    pub testo_ancora: String,
    pub mappa_campi: HashMap<String, String>,
    pub pagine_locali: Vec<usize>,
    pub indici_bollettino: Vec<usize>,
}

#[derive(Debug, Clone)]
pub struct ScanRecord {
    pub filename: String,
    pub full_path: PathBuf,
    pub records_anagrafici: Vec<RecordEstratto>,
}

pub fn carica_pdfium_motore() -> Pdfium {
    let bindings = Pdfium::bind_to_system_library().unwrap_or_else(|_| std::process::exit(1));
    Pdfium::new(bindings)
}

pub fn prepara_campi_compilati(config: &AppConfig) -> Vec<CampoCompilato> {
    config.campi_aggiuntivi.iter()
        .filter(|c| c.attivo)
        .map(|campo| CampoCompilato {
            nome_campo: campo.nome_campo.clone(),
            strategia_idx: campo.strategia.as_u8(),
            regex: campo.regex(),
            line_offset: campo.line_offset,
        })
        .collect()
}

#[inline]
fn estrai_ancora_stessa_riga(lines: &[&str], re: &Regex) -> String {
    for riga in lines {
        if let Some(mat) = re.find(riga) {
            return riga[mat.end()..].trim().to_string();
        }
    }
    String::new()
}

#[inline]
fn estrai_ancora_riga_successiva(lines: &[&str], re: &Regex, offset: i32) -> String {
    for (i, riga) in lines.iter().enumerate() {
        if re.is_match(riga) {
            let target_idx = (i as i32) + offset;
            if target_idx >= 0 && (target_idx as usize) < lines.len() {
                return lines[target_idx as usize].trim().to_string();
            }
        }
    }
    String::new()
}

#[inline]
fn estrai_regex_globale(testo_intero: &str, re: &Regex) -> String {
    re.captures(testo_intero)
        .and_then(|caps| {
            if caps.len() > 1 {
                caps.get(1).map(|m| m.as_str())
            } else {
                caps.get(0).map(|m| m.as_str())
            }
        })
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

#[inline]
pub fn clean_text(s: &str) -> String {
    let mut final_out = String::with_capacity(s.len());
    let mut has_alpha = false;
    for c in RE_PUNTEGGIATURA_CODA.replace_all(s, "").chars() {
        match c {
            ';' => final_out.push(','),
            c if (32..=126).contains(&(c as u32)) || "Ã Ã¨Ã¬Ã²Ã¹Ã€ÃˆÃŒÃ’Ã™".contains(c) => {
                if c.is_alphabetic() { has_alpha = true; }
                final_out.push(c);
            }
            _ => final_out.push(' '),
        }
    }
    if !has_alpha && final_out.trim().is_empty() { String::new() } else { final_out.trim().to_string() }
}

pub fn pulisci_testo_ottimizzato(testo: &str) -> String {
    let lower = testo.to_lowercase();
    let mut result = String::with_capacity(lower.len());
    for c in lower.chars() {
        if c.is_alphanumeric() || "><-/,".contains(c) {
            result.push(c);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use regex::Regex;

    #[test]
    fn estrazione_ancora_stessa_riga() {
        let re = Regex::new(r"(?i)FATTURA N\.").unwrap();
        let lines = ["FATTURA N. 12345", "altra riga"];
        assert_eq!(estrai_ancora_stessa_riga(&lines, &re), "12345");
        // nessuna riga corrispondente → vuoto
        let lines2 = ["riga 1", "riga 2"];
        assert_eq!(estrai_ancora_stessa_riga(&lines2, &re), "");
    }

    #[test]
    fn estrazione_ancora_riga_successiva() {
        let re = Regex::new(r"(?i)PAGAMENTO").unwrap();
        let lines = ["PAGAMENTO", "TD 896", "fine"];
        // offset 1 → riga successiva
        assert_eq!(estrai_ancora_riga_successiva(&lines, &re, 1), "TD 896");
        // offset 0 → la riga stessa
        assert_eq!(estrai_ancora_riga_successiva(&lines, &re, 0), "PAGAMENTO");
        // offset oltre i limiti → vuoto
        assert_eq!(estrai_ancora_riga_successiva(&lines, &re, 5), "");
        assert_eq!(estrai_ancora_riga_successiva(&lines, &re, -1), "");
    }

    #[test]
    fn estrazione_regex_globale() {
        // con gruppo di cattura → restituisce il gruppo 1
        let re = Regex::new(r"(?i)MOTIVO[: ]+(.+)$").unwrap();
        assert_eq!(estrai_regex_globale("motivo: pagamento", &re), "pagamento");
        // senza gruppi → intero match
        let re2 = Regex::new(r"\d{5}").unwrap();
        assert_eq!(estrai_regex_globale("CAP 35031", &re2), "35031");
        // nessun match → vuoto
        assert_eq!(estrai_regex_globale("nessun cap", &re2), "");
    }

    #[test]
    fn clean_text_rimuove_punteggiatura_finale() {
        assert_eq!(clean_text("Via Roma 1."), "Via Roma 1");
        assert_eq!(clean_text("Via Roma 1-"), "Via Roma 1");
        // punto e virgola → virgola
        assert_eq!(clean_text("Via;Roma"), "Via,Roma");
        // solo punteggiatura → vuoto
        assert_eq!(clean_text("."), "");
        assert_eq!(clean_text("-"), "");
        // spazi iniziali/finali rimossi
        assert_eq!(clean_text("  Via Roma  "), "Via Roma");
    }

    #[test]
    fn pulisci_testo_ottimizzato_minuscolo_e_solo_separatori() {
        assert_eq!(pulisci_testo_ottimizzato("Via Roma, 10 - MI"), "viaroma,10-mi");
        assert_eq!(pulisci_testo_ottimizzato(""), "");
    }

    #[test]
    fn prepara_campi_solo_attivi() {
        use crate::config::{AppConfig, CampoAggiuntivo, TipoEstrazione};
        let cfg = AppConfig {
            campi_aggiuntivi: vec![
                CampoAggiuntivo {
                    nome_campo: "Attivo".into(),
                    attivo: true,
                    strategia: TipoEstrazione::Numero(0),
                    ancora_o_pattern: "FATTURA N.".into(),
                    line_offset: 0,
                },
                CampoAggiuntivo {
                    nome_campo: "Inattivo".into(),
                    attivo: false,
                    strategia: TipoEstrazione::Numero(2),
                    ancora_o_pattern: ".*".into(),
                    line_offset: 1,
                },
            ],
            ..AppConfig::default()
        };
        let campi = prepara_campi_compilati(&cfg);
        assert_eq!(campi.len(), 1);
        assert_eq!(campi[0].nome_campo, "Attivo");
        assert_eq!(campi[0].strategia_idx, 0);
        assert!(campi[0].regex.is_match("FATTURA N. 7"));
    }
}



pub fn scan_all_pdfs(
    files: &[PathBuf],
    config: &AppConfig,
    campi_compilati: &[CampoCompilato],
    total_files: usize,
    documenti_elaborati: &Arc<AtomicUsize>,
    necessita_rotazione: &Arc<AtomicBool>,
    ocr_exe: Option<&PathBuf>,
) -> (Vec<ScanRecord>, Vec<(String, String)>) {
    let inizio_fase1 = Instant::now();
    let total_cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(8);

    // 1. REGISTA: Prepara i file e li ordina per dimensione (LPT scheduling)
    let mut files_con_peso: Vec<(PathBuf, u64)> = files
        .iter()
        .map(|p| {
            let size = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
            (p.clone(), size)
        })
        .collect();

    // Ordiniamo dal piÃ¹ pesante al piÃ¹ leggero
    files_con_peso.sort_by(|a, b| b.1.cmp(&a.1));

    // 2. REGISTA: Crea il canale (Work Queue) e invia i file agli operai
    let (tx_work, rx_work) = mpsc::channel::<PathBuf>();
    for (path, _) in files_con_peso {
        let _ = tx_work.send(path);
    }
    drop(tx_work); // Chiude il trasmettitore nel Regista

    // Canale di ritorno dai Worker al Regista per raccogliere i risultati
    let (tx_result, rx_result) = mpsc::channel::<Result<ScanRecord, (String, String)>>();

    let processed_files = Arc::new(AtomicUsize::new(0));
    let nomi_campi_attivi: Vec<String> = config.campi_aggiuntivi.iter()
        .filter(|c| c.attivo)
        .map(|c| c.nome_campo.clone())
        .collect();

    // 3. OPERAI: Spawna N thread operai che consumano dinamicamente dalla coda
    let rx_work = Arc::new(Mutex::new(rx_work));
    let mut handles = Vec::with_capacity(total_cores);
    let ocr_exe_arc = ocr_exe.cloned().map(|p| Arc::new(p));

    for _ in 0..total_cores {
        let rx_work = Arc::clone(&rx_work);
        let tx_result = tx_result.clone();
        let cfg = config.clone();
        let processed_files = Arc::clone(&processed_files);
        let nomi_attivi_thread = nomi_campi_attivi.clone();
        let campi_compilati_thread = campi_compilati.to_vec();
        let doc_elab_ref = Arc::clone(documenti_elaborati);
        let rot_ref = Arc::clone(necessita_rotazione);
        let ocr_ref = ocr_exe_arc.clone();

        let handle = std::thread::spawn(move || {
            // Ogni operaio carica il motore pdfium una sola volta per la sua vita
            let pdfium = carica_pdfium_motore();
            
            let target_cleaned = pulisci_testo_ottimizzato(&cfg.stringa_bollettino);
            let ancora_lower = cfg.ancora_testo.to_lowercase();
            let timeout_ocr = ocr::timeout_scalato(total_cores);
            let rect_finestra = PdfRect::new(
                PdfPoints::new(cfg.y), 
                PdfPoints::new(cfg.x),
                PdfPoints::new(cfg.y + cfg.h), 
                PdfPoints::new(cfg.x + cfg.w)
            );

            loop {
                // Preleva il prossimo lavoro dalla coda in modo thread-safe
                let pdf_path = {
                    let lock = rx_work.lock().unwrap();
                    match lock.recv() {
                        Ok(path) => path,
                        Err(_) => break, // Coda vuota, l'operaio termina
                    }
                };

                let original_path = pdf_path.clone();
                let filename = pdf_path.file_name().unwrap_or_default().to_string_lossy().to_string();

                let pdf_bytes = match std::fs::read(&pdf_path) {
                    Ok(bytes) => bytes,
                    Err(e) => {
                        let _ = tx_result.send(Err((filename, format!("Errore I/O: {}", e))));
                        let current = processed_files.fetch_add(1, Ordering::Relaxed) + 1;
                        print_progress_bar(current, total_files, false, Some(doc_elab_ref.load(Ordering::Relaxed)));
                        continue;
                    }
                };

                let doc = match pdfium.load_pdf_from_byte_slice(&pdf_bytes, None) {
                    Ok(documento) => documento,
                    Err(e) => {
                        let _ = tx_result.send(Err((filename, format!("PDF corrotto: {:?}", e))));
                        let current = processed_files.fetch_add(1, Ordering::Relaxed) + 1;
                        print_progress_bar(current, total_files, false, Some(doc_elab_ref.load(Ordering::Relaxed)));
                        continue;
                    }
                };

                let total_pages = doc.pages().len() as usize;
                let ocr_tmp: Option<PathBuf> = ocr_ref.as_ref().map(|_| {
                    std::env::temp_dir().join(format!("ocr_{}", filename.replace(".pdf", "")).replace(' ', "_"))
                });
                if let Some(ref dir) = ocr_tmp {
                    let _ = std::fs::create_dir_all(dir);
                }
                let mut records_anagrafici = Vec::new();
                let mut current_start_page: Option<usize> = None;
                let mut current_indirizzo_lines: Vec<String> = Vec::new();
                let mut current_campi_aggiuntivi: HashMap<String, String> =
                    nomi_attivi_thread.iter().map(|n| (n.clone(), String::new())).collect();
                let mut current_pagine_bollettino: Vec<usize> = Vec::new();

                for idx in 0..total_pages {
                    if let Ok(page) = doc.pages().get(idx as u16) {
                        let width = page.width().value;
                        let height = page.height().value;

                        if width > height {
                            rot_ref.store(true, Ordering::Relaxed);
                        }

                        let (intero_testo_pagina, mut area_testo) = if let Some(ref tess_exe) = ocr_ref {
                            // Pass OCR bollettino: 1 sola OCR a 150 DPI su ogni pagina (0..N-1),
                            // immagine embedded -> fallback render.
                            let ocr_tmp = ocr_tmp.as_ref().unwrap();
                            let full = ocr::ocr_bollettino_pagina(
                                &doc, &page, idx as u16,
                                ocr::DPI_BOLLETTINO, tess_exe, ocr_tmp, timeout_ocr,
                            ).unwrap_or_default();
                            (full, String::new())
                        } else {
                            match page.text() {
                                Ok(text_object) => {
                                    let full = text_object.all().to_string();
                                    let area = text_object.inside_rect(rect_finestra).to_string();
                                    (full, area)
                                }
                                Err(_) => (String::new(), String::new()),
                            }
                        };

                        let testo_lower = intero_testo_pagina.to_lowercase();
                        let pulito = pulisci_testo_ottimizzato(&testo_lower);
                        let contains_bollettino = !target_cleaned.is_empty() && 
                            pulito.contains(&target_cleaned);
                        let contains_ancora = !ancora_lower.is_empty() && 
                            testo_lower.contains(&ancora_lower);

                        if let Some(ref tess_exe) = ocr_ref {
                            // Pass OCR indirizzo: una sola volta per record
                            // (pagina 0 o inizio nuovo record), non su ogni pagina.
                            let vuole_area = idx == 0 ||
                                (current_indirizzo_lines.is_empty() && contains_ancora && !intero_testo_pagina.is_empty());
                            if vuole_area {
                                let ocr_tmp = ocr_tmp.as_ref().unwrap();
                                area_testo = ocr::ocr_regione_indirizzo(
                                    &doc, &page, idx as u16,
                                    cfg.x, cfg.y, cfg.w, cfg.h,
                                    tess_exe, ocr_tmp, timeout_ocr,
                                ).unwrap_or_default();
                            }
                        }
                        
                        if contains_ancora {
                            if cfg.multidocumento {
                                if let Some(sp) = current_start_page {
                                    if idx > sp {
                                        chiudi_record(sp, idx - 1, &mut current_indirizzo_lines, 
                                            &mut current_campi_aggiuntivi, &mut current_pagine_bollettino, 
                                            &mut records_anagrafici, &doc_elab_ref, &nomi_attivi_thread);
                                        current_start_page = Some(idx);
                                    }
                                }
                            }
                            if current_start_page.is_none() { current_start_page = Some(idx); }
                        }
                        if current_start_page.is_none() { current_start_page = Some(idx); }

                        if current_indirizzo_lines.is_empty() && !area_testo.is_empty() {
                            let grezzi: Vec<String> = area_testo.replace('\r', "").split('\n')
                                .map(|l| clean_text(l))
                                .filter(|l| !l.trim().is_empty())
                                .collect();
                            
                            for riga_grezza in grezzi {
                                let trim_riga = riga_grezza.trim().to_string();
                                if trim_riga.is_empty() { continue; }
                                
                                let is_provincia = (trim_riga.starts_with('(') && 
                                    trim_riga.ends_with(')') && trim_riga.len() <= 6)
                                    || (trim_riga.len() == 2 && 
                                    trim_riga.chars().all(|c| c.is_ascii_alphabetic()));
                                
                                if is_provincia && !current_indirizzo_lines.is_empty() {
                                    if let Some(prec) = current_indirizzo_lines.last_mut() {
                                        prec.push(' ');
                                        prec.push_str(&trim_riga);
                                    }
                                } else {
                                    current_indirizzo_lines.push(trim_riga);
                                }
                            }
                        }

                        if cfg.cerca_bollettino && contains_bollettino { 
                            current_pagine_bollettino.push(idx + 1); 
                        }

                        if !intero_testo_pagina.is_empty() {
                            let mut serve_estrazione = false;
                            let mut serve_righe = false;
                            for campo in &campi_compilati_thread {
                                if current_campi_aggiuntivi[&campo.nome_campo].is_empty() {
                                    serve_estrazione = true;
                                    if campo.strategia_idx == 0 || campo.strategia_idx == 1 {
                                        serve_righe = true;
                                    }
                                }
                            }

                            if serve_estrazione {
                                let lines_pg: Vec<&str> = if serve_righe {
                                    intero_testo_pagina
                                        .split(|c| c == '\n' || c == '\r')
                                        .filter(|l| !l.is_empty())
                                        .collect()
                                } else {
                                    Vec::new()
                                };
                                
                                for campo in &campi_compilati_thread {
                                    if !current_campi_aggiuntivi[&campo.nome_campo].is_empty() { continue; }
                                    
                                    let val = match campo.strategia_idx {
                                        0 => estrai_ancora_stessa_riga(&lines_pg, &campo.regex),
                                        1 => estrai_ancora_riga_successiva(&lines_pg, &campo.regex, campo.line_offset),
                                        2 => estrai_regex_globale(&intero_testo_pagina, &campo.regex),
                                        _ => String::new(),
                                    };
                                    if !val.is_empty() { 
                                        current_campi_aggiuntivi.insert(campo.nome_campo.clone(), clean_text(&val)); 
                                    }
                                }
                            }
                        }
                    }
                }

                // Pulizia cartella OCR temporanea di questo file
                if let Some(dir) = ocr_tmp {
                    let _ = std::fs::remove_dir_all(&dir);
                }

                if let Some(sp) = current_start_page {
                    chiudi_record(sp, total_pages - 1, &mut current_indirizzo_lines, 
                        &mut current_campi_aggiuntivi, &mut current_pagine_bollettino, 
                        &mut records_anagrafici, &doc_elab_ref, &nomi_attivi_thread);
                }

                let _ = tx_result.send(Ok(ScanRecord {
                    filename,
                    full_path: original_path,
                    records_anagrafici,
                }));

                let current = processed_files.fetch_add(1, Ordering::Relaxed) + 1;
                print_progress_bar(current, total_files, false, Some(doc_elab_ref.load(Ordering::Relaxed)));
            }
        });
        handles.push(handle);
    }

    drop(tx_result); // Chiude il trasmettitore master per fare terminare l'iteratore del receiver

    // 4. REGISTA: Raccoglie i risultati mentre gli operai lavorano
    let mut scan_results = Vec::with_capacity(total_files);
    let mut file_falliti = Vec::new();

    for res in rx_result {
        match res {
            Ok(record) => scan_results.push(record),
            Err(err) => file_falliti.push(err),
        }
    }

    for h in handles {
        let _ = h.join();
    }

    print_progress_bar(total_files, total_files, true, Some(documenti_elaborati.load(Ordering::Relaxed)));
    sprintln!();
    let _durata_fase1 = inizio_fase1.elapsed().as_millis();

    scan_results.sort_by(|a, b| a.filename.cmp(&b.filename));

    (scan_results, file_falliti)
}

#[inline]
fn chiudi_record(
    start_page: usize,
    end_page: usize,
    lines: &mut Vec<String>,
    campi: &mut HashMap<String, String>,
    boll_list: &mut Vec<usize>,
    recs: &mut Vec<RecordEstratto>,
    doc_elab_ref: &Arc<AtomicUsize>,
    nomi_attivi: &[String],
) {
    let anagrafica = crate::address::parse_anagrafica_csv(lines);
    let pagine: Vec<usize> = (start_page..=end_page).collect();

    let indici_boll: Vec<usize> = boll_list.iter()
        .filter_map(|&pg_boll_1based| {
            let pg_0based = pg_boll_1based.saturating_sub(1);
            pagine.iter().position(|&p| p == pg_0based)
        })
        .collect();

    let testo_ancora = crate::address::format_anagrafica_csv_row(&anagrafica);
    
    recs.push(RecordEstratto {
        testo_ancora,
        mappa_campi: campi.clone(),
        pagine_locali: pagine,
        indici_bollettino: indici_boll,
    });
    
    doc_elab_ref.fetch_add(1, Ordering::SeqCst);

    lines.clear();
    boll_list.clear();
    for nc in nomi_attivi { campi.insert(nc.clone(), String::new()); }
}