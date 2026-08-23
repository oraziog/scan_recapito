use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;
use rayon::prelude::*;
 

// Importazione di lopdf per la gestione dei Bookmarks
use lopdf::{Document, Object, Dictionary, StringFormat, ObjectId};

use crate::scanner::ScanRecord;
use crate::address::estrai_estero_da_csv_blocco;
use crate::pdf_merge;
use crate::utils::log_info;
use crate::{sprintln, seprintln};

#[derive(Debug, Clone)]
pub struct RecordFixed {
    pub da_pag: usize,
    pub a_pag: usize,
    pub tot_pag: usize,
    pub bollettino: String,
    pub blocco_csv_anagrafica: String,
    pub mappa_campi: HashMap<String, String>,
}

#[derive(Clone, PartialEq)]
pub struct VoceSequenza {
    pub path: PathBuf,
    pub pagina: usize,
}

pub(crate) fn crea_pdf_blank(blank_path: &Path) -> std::io::Result<()> {
    let blank_str = blank_path.to_string_lossy();
    let mut cmd = Command::new("cpdf");
    cmd.arg("-create-pdf").arg("-o").arg(blank_str.as_ref());
    
    let status = cmd.stdout(Stdio::null()).stderr(Stdio::null()).status()?;
    if !status.success() {
        return Err(std::io::Error::new(std::io::ErrorKind::Other, "cpdf blank creation fallita"));
    }
    Ok(())
}

fn comprimi_pdf(input: &Path, output: &Path, temp_dir: &Path) -> std::io::Result<()> {
    let args_file = temp_dir.join("compress_args.txt");
    let mut f = BufWriter::new(File::create(&args_file)?);
    writeln!(f, "-squeeze")?;
    writeln!(f, "{}", input.to_string_lossy())?;
    writeln!(f, "-o")?;
    writeln!(f, "{}", output.to_string_lossy())?;
    f.flush()?;

    let status = Command::new("cpdf")
        .arg("-args")
        .arg(args_file.to_string_lossy().as_ref())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;

    if !status.success() {
        return Err(std::io::Error::new(std::io::ErrorKind::Other, "cpdf compressione fallita"));
    }
    Ok(())
}

/// Esegue rotazione intelligente con lopdf
fn esegui_rotazione_intelligente(
    input_path: &Path,
    temp_dir: &Path,
) -> std::io::Result<usize> {
    // Usa direttamente la funzione con fallback
    crate::pdf_merge::esegui_rotazione_intelligente_con_fallback(input_path, temp_dir)
        .map_err(|e| std::io::Error::new(
            std::io::ErrorKind::Other,
            format!("Rotazione fallita: {}", e)
        ))
}


pub struct PipelineConfig<'a> {
    pub temp_dir: &'a Path,
    pub blank_path: &'a Path,
    pub final_pdf_path: &'a Path,
    pub final_csv_path: &'a Path,
    pub nomi_campi_attivi: &'a [String],
    pub necessita_rotazione: &'a std::sync::atomic::AtomicBool,
    pub log_path: &'a std::path::PathBuf,
    pub flag_fix_bianca: bool,
    pub flag_rotazione: bool,
    pub flag_compressione: bool,
    pub flag_estero: bool,
    pub ha_campi_aggiuntivi: bool,
}

