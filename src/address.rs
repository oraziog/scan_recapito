use regex::Regex;
use once_cell::sync::Lazy;
use once_cell::sync::OnceCell;
use std::collections::{HashSet, HashMap};
use std::fs::File;
use std::io::{BufRead, BufReader};
 
#[derive(Debug, Clone)]
pub struct AnagraficaParsed {
    pub destinatario: String,
    pub indirizzo: String,
    pub caploc: String,
    pub cap: String,
    pub localita: String,
    pub provincia: String,
}

pub static RE_CAP_ITALIA: Lazy<Regex> = Lazy::new(|| Regex::new(r"\b\d{5}\b").expect("Regex RE_CAP_ITALIA"));
pub static RE_CAP_ESTERI: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)\b([A-Z]{1,2}-\d{3,5}|\d{5}-\d{4}|[A-Z]\d[A-Z]\s*\d[A-Z]\d|[A-Z]{1,2}\d[A-Z0-9]?\s*\d[A-Z]{2})\b").expect("Regex RE_CAP_ESTERI"));
pub static RE_CAP_GENERICO: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\d{5}$").expect("Regex RE_CAP_GENERICO"));
pub static RE_PROV_END: Lazy<Regex> = Lazy::new(|| Regex::new(r"\b([A-Z]{2})\b$|\(([A-Z]{2})\)$").expect("Regex RE_PROV_END"));
pub static RE_ANY_CAP: Lazy<Regex> = Lazy::new(|| Regex::new(r"\b\d{4,5}\b").expect("Regex RE_ANY_CAP"));
pub static RE_ACCENTI_ESTERI: Lazy<Regex> = Lazy::new(|| Regex::new(r"[ñßäöüçøåœ]").expect("Regex RE_ACCENTI_ESTERI"));
pub static RE_SIGLA_STATO: Lazy<Regex> = Lazy::new(|| Regex::new(r"\b(BE|NL|SA|EE|EX|CH|LU|AT|DE|UK|GB|FR|ES|DK|SE|FI|NO|CZ|EN|CA)\b$").expect("Regex RE_SIGLA_STATO"));

pub static FOREIGN_KEYWORDS: Lazy<HashSet<&'static str>> = Lazy::new(|| {
    [
"Albania", "Shqipëria", "Argentina", "Australia", "Austria", "Belgio", "Belgique", "Brasile", "Brasil", "Canada", "Cile", "Chile", "Cina", "Croazia", "Hrvatska", "Danimarca", "Danmark", "Egitto", "Emirati Arabi", "Finlandia", "Suomi", "Francia",  "Malta", "France", "Germania", "Deutschland", "Giappone", "Grecia", "Ellada", "Irlanda", "Israele", "Lussemburgo", "Luxembourg", "Marocco", "Maroc", "Messico", "México", "Norvegia", "Norge", "Paesi Bassi", "Nederland", "Polonia", "Polska", "Portogallo", "Portugal", "Regno Unito", "United Kingdom", "Repubblica Ceca", "Romania", "Russia", "Spagna", "Stati Uniti", "United States", "Svezia", "Sverige", "Svizzera", "Schweiz", "Suisse", "Tunisia", "Tunisie", "Turchia", "Türkiye", "Ucraina", "Ungheria", "Uruguay", "Venezuela", "Amsterdam", "Atene", "Barcellona", "Barcelona", "Berlino", "Berlin", "Bruxelles", "Budapest", "Colonia", "Köln", "Copenaghen", "København", "Francoforte", "Frankfurt am Main", "Amburgo", "Hamburg", "Istanbul", "İstanbul", "Kiev", "Lisbona", "Lisboa", "Londra", "London", "Madrid", "Minsk", "Monaco di Baviera", "Mosca", "Parigi", "Paris", "Praga", "Praha", "Riga", "Sofia", "Stoccolma", "Stockholm", "Varsavia", "Warszawa", "Vienna", "Wien", "ALAGOA", "ALLEE", "ALLÉE", "AVENIDA", "AVENUE", "BAIRRO", "BOULEVARD", "CALLE", "CAMINO", "CARRER", "CHAUSSÉE", "COURT", "DRIVE", "FRACAO", "GASSE", "HIGHWAY", "LANE", "PASSEIG", "PASEO", "PLACE", "PLATZ", "PLAZA", "RING", "ROAD", "RODACH", "ROUTE", "RUA", "RUE", "SQUARE", "STRADA", "STRASSE", "STREET", "VIADUCT", "WAY", "WEG"

    ].iter().cloned().collect()
});

