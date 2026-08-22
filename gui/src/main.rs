// =========================================================================
//  ScanRecapito GUI (scan_recapito_gui) — GUI Rust / egui per il motore scan_recapito (calibrazione area, anteprima, avvio pipeline)
// =========================================================================

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use egui::{
    Color32, ColorImage, CornerRadius, CursorIcon, DragValue, Pos2, Rect,
    Stroke, StrokeKind, TextureHandle, TextureOptions, Vec2,
};
use pdfium_render::prelude::*;
use serde::{Deserialize, Serialize};
use std::{
    env,
    path::{Path, PathBuf},
    process::{Command, Stdio, Child},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

// ─────────────────────────────────────────────────────────────────
//  MODULO PDFIUM (Caricamento dinamico, NO embed)
// ─────────────────────────────────────────────────────────────────
mod pdfium_embedded {
    pub fn inizializza() -> Result<pdfium_render::prelude::Pdfium, String> {
        use pdfium_render::prelude::Pdfium;
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        let dir = exe_dir.to_string_lossy().to_string();
        Pdfium::bind_to_library(Pdfium::pdfium_platform_library_name_at_path(&dir))
            .or_else(|_| Pdfium::bind_to_system_library())
            .map(Pdfium::new)
            .map_err(|e| format!("pdfium.dll non trovata accanto all'exe.\nDettaglio: {e}"))
    }
}

// ─────────────────────────────────────────────────────────────────
//  STRUTTURE PER INTERFACCIA RETTANGOLO (8 Handle)
// ─────────────────────────────────────────────────────────────────
#[derive(Debug, Clone, Copy, PartialEq)]
struct HandleDrag {
    id: u8,
    mouse_start: Pos2,
    rect_start: Rect,
}

const HANDLE_RADIUS: f32 = 6.0;
const HANDLE_HIT: f32 = 10.0;

fn handle_positions(r: Rect) -> [Pos2; 8] {
    let cx = r.center().x;
    let cy = r.center().y;
    [
        r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(),
        Pos2::new(cx, r.top()), Pos2::new(r.right(), cy),
        Pos2::new(cx, r.bottom()), Pos2::new(r.left(), cy),
    ]
}

fn applica_handle(hd: HandleDrag, mouse_now: Pos2) -> Rect {
    let delta = mouse_now - hd.mouse_start;
    let r = hd.rect_start;
    match hd.id {
        0 => Rect::from_two_pos(r.right_bottom(), r.left_top()     + delta),
        1 => Rect::from_two_pos(r.left_bottom(),  r.right_top()    + delta),
        2 => Rect::from_two_pos(r.left_top(),     r.right_bottom() + delta),
        3 => Rect::from_two_pos(r.right_top(),    r.left_bottom()  + delta),
        4 => Rect::from_min_max(Pos2::new(r.left(), r.top() + delta.y), r.right_bottom()),
        5 => Rect::from_min_max(r.left_top(), Pos2::new(r.right() + delta.x, r.bottom())),
        6 => Rect::from_min_max(r.left_top(), Pos2::new(r.right(), r.bottom() + delta.y)),
        7 => Rect::from_min_max(Pos2::new(r.left() + delta.x, r.top()), r.right_bottom()),
        8 => Rect::from_min_max(r.min + delta, r.max + delta),
        _ => r,
    }
}

fn cursore_handle(id: u8) -> CursorIcon {
    match id {
        0 | 2 => CursorIcon::ResizeNwSe,
        1 | 3 => CursorIcon::ResizeNeSw,
        4 | 6 => CursorIcon::ResizeVertical,
        5 | 7 => CursorIcon::ResizeHorizontal,
        8     => CursorIcon::Move,
        _     => CursorIcon::Default,
    }
}

// ─────────────────────────────────────────────────────────────────
//  CONFIGURAZIONE STRUTTURA JSON (app.json del motore ScanRecapito)
// ─────────────────────────────────────────────────────────────────
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum TipoEstrazione { Numero(u8), Testo(String) }

impl Default for TipoEstrazione { fn default() -> Self { TipoEstrazione::Numero(0) } }

impl TipoEstrazione {
    fn as_u8(&self) -> u8 {
        match self {
            TipoEstrazione::Numero(n) => *n,
            TipoEstrazione::Testo(s)  => match s.to_lowercase().as_str() {
                "ancorastessariga" => 0,
                "ancorarigasuccessiva" => 1,
                "regexglobale" => 2,
                _ => 0,
            },
        }
    }

    fn label(&self) -> &'static str {
        match self.as_u8() {
            0 => "Ancora - Stessa Riga",
            1 => "Ancora - Riga Successiva",
            2 => "Regex Globale",
            _ => "Ancora - Stessa Riga",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct CampoAddizionale {
    pub nome_campo: String,
    pub attivo: bool,
    pub strategia: TipoEstrazione,
    pub ancora_o_pattern: String,
    pub line_offset: i32,
}

impl Default for CampoAddizionale {
    fn default() -> Self {
        CampoAddizionale {
            nome_campo: "Nuovo_Campo".to_string(),
            attivo: true,
            strategia: TipoEstrazione::Numero(0),
            ancora_o_pattern: String::new(),
            line_offset: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(rename = "X")] pub x: f32,
    #[serde(rename = "Y")] pub y: f32,
    #[serde(rename = "W")] pub w: f32,
    #[serde(rename = "H")] pub h: f32,
    #[serde(rename = "Ancora")] pub ancora: String,
    #[serde(rename = "Multidocumento")] pub multidocumento: bool,
    #[serde(rename = "CercaBollettino")] pub cerca_bollettino: bool,
    
    #[serde(rename = "StringaBollettino")] pub stringa_bollettino_principale: String,
    pub stringa_bollettino: String,
    
    
    pub cartella_input_pdf: String,
    pub cartella_output_pdf: String,
    pub percorso_file_log: String,
    
    #[serde(rename = "CampiAggiuntivi")] pub campi_aggiuntivi: Vec<CampoAddizionale>,
}

impl Default for AppSettings {
    fn default() -> Self {
        AppSettings {
            x: 305.0, y: 576.0, w: 273.0, h: 81.0,
            ancora: "FATTURA N.".to_string(),
            multidocumento: true,
            cerca_bollettino: true,
            stringa_bollettino_principale: "PAGAMENTO".to_string(),
            stringa_bollettino: "PAGAMENTO".to_string(),
            campi_aggiuntivi: Vec::new(),
            cartella_input_pdf: r".\input_pdf".to_string(),
            cartella_output_pdf: r".\output_pdf".to_string(),
            percorso_file_log: r".\logs\elaborazione.log".to_string(),
        }
    }
}

// ------------------------------------------------------------------
//  STATO DEL PROCESSO IN BACKGROUND
// ─────────────────────────────────────────────────────────────────
#[derive(Default)]
struct StatoMotore {
    in_esecuzione: bool,
    log_lines: Vec<String>,
    completato: bool,
    errore: Option<String>,
    inizio: Option<Instant>,
    durata_totale: Option<Duration>,
}

impl StatoMotore {
    fn elapsed_str(&self) -> String {
        match (&self.inizio, &self.durata_totale) {
            (_, Some(d)) => fmt_duration(*d),
            (Some(i), None) => fmt_duration(i.elapsed()),
            _ => "—".to_string(),
        }
    }
}

fn fmt_duration(d: Duration) -> String {
    let s = d.as_secs();
    if s < 60 { format!("{s}s") }
    else { format!("{}m {:02}s", s / 60, s % 60) }
}

// ─────────────────────────────────────────────────────────────────
//  MONITORAGGIO HARDWARE (sysinfo v0.30 - refresh_cpu_usage)
// ─────────────────────────────────────────────────────────────────
struct SysMonitor {
    gpu_name: String,
    cpu_usages: Vec<f32>,
    ram_used_mb: u64,
    ram_total_mb: u64,
    sys: sysinfo::System,
}

impl SysMonitor {
    fn new() -> Self {
        let mut sys = sysinfo::System::new_all();
        sys.refresh_cpu_usage();
        std::thread::sleep(Duration::from_millis(50));
        sys.refresh_cpu_usage();

        let gpu_name = Self::detect_gpu();
        let ram_total_mb = sys.total_memory() / 1024 / 1024;
        let ram_used_mb = sys.used_memory() / 1024 / 1024;
        let cpu_usages = sys.cpus().iter().map(|cpu| cpu.cpu_usage()).collect();
        SysMonitor { gpu_name, cpu_usages, ram_used_mb, ram_total_mb, sys }
    }

    fn detect_gpu() -> String {
        let mut cmd = Command::new("wmic");
        cmd.args(["path", "win32_VideoController", "get", "Name", "/value"]);
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        if let Ok(out) = cmd.output() {
            let s = String::from_utf8_lossy(&out.stdout);
            for line in s.lines() {
                let line = line.trim();
                if line.to_lowercase().starts_with("name=") && line.len() > 5 {
                    return line[5..].trim().to_string();
                }
            }
        }
        "GPU non rilevata".to_string()
    }

    fn refresh(&mut self) {
        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
        self.ram_total_mb = self.sys.total_memory() / 1024 / 1024;
        self.ram_used_mb = self.sys.used_memory() / 1024 / 1024;
        self.cpu_usages = self.sys.cpus().iter().map(|cpu| cpu.cpu_usage()).collect();
    }
}

// ─────────────────────────────────────────────────────────────────
//  ANTEPRIMA STRUTTURE
// ─────────────────────────────────────────────────────────────────
#[derive(Default)]
struct RigaAnteprima {
    pag_inizio: usize,
    testo_area: String,
    campi_extra: Vec<String>,
}

#[derive(Default)]
struct AnteprimaTabellare {
    aperta: bool,
    righe: Vec<RigaAnteprima>,
    nomi_colonne_extra: Vec<String>,
    in_caricamento: bool,
}

// ─────────────────────────────────────────────────────────────────
//  APPLICAZIONE PRINCIPALE
// ─────────────────────────────────────────────────────────────────
struct App {
    settings: AppSettings,
    config_path: PathBuf,

    pdf_path: Option<PathBuf>,
    pdf_texture: Option<TextureHandle>,
    pdf_page_size: Vec2,
    pagina_corrente: usize,
    num_pagine: usize,

    drag_new_start: Option<Pos2>,
    rect_schermo: Option<Rect>,
    handle_drag: Option<HandleDrag>,
    hover_handle: Option<u8>,

    tab_attiva: usize,
    messaggio_stato: String,
    anteprima: AnteprimaTabellare,

    motore: Option<PathBuf>,
    stato_motore: Arc<Mutex<StatoMotore>>,
    processo_figlio: Arc<Mutex<Option<Child>>>,

    // Flag degli argomenti CLI del motore
    arg_estero: bool,
    arg_unicofile: bool,
    arg_fixbianca: bool,
    arg_rotazione: bool,
    arg_compressione: bool,
    arg_ocr: bool,

    monitor: SysMonitor,
    ultimo_refresh_sys: Instant,
    pdfium: Option<Pdfium>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());

        let exe_dir = env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_default();
        let mut app = App {
            settings: AppSettings::default(),
            config_path: exe_dir.join("app.json"),
            pdf_path: None,
            pdf_texture: None,
            pdf_page_size: Vec2::new(595.0, 842.0),
            pagina_corrente: 0,
            num_pagine: 0,
            drag_new_start: None,
            rect_schermo: None,
            handle_drag: None,
            hover_handle: None,
            tab_attiva: 0,
            messaggio_stato: "Pronto.".to_string(),
            anteprima: AnteprimaTabellare::default(),
            motore: None,
            stato_motore: Arc::new(Mutex::new(StatoMotore::default())),
            processo_figlio: Arc::new(Mutex::new(None)),
            arg_estero: false,
            arg_unicofile: false,
            arg_fixbianca: false,
            arg_rotazione: false,
            arg_compressione: false,
            arg_ocr: false,
            monitor: SysMonitor::new(),
            ultimo_refresh_sys: Instant::now(),
            pdfium: None,
        };

        match pdfium_embedded::inizializza() {
            Ok(p)  => app.pdfium = Some(p),
            Err(e) => app.messaggio_stato = format!("⚠ PDFium: {e}"),
        }

        for nome in &["scan_recapito.exe", "Scan_Recapito.exe"] {
            let p = exe_dir.join(nome);
            if p.exists() { app.motore = Some(p); break; }
        }

        if app.config_path.exists() {
            if let Ok(json) = std::fs::read_to_string(&app.config_path) {
                if let Ok(s) = serde_json::from_str::<AppSettings>(&json) {
                    app.settings = s;
                }
            }
        }
        app
    }

    fn salva_config(&mut self) {
        self.settings.stringa_bollettino_principale = self.settings.stringa_bollettino.clone();
        match serde_json::to_string_pretty(&self.settings) {
            Ok(json) => match std::fs::write(&self.config_path, &json) {
                Ok(_)  => self.messaggio_stato = format!("✔ Salvato: {}", self.config_path.display()),
                Err(e) => self.messaggio_stato = format!("✖ Errore scrittura JSON: {e}"),
            },
            Err(e) => self.messaggio_stato = format!("✖ Errore JSON: {e}"),
        }
    }

    fn motore_attivo(&self) -> Option<&PathBuf> {
        self.motore.as_ref()
    }

    fn apri_directory_risorsa(percorso_str: &str) {
        let p = Path::new(percorso_str);
        let da_aprire = if p.is_file() { p.parent().unwrap_or(p) } else { p };
        if da_aprire.exists() {
            #[cfg(target_os = "windows")]
            let _ = Command::new("explorer").arg(da_aprire).spawn();
        }
    }

    fn s2p(&self, pos: Pos2, ir: Rect) -> (f32, f32) {
        let rx = (pos.x - ir.left()) / ir.width();
        let ry = (pos.y - ir.top())  / ir.height();
        (rx * self.pdf_page_size.x, (1.0 - ry) * self.pdf_page_size.y)
    }

    fn rect_s2p(&self, r: Rect, ir: Rect) -> (f32, f32, f32, f32) {
        let (x1, y1) = self.s2p(r.left_top(), ir);
        let (x2, y2) = self.s2p(r.right_bottom(), ir);
        (x1.min(x2), y2.min(y1), (x2 - x1).abs(), (y1 - y2).abs())
    }

    fn pdf_to_screen_rect(&self, ir: Rect) -> Option<Rect> {
        if self.settings.w <= 0.0 || self.settings.h <= 0.0 { return None; }
        let pw = self.pdf_page_size.x;
        let ph = self.pdf_page_size.y;
        let sx = (self.settings.x / pw) * ir.width() + ir.left();
        let ex = sx + (self.settings.w / pw) * ir.width();
        let sy = ((ph - self.settings.y - self.settings.h) / ph) * ir.height() + ir.top();
        let ey = sy + (self.settings.h / ph) * ir.height();
        Some(Rect::from_min_max(Pos2::new(sx, sy), Pos2::new(ex, ey)))
    }

    fn commit_rect(&mut self, r: Rect, ir: Rect) {
        let (x, y, w, h) = self.rect_s2p(r, ir);
        self.settings.x = x; self.settings.y = y;
        self.settings.w = w; self.settings.h = h;
        self.rect_schermo = None;
        self.messaggio_stato = format!("✔ Area acquisita: X={x:.1} Y={y:.1} W={w:.1} H={h:.1} (salvata in app.json)");
    }

    fn renderizza_pagina(&mut self, ctx: &egui::Context) {
        let Some(pdf_path) = self.pdf_path.clone() else { return };
        let Some(pdfium)   = &self.pdfium            else { return };
        let Ok(doc)  = pdfium.load_pdf_from_file(&pdf_path, None) else { return };

        let n = doc.pages().len() as usize;
        self.num_pagine = n;
        if self.pagina_corrente >= n { self.pagina_corrente = 0; }

        let Ok(page) = doc.pages().get(self.pagina_corrente as u16) else { return };
        let pw = page.width().value; let ph = page.height().value;
        self.pdf_page_size = Vec2::new(pw, ph);

        let target_w = 1400_i32;
        let target_h = ((ph / pw) * target_w as f32) as i32;
        let Ok(bitmap) = page.render_with_config(
            &PdfRenderConfig::new().set_target_width(target_w).set_target_height(target_h),
        ) else { return };
        let img = bitmap.as_image();
        let w   = img.width()  as usize;
        let h   = img.height() as usize;
        let pixels: Vec<Color32> = img.to_rgba8().pixels()
            .map(|p| Color32::from_rgba_premultiplied(p[0], p[1], p[2], p[3]))
            .collect();
        self.pdf_texture = Some(ctx.load_texture("pdf_page", ColorImage { size: [w, h], pixels }, TextureOptions::LINEAR));
    }

    fn carica_anteprima(&mut self) {
            let Some(pdf_path) = self.pdf_path.clone() else { return };
            let Some(pdfium) = &self.pdfium else { return };
            let Ok(doc) = pdfium.load_pdf_from_file(&pdf_path, None) else { return };
            let total = doc.pages().len() as usize;
            let al = self.settings.ancora.to_lowercase();
            
            let mut starts: Vec<usize> = Vec::new();
            // Il motore assume SEMPRE la prima pagina come inizio del primo record
            if total > 0 {
                starts.push(0);
            }
    
            for idx in 0..total {
                let Ok(pg) = doc.pages().get(idx as u16) else { continue };
                let text = pg.text().map(|t| t.all()).unwrap_or_default();
                if self.settings.multidocumento && !al.is_empty() {
                    // Se trova l'ancora e non è la prima pagina (già inserita), segna un nuovo inizio
                    if text.to_lowercase().contains(&al) && idx != 0 { 
                        starts.push(idx); 
                    }
                }
            }
    
            let rp = PdfRect::new(
                PdfPoints::new(self.settings.y), PdfPoints::new(self.settings.x),
                PdfPoints::new(self.settings.y + self.settings.h), PdfPoints::new(self.settings.x + self.settings.w),
            );
            let campi: Vec<&CampoAddizionale> = self.settings.campi_aggiuntivi.iter().filter(|c| c.attivo).collect();
            self.anteprima.nomi_colonne_extra = campi.iter().map(|c| c.nome_campo.clone()).collect();

            let regex_cache: Vec<Option<regex::Regex>> = campi.iter().map(|c| {
                match c.strategia.as_u8() {
                    0 | 1 => regex::Regex::new(&format!("(?i){}", regex::escape(&c.ancora_o_pattern))).ok(),
                    2 => regex::Regex::new(&format!("(?i){}", &c.ancora_o_pattern)).ok(),
                    _ => None,
                }
            }).collect();
    
            let mut righe = Vec::new();
            for idx in 0..starts.len().min(15) {
                let sp = starts[idx];
                let ep = if idx + 1 < starts.len() { starts[idx+1] - 1 } else { total - 1 };
                let Ok(pg) = doc.pages().get(sp as u16) else { continue };
                let testo_area = pg.text().map(|t| t.inside_rect(rp).replace('\n', " | ")).unwrap_or_default();
                let mut campi_extra = vec![String::new(); campi.len()];
                'campo: for (ci, campo) in campi.iter().enumerate() {
                    if let Some(ref re) = regex_cache[ci] {
                        for pidx in sp..=ep {
                            let Ok(p) = doc.pages().get(pidx as u16) else { continue };
                            let ft = p.text().map(|t| t.all()).unwrap_or_default();
                            let lines: Vec<&str> = ft.split(|c| c == '\n' || c == '\r').filter(|l| !l.is_empty()).collect();
                            let v = match campo.strategia.as_u8() {
                                0 => helper_ancora_stessa(&lines, re),
                                1 => helper_ancora_succ(&lines, re, campo.line_offset),
                                2 => helper_regex(&ft, re),
                                _ => String::new(),
                            };
                            if !v.is_empty() { campi_extra[ci] = v; continue 'campo; }
                        }
                    }
                }
                righe.push(RigaAnteprima { pag_inizio: sp + 1, testo_area: testo_area.trim().to_string(), campi_extra });
            }
    
            self.anteprima.righe = righe;
            self.anteprima.aperta = true;
            self.anteprima.in_caricamento = false;
    }

    fn costruisci_args(&self) -> Vec<String> {
        let mut args = vec![];
        if self.arg_estero { args.push("--ESTERO".to_string()); }
        if self.arg_unicofile { args.push("--UNICOFILE".to_string()); }
        if self.arg_fixbianca { args.push("--FIXBIANCA".to_string()); }
        if self.arg_rotazione { args.push("--ROTAZIONE".to_string()); }
        if self.arg_compressione { args.push("--COMPRESSIONE".to_string()); }
        if self.arg_ocr { args.push("--OCR".to_string()); }
        args
    }

    fn genera_batch(&self) -> String {
        let Some(motore) = self.motore_attivo() else { return String::new() };
        let nome = motore.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let args_str = self.costruisci_args().join(" ");

        let mut content = String::new();
        content.push_str("@echo off\r\n");
        content.push_str("cd /d \"%~dp0\"\r\n");
        content.push_str(&format!("\"{}\" {}\r\n", nome, args_str));
        content.push_str("echo.\r\n");
        content.push_str("echo Elaborazione completata. Premi un tasto per chiudere...\r\n");
        content.push_str("pause > nul\r\n");

        content
    }

    fn salva_batch(&self) -> Result<PathBuf, String> {
        let Some(motore) = self.motore_attivo() else { return Err("Motore non configurato".into()) };
        let motore_dir = motore.parent().ok_or("Impossibile determinare la cartella del motore")?;
        let nome_batch = "Avvia_Scan_Recapito.cmd";
        let batch_path = motore_dir.join(nome_batch);
        let content = self.genera_batch();
        std::fs::write(&batch_path, content).map_err(|e| format!("Errore scrittura: {e}"))?;
        Ok(batch_path)
    }

    fn lancia_motore(&mut self) {
        let stato = Arc::clone(&self.stato_motore);
        let processo_w = Arc::clone(&self.processo_figlio);
        let Some(motore) = self.motore_attivo().cloned() else { return };

        if let Ok(p) = self.salva_batch() {
            self.messaggio_stato = format!("📄 Batch aggiornato: {}", p.file_name().unwrap_or_default().to_string_lossy());
        }

        let args = self.costruisci_args();

        {
            let mut st = stato.lock().unwrap();
            st.in_esecuzione = true;
            st.completato    = false;
            st.errore        = None;
            st.log_lines.clear();
            st.inizio        = Some(Instant::now());
            st.durata_totale = None;
            st.log_lines.push(format!("▶ Lancio Core Engine: {} {:?}", motore.file_name().unwrap_or_default().to_string_lossy(), args));
        }

        thread::spawn(move || {
            let mut cmd = Command::new(&motore);
            cmd.args(&args);

            if let Some(motore_dir) = motore.parent() {
                cmd.current_dir(motore_dir);
            }

            #[cfg(target_os = "windows")]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x0800_0000);
            }
            cmd.env("CLICOLOR_FORCE", "1");
            cmd.env("RUST_LOG_STYLE", "always");
            cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

            match cmd.spawn() {
                Err(e) => {
                    let mut st = stato.lock().unwrap();
                    st.errore = Some(format!("Impossibile avviare il processo: {e}"));
                    st.in_esecuzione = false;
                }
                Ok(mut child) => {
                    let stdout = child.stdout.take();
                    let stderr = child.stderr.take();
                    {
                        let mut lock = processo_w.lock().unwrap();
                        *lock = Some(child);
                    }

                    use std::io::{BufRead, BufReader, Read};
                    if let Some(stdout) = stdout {
                        let mut reader = BufReader::new(stdout);
                        let mut buf = Vec::new();
                        let mut cr_mode = false;
                        let mut byte = [0u8; 1];
                        loop {
                            match reader.read(&mut byte) {
                                Ok(0) => break,
                                Ok(_) => match byte[0] {
                                    b'\r' => {
                                        let s = String::from_utf8_lossy(&buf).trim_end().to_string();
                                        buf.clear();
                                        if !s.is_empty() && !s.starts_with("[DATA]") {
                                            let mut st = stato.lock().unwrap();
                                            if cr_mode { if !st.log_lines.is_empty() { st.log_lines.pop(); } }
                                            st.log_lines.push(s);
                                        }
                                        cr_mode = true;
                                    }
                                    b'\n' => {
                                        let s = String::from_utf8_lossy(&buf).trim_end().to_string();
                                        buf.clear();
                                        if !s.is_empty() && !s.starts_with("[DATA]") {
                                            let mut st = stato.lock().unwrap();
                                            if cr_mode { if !st.log_lines.is_empty() { st.log_lines.pop(); } }
                                            st.log_lines.push(s);
                                        }
                                        cr_mode = false;
                                    }
                                    b => buf.push(b),
                                },
                                Err(_) => break,
                            }
                        }
                        if !buf.is_empty() {
                            let s = String::from_utf8_lossy(&buf).trim_end().to_string();
                            if !s.is_empty() && !s.starts_with("[DATA]") {
                                let mut st = stato.lock().unwrap();
                                if cr_mode { if !st.log_lines.is_empty() { st.log_lines.pop(); } }
                                st.log_lines.push(s);
                            }
                        }
                    }
                    if let Some(stderr) = stderr {
                        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                            if !line.is_empty() { stato.lock().unwrap().log_lines.push(format!("⚠ {line}")); }
                        }
                    }
                    
                    let status = processo_w.lock().unwrap()
                        .as_mut()
                        .map(|c| c.wait())
                        .transpose()
                        .unwrap_or(None);
                    let mut st = stato.lock().unwrap();
                    let elapsed = st.inizio.map(|i| i.elapsed()).unwrap_or_default();
                    st.durata_totale = Some(elapsed);
                    st.in_esecuzione = false;
                    st.completato    = true;
                    if status.map_or(false, |s| s.success()) {
                        st.log_lines.push(format!("✔ Pipeline completata con successo in {}!", fmt_duration(elapsed)));
                    } else {
                        st.errore = Some(format!("Il motore si è interrotto con codice d'uscita: {:?}", status.and_then(|s| s.code())));
                    }
                }
            }
        });
    }

    fn interrompi_motore(&mut self) {
        if let Ok(mut lock) = self.processo_figlio.lock() {
            if let Some(mut child) = lock.take() {
                let _ = child.kill();
                self.messaggio_stato = "🛑 Arresto forzato inviato correttamente al motore.".to_string();
            }
        }
        self.stato_motore.lock().unwrap().in_esecuzione = false;
    }

    fn ui_sys_monitor(&self, ui: &mut egui::Ui) {
        let m = &self.monitor;
        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("🖥 GPU Device:").strong().size(11.0));
                ui.label(egui::RichText::new(&m.gpu_name).color(Color32::from_rgb(130, 200, 255)).size(11.0));
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("💾 RAM Usata:").strong().size(11.0));
                let ram_pct = m.ram_used_mb as f32 / m.ram_total_mb.max(1) as f32;
                ui.label(egui::RichText::new(format!("{} MB / {} MB ({:.0}%)", m.ram_used_mb, m.ram_total_mb, ram_pct * 100.0)).size(11.0));
            });
            ui.separator();
            ui.label(egui::RichText::new("⚙ Carico di lavoro CPU per Core:").strong().size(11.0));
            ui.add_space(2.0);

            ui.horizontal(|ui| {
                for (i, &usage) in m.cpu_usages.iter().enumerate().take(16) {
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new(format!("{:.0}%", usage)).size(8.0));
                        let (rect, _) = ui.allocate_exact_size(Vec2::new(16.0, 35.0), egui::Sense::hover());
                        ui.painter().rect_filled(rect, CornerRadius::same(1), Color32::from_gray(35));
                        let fill_h = 35.0 * (usage / 100.0).clamp(0.0, 1.0);
                        let fill_rect = Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - fill_h), rect.right_bottom());
                        ui.painter().rect_filled(fill_rect, CornerRadius::same(1), Color32::from_rgb(100, 150, 255));
                        ui.label(egui::RichText::new(format!("C{i}")).size(8.0).color(Color32::GRAY));
                    });
                }
            });
        });
    }
}