pub fn genera_pdf_da_records(
    records_fase1: &[ScanRecord],
    pipe: &PipelineConfig,
) -> std::io::Result<(usize, usize, bool)> {
    let mut records_fixed: Vec<RecordFixed> = Vec::with_capacity(records_fase1.len());
    let mut sequenza_merge_finale: Vec<VoceSequenza> = Vec::new();
    let mut cursore_pagine_output_reale = 1usize;
    let mut fogli_bianchi_aggiunti = 0usize;
    let mut serve_bianca = false;
        
    for rec in records_fase1 {
        for record_anagrafica in &rec.records_anagrafici {
            let n = record_anagrafica.pagine_locali.len();
            let mut pagine_inserite = 0usize;
            let mut seq_locale: Vec<VoceSequenza> = Vec::new();
            let mut posizioni_offset_boll: Vec<usize> = Vec::new();
            
            for (i, &page_num) in record_anagrafica.pagine_locali.iter().enumerate() {
                let is_boll = record_anagrafica.indici_bollettino.contains(&i);
                
                if is_boll && pipe.flag_fix_bianca && pagine_inserite % 2 != 0 {
                    seq_locale.push(VoceSequenza { path: pipe.blank_path.to_path_buf(), pagina: 0 });
                    pagine_inserite += 1;
                    fogli_bianchi_aggiunti += 1;
                    serve_bianca = true;
                }

                if is_boll { 
                    posizioni_offset_boll.push(pagine_inserite + 1); 
                }

                seq_locale.push(VoceSequenza { path: rec.full_path.clone(), pagina: page_num });
                pagine_inserite += 1;

                if is_boll {
                    let next_is_real_non_boll = (i + 1) < n && !record_anagrafica.indici_bollettino.contains(&(i + 1));
                    if !next_is_real_non_boll && pipe.flag_fix_bianca {
                        seq_locale.push(VoceSequenza { path: pipe.blank_path.to_path_buf(), pagina: 0 });
                        pagine_inserite += 1;
                        fogli_bianchi_aggiunti += 1;
                        serve_bianca = true;
                    }
                }
            }

            if pipe.flag_fix_bianca && pagine_inserite % 2 != 0 {
                seq_locale.push(VoceSequenza { path: pipe.blank_path.to_path_buf(), pagina: 0 });
                pagine_inserite += 1;
                fogli_bianchi_aggiunti += 1;
                serve_bianca = true;
            }

            let nuove_pagine_totali = pagine_inserite;
            let da_pag_nuovo = cursore_pagine_output_reale;
            let a_pag_nuovo  = cursore_pagine_output_reale + nuove_pagine_totali - 1;
            cursore_pagine_output_reale += nuove_pagine_totali;

            let boll_str = posizioni_offset_boll.iter()
                .map(|&pos| format!("B{}B", pos))
                .collect::<Vec<_>>()
                .join(",");

            records_fixed.push(RecordFixed {
                da_pag: da_pag_nuovo,
                a_pag: a_pag_nuovo,
                tot_pag: nuove_pagine_totali,
                bollettino: boll_str,
                blocco_csv_anagrafica: record_anagrafica.testo_ancora.clone(),
                mappa_campi: record_anagrafica.mappa_campi.clone(),
            });

            sequenza_merge_finale.extend(seq_locale);
        }
    }

    sprintln!("    Merge PDF ...");
    let temp_merged_pdf = pipe.temp_dir.join("big_unito_temp.pdf");
    
    esegui_merge_lopdf_da_sequenza(&sequenza_merge_finale, &temp_merged_pdf)?;

    if !temp_merged_pdf.exists() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("PDF merge fallito: {} non generato", temp_merged_pdf.display())
        ));
    }

    if let Err(e) = fs::rename(&temp_merged_pdf, pipe.final_pdf_path) {
        if e.kind() == std::io::ErrorKind::CrossesDevices {
            fs::copy(&temp_merged_pdf, pipe.final_pdf_path)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, 
                    format!("Impossibile copiare PDF finale: {}", e)))?;
            let _ = fs::remove_file(&temp_merged_pdf);
        } else {
            return Err(e);
        }
    }

    if !pipe.final_pdf_path.exists() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("PDF finale non trovato dopo spostamento: {}", pipe.final_pdf_path.display())
        ));
    }

    let necessita_rot = pipe.necessita_rotazione.load(Ordering::Relaxed);
    
    if pipe.flag_rotazione && necessita_rot {
        match esegui_rotazione_intelligente(pipe.final_pdf_path, pipe.temp_dir) {
            Ok(count) => {
                if count > 0 {
                    sprintln!("    Rotazione completata: {} pagine ruotate", count);
                } else {
                    sprintln!("    Nessuna pagina landscape da ruotare.");
                }
            }
            Err(e) => {
                log_info(pipe.log_path, &format!("ERRORE MERGE LOPDF FALBACK CPDF: {}", e));
                seprintln!("  AVVISO: Rotazione fallita: {}. PDF rimane NON ruotato.", e);
            }
        }
    }

    if pipe.flag_compressione && pipe.final_pdf_path.exists() {
        sprintln!("    Compressione PDF...");
        let compressed_path = pipe.temp_dir.join("output_compressed.pdf");
        match comprimi_pdf(pipe.final_pdf_path, &compressed_path, pipe.temp_dir) {
            Ok(_) => {
                let _ = fs::remove_file(pipe.final_pdf_path);
                if let Err(e) = fs::rename(&compressed_path, pipe.final_pdf_path) {
                    if e.kind() == std::io::ErrorKind::CrossesDevices {
                        if let Err(copy_err) = fs::copy(&compressed_path, pipe.final_pdf_path) {
                            seprintln!("  AVVISO: Copia fallita: {}. Utilizzo non compresso.", copy_err);
                        } else {
                            let _ = fs::remove_file(&compressed_path);
                        }
                    } else {
                        seprintln!("  AVVISO: Spostamento fallito: {}. Utilizzo non compresso.", e);
                    }
                }
            }
            Err(e) => {
                seprintln!("  AVVISO: Compressione cpdf fallita: {}. PDF generato ma non compresso.", e);
                let _ = fs::remove_file(&compressed_path);
            }
        }
    }

    let nome_pdf_output = pipe.final_pdf_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "output.pdf".to_string());

    if pipe.final_pdf_path.exists() {
        sprintln!("    Generazione segnalibri PDF ...");
        if let Err(e) = applica_segnalibri_lopdf(
            pipe.final_pdf_path, 
            &records_fixed, 
            &nome_pdf_output, 
            pipe.flag_estero, 
            pipe.ha_campi_aggiuntivi, 
            pipe.nomi_campi_attivi
        ) {
            seprintln!("  AVVISO: Inserimento segnalibri fallito: {}. Procedo senza Bookmarks.", e);
        }
    }

    sprintln!("    Scrittura CSV finale...");
    scrivi_csv_finale(
        pipe.final_csv_path, 
        &records_fixed, 
        pipe.flag_estero, 
        pipe.ha_campi_aggiuntivi, 
        pipe.nomi_campi_attivi,
        &nome_pdf_output,
    )?;

    Ok((records_fixed.len(), fogli_bianchi_aggiunti, serve_bianca))
}

