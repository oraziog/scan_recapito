# Third-Party Notices

ScanRecapito utilizza i seguenti componenti di terze parti. Le licenze complete
sono disponibili sui rispettivi repository ufficiali.

## Componenti esterni distribuiti con la release

### PDFium (libreria `pdfium.dll`)
- **Licenza**: BSD 3-Clause
- **Progetto**: https://pdfium.googlesource.com/pdfium/
- **Uso**: rendering ed estrazione testo dai PDF

### Dizionario CAP/città (`CAP-CITTA-PROV_ITALIAne.csv`)
- **Licenza**: dati pubblici (banca dati CAP dell'ente postale italiano)
- **Uso**: validazione/inferenza di CAP, località e provincia negli indirizzi estratti

## Componenti esterni opzionali

### cpdf (Coherent PDF Command Line Tools)
- **Licenza**: software proprietario gratuito di Coherent Graphics Ltd.
- **Progetto**: https://www.coherentpdf.com/
- **Uso**: compressione finale e gestione pagine bianche (flag `--COMPRESSIONE` / `--FIXBIANCA`)

### Tesseract OCR
- **Licenza**: Apache License 2.0
- **Progetto**: https://github.com/tesseract-ocr/tesseract
- **Build Windows (scaricata automaticamente dal motore)**: https://digi.bib.uni-mannheim.de/tesseract/tesseract-ocr-w64-setup-5.4.0.20240606.exe
- **Uso**: OCR delle pagine scansionate (flag `--OCR`)

## Librerie Rust (crates.io)

| Crate | Licenza |
|---|---|
| `eframe` / `egui` (GUI) | MIT o Apache-2.0 |
| `wgpu` | MIT o Apache-2.0 |
| `pdfium-render` | MIT |
| `image` | MIT o Apache-2.0 |
| `serde` / `serde_json` | MIT o Apache-2.0 |
| `regex` | MIT o Apache-2.0 |
| `rayon` | MIT o Apache-2.0 |
| `crossterm` | MIT |
| `indicatif` | MIT |
| `chrono` | MIT o Apache-2.0 |
| `ctrlc` | MIT o Apache-2.0 |
| `lopdf` | MIT |
| `xxhash-rust` | BSD 2-Clause |
| `rfd` | MIT o Apache-2.0 |
| `sysinfo` | MIT |
| `once_cell` | MIT or Apache-2.0 |
| `embed-resource` | MIT |

Le licenze complete di ogni crate sono incluse nel sorgente distribuito
(vedi `Cargo.lock` per le versioni esatte e `~/.cargo/registry` per i testi).