// ─────────────────────────────────────────────────────────────────
//  RENDERING DEI TAB DELL'INTERFACCIA GRAFICA
// ─────────────────────────────────────────────────────────────────
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Controllo se l'utente ha richiesto la chiusura della finestra
        if ctx.input(|i| i.viewport().close_requested()) {
            self.interrompi_motore();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        if self.ultimo_refresh_sys.elapsed() >= Duration::from_secs(1) {
            self.monitor.refresh();
            self.ultimo_refresh_sys = Instant::now();
        }

        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("📊 ScanRecapito Control Dashboard");
                ui.separator();
                ui.selectable_value(&mut self.tab_attiva, 0, "🖼 Disegna Area");
                ui.selectable_value(&mut self.tab_attiva, 1, "⚙ Impostazioni & Percorsi");
                ui.selectable_value(&mut self.tab_attiva, 2, "🧩 Campi Dinamici");
                ui.selectable_value(&mut self.tab_attiva, 3, "🚀 Controllo Avvio");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("👁 Genera Anteprima").clicked() {
                        self.anteprima.in_caricamento = true;
                        self.carica_anteprima();
                    }
                });
            });
        });

        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal(|ui| {
                let st = self.stato_motore.lock().unwrap();
                if st.in_esecuzione {
                    ui.spinner();
                    ui.label(egui::RichText::new(format!("In esecuzione... ⏱ {}", st.elapsed_str())).color(Color32::YELLOW).small());
                } else {
                    ui.label(egui::RichText::new("●").color(Color32::GRAY));
                }
                drop(st);
                ui.label(egui::RichText::new(&self.messaggio_stato).small().color(Color32::LIGHT_GRAY));
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            match self.tab_attiva {
                0 => {
                    ui.horizontal(|ui| {
                        if ui.button("📁 Carica File PDF").clicked() {
                            if let Some(path) = rfd::FileDialog::new().add_filter("Documenti PDF (*.pdf)", &["pdf"]).pick_file() {
                                self.pdf_path = Some(path);
                                self.pagina_corrente = 0;
                                self.renderizza_pagina(ctx);
                                self.messaggio_stato = "PDF caricato correttamente.".to_string();
                            }
                        }
                        if self.pdf_path.is_some() {
                            ui.separator();
                            if ui.button("◀").clicked() && self.pagina_corrente > 0 {
                                self.pagina_corrente -= 1;
                                self.renderizza_pagina(ctx);
                            }
                            ui.label(format!("Pagina {} di {}", self.pagina_corrente + 1, self.num_pagine));
                            if ui.button("▶").clicked() && self.pagina_corrente + 1 < self.num_pagine {
                                self.pagina_corrente += 1;
                                self.renderizza_pagina(ctx);
                            }
                        }
                    });
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label("Coordinate Correnti (pt):");
                        ui.label("X:"); ui.add(DragValue::new(&mut self.settings.x).speed(0.5));
                        ui.label("Y:"); ui.add(DragValue::new(&mut self.settings.y).speed(0.5));
                        ui.label("W:"); ui.add(DragValue::new(&mut self.settings.w).speed(0.5));
                        ui.label("H:"); ui.add(DragValue::new(&mut self.settings.h).speed(0.5));
                    });
                    ui.separator();

                    if self.pdf_texture.is_none() {
                        ui.centered_and_justified(|ui| {
                            ui.label("Seleziona o trascina un PDF per iniziare il disegno geometrico di cattura.");
                        });
                    } else {
                        let avail_w = ui.available_width();
                        let ratio = self.pdf_page_size.y / self.pdf_page_size.x;
                        let disp_h = avail_w * ratio;
                        egui::ScrollArea::vertical().id_salt("pdf_scroll").show(ui, |ui| {
                            let (resp, painter) = ui.allocate_painter(Vec2::new(avail_w, disp_h), egui::Sense::click_and_drag());
                            let ir = resp.rect;
                            if let Some(tex) = &self.pdf_texture {
                                painter.image(tex.id(), ir, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                            }
                            
                            // Aggiorna rect_schermo se non stiamo interagendo
                            if self.rect_schermo.is_none() && self.handle_drag.is_none() && self.drag_new_start.is_none() {
                                self.rect_schermo = self.pdf_to_screen_rect(ir);
                            }

                            let current_rect_s = self.rect_schermo;
                            let mut new_hover: Option<u8> = None;

                            if let Some(cr) = current_rect_s {
                                let handles = handle_positions(cr);
                                if self.handle_drag.is_none() && self.drag_new_start.is_none() {
                                    if let Some(mp) = resp.hover_pos() {
                                        for (i, &hp) in handles.iter().enumerate() {
                                            if (mp - hp).length() < HANDLE_HIT {
                                                new_hover = Some(i as u8);
                                                ctx.set_cursor_icon(cursore_handle(i as u8));
                                                break;
                                            }
                                        }
                                    }
                                }
                            }
                            self.hover_handle = new_hover;

                            if let Some(hd) = self.handle_drag {
                                if let Some(mp) = resp.interact_pointer_pos() {
                                    self.rect_schermo = Some(applica_handle(hd, mp));
                                    ctx.set_cursor_icon(cursore_handle(hd.id));
                                }
                                if resp.drag_stopped() {
                                    if let Some(r) = self.rect_schermo { self.commit_rect(r, ir); }
                                    self.handle_drag = None;
                                }
                            } else if resp.drag_started() {
                                if let Some(mp) = resp.interact_pointer_pos() {
                                    let mut handled = false;
                                    if let Some(cr) = current_rect_s {
                                        for (i, &hp) in handle_positions(cr).iter().enumerate() {
                                            if (mp - hp).length() < HANDLE_HIT {
                                                self.handle_drag = Some(HandleDrag { id: i as u8, mouse_start: mp, rect_start: cr });
                                                handled = true;
                                                break;
                                            }
                                        }
                                        if !handled && cr.contains(mp) {
                                            self.handle_drag = Some(HandleDrag { id: 8, mouse_start: mp, rect_start: cr });
                                            handled = true;
                                        }
                                    }
                                    if !handled {
                                        self.drag_new_start = Some(mp);
                                    }
                                }
                            } else if let Some(start) = self.drag_new_start {
                                if let Some(mp) = resp.interact_pointer_pos() {
                                    let r = Rect::from_two_pos(start, mp);
                                    self.rect_schermo = Some(r);
                                    painter.rect_stroke(r, CornerRadius::ZERO, Stroke::new(1.5, Color32::RED), StrokeKind::Middle);
                                }
                                if resp.drag_stopped() {
                                    if let Some(r) = self.rect_schermo { self.commit_rect(r, ir); }
                                    self.drag_new_start = None;
                                }
                            }
                            
                            // Visualizzazione rettangolo (sempre attivo se presente)
                            if let Some(cr) = self.rect_schermo {
                                painter.rect_filled(cr, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(220, 40, 40, 25));
                                painter.rect_stroke(cr, CornerRadius::ZERO, Stroke::new(1.5, Color32::from_rgb(235, 60, 60)), StrokeKind::Middle);
                                for (i, &hp) in handle_positions(cr).iter().enumerate() {
                                    let is_hover = self.hover_handle == Some(i as u8);
                                    let c = if is_hover { Color32::YELLOW } else { Color32::from_rgb(235, 60, 60) };
                                    painter.circle_filled(hp, HANDLE_RADIUS, c);
                                }
                            }
                        });
                    }
                }
                1 => {
                    ui.heading("📂 Configurazione Percorsi Locali I/O");
                    ui.separator();
                    egui::Grid::new("grid_percorsi_io")
                        .num_columns(4)
                        .spacing([12.0, 14.0])
                        .min_col_width(150.0)
                        .show(ui, |ui| {
                            ui.label("📁 Cartella di Input PDF:");
                            ui.add_sized([370.0, 20.0], egui::TextEdit::singleline(&mut self.settings.cartella_input_pdf));
                            if ui.button("🔍 Seleziona...").clicked() {
                                if let Some(path) = rfd::FileDialog::new().pick_folder() {
                                    self.settings.cartella_input_pdf = path.to_string_lossy().to_string();
                                }
                            }
                            if ui.button("👁 Apri").clicked() { Self::apri_directory_risorsa(&self.settings.cartella_input_pdf); }
                            ui.end_row();

                            ui.label("📄 Cartella PDF Output:");
                            ui.add_sized([370.0, 20.0], egui::TextEdit::singleline(&mut self.settings.cartella_output_pdf));
                            if ui.button("🔍 Seleziona...").clicked() {
                                if let Some(path) = rfd::FileDialog::new().pick_folder() {
                                    self.settings.cartella_output_pdf = path.to_string_lossy().to_string();
                                }
                            }
                            if ui.button("👁 Apri").clicked() { Self::apri_directory_risorsa(&self.settings.cartella_output_pdf); }
                            ui.end_row();

                            ui.label("📝 Cartella Log di Tracciamento:");
                            ui.add_sized([370.0, 20.0], egui::TextEdit::singleline(&mut self.settings.percorso_file_log));
                            if ui.button("🔍 Seleziona...").clicked() {
                                if let Some(path) = rfd::FileDialog::new().pick_folder() {
                                    self.settings.percorso_file_log = path.to_string_lossy().to_string();
                                }
                            }
                            if ui.button("👁 Apri").clicked() { Self::apri_directory_risorsa(&self.settings.percorso_file_log); }
                            ui.end_row();
                        });
                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(5.0);

                    egui::Grid::new("grid_settings").num_columns(2).spacing([20.0, 10.0]).show(ui, |ui| {
                        ui.label("🔍 Parola Chiave Ancora:");
                        ui.text_edit_singleline(&mut self.settings.ancora);
                        ui.end_row();
                        ui.label("🗂 Abilita Multidocumento:");
                        ui.checkbox(&mut self.settings.multidocumento, "Dividi sub-file per Record");
                        ui.end_row();
                        ui.label("📄 Rilevamento Bollettino:");
                        ui.checkbox(&mut self.settings.cerca_bollettino, "Attiva scansione modulo postale");
                        ui.end_row();
                        if self.settings.cerca_bollettino {
                            ui.label(" Identificatore Bollettino:");
                            ui.text_edit_singleline(&mut self.settings.stringa_bollettino);
                            ui.end_row();
                        }
                    });
                    ui.separator();
                    if ui.button("💾 Salva Impostazioni Strutturali").clicked() { self.salva_config(); }
                }
                2 => {
                    ui.horizontal(|ui| {
                        ui.heading("🧩 Estrazione Metadati ed Indici Addizionali");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("➕ Inserisci Nuovo Campo Estrazione").clicked() {
                                self.settings.campi_aggiuntivi.push(CampoAddizionale::default());
                            }
                        });
                    });
                    ui.separator();

                    let mut da_rimuovere = None;
                    let mut da_spostare_su = None;
                    let mut da_spostare_giu = None;

                    // Salviamo la lunghezza totale fuori dal ciclo per evitare conflitti di borrow mutabile/immutabile
                    let totale_campi = self.settings.campi_aggiuntivi.len();

                    egui::ScrollArea::vertical().id_salt("scroll_campi").show(ui, |ui| {
                        for (i, campo) in self.settings.campi_aggiuntivi.iter_mut().enumerate() {
                            let gid = ui.make_persistent_id(format!("campo_block_{i}"));
                            ui.group(|ui| {
                                ui.horizontal(|ui| {
                                    ui.checkbox(&mut campo.attivo, "");
                                    ui.label(egui::RichText::new(format!("#{}", i+1)).strong());
                                    ui.add_sized([180.0, 20.0], egui::TextEdit::singleline(&mut campo.nome_campo));
                                    
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if ui.button("🗑 Rimuovi").clicked() { da_rimuovere = Some(i); }
                                        if i < totale_campi - 1 && ui.button("🔽").clicked() { da_spostare_giu = Some(i); }
                                        if i > 0 && ui.button("🔼").clicked() { da_spostare_su = Some(i); }
                                    });
                                });
                                ui.add_space(4.0);

                                egui::Grid::new(gid).num_columns(2).spacing([15.0, 6.0]).show(ui, |ui| {
                                    ui.label("Logica Algoritmo:");
                                    egui::ComboBox::from_id_salt(gid.with("combo"))
                                        .selected_text(campo.strategia.label())
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(&mut campo.strategia, TipoEstrazione::Numero(0), "Ancora - Stessa Riga");
                                            ui.selectable_value(&mut campo.strategia, TipoEstrazione::Numero(1), "Ancora - Riga Successiva");
                                            ui.selectable_value(&mut campo.strategia, TipoEstrazione::Numero(2), "Regex Globale");
                                        });
                                    ui.end_row();
                                    ui.label("Stringa Cerca / Pattern:");
                                    ui.text_edit_singleline(&mut campo.ancora_o_pattern);
                                    ui.end_row();
                                    if campo.strategia.as_u8() == 1 {
                                        ui.label("Offset Righe Totali:");
                                        ui.add(DragValue::new(&mut campo.line_offset).range(-10..=10));
                                        ui.end_row();
                                    }
                                });
                            });
                        }
                    });
                    if let Some(i) = da_rimuovere { self.settings.campi_aggiuntivi.remove(i); }
                    if let Some(i) = da_spostare_su { self.settings.campi_aggiuntivi.swap(i, i - 1); }
                    if let Some(i) = da_spostare_giu { self.settings.campi_aggiuntivi.swap(i, i + 1); }
                    ui.separator();
                    if ui.button("💾 Memorizza Struttura Campi Modificati").clicked() { self.salva_config(); }
                }
                3 => {
                    ui.heading("🚀 Gestione Esecuzione Pipeline");
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label("Stato Motore:");
                        match &self.motore {
                            Some(p) => { ui.label(egui::RichText::new(format!("scan_recapito.exe rilevato ({})", p.file_name().unwrap_or_default().to_string_lossy())).color(Color32::GREEN)); }
                            None => { ui.label(egui::RichText::new("scan_recapito.exe non trovato accanto alla GUI").color(Color32::GRAY)); }
                        }
                        ui.add_space(10.0);
                        if ui.button("🔄 Cambia...").clicked() {
                            if let Some(path) = rfd::FileDialog::new().add_filter("Eseguibile (*.exe)", &["exe"]).set_title("Seleziona scan_recapito.exe").pick_file() {
                                self.motore = Some(path);
                                self.messaggio_stato = "Motore aggiornato manualmente.".to_string();
                            }
                        }
                    });
                    ui.add_space(10.0);
                    
                    ui.group(|ui| {
                            ui.label(egui::RichText::new("Opzioni di Post-Processing ed Unione File").strong());
                            ui.checkbox(&mut self.arg_estero, "Valutazione Geografica Indirizzi Esteri (--ESTERO)");
                            ui.checkbox(&mut self.arg_unicofile, "Genera Output a File Singolo Compilato (--UNICOFILE)");
                            ui.checkbox(&mut self.arg_fixbianca, "Riconoscimento e Aggiunta di Pagine Bianche (--FIXBIANCA)");
                            ui.checkbox(&mut self.arg_rotazione, "Raddrizzamento Automatico Orientamento Intelligente (--ROTAZIONE)");
                            ui.checkbox(&mut self.arg_compressione, "Compressione Flussi Oggetti e Linearizzazione Post-Unione (--COMPRESSIONE)");
                            ui.checkbox(&mut self.arg_ocr, "Riconoscimento OCR delle Pagine (--OCR)");
		                        });
		                        ui.add_space(8.0);
		    
		                        ui.group(|ui| {
		                            ui.horizontal(|ui| {
		                                ui.label("Anteprima Stringa Comando CLI:");
		                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
		                                    if ui.add_enabled(self.motore_attivo().is_some(), egui::Button::new(egui::RichText::new("📄 Genera Batch .cmd").size(11.0))).clicked() {
		                                        match self.salva_batch() {
		                                            Ok(p) => self.messaggio_stato = format!("✔ Batch creato: {}", p.display()),
		                                            Err(e) => self.messaggio_stato = format!("✖ {e}"),
		                                        }
		                                    }
		                                });
		                            });
                            let nome_motore = self.motore.as_ref()
                                .and_then(|p| p.file_name())
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_else(|| "scan_recapito.exe".to_string());
                            let mut cmd_preview = nome_motore;
                            if self.arg_estero { cmd_preview.push_str(" --ESTERO"); }
                            if self.arg_unicofile { cmd_preview.push_str(" --UNICOFILE"); }
                            if self.arg_fixbianca { cmd_preview.push_str(" --FIXBIANCA"); }
                            if self.arg_rotazione { cmd_preview.push_str(" --ROTAZIONE"); }
                            if self.arg_compressione { cmd_preview.push_str(" --COMPRESSIONE"); }
                            if self.arg_ocr { cmd_preview.push_str(" --OCR"); }
                            ui.colored_label(Color32::from_rgb(100, 180, 255), cmd_preview);
                    });
                    ui.add_space(12.0);

                    ui.horizontal(|ui| {
                        let is_running = self.stato_motore.lock().unwrap().in_esecuzione;
                        if is_running {
                            if ui.button(egui::RichText::new("🛑 Interrompi Elaborazione").size(14.0).color(Color32::RED)).clicked() {
                                self.interrompi_motore();
                            }
                        } else {
                            let abilitato = self.motore_attivo().is_some();
                            if ui.add_enabled(abilitato, egui::Button::new(egui::RichText::new("▶ Avvia Elaborazione Documentale").size(14.0).color(Color32::GREEN))).clicked() {
                                self.salva_config();
                                self.lancia_motore();
                            }
                        }
                    });
                    ui.separator();

                    let avail = ui.available_size();
                    let log_w = (avail.x * 0.60).max(300.0);
                    let mon_w = avail.x - log_w - 8.0;
                    let altezza_fissa = 340.0;

                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(log_w);
                            ui.label("📝 Console Log a Schermo:");
                            egui::ScrollArea::vertical()
                                .id_salt("console_scroll")
                                .max_height(altezza_fissa)
                                .min_scrolled_height(altezza_fissa)
                                .stick_to_bottom(true)
                                .show(ui, |ui| {
                                    let st = self.stato_motore.lock().unwrap();
                                    for line in &st.log_lines {
                                        if line.trim().is_empty() { continue; }
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing.x = 0.0;
                                            renderizza_riga_ansi(ui, line);
                                        });
                                    }
                                    if let Some(err) = &st.errore {
                                        ui.label(egui::RichText::new(format!("✖ Errore Arresto: {err}")).color(Color32::RED).monospace().size(11.0));
                                    }
                                });
                        });
                        ui.add_space(8.0);
                        ui.vertical(|ui| {
                            ui.set_width(mon_w);
                            ui.label("📊 Metriche di Sistema:");
                            ui.allocate_ui(Vec2::new(mon_w, altezza_fissa), |ui| {
                                self.ui_sys_monitor(ui);
                            });
                        });
                    });
                }
                _ => {}
            }
        });

        if self.anteprima.aperta {
            let mut aperta = self.anteprima.aperta;
            egui::Window::new("Anteprima Tabellare — Analisi Primi 15 Record").open(&mut aperta).default_size([850.0, 450.0]).show(ctx, |ui| {
                egui::ScrollArea::both().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Pag. Inizio").strong());
                        ui.separator();
                        ui.label(egui::RichText::new("Testo Area Estratto").strong());
                        for extra in &self.anteprima.nomi_colonne_extra {
                            ui.separator();
                            ui.label(egui::RichText::new(extra).strong());
                        }
                    });
                    ui.separator();
                    for riga in &self.anteprima.righe {
                        ui.horizontal(|ui| {
                            ui.label(riga.pag_inizio.to_string());
                            ui.separator();
                            ui.label(&riga.testo_area);
                            for val_extra in &riga.campi_extra {
                                ui.separator();
                                ui.label(val_extra);
                            }
                        });
                        ui.separator();
                    }
                });
            });
            self.anteprima.aperta = aperta;
        }
    }
}