pub static FOREIGN_SUFFIXES: &[&str] = &[
    " NEDERLAND", " NETHERLANDS", " GERMANY", " FRANCE", " DEUTSCHLAND", " CAPE TOWN", " DEU", " BELGIUM", " SWITZERLAND",
    " AUSTRIA", " ESPAÑA", " SUISSE", " BELGIQUE", " NORGE", " SVERIGE", " DANMARK", " ICELAND",
    " LONDON", " PARIS", " BERLIN", " MADRID", " BRUXELLES",
    " ALAGOA", " ALGARVE", " COVILHA", " GUARDA",
    " TOZEUR", " GAFSA", " KASSERINE", " TUNIS",
    " PORTOGALLO", " TUNISIA", " MAROCCO", " ALGERIA", " INGHILTERRA"
];

pub static HISTORIC_ITALIAN_CITIES: Lazy<HashSet<String>> = Lazy::new(|| {
    [
        "MOSSO", "SOPRANA", "VALLE MOSSO", "VALLE MOSSO BI", "MOSSO SANTA MARIA", "MOSSO S. MARIA", 
        "TRIVERO", "PERNATE", "ROTEGLIA", "SANTOPADRE", "RONAGO", "MUGGIO", "ALANO DI PIAVE", "ALANO",
    ].iter().map(|&s| s.to_string()).collect()
});

pub struct ReferenceData {
    pub valid_italian_caps: HashSet<String>,
    pub city_to_prov_map: HashMap<String, String>,
    pub valid_italian_provinces: HashSet<String>,
}

pub static REFERENCE_DATA: OnceCell<ReferenceData> = OnceCell::new();

pub fn carica_dati_riferimento(filepath: &str) -> Result<(), String> {
    let file = File::open(filepath).map_err(|e| e.to_string())?;
    let reader = BufReader::new(file);
    let data = parse_reference_rows(reader);
    let _ = REFERENCE_DATA.set(data);
    Ok(())
}

/// Legge un CSV `CAP;Comune;Provincia` (con intestazione) e costruisce i dati
/// di riferimento. Separata da `carica_dati_riferimento` per poterla testare
/// senza dipendere dallo stato globale `REFERENCE_DATA`.
fn parse_reference_rows<R: BufRead>(reader: R) -> ReferenceData {
    let mut valid_italian_caps = HashSet::new();
    let mut city_to_prov_map = HashMap::new();
    let mut valid_italian_provinces = HashSet::new();

    let mut linee = reader.lines();
    let _ = linee.next(); // Skip header

    for linea in linee {
        let riga = linea.unwrap_or_default();
        if riga.trim().is_empty() { continue; }
        
        let riga_pulita = riga.replace('"', "");
        let parti: Vec<&str> = riga_pulita.split(';').collect();
        if parti.len() < 3 { continue; }

        let cap = parti[0].trim().to_string();
        let citta_normale = parti[1].trim().to_uppercase();
        let prov = parti[2].trim().to_uppercase();
        let citta_compressa = super_compress_text(parti[1]);

        let cap_upper = cap.to_uppercase();
        if !cap_upper.is_empty() && RE_CAP_GENERICO.is_match(&cap_upper) {
            valid_italian_caps.insert(cap_upper);
        }

        if !prov.is_empty() {
            valid_italian_provinces.insert(prov.clone());
            city_to_prov_map.entry(citta_compressa).or_insert(prov.clone());
            city_to_prov_map.entry(citta_normale).or_insert(prov);
        }
    }

    ReferenceData {
        valid_italian_caps,
        city_to_prov_map,
        valid_italian_provinces,
    }
}

