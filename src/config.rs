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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tipo_estrazione_as_u8() {
        assert_eq!(TipoEstrazione::Numero(0).as_u8(), 0);
        assert_eq!(TipoEstrazione::Numero(2).as_u8(), 2);
        assert_eq!(TipoEstrazione::Testo("AncoraStessaRiga".into()).as_u8(), 0);
        assert_eq!(TipoEstrazione::Testo("AncoraRigaAddizionale".into()).as_u8(), 1);
        assert_eq!(TipoEstrazione::Testo("AncoraRigaSuccessiva".into()).as_u8(), 1);
        assert_eq!(TipoEstrazione::Testo("RegexGlobale".into()).as_u8(), 2);
        // valore sconosciuto → default 0
        assert_eq!(TipoEstrazione::Testo("Sconosciuto".into()).as_u8(), 0);
    }

    #[test]
    fn campo_aggiuntivo_regex_ancora_scappata() {
        // Strategia ancora (0): il pattern è testo letterale (punto scappato)
        let campo = CampoAggiuntivo {
            nome_campo: "N.Fattura".into(),
            attivo: true,
            strategia: TipoEstrazione::Testo("AncoraStessaRiga".into()),
            ancora_o_pattern: "FATTURA N.".into(),
            line_offset: 0,
        };
        let re = campo.regex();
        assert!(re.is_match("FATTURA N. 123"));
        // il punto non è un wildcard: "FATTURA X 123" non deve corrispondere
        assert!(!re.is_match("FATTURA X 123"));
    }

    #[test]
    fn campo_aggiuntivo_regex_globale_libera() {
        // Strategia regex globale (2): il pattern è una vera regex
        let campo = CampoAggiuntivo {
            nome_campo: "Motivo".into(),
            attivo: true,
            strategia: TipoEstrazione::Numero(2),
            ancora_o_pattern: "MOTIVO.*PAG".into(),
            line_offset: 0,
        };
        let re = campo.regex();
        assert!(re.is_match("motivo del pagamento"));
        assert!(re.is_match("MOTIVO DI PAG"));
        assert!(!re.is_match("motivo"));
    }

    #[test]
    fn app_config_default() {
        let def = AppConfig::default();
        assert_eq!(def.x, 305.0);
        assert_eq!(def.y, 576.0);
        assert_eq!(def.ancora_testo, "FATTURA N.");
        assert!(def.multidocumento);
        assert_eq!(def.stringa_bollettino, "PAGAMENTO");
        assert!(def.campi_aggiuntivi.is_empty());
    }

    #[test]
    fn app_config_deserializza_json_completo() {
        let json = r#"{
            "X": 100, "Y": 200, "W": 50, "H": 30,
            "Ancora": "PAGAMENTO", "Multidocumento": false, "CercaBollettino": true,
            "StringaBollettino": "TD 896",
            "cartella_input_pdf": "in", "cartella_output_pdf": "out",
            "percorso_file_log": "log.txt", "stringa_bollettino": "TD 896",
            "CampiAggiuntivi": [
                {"NomeCampo": "N.Fattura", "Attivo": true, "Strategia": 0,
                 "AncoraOPattern": "FATTURA N.", "LineOffset": 0}
            ]
        }"#;
        let cfg: AppConfig = serde_json::from_str(json).unwrap();
        assert_eq!(cfg.x, 100.0);
        assert_eq!(cfg.w, 50.0);
        assert_eq!(cfg.ancora_testo, "PAGAMENTO");
        assert!(!cfg.multidocumento);
        assert_eq!(cfg.campi_aggiuntivi.len(), 1);
        assert_eq!(cfg.campi_aggiuntivi[0].nome_campo, "N.Fattura");
        assert_eq!(cfg.campi_aggiuntivi[0].strategia.as_u8(), 0);
    }

    #[test]
    fn app_config_campi_mancanti_usano_default() {
        // serde(default): un JSON minimo riempie il resto coi default
        let json = r#"{"X": 10}"#;
        let cfg: AppConfig = serde_json::from_str(json).unwrap();
        assert_eq!(cfg.x, 10.0);
        assert_eq!(cfg.y, 576.0); // default
        assert_eq!(cfg.ancora_testo, "FATTURA N.");
        assert!(cfg.multidocumento);
    }

    #[test]
    fn app_config_roundtrip_serde() {
        let cfg = AppConfig::default();
        let json = serde_json::to_string(&cfg).unwrap();
        let cfg2: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(cfg2.x, cfg.x);
        assert_eq!(cfg2.y, cfg.y);
        assert_eq!(cfg2.ancora_testo, cfg.ancora_testo);
        assert_eq!(cfg2.stringa_bollettino_principale, cfg.stringa_bollettino_principale);
    }
}