// ─────────────────────────────────────────────────────────────────
//  METODI DI SUPPORTO PER ANTEPRIMA (HELPER)
// ─────────────────────────────────────────────────────────────────
fn helper_ancora_stessa(lines: &[&str], re: &regex::Regex) -> String {
    for line in lines {
        if let Some(mat) = re.find(line) {
            return line[mat.end()..].trim().to_string();
        }
    }
    String::new()
}

fn helper_ancora_succ(lines: &[&str], re: &regex::Regex, offset: i32) -> String {
    for (idx, line) in lines.iter().enumerate() {
        if re.is_match(line) {
            let target = idx as i32 + offset;
            if target >= 0 && target < lines.len() as i32 {
                return lines[target as usize].trim().to_string();
            }
        }
    }
    String::new()
}

fn helper_regex(text: &str, re: &regex::Regex) -> String {
    if let Some(cap) = re.captures(text) {
        if let Some(m) = cap.get(1) {
            return m.as_str().trim().to_string();
        } else if let Some(m) = cap.get(0) {
            return m.as_str().trim().to_string();
        }
    }
    String::new()
}

// ─────────────────────────────────────────────────────────────────
//  PARSER CODICI COLORE ANSI (Terminale egui)
// ─────────────────────────────────────────────────────────────────
fn renderizza_riga_ansi(ui: &mut egui::Ui, riga: &str) {
    let mut colore_corrente = Color32::LIGHT_GRAY;
    let mut parti = riga.split('\x1b');

    if let Some(primo_testo) = parti.next() {
        if !primo_testo.is_empty() {
            ui.label(egui::RichText::new(primo_testo).monospace().size(11.0).color(colore_corrente));
        }
    }

    for parte in parti {
        if parte.is_empty() { continue; }
        if parte.starts_with('[') {
            if let Some(idx_m) = parte.find('m') {
                let codici = &parte[1..idx_m];
                let testo_rimanente = &parte[idx_m + 1..];

                match codici {
                    "0" => colore_corrente = Color32::LIGHT_GRAY,
                    "31" | "1;31" => colore_corrente = Color32::from_rgb(240, 90, 90),
                    "32" | "1;32" | "38;5;10" | "38;5;10m" => colore_corrente = Color32::from_rgb(60, 230, 110),
                    "33" | "1;33" => colore_corrente = Color32::from_rgb(245, 210, 60),
                    "36" | "1;36" => colore_corrente = Color32::from_rgb(0, 215, 255),
                    "1" => {},
                    _ => {}
                }

                if !testo_rimanente.is_empty() {
                    ui.label(egui::RichText::new(testo_rimanente).monospace().size(11.0).color(colore_corrente));
                }
                continue;
            }
        }
        ui.label(egui::RichText::new(parte).monospace().size(11.0).color(colore_corrente));
    }
}