#[inline]
fn super_compress_text(input: &str) -> String {
    if input.is_empty() { return String::new(); }
    let mut result = String::with_capacity(input.len());
    for c in input.chars() {
        match c {
            '"' | '\'' | '`' | '-' | ' ' | '\t' | '\r' | '\n' => {},
            other => {
                for uc in other.to_uppercase() {
                    result.push(uc);
                }
            }
        }
    }
    result
}

#[inline]
fn normalize_text_fast(input: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let mut last_was_space = false;
    for c in input.chars() {
        match c {
            '.' | ',' | ';' | '\r' | '\n' | ' ' => {
                if !last_was_space && !result.is_empty() {
                    result.push(' ');
                    last_was_space = true;
                }
            }
            other => {
                for uc in other.to_uppercase() {
                    result.push(uc);
                }
                last_was_space = false;
            }
        }
    }
    if last_was_space {
        result.pop();
    }
    result
}

#[inline]
fn check_empty_or_zero(text: &str) -> bool {
    text.is_empty() || text == "0" || text == "00000"
}

#[inline]
fn check_foreign_keywords(text_upper: &str) -> bool {
    FOREIGN_KEYWORDS.iter().any(|kw| text_upper.contains(kw)) ||
    FOREIGN_SUFFIXES.iter().any(|suf| text_upper.ends_with(suf))
}

#[inline]
fn check_foreign_accents(text: &str) -> bool {
    RE_ACCENTI_ESTERI.is_match(text)
}

#[inline]
fn check_state_abbreviation_end(text_upper: &str, prov_valida: bool) -> bool {
    RE_SIGLA_STATO.is_match(text_upper) && !prov_valida
}

fn extract_and_validate_province(text_upper: &str, ref_data: &ReferenceData) -> (String, bool) {
    if let Some(caps) = RE_PROV_END.captures(text_upper) {
        if let Some(m) = caps.get(1).or_else(|| caps.get(2)) {
            let prov = m.as_str().to_string();
            let is_valid = ref_data.valid_italian_provinces.contains(&prov);
            return (prov, is_valid);
        }
    }
    (String::new(), false)
}

fn validate_italian_caps(text_upper: &str, ref_data: &ReferenceData) -> bool {
    RE_CAP_ITALIA.find_iter(text_upper)
        .any(|mat| ref_data.valid_italian_caps.contains(mat.as_str()))
}

fn check_italian_city_in_db(text_upper: &str, ref_data: &ReferenceData) -> bool {
    let text_flat = super_compress_text(text_upper);
    
    if ref_data.city_to_prov_map.contains_key(&text_flat) || ref_data.city_to_prov_map.contains_key(text_upper) {
        return true;
    }
    
    let senza_cap = RE_ANY_CAP.replace_all(text_upper, "");
    let localita_pula = RE_PROV_END.replace_all(&senza_cap, "");
    let localita_flat = super_compress_text(&localita_pula);
    
    ref_data.city_to_prov_map.contains_key(&localita_flat)
}

fn check_foreign_cap_format(text_upper: &str) -> bool {
    if !RE_CAP_ESTERI.is_match(text_upper) { return false; }
    !RE_CAP_ITALIA.is_match(text_upper)
}

fn check_empty_fallback(via_civico: &str) -> String {
    let via_upper = normalize_text_fast(via_civico);
    if check_foreign_keywords(&via_upper) || check_foreign_accents(&via_upper) {
        "SI".to_string()
    } else {
        "NO".to_string()
    }
}

fn is_definitely_italian(text_upper: &str, ref_data: &ReferenceData) -> bool {
    let has_valid_cap = validate_italian_caps(text_upper, ref_data);
    let (_, prov_valida) = extract_and_validate_province(text_upper, ref_data);
    let is_city = check_italian_city_in_db(text_upper, ref_data);
    
    has_valid_cap || prov_valida || is_city || HISTORIC_ITALIAN_CITIES.iter().any(|c| text_upper.contains(c))
}

fn is_definitely_foreign(text_upper: &str, via_upper: &str) -> bool {
    let combined = format!("{} {}", via_upper, text_upper);
    
    if check_foreign_keywords(&combined) || check_state_abbreviation_end(text_upper, false) {
        return true;
    }
    
    if check_foreign_accents(&combined) || check_foreign_cap_format(text_upper) {
        return true;
    }
    
    false
}

