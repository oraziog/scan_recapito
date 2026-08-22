/// Modulo pdf_merge.rs - Merge PDF con lopdf (pure-Rust)
/// 
/// Gestisce:
/// - Merge di PDF con sequenza arbitraria
/// - Clonazione ricorsiva profonda per evitare reference rotte
/// - Rotazione intelligente delle pagine landscape
/// - Gestione di Parent pointer e catalogo
 
use lopdf::{Document, Object, ObjectId};
use std::collections::HashMap;
use std::io;
use std::path::Path;
use rayon::prelude::*;

use crate::sprintln;

/// Errore specifico del merge
#[derive(Debug)]
pub enum MergeError {
    Load(String),
    Pages(String),
    Save(String),
    Rotation(String),
    Io(io::Error),
}

impl From<io::Error> for MergeError {
    fn from(e: io::Error) -> Self {
        MergeError::Io(e)
    }
}

impl std::fmt::Display for MergeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MergeError::Load(s) => write!(f, "Errore caricamento PDF: {}", s),
            MergeError::Pages(s) => write!(f, "Errore pagine: {}", s),
            MergeError::Save(s) => write!(f, "Errore salvataggio: {}", s),
            MergeError::Rotation(s) => write!(f, "Errore rotazione: {}", s),
            MergeError::Io(e) => write!(f, "Errore IO: {}", e),
        }
    }
}

/// Clona ricorsivamente un oggetto da doc_src a doc_dst
pub fn clona_oggetto_ricorsivo(
    obj: &Object,
    doc_src: &Document,
    doc_dst: &mut Document,
    clonati_id: &mut HashMap<ObjectId, ObjectId>,
) -> Result<Object, MergeError> {
    match obj {
        Object::Reference(old_id) => {
            if let Some(&new_id) = clonati_id.get(old_id) {
                Ok(Object::Reference(new_id))
            } else {
                let new_id = doc_dst.new_object_id();
                clonati_id.insert(*old_id, new_id);
                
                if let Ok(source_obj) = doc_src.get_object(*old_id) {
                    let deep_cloned = clona_oggetto_ricorsivo(source_obj, doc_src, doc_dst, clonati_id)?;
                    doc_dst.objects.insert(new_id, deep_cloned);
                }
                Ok(Object::Reference(new_id))
            }
        }
        Object::Dictionary(dict) => {
            let mut new_dict = lopdf::Dictionary::new();
            for (key, val) in dict {
                if key == b"Parent" {
                    continue;
                }
                let cloned_val = clona_oggetto_ricorsivo(val, doc_src, doc_dst, clonati_id)?;
                new_dict.set(key.clone(), cloned_val);
            }
            Ok(Object::Dictionary(new_dict))
        }
        Object::Array(arr) => {
            let mut new_arr = Vec::with_capacity(arr.len());
            for val in arr {
                new_arr.push(clona_oggetto_ricorsivo(val, doc_src, doc_dst, clonati_id)?);
            }
            Ok(Object::Array(new_arr))
        }
        Object::Stream(stream) => {
            let mut new_dict = lopdf::Dictionary::new();
            for (key, val) in &stream.dict {
                let cloned_val = clona_oggetto_ricorsivo(val, doc_src, doc_dst, clonati_id)?;
                new_dict.set(key.clone(), cloned_val);
            }
            let mut new_stream = lopdf::Stream::new(new_dict, stream.content.clone());
            new_stream.allows_compression = stream.allows_compression;
            Ok(Object::Stream(new_stream))
        }
        other => Ok(other.clone()),
    }
}




/// Ispeziona una pagina per determinare se richiede rotazione
fn ispeziona_pagina_per_rotazione(page_obj_id: ObjectId, doc: &Document) -> Option<(ObjectId, f64)> {
    if let Ok(page_obj) = doc.get_object(page_obj_id) {
        if let Ok(page_dict) = page_obj.as_dict() {
            if let Ok((is_landscape, _, _, height)) = rileva_orientamento_pagina(page_dict, doc) {
                if is_landscape {
                    return Some((page_obj_id, height));
                }
            }
        }
    }
    None
}