#[inline]
fn genera_riga_csv(
    rf: &RecordFixed,
    nome_pdf_output: &str,
    flag_estero: bool,
    ha_campi_aggiuntivi: bool,
    nomi_campi_attivi: &[String],
) -> String {
    let mut riga = format!("{};{};{};{};{}",
        nome_pdf_output, rf.blocco_csv_anagrafica, rf.da_pag, rf.a_pag, rf.tot_pag
    );
    riga.push_str(&format!(";{}", rf.bollettino));
    
    if flag_estero {
        let esito = estrai_estero_da_csv_blocco(&rf.blocco_csv_anagrafica);
        riga.push_str(&format!(";\"{}\"", esito));
    }

    if ha_campi_aggiuntivi {
        for k in nomi_campi_attivi {
            let val = rf.mappa_campi.get(k).map(|s| s.as_str()).unwrap_or("");
            riga.push_str(&format!(";\"{}\"", val.replace('"', "\"\"")));
        }
    }
    riga
}


fn scrivi_csv_finale(
    csv_path: &Path,
    records_fixed: &[RecordFixed],
    flag_estero: bool,
    ha_campi_aggiuntivi: bool,
    nomi_campi_attivi: &[String],
    nome_pdf_output: &str,
) -> std::io::Result<()> {
    let mut csv_writer = BufWriter::new(File::create(csv_path)?);
    let _ = csv_writer.write_all(b"\xEF\xBB\xBF");
    
    let mut intestazione = "nome_file;Destinatario;Indirizzo;Cap-Loc-Prv;CAP_E;LOCALITA_E;PROV_E;Da_Pag;A_Pag;TotPag;Bollettino".to_string();
    if flag_estero { intestazione.push_str(";Estero"); }
    if ha_campi_aggiuntivi {
        for nome_colonna in nomi_campi_attivi { intestazione.push_str(&format!(";{}", nome_colonna)); }
    }
    writeln!(csv_writer, "{}", intestazione)?;

    for rf in records_fixed {
        let riga = genera_riga_csv(rf, nome_pdf_output, flag_estero, ha_campi_aggiuntivi, nomi_campi_attivi);
        writeln!(csv_writer, "{}", riga)?;
    }
    csv_writer.flush()?;
    Ok(())
}