pub fn estrai_estero_da_csv_blocco(blocco_csv: &str) -> String {
    let mut parti = blocco_csv.split(';');
    let _dest = parti.next().unwrap_or("");
    let ind = parti.next().unwrap_or("").trim_matches('"');
    let caploc = parti.next().unwrap_or("").trim_matches('"');
    evaluate_address_optimized(caploc, ind)
}

pub fn evaluate_address_optimized(cap_loc_prov: &str, via_civico: &str) -> String {
    let text_upper = normalize_text_fast(cap_loc_prov);
    let via_upper = normalize_text_fast(via_civico);

    if text_upper.split(char::is_whitespace).any(|w| w == "EE") {
        return "SI".to_string();
    }
    
    if check_empty_or_zero(&text_upper) {
        return check_empty_fallback(&via_upper);
    }

    let ref_data = match REFERENCE_DATA.get() {
        Some(d) => d,
        None => return "NO".to_string(),
    };

    if is_definitely_italian(&text_upper, ref_data) {
        return "NO".to_string();
    }

    if is_definitely_foreign(&text_upper, &via_upper) {
        return "SI".to_string();
    }

    "NO".to_string()
}

pub fn parse_anagrafica_csv(linee: &[String]) -> AnagraficaParsed {
    let righe: Vec<&str> = linee.iter()
        .map(|l| l.trim())
        .filter(|s| !s.is_empty())
        .collect();

    let mut dest = String::new();
    let mut ind = String::new();
    let mut caploc = String::new();

    match righe.len() {
        0 => {
            // Nessuna riga
        }
        1 => {
            // Una sola riga: prova a estrarre CAP
            let t = righe[0];
            if let Some(mat_cap) = RE_CAP_ITALIA.find(t) {
                caploc = t.to_string();
                dest = t[..mat_cap.start()].trim().to_string();
            } else if let Some(mat_cap_e) = RE_CAP_ESTERI.find(t) {
                caploc = t.to_string();
                dest = t[..mat_cap_e.start()].trim().to_string();
            } else {
                dest = t.to_string();
            }
        }
        2 => {
            // Due righe: controlla se seconda ha CAP
            let ultima_ha_cap = RE_CAP_ITALIA.is_match(righe[1]) || RE_CAP_ESTERI.is_match(righe[1]);
            
            if ultima_ha_cap {
                // Seconda riga ha CAP → è cap-loc-prov
                caploc = righe[1].to_string();
                
                // Prima riga è destinatario (potrebbe contenere anche C/O NOME)
                dest = righe[0].to_string();
            } else {
                // Seconda riga no CAP
                let prima_is_coo = righe[0].to_uppercase().starts_with("C/O ") || 
                                   righe[0].to_uppercase().starts_with("C.O. ");
                
                if prima_is_coo {
                    // Prima riga è C/O → parte di destinatario, seconda è indirizzo
                    dest = righe[0].to_string();
                    ind = righe[1].to_string();
                } else {
                    // Prima = destinatario, seconda = indirizzo
                    dest = righe[0].to_string();
                    ind = righe[1].to_string();
                }
            }
        }
        _ => {
            let len = righe.len();
            let ultima = righe[len - 1];
            let penultima = righe[len - 2];
            
            let ultima_ha_cap = RE_CAP_ITALIA.is_match(ultima) || RE_CAP_ESTERI.is_match(ultima);
            
            if ultima_ha_cap {
                caploc = ultima.to_string();
                ind = penultima.to_string();
                
                // Destinatario = tutte le righe eccetto le ultime 2
                // Se una di queste inizia con C/O, mantienila come parte del destinatario
                dest = righe[..righe.len() - 2]
                    .iter()
                    .copied()
                    .collect::<Vec<_>>()
                    .join(" ");
            } else {
                // Ultima riga non ha CAP, quindi è parte dell'indirizzo
                ind = righe[1..].iter().copied().collect::<Vec<_>>().join(" ");
                dest = righe[0].to_string();
            }
        }
    }

    let (cap, loc, prv) = parse_cap_loc_prov(&caploc);

    AnagraficaParsed {
        destinatario: crate::utils::clean_string(&dest),
        indirizzo: crate::utils::clean_string(&ind),
        caploc: crate::utils::clean_string(&caploc),
        cap: crate::utils::clean_string(&cap),
        localita: crate::utils::clean_string(&loc),
        provincia: crate::utils::clean_string(&prv),
    }
}