/// Esegue rotazione intelligente su tutto il PDF gestendo l'iniezione fisica dei contenuti
pub fn esegui_rotazione_intelligente_lopdf(
    pdf_path: &Path
) -> Result<usize, MergeError> {
    let mut doc = Document::load(pdf_path)
        .map_err(|e| MergeError::Load(format!("Impossibile aprire {}: {}", pdf_path.display(), e)))?;

    let pages = doc.get_pages();
    
    // Fase 1: Ispezione parallela (sola lettura)
    let pagine_da_ruotare: Vec<(ObjectId, f64)> = pages.par_iter()
        .filter_map(|(_, &page_obj_id)| ispeziona_pagina_per_rotazione(page_obj_id, &doc))
        .collect();

    let mut pagine_ruotate = 0;
    
    // Fase 2: Applicazione sequenziale (scrittura sul documento)
    if !pagine_da_ruotare.is_empty() {
        // Clone read-only doc for lookups to avoid borrow conflict
        let doc_readonly = doc.clone();
        for (page_obj_id, h) in pagine_da_ruotare {
            let prepend_content = format!("q 0 1 -1 0 {} 0 cm ", h).into_bytes();
            let prepend_stream = lopdf::Stream::new(lopdf::Dictionary::new(), prepend_content);
            let prepend_id = doc.add_object(prepend_stream);

            let append_stream = lopdf::Stream::new(lopdf::Dictionary::new(), b" Q ".to_vec());
            let append_id = doc.add_object(append_stream);

            if let Ok(page_obj) = doc.get_object_mut(page_obj_id) {
                if let Ok(page_dict) = page_obj.as_dict_mut() {
                    // Use doc_readonly for lookups
                    if applica_rotazione_pagina(page_dict, &doc_readonly, prepend_id, append_id)? {
                        pagine_ruotate += 1;
                    }
                }
            }
        }

        comprimi_stream_in_parallelo(&mut doc);
        doc.save(pdf_path)
            .map_err(|e| MergeError::Save(format!("Errore salvataggio dopo rotazione: {}", e)))?;
    }

    Ok(pagine_ruotate)
}

/// Fallback alla rotazione cpdf (due passaggi) - resa pubblica
pub fn esegui_rotazione_cpdf_fallback(
    input_path: &Path,
    temp_dir: &Path,
) -> Result<usize, MergeError> {
    use std::process::Command;
    use std::fs;

    let temp_rot_1 = temp_dir.join("temp_rot_1.pdf");
    let temp_rot_finale = temp_dir.join("temp_rot_finale.pdf");

    let status = Command::new("cpdf")
        .arg(input_path.to_string_lossy().as_ref())
        .arg("landscape")
        .arg("-rotate").arg("270")
        .arg("-o").arg(&temp_rot_1)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map_err(|e| MergeError::Io(e))?;

    if !status.success() {
        return Err(MergeError::Rotation("cpdf fase 1 fallita".to_string()));
    }

    let status = Command::new("cpdf")
        .arg(&temp_rot_1)
        .arg("portrait")
        .arg("-rotate").arg("0")
        .arg("-o").arg(&temp_rot_finale)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map_err(|e| MergeError::Io(e))?;

    if !status.success() {
        return Err(MergeError::Rotation("cpdf fase 2 fallita".to_string()));
    }

    fs::copy(&temp_rot_finale, input_path)
        .map_err(|e| MergeError::Io(e))?;

    let _ = fs::remove_file(&temp_rot_1);
    let _ = fs::remove_file(&temp_rot_finale);

    Ok(1)
}

/// Esegue rotazione intelligente con fallback a cpdf
pub fn esegui_rotazione_intelligente_con_fallback(
    pdf_path: &Path,
    temp_dir: &Path,
) -> Result<usize, MergeError> {
    match esegui_rotazione_intelligente_lopdf(pdf_path) {
        Ok(count) => {
            if count > 0 {
                //sprintln!("    [lopdf] Rotazione intelligente: {} pagine ruotate", count);
            } else {
                sprintln!("    [lopdf] Nessuna pagina landscape da ruotare.");
            }
            Ok(count)
        }
        Err(e) => {
            sprintln!("    [lopdf] Rotazione fallita: {}. Ricado su cpdf...", e);
            esegui_rotazione_cpdf_fallback(pdf_path, temp_dir)
                .map(|count| {
                    sprintln!("    [cpdf] Rotazione completata: {} pagine ruotate", count);
                    count
                })
        }
    }
}

