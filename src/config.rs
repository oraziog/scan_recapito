use serde::{Serialize, Deserialize};
use std::fs;
use std::path::Path;
use std::collections::HashMap;
use once_cell::sync::Lazy;
use regex::Regex;
use std::sync::{Arc, RwLock};

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(untagged)]
pub enum TipoEstrazione { Numero(u8), Testo(String) }
 
impl TipoEstrazione {
    pub fn as_u8(&self) -> u8 {
        match self {
            TipoEstrazione::Numero(n) => *n,
            TipoEstrazione::Testo(s) => match s.to_lowercase().as_str() {
                "ancorastessariga" => 0,
                "ancorarigaaddizionale" | "ancorarigasuccessiva" => 1,
                "regexglobale" => 2,
                _ => 0,
            }
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct CampoAggiuntivo {
    #[serde(rename = "NomeCampo")]
    pub nome_campo: String,
    #[serde(rename = "Attivo")]
    pub attivo: bool,
    #[serde(rename = "Strategia")]
    pub strategia: TipoEstrazione,
    #[serde(rename = "AncoraOPattern")]
    pub ancora_o_pattern: String,
    #[serde(rename = "LineOffset")]
    pub line_offset: i32,
}

static CAMPO_REGEX_CACHE: Lazy<RwLock<HashMap<String, Arc<Regex>>>> = Lazy::new(|| RwLock::new(HashMap::new()));

fn build_campo_regex(strategy: u8, pattern: &str) -> Arc<Regex> {
    let re_str = match strategy {
        2 => format!("(?i){}", pattern),
        _ => format!("(?i){}", regex::escape(pattern)),
    };
    Arc::new(Regex::new(&re_str).expect("Regex valido"))
}

impl CampoAggiuntivo {
    pub fn regex(&self) -> Arc<Regex> {
        let key = format!("{}_{}", self.strategia.as_u8(), self.ancora_o_pattern);
        
        if let Ok(cache) = CAMPO_REGEX_CACHE.read() {
            if let Some(re) = cache.get(&key) {
                return Arc::clone(re);
            }
        }
        
        let re = build_campo_regex(self.strategia.as_u8(), &self.ancora_o_pattern);
        
        if let Ok(mut cache) = CAMPO_REGEX_CACHE.write() {
            cache.entry(key).or_insert_with(|| Arc::clone(&re));
        }
        
        re
    }
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(default)] 
pub struct AppConfig {
    #[serde(rename = "X")] pub x: f32, 
    #[serde(rename = "Y")] pub y: f32, 
    #[serde(rename = "W")] pub w: f32, 
    #[serde(rename = "H")] pub h: f32,
    #[serde(rename = "Ancora")] pub ancora_testo: String,
    #[serde(rename = "Multidocumento")] pub multidocumento: bool,
    #[serde(rename = "CercaBollettino")] pub cerca_bollettino: bool,
    #[serde(rename = "StringaBollettino")] pub stringa_bollettino_principale: String,
    pub cartella_input_pdf: String,
    pub cartella_output_pdf: String,
    pub percorso_file_log: String,
    pub stringa_bollettino: String,
    #[serde(rename = "CampiAggiuntivi")]
    pub campi_aggiuntivi: Vec<CampoAggiuntivo>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            x: 305.0, y: 576.0, w: 273.0, h: 81.0,
            ancora_testo: "FATTURA N.".to_string(),
            multidocumento: true,
            cerca_bollettino: true,
            stringa_bollettino_principale: "PAGAMENTO".to_string(),
            cartella_input_pdf: r".\input_pdf".to_string(),
            cartella_output_pdf: r".\output_pdf".to_string(),
            percorso_file_log: r".\logs\elaborazione.log".to_string(),
            stringa_bollettino: "PAGAMENTO".to_string(),
            campi_aggiuntivi: Vec::new(),
        }
    }
}

pub fn carica_configurazione_safe() -> Result<AppConfig, ()> {
    let path = Path::new(crate::utils::CONFIG_FILE);
    if !path.exists() {
        let def = AppConfig::default();
        if let Ok(txt) = serde_json::to_string_pretty(&def) {
            let _ = fs::write(path, txt);
        }
        return Ok(def);
    }
    let contenuto = fs::read_to_string(path).map_err(|_| ())?;
    serde_json::from_str::<AppConfig>(contenuto.trim()).map_err(|_| ())
}