fn parse_cap_loc_prov(caploc: &str) -> (String, String, String) {
    if caploc.is_empty() {
        return (String::new(), String::new(), String::new());
    }

    let t = caploc.trim();
    
    // STEP 1: Estrai CAP (primi 5 digit)
    if t.len() >= 5 && t.chars().take(5).all(|c| c.is_ascii_digit()) {
        let cap = t[..5].to_string();
        let rest = t[5..].trim_start_matches(['-','–','—',' ']).trim();
        
        // STEP 2: Controlla parentesi (PROV)
        if let (Some(o), Some(cl)) = (rest.rfind('('), rest.rfind(')')) {
            if cl > o {
                let loc = rest[..o].trim().to_string();
                let prv = rest[o+1..cl].trim().to_string();
                return (cap, loc, prv);
            }
        }
        
        // STEP 3: Se NO parentesi, verifica SOLO province VALIDE dal DB (Ottimizzato O(1))
        let rest_upper = rest.to_uppercase();
        if let Some(db) = REFERENCE_DATA.get() {
            if let Some(space_idx) = rest_upper.rfind(' ') {
                let prov_candidate = &rest_upper[space_idx + 1..];
                if db.valid_italian_provinces.contains(prov_candidate) {
                    let loc = rest[..space_idx].trim().to_string();
                    return (cap, loc, prov_candidate.to_string());
                }
            }
        }
        
        // STEP 4: Se nessuna provincia VALIDA trovata → tutto è località
        return (cap, rest.to_string(), String::new());
    }

    if let Some(mat) = RE_CAP_ESTERI.find(t) {
        let cap = mat.as_str().to_string();
        let loc = t.replace(&cap, "").trim_matches(['-','–','—',' ']).to_string();
        return (cap, loc, String::new());
    }

    (String::new(), t.to_string(), String::new())
}