/// Risale l'albero dei Parent di una pagina e recupera il primo valore valido per `key`.
pub fn risali_parent_e_cerca(page_dict: &lopdf::Dictionary, doc: &Document, key: &[u8]) -> Option<Object> {
    if let Ok(obj) = page_dict.get(key) {
        return Some(obj.clone());
    }
    let mut current_ref = page_dict.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
    while let Some(p_id) = current_ref {
        if let Ok(p_obj) = doc.get_object(p_id) {
            if let Ok(p_dict) = p_obj.as_dict() {
                if let Ok(obj) = p_dict.get(key) {
                    return Some(obj.clone());
                }
                current_ref = p_dict.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
            } else { break; }
        } else { break; }
    }
    None
}

/// Helper privato per recuperare un box vettoriale risalendo l'albero dei Parent
fn recupera_box(page_dict: &lopdf::Dictionary, doc: &Document, key: &[u8]) -> Option<Vec<Object>> {
    risali_parent_e_cerca(page_dict, doc, key)?
        .as_array()
        .ok()
        .cloned()
}

/// Rileva l'orientamento effettivo visivo di una pagina combinando MediaBox, CropBox e /Rotate
pub fn rileva_orientamento_pagina(
    page_dict: &lopdf::Dictionary,
    doc: &Document,
) -> Result<(bool, i64, f64, f64), MergeError> {
    let crop_box = recupera_box(page_dict, doc, b"CropBox");
    let media_box = recupera_box(page_dict, doc, b"MediaBox");
    
    let box_elements = crop_box.as_ref().or(media_box.as_ref())
        .ok_or_else(|| MergeError::Pages("MediaBox o CropBox non trovato nell'albero delle pagine".to_string()))?;

    if box_elements.len() < 4 {
        return Err(MergeError::Pages("Box delimitatore ha meno di 4 elementi".to_string()));
    }

    let x1 = match &box_elements[0] {
        &Object::Integer(i) => i as f64,
        &Object::Real(f) => f as f64,
        _ => return Err(MergeError::Pages("Box[0] non Ã¨ un numero".to_string())),
    };
    let y1 = match &box_elements[1] {
        &Object::Integer(i) => i as f64,
        &Object::Real(f) => f as f64,
        _ => return Err(MergeError::Pages("Box[1] non Ã¨ un numero".to_string())),
    };
    let x2 = match &box_elements[2] {
        &Object::Integer(i) => i as f64,
        &Object::Real(f) => f as f64,
        _ => return Err(MergeError::Pages("Box[2] non Ã¨ un numero".to_string())),
    };
    let y2 = match &box_elements[3] {
        &Object::Integer(i) => i as f64,
        &Object::Real(f) => f as f64,
        _ => return Err(MergeError::Pages("Box[3] non Ã¨ un numero".to_string())),
    };

    let width = (x2 - x1).abs();
    let height = (y2 - y1).abs();

    let rotation = match page_dict.get(b"Rotate") {
        Ok(obj) => {
            match obj {
                Object::Integer(i) => *i,
                Object::Real(f) => *f as i64,
                _ => 0,
            }
        }
        Err(_) => 0,
    };

    let norm_rot = ((rotation % 360) + 360) % 360;
    
    let is_landscape = if norm_rot == 90 || norm_rot == 270 {
        height > width
    } else {
        width > height
    };

    Ok((is_landscape, rotation, width, height))
}

/// Applica rotazione a una pagina sia in modo logico (/Rotate) sia fisico (MediaBox/CropBox + Matrice)
pub fn applica_rotazione_pagina(
    page_dict: &mut lopdf::Dictionary,
    doc: &Document,
    prepend_id: ObjectId,
    append_id: ObjectId,
) -> Result<bool, MergeError> {
    let (is_landscape, current_rotation, width, height) = 
        rileva_orientamento_pagina(page_dict, doc)?;

    if is_landscape {
        let norm_rot = ((current_rotation % 360) + 360) % 360;
        
        if norm_rot == 90 || norm_rot == 270 {
            page_dict.set("Rotate", Object::Integer(0));
            Ok(true)
        } else {
            let new_box = vec![
                Object::Integer(0),
                Object::Integer(0),
                Object::Real(height as f32),
                Object::Real(width as f32),
            ];
            
            page_dict.set("MediaBox", Object::Array(new_box.clone()));
            page_dict.set("CropBox", Object::Array(new_box));
            
            if let Ok(contents) = page_dict.get(b"Contents") {
                match contents {
                    Object::Array(arr) => {
                        let mut new_arr = vec![Object::Reference(prepend_id)];
                        new_arr.extend(arr.clone());
                        new_arr.push(Object::Reference(append_id));
                        page_dict.set("Contents", Object::Array(new_arr));
                    }
                    other => {
                        let new_arr = vec![
                            Object::Reference(prepend_id),
                            other.clone(),
                            Object::Reference(append_id),
                        ];
                        page_dict.set("Contents", Object::Array(new_arr));
                    }
                }
            } else {
                let new_arr = vec![
                    Object::Reference(prepend_id),
                    Object::Reference(append_id),
                ];
                page_dict.set("Contents", Object::Array(new_arr));
            }

            page_dict.set("Rotate", Object::Integer(0));
            Ok(true)
        }
    } else {
        if current_rotation != 0 {
            page_dict.set("Rotate", Object::Integer(0));
        }
        Ok(false)
    }
}