// -----------------------------------------------------------------------------
// FUNZIONE PER CREAZIONE BOOKMARKS
// -----------------------------------------------------------------------------
#[inline]
fn applica_segnalibri_lopdf(
    pdf_path: &Path, 
    records: &[RecordFixed],
    nome_pdf_output: &str,
    flag_estero: bool,
    ha_campi_aggiuntivi: bool,
    nomi_campi_attivi: &[String],
) -> std::io::Result<()> {
    let mut doc = Document::load(pdf_path)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, format!("Errore caricamento lopdf: {}", e)))?;

    let pages = doc.get_pages();
    if pages.is_empty() || records.is_empty() { return Ok(()); }

    let outlines_id = doc.add_object(Dictionary::new());
    let mut outline_item_ids = Vec::with_capacity(records.len());

    for _ in 0..records.len() {
        outline_item_ids.push(doc.add_object(Dictionary::new()));
    }

    for (i, rec) in records.iter().enumerate() {
        let id = outline_item_ids[i];
        
        let page_id = pages.get(&(rec.da_pag as u32))
            .unwrap_or_else(|| pages.values().next().unwrap());

        let mut dict = Dictionary::new();
        
        let riga_completa = genera_riga_csv(rec, nome_pdf_output, flag_estero, ha_campi_aggiuntivi, nomi_campi_attivi);
        dict.set("Title", Object::String(riga_completa.into_bytes(), StringFormat::Literal));
        dict.set("Parent", Object::Reference(outlines_id));
        dict.set("Dest", Object::Array(vec![Object::Reference(*page_id), Object::Name(b"Fit".to_vec())]));

        if i > 0 { dict.set("Prev", Object::Reference(outline_item_ids[i - 1])); }
        if i < records.len() - 1 { dict.set("Next", Object::Reference(outline_item_ids[i + 1])); }

        doc.set_object(id, Object::Dictionary(dict));
    }

    let mut root_dict = Dictionary::new();
    root_dict.set("Type", Object::Name(b"Outlines".to_vec()));
    root_dict.set("First", Object::Reference(*outline_item_ids.first().unwrap()));
    root_dict.set("Last", Object::Reference(*outline_item_ids.last().unwrap()));
    root_dict.set("Count", Object::Integer(outline_item_ids.len() as i64));

    doc.set_object(outlines_id, Object::Dictionary(root_dict));

    let catalog_id = doc.trailer.get(b"Root")
        .and_then(Object::as_reference)
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::Other, "Catalog (Root) mancante nel PDF"))?;

    if let Some(Object::Dictionary(catalog)) = doc.objects.get_mut(&catalog_id) {
        catalog.set("Outlines", Object::Reference(outlines_id));
    }

    doc.save(pdf_path)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, format!("Errore salvataggio lopdf: {}", e)))?;
    
    Ok(())
}