// ─────────────────────────────────────────────────────────────────

// ─────────────────────────────────────────────────────────────────
//  ICONA FINESTRA (PNG incluso nel binario)
// ─────────────────────────────────────────────────────────────────
fn icona_finestra() -> Arc<egui::IconData> {
    // L'icona e' presa dal .ico (committato, serve anche per l'exe):
    // il file contiene le immagini come PNG, si estrae la piu' grande.
    const ICO: &[u8] = include_bytes!("../../Ico/Scan_Recapito_gui.ico");
    match estrai_png_da_ico(ICO).and_then(|png| image::load_from_memory(png).ok()) {
        Some(img) => {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            Arc::new(egui::IconData { rgba: rgba.into_raw(), width: w, height: h })
        }
        None => Arc::new(egui::IconData::default()),
    }
}

/// Estrae la piu' grande immagine PNG da un file .ico (entry in formato PNG).
fn estrai_png_da_ico(ico: &[u8]) -> Option<&[u8]> {
    if ico.len() < 6 {
        return None;
    }
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let mut best: Option<&[u8]> = None;
    let mut best_w: u8 = 0;
    for i in 0..count {
        let off = 6 + i * 16;
        if off + 16 > ico.len() {
            break;
        }
        let w = ico[off];
        let size = u32::from_le_bytes([ico[off + 8], ico[off + 9], ico[off + 10], ico[off + 11]]) as usize;
        let img_off = u32::from_le_bytes([ico[off + 12], ico[off + 13], ico[off + 14], ico[off + 15]]) as usize;
        if img_off + size > ico.len() {
            continue;
        }
        let blob = &ico[img_off..img_off + size];
        if blob.starts_with(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) {
            let prefer = w == 0 || (best_w != 0 && w > best_w);
            if best.is_none() || prefer {
                best = Some(blob);
                best_w = w;
            }
        }
    }
    best
}

// ─────────────────────────────────────────────────────────────────
//  ENTRY POINT
// ─────────────────────────────────────────────────────────────────
fn main() -> eframe::Result<()> {
    eframe::run_native(
        "ScanRecapito GUI",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([1120.0, 740.0])
                .with_min_inner_size([720.0, 520.0])
                .with_icon(icona_finestra()),
            ..Default::default()
        },
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}