/// Helper privato per aggiornare ricorsivamente tutti i riferimenti mappati all'interno di un oggetto
fn aggiorna_riferimenti(obj: &mut Object, mappa: &HashMap<ObjectId, ObjectId>) {
    match obj {
        Object::Reference(id) => {
            if let Some(&new_id) = mappa.get(id) {
                *id = new_id;
            }
        }
        Object::Dictionary(dict) => {
            for (_, val) in dict.iter_mut() {
                aggiorna_riferimenti(val, mappa);
            }
        }
        Object::Array(arr) => {
            for val in arr.iter_mut() {
                aggiorna_riferimenti(val, mappa);
            }
        }
        Object::Stream(stream) => {
            for (_, val) in stream.dict.iter_mut() {
                aggiorna_riferimenti(val, mappa);
            }
        }
        _ => {}
    }
}

pub fn ottimizza_e_deduplica_documento(doc: &mut Document) -> Result<usize, MergeError> {
    use std::collections::BTreeMap;
    use xxhash_rust::xxh3::xxh3_128;
    
    let stream_hashes: Vec<(ObjectId, u128)> = doc.objects
        .par_iter()
        .filter_map(|(&id, obj)| {
            obj.as_stream().ok().map(|stream| (id, xxh3_128(&stream.content)))
        })
        .collect();

    let mut streams_by_hash: BTreeMap<u128, Vec<ObjectId>> = BTreeMap::new();
    for (id, hash) in stream_hashes {
        streams_by_hash.entry(hash).or_default().push(id);
    }
    
    let mut mappa_sostituzioni: HashMap<ObjectId, ObjectId> = HashMap::new();
    
    for (_, ids) in streams_by_hash.iter() {
        if ids.len() < 2 { continue; }
        
        let mut master_ids: Vec<ObjectId> = Vec::new();
        
        for &id_corrente in ids {
            let dict_corrente = doc.objects.get(&id_corrente)
                .and_then(|o| o.as_stream().ok())
                .map(|s| &s.dict);
            
            let mut found_master = false;
            for &id_master in &master_ids {
                let dict_master = doc.objects.get(&id_master)
                    .and_then(|o| o.as_stream().ok())
                    .map(|s| &s.dict);
                
                if let (Some(dm), Some(dc)) = (dict_master, dict_corrente) {
                    if dm == dc {
                        mappa_sostituzioni.insert(id_corrente, id_master);
                        found_master = true;
                        break;
                    }
                }
            }
            
            if !found_master {
                master_ids.push(id_corrente);
            }
        }
    }
    
    let count_rimossi = mappa_sostituzioni.len();
    
    if count_rimossi > 0 {
        doc.objects.par_iter_mut().for_each(|(_, obj)| {
            aggiorna_riferimenti(obj, &mappa_sostituzioni);
        });
        
        for id_duplicato in mappa_sostituzioni.keys() {
            doc.objects.remove(id_duplicato);
        }
    }
    
    Ok(count_rimossi)
}


// Target function: comprimi_stream_in_parallelo
/// Comprime in parallelo tutti gli stream presenti nel documento utilizzando Rayon
pub fn comprimi_stream_in_parallelo(doc: &mut Document) {
    doc.objects
        .values_mut()
        .collect::<Vec<_>>()
        .into_par_iter()
        .for_each(|obj| {
            if let Object::Stream(ref mut stream) = obj {
                let _ = stream.compress();
            }
        });
}