/// Merge lopdf da sequenza con clonazione ricorsiva profonda e caricamento parallelo (Rayon)
pub fn esegui_merge_lopdf_da_sequenza(
    sequenza: &[VoceSequenza],
    output_path: &Path,
) -> std::io::Result<()> {
    if sequenza.is_empty() {
        return Err(std::io::Error::new(std::io::ErrorKind::Other, "Sequenza vuota"));
    }

    // 1. Estrazione dei percorsi unici per evitare di caricare piÃ¹ volte lo stesso file
    let percorsi_unici: Vec<PathBuf> = sequenza
        .iter()
        .map(|v| v.path.clone())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();

    // 2. Caricamento PARALLELO di tutti i documenti sorgente tramite Rayon
    let caricati: Result<HashMap<PathBuf, Document>, std::io::Error> = percorsi_unici
        .into_par_iter()
        .map(|path| {
            let doc = Document::load(&path).map_err(|e| {
                std::io::Error::new(
                    std::io::ErrorKind::Other,
                    format!("Impossibile aprire {}: {}", path.display(), e),
                )
            })?;
            Ok((path, doc))
        })
        .collect();

    let docs_cache = caricati?;

    // 3. Estrazione e clonazione del primo documento come base (doc1)
    let first_file = &sequenza[0].path;
    let mut doc1 = docs_cache
        .get(first_file)
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::Other,
                format!("Impossibile recuperare il file base {}", first_file.display()),
            )
        })?
        .clone();

    let catalog = doc1.catalog()
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, format!("Catalogo: {}", e)))?;
    
    let pages_ref = catalog.get(b"Pages")
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, format!("Impossibile trovare /Pages: {}", e)))?
        .as_reference()
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, format!("/Pages non Ã¨ reference: {}", e)))?;

    let mut kids_nuovi: Vec<Object> = Vec::new();
    let mut clonati_id_per_file: HashMap<PathBuf, HashMap<ObjectId, ObjectId>> = HashMap::new();

    // 4. Assemblaggio della sequenza (operazione sequenziale nel documento unico)
    for (idx, voce) in sequenza.iter().enumerate() {
        let file_path = &voce.path;
        let page_num = voce.pagina + 1; // Converti 0-based a 1-based per lopdf

        let is_first_page = idx == 0;

        if is_first_page {
            // Prima pagina del documento base: referenza diretta
            let pages_map = doc1.get_pages();
            if let Some(&page_id) = pages_map.get(&(page_num as u32)) {
                if let Ok(p_obj) = doc1.get_object_mut(page_id) {
                    if let Ok(p_dict) = p_obj.as_dict_mut() {
                        p_dict.set("Parent", Object::Reference(pages_ref));
                    }
                }
                kids_nuovi.push(Object::Reference(page_id));
            } else {
                return Err(std::io::Error::new(std::io::ErrorKind::Other, format!("Pagina {} non trovata in {}", page_num, first_file.display())));
            }
        } else {
            // Pagina da file esterno: recupera dalla cache pre-caricata in parallelo
            let doc_src = docs_cache.get(file_path).ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::Other,
                    format!("Documento sorgente non trovato in cache: {}", file_path.display()),
                )
            })?;

            let pages_map_src = doc_src.get_pages();

            if let Some(&page_id_src) = pages_map_src.get(&(page_num as u32)) {
                let page_id_new = doc1.new_object_id();
                let clonati_id = clonati_id_per_file.entry(file_path.clone()).or_insert_with(HashMap::new);
                clonati_id.insert(page_id_src, page_id_new);

                if let Ok(page_obj_src) = doc_src.get_object(page_id_src) {
                    let page_obj_cloned = pdf_merge::clona_oggetto_ricorsivo(
                        page_obj_src, 
                        doc_src, 
                        &mut doc1, 
                        clonati_id
                    );
                    
                    match page_obj_cloned {
                        Ok(Object::Dictionary(mut dict)) => {
                            // Risali l'albero Parent nel doc sorgente per trovare Resources e MediaBox mancanti
                            if dict.get(b"Resources").is_err() {
                                if let Some(res_obj) = pdf_merge::risali_parent_e_cerca(
                                    page_obj_src.as_dict().unwrap_or(&lopdf::Dictionary::new()),
                                    doc_src, b"Resources"
                                ) {
                                    if let Ok(cloned_res) = pdf_merge::clona_oggetto_ricorsivo(&res_obj, doc_src, &mut doc1, clonati_id) {
                                        dict.set("Resources", cloned_res);
                                    }
                                }
                            }

                            if dict.get(b"MediaBox").is_err() {
                                if let Some(mb_obj) = pdf_merge::risali_parent_e_cerca(
                                    page_obj_src.as_dict().unwrap_or(&lopdf::Dictionary::new()),
                                    doc_src, b"MediaBox"
                                ) {
                                    if let Ok(cloned_mb) = pdf_merge::clona_oggetto_ricorsivo(&mb_obj, doc_src, &mut doc1, clonati_id) {
                                        dict.set("MediaBox", cloned_mb);
                                    }
                                }
                            }
                            
                            dict.set("Parent", Object::Reference(pages_ref));
                            doc1.objects.insert(page_id_new, Object::Dictionary(dict));
                            kids_nuovi.push(Object::Reference(page_id_new));
                        }
                        Err(e) => {
                            return Err(std::io::Error::new(std::io::ErrorKind::Other, format!("Clonazione pagina fallita: {}", e)));
                        }
                        _ => {
                            return Err(std::io::Error::new(std::io::ErrorKind::Other, "Clonazione fallita: atteso Dictionary"));
                        }
                    }
                }
            } else {
                return Err(std::io::Error::new(std::io::ErrorKind::Other, format!("Pagina {} non trovata in {}", page_num, file_path.display())));
            }
        }
    }

    // Ricostruzione finale dell'albero delle pagine
    let pages_obj = doc1.get_object_mut(pages_ref)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, format!("Accesso /Pages: {}", e)))?;
    let pages_dict = pages_obj.as_dict_mut()
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, format!("/Pages dict: {}", e)))?;
    
    pages_dict.set("Kids", Object::Array(kids_nuovi.clone()));
    pages_dict.set("Count", Object::Integer(kids_nuovi.len() as i64));

    // INNESTO OTTIMIZZAZIONE PURE RUST: Esegue la deduplicazione degli stream e pulizia metadati
    match pdf_merge::ottimizza_e_deduplica_documento(&mut doc1) {
        Ok(oggetti_rimossi) => {
            if oggetti_rimossi > 0 {
                sprintln!("    Rimossi {} stream duplicati (font/immagini).", oggetti_rimossi);
            }
        }
        Err(e) => {
            seprintln!("  AVVISO: Ottimizzazione e deduplicazione fallita: {}", e);
        }
    }

    pdf_merge::comprimi_stream_in_parallelo(&mut doc1);
    doc1.save(output_path)?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record_base() -> RecordFixed {
        RecordFixed {
            da_pag: 1,
            a_pag: 2,
            tot_pag: 2,
            bollettino: "PAGAMENTO".into(),
            blocco_csv_anagrafica: "\"Mario Rossi\";\"Via Roma 1\";\"00100 Roma RM\"".into(),
            mappa_campi: HashMap::new(),
        }
    }

    #[test]
    fn genera_riga_csv_base() {
        let riga = genera_riga_csv(&record_base(), "out.pdf", false, false, &[]);
        assert_eq!(
            riga,
            "out.pdf;\"Mario Rossi\";\"Via Roma 1\";\"00100 Roma RM\";1;2;2;PAGAMENTO"
        );
    }

    #[test]
    fn genera_riga_csv_con_estero() {
        let _ = crate::address::carica_dati_riferimento(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/CAP-CITTA-PROV_ITALIAne.csv"
        ));
        let riga = genera_riga_csv(&record_base(), "out.pdf", true, false, &[]);
        assert!(riga.ends_with(";\"NO\""), "riga: {}", riga);
    }

    #[test]
    fn genera_riga_csv_con_campi_aggiuntivi() {
        let mut rf = record_base();
        rf.mappa_campi.insert("N.Fattura".into(), "123\"A".into());
        // valore con virgolette → escape CSV (raddoppiate)
        let riga = genera_riga_csv(&rf, "out.pdf", false, true, &["N.Fattura".to_string()]);
        assert!(riga.ends_with(";\"123\"\"A\""), "riga: {}", riga);
        // campo assente dalla mappa → cella vuota
        let riga2 = genera_riga_csv(&record_base(), "out.pdf", false, true, &["Altro".to_string()]);
        assert!(riga2.ends_with(";\"\""), "riga: {}", riga2);
    }

    #[test]
    fn scrivi_csv_finale_header_con_bom() {
        let dir = std::env::temp_dir().join(format!("scanrecapito_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test.csv");

        scrivi_csv_finale(&path, &[record_base()], false, false, &[], "out.pdf").unwrap();
        let contenuto = std::fs::read(&path).unwrap();
        // BOM UTF-8 presente (per l'apertura corretta in Excel)
        assert_eq!(&contenuto[..3], b"\xEF\xBB\xBF");
        let testo = String::from_utf8_lossy(&contenuto);
        assert!(testo.contains(
            "nome_file;Destinatario;Indirizzo;Cap-Loc-Prv;CAP_E;LOCALITA_E;PROV_E;Da_Pag;A_Pag;TotPag;Bollettino"
        ));
        assert!(testo.contains("out.pdf;"));

        // con flag estero e campi aggiuntivi le colonne extra compaiono nell'header
        scrivi_csv_finale(&path, &[], true, true, &["N.Fattura".to_string()], "out.pdf").unwrap();
        let testo2 = std::fs::read_to_string(&path).unwrap();
        assert!(testo2.contains(";Estero"));
        assert!(testo2.contains(";N.Fattura"));

        std::fs::remove_dir_all(&dir).ok();
    }
}