pub fn format_anagrafica_csv_row(parsed: &AnagraficaParsed) -> String {
    format!("\"{}\";\"{}\";\"{}\";\"{}\";\"{}\";\"{}\"",
        parsed.destinatario, parsed.indirizzo, parsed.caploc,
        parsed.cap, parsed.localita, parsed.provincia
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// Carica il dizionario CAP reale (committato nel repo). La prima
    /// chiamata vince nel OnceCell, ma tutti i test usano lo stesso file,
    /// quindi l'ordine di esecuzione non cambia il risultato.
    fn carica_db_reale() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/CAP-CITTA-PROV_ITALIAne.csv");
        let _ = carica_dati_riferimento(path);
    }

    // ─── Parsing CSV di riferimento ────────────────────────────────────

    #[test]
    fn parse_reference_csv_fixture() {
        let csv = "CAP;Comune;Provincia\n\
                   35031;Abano Terme;PD\n\
                   \n\
                   \"35032\";\"Abano Terme\";\"PD\"\n\
                   001xx;Roma;RM\n\
                   26834;Abbadia Cerreto;LO\n\
                   riga_malformata_senza_punti_e_virgola\n";
        let data = parse_reference_rows(Cursor::new(csv));

        // CAP a 5 cifre validi, anche tra virgolette
        assert!(data.valid_italian_caps.contains("35031"));
        assert!(data.valid_italian_caps.contains("35032"));
        assert!(data.valid_italian_caps.contains("26834"));
        // I CAP non numerici (es. "001xx") non vengono validati
        assert!(!data.valid_italian_caps.contains("001XX"));
        // Le righe malformate (< 3 campi) vengono saltate
        assert_eq!(data.valid_italian_caps.len(), 3);

        assert!(data.valid_italian_provinces.contains("PD"));
        assert!(data.valid_italian_provinces.contains("LO"));
        assert!(data.valid_italian_provinces.contains("RM"));

        // Mappa città → provincia, sia compressa che normalizzata
        assert_eq!(data.city_to_prov_map.get("ABANOTERME"), Some(&"PD".to_string()));
        assert_eq!(data.city_to_prov_map.get("ABANO TERME"), Some(&"PD".to_string()));
        assert_eq!(data.city_to_prov_map.get("ROMA"), Some(&"RM".to_string()));
    }

    #[test]
    fn carica_csv_reale_e_verifica_dati() {
        carica_db_reale();
        let db = REFERENCE_DATA.get().expect("dati di riferimento caricati");
        assert!(db.valid_italian_caps.contains("35031"));
        assert!(db.valid_italian_provinces.contains("PD"));
        assert!(db.valid_italian_provinces.contains("RM"));
        assert_eq!(db.city_to_prov_map.get("ROMA"), Some(&"RM".to_string()));
        assert_eq!(db.city_to_prov_map.get("MILANO"), Some(&"MI".to_string()));
        // CAP sicuramente assente dal dizionario
        assert!(!db.valid_italian_caps.contains("99998"));
    }

    // ─── Validazione CAP e provincia ───────────────────────────────────

    #[test]
    fn cap_generico_regex() {
        assert!(RE_CAP_GENERICO.is_match("00100"));
        assert!(!RE_CAP_GENERICO.is_match("1234"));
        assert!(!RE_CAP_GENERICO.is_match("123456"));
        assert!(!RE_CAP_GENERICO.is_match("001XX"));
    }

    #[test]
    fn validazione_cap_italiani_nel_db() {
        carica_db_reale();
        let db = REFERENCE_DATA.get().unwrap();
        // CAP presente nel dizionario → italiano
        assert!(validate_italian_caps("35031 ABANO TERME", db));
        // CAP assente → non riconosciuto
        assert!(!validate_italian_caps("99998 FANTASIA", db));
        // Nessun CAP nel testo → falso
        assert!(!validate_italian_caps("ABANO TERME", db));
    }

    #[test]
    fn rilevamento_provincia_valida() {
        carica_db_reale();
        let db = REFERENCE_DATA.get().unwrap();
        let (prov, valida) = extract_and_validate_province("ABANO TERME PD", db);
        assert_eq!(prov, "PD");
        assert!(valida);
        // Sigla non presente tra le province italiane
        let (_, valida2) = extract_and_validate_province("ABANO TERME XX", db);
        assert!(!valida2);
    }

    // ─── parse_cap_loc_prov ────────────────────────────────────────────

    #[test]
    fn parse_cap_loc_prov_varianti() {
        carica_db_reale();
        // cap + località + provincia (senza parentesi, validata dal DB)
        assert_eq!(
            parse_cap_loc_prov("35031 Abano Terme PD"),
            ("35031".into(), "Abano Terme".into(), "PD".into())
        );
        // provincia tra parentesi
        assert_eq!(
            parse_cap_loc_prov("35031 Abano Terme (PD)"),
            ("35031".into(), "Abano Terme".into(), "PD".into())
        );
        // senza provincia → tutto resta località
        assert_eq!(
            parse_cap_loc_prov("35031 Abano Terme"),
            ("35031".into(), "Abano Terme".into(), "".into())
        );
        // solo CAP
        assert_eq!(
            parse_cap_loc_prov("35031"),
            ("35031".into(), "".into(), "".into())
        );
        // formato CAP estero (lettere + numeri, es. Canada)
        assert_eq!(
            parse_cap_loc_prov("M5V 2T6 Toronto"),
            ("M5V 2T6".into(), "Toronto".into(), "".into())
        );
        // vuoto
        assert_eq!(
            parse_cap_loc_prov(""),
            ("".into(), "".into(), "".into())
        );
    }

    // ─── Valutazione italiano/estero ───────────────────────────────────

    #[test]
    fn valutazione_italiano_estero() {
        carica_db_reale();
        // CAP italiano valido nel DB → italiano
        assert_eq!(evaluate_address_optimized("35031 Abano Terme PD", "Via Roma 1"), "NO");
        // Città italiana riconosciuta dal DB → italiano
        assert_eq!(evaluate_address_optimized("Abano Terme", "Via Roma 1"), "NO");
        // Parola chiave estera (città) → estero
        assert_eq!(evaluate_address_optimized("Paris", "Rue de la Paix 10"), "SI");
        // Marcatore esplicito EE → estero
        assert_eq!(evaluate_address_optimized("EE", "Whatever 1"), "SI");
        // Riga vuota ma indirizzo con riferimenti esteri → estero
        assert_eq!(evaluate_address_optimized("", "Rue de la Paix 10 Paris"), "SI");
        // Riga vuota con indirizzo generico italiano → italiano
        assert_eq!(evaluate_address_optimized("", "Via Roma 1"), "NO");
    }

    // ─── parse_anagrafica_csv ──────────────────────────────────────────

    #[test]
    fn parse_anagrafica_una_riga_con_cap() {
        // Una sola riga: il destinatario finisce prima del CAP; il caploc
        // resta l'intera riga (comportamento attuale del motore)
        let a = parse_anagrafica_csv(&["Mario Rossi 35031 Abano Terme PD".to_string()]);
        assert_eq!(a.destinatario, "Mario Rossi");
        assert!(a.caploc.contains("35031"));
        assert!(a.caploc.contains("Abano Terme"));
    }

    #[test]
    fn parse_anagrafica_due_righe_con_cap() {
        carica_db_reale();
        let a = parse_anagrafica_csv(&[
            "Mario Rossi".to_string(),
            "35031 Abano Terme PD".to_string(),
        ]);
        assert_eq!(a.destinatario, "Mario Rossi");
        assert_eq!(a.indirizzo, "");
        assert_eq!(a.caploc, "35031 Abano Terme PD");
        assert_eq!(a.cap, "35031");
        assert_eq!(a.localita, "Abano Terme");
        assert_eq!(a.provincia, "PD");
    }

    #[test]
    fn parse_anagrafica_tre_righe() {
        carica_db_reale();
        let a = parse_anagrafica_csv(&[
            "Mario Rossi".to_string(),
            "Via Roma 1".to_string(),
            "35031 Abano Terme PD".to_string(),
        ]);
        assert_eq!(a.destinatario, "Mario Rossi");
        assert_eq!(a.indirizzo, "Via Roma 1");
        assert_eq!(a.caploc, "35031 Abano Terme PD");
        assert_eq!(a.cap, "35031");
        assert_eq!(a.localita, "Abano Terme");
        assert_eq!(a.provincia, "PD");
    }

    #[test]
    fn parse_anagrafica_coo() {
        let a = parse_anagrafica_csv(&[
            "C/O Studio Bianchi".to_string(),
            "Via Roma 1".to_string(),
        ]);
        assert_eq!(a.destinatario, "C/O Studio Bianchi");
        assert_eq!(a.indirizzo, "Via Roma 1");
        assert_eq!(a.caploc, "");
    }

    #[test]
    fn parse_anagrafica_vuota() {
        let a = parse_anagrafica_csv(&[]);
        assert_eq!(a.destinatario, "");
        assert_eq!(a.indirizzo, "");
        assert_eq!(a.caploc, "");
        assert_eq!(a.cap, "");
        assert_eq!(a.localita, "");
        assert_eq!(a.provincia, "");
    }

    // ─── Formattazione riga CSV ────────────────────────────────────────

    #[test]
    fn format_riga_csv() {
        let a = AnagraficaParsed {
            destinatario: "Mario Rossi".into(),
            indirizzo: "Via Roma 1".into(),
            caploc: "35031 Abano Terme PD".into(),
            cap: "35031".into(),
            localita: "Abano Terme".into(),
            provincia: "PD".into(),
        };
        assert_eq!(
            format_anagrafica_csv_row(&a),
            "\"Mario Rossi\";\"Via Roma 1\";\"35031 Abano Terme PD\";\"35031\";\"Abano Terme\";\"PD\""
        );
    }

    // ─── Utility ───────────────────────────────────────────────────────

    #[test]
    fn super_compress_rimuove_separatori() {
        assert_eq!(super_compress_text("Roma"), "ROMA");
        assert_eq!(super_compress_text("Sant'Angelo Lodigiano"), "SANTANGELOLODIGIANO");
        assert_eq!(super_compress_text(""), "");
    }
}