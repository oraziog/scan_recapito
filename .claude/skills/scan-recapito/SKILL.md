---
name: scan-recapito
description: Skill compagna del progetto ScanRecapito v0.1.0 (Rust, Windows, workspace Cargo) — motore CLI per elaborazione massiva di PDF (estrazione anagrafiche da aree a coordinate, OCR Tesseract, composizione PDF) + GUI calibratore scan_recapito_gui. Documenta architettura workspace, comandi reali di build/run, flag CLI, formato app.json, icone e output. Usala quando lavori su questo codebase o esegui i binari.
---

# ScanRecapito — Skill compagna di progetto

## Panoramica
Workspace Rust (Windows, edition 2021) con **due eseguibili**:

- **`scan_recapito`** (root, motore CLI): elaborazione massiva di PDF — estrazione di record anagrafici da aree a coordinate fisse (pdfium_render), validazione indirizzi con dizionario CAP/città, OCR (Tesseract, flag `--OCR`), composizione PDF (fronte-retro, rotazione, compressione) tramite cpdf/lopdf. Elaborazione parallela con rayon.
- **`scan_recapito_gui`** (crate `gui/`, eframe/egui): calibratore grafico — disegna l'area di estrazione (8 maniglie), configura `app.json`, gestisce campi aggiuntivi, avvia/interrompe la pipeline con log a schermo e metriche di sistema.

## Architettura — workspace
| Percorso | Ruolo |
|---|---|
| `src/main.rs` | Motore: entry point, parsing flag CLI, orchestrazione pipeline, handler Ctrl+C, verifica prerequisiti |
| `src/scanner.rs` | Estrazione testo da aree coordinate (pdfium_render), identificazione ancora e bollettini |
| `src/composer.rs` | Logica merge segmentato (RAM-aware), pagine bianche fronte-retro, comandi cpdf |
| `src/address.rs` | Parsing semantico indirizzi, validazione/inferenza CAP-città da dizionario |
| `src/config.rs` | Caricamento `app.json` (serde_json), cache thread-safe delle regex (RwLock<HashMap>) |
| `src/ocr.rs` | Verifica/installazione motore OCR Tesseract (flag `--OCR`) |
| `src/pdf_merge.rs` / `src/utils.rs` | Merge via lopdf / utilità varie |
| `gui/src/main.rs` | GUI eframe: tab Disegna Area / Impostazioni / Campi Dinamici / Controllo Avvio |
| `Ico/` | `.ico` (committati) embeddati negli exe in build (`build.rs` root → motore, `gui/build.rs` → GUI); jpg/png ignorati |
| `docs/` | Manuali (QUICKSTART, MANUALE_OPERATORE, `app.example.json`) — versione pubblica sanificata |

## Pipeline
1. Verifica prerequisiti: `app.json` (deve esistere in cwd), `pdfium.dll` (obbligatoria), `CAP-CITTA-PROV_ITALIAne.csv` (obbligatorio), cpdf (opzionale)
2. Lettura PDF da `cartella_input_pdf`, ordinati, in parallelo (rayon/chunk)
3. Scansione: estrazione area ancora → `ScanRecord` (pagine mappate, bollettini)
4. Composizione: sequenza pagine (blank per bilanciamento), merge diretto o segmentato in base alla RAM
5. Trasformazioni: merge, rotazione Landscape→Portrait, squeeze; output PDF + CSV di tracciatura

## Build
```bat
SET "RUSTFLAGS=-C target-cpu=native"
cargo build --release --workspace
```
⚠️ Profilo release: LTO "fat" + codegen-units=1 → ~1.5 GB RAM e 10–20 min su PC con poche risorse.
Output: `target/release/scan_recapito.exe` (motore) + `target/release/scan_recapito_gui.exe` (GUI).
Le icone sono embeddate nei due exe (embed-resource + file `.rc`; gli `.ico` in `Ico/` servono alla build).

## Run
```bat
scan_recapito.exe                  :: motore: usa app.json in cwd
scan_recapito.exe --OCR --UNICOFILE
scan_recapito_gui.exe              :: GUI: rileva scan_recapito.exe nella stessa cartella e lo lancia
```

## Flag CLI (case-sensitive; con o senza `--`)
| Flag | Effetto |
|---|---|
| `--UNICOFILE` | Merge di tutti i PDF in un unico file |
| `--FIXBIANCA` | Inserimento pagine bianche per fronte-retro |
| `--ROTAZIONE` | Rotazione condizionale Landscape→Portrait |
| `--COMPRESSIONE` | Compressione finale (squeeze) via cpdf |
| `--ESTERO` | Gestione indirizzi esteri (colonna `;Estero` nel CSV) |
| `--OCR` | Attiva OCR (ocr.rs, Tesseract) |
| `--SILENT` | Output minimo, niente barre |
| `--test-lopdf-merge f1 f2 out` | Test merge lopdf |
| `--help` / `-h` | Aiuto |

## Config `app.json` (deve esistere prima dell'avvio: la GUI la crea, o da `docs/app.example.json`)
Campi principali: `X/Y/W/H` (area ancora, **punti**, origine basso-sinistra), `Ancora` (stringa chiave, es. "FATTURA N."),
`Multidocumento`, `CercaBollettino`/`StringaBollettino` (es. "PAGAMENTO"),
`cartella_input_pdf`, `cartella_output_pdf`, `percorso_file_log`,
`CampiAggiuntivi[]` con `NomeCampo`, `Attivo`, `Strategia` (0 = stessa riga, 1 = riga successiva, 2 = regex globale), `AncoraOPattern`, `LineOffset`.

## Output
- **CSV**: `input_pdf/recapiti_estratti.csv` (UTF-8 BOM, `;`) — intestazione
  `nome_file;Destinatario;Indirizzo;Cap-Loc-Prv;CAP_E;LOCALITA_E;PROV_E;Da_Pag;A_Pag;TotPag;Bollettino`
  + opzionali `;Estero` e campi aggiuntivi; bollettino come `B{n}B` (es. `B3B,B5B`)
- **PDF**: `cartella_output_pdf` (unico o singoli) + log di sessione in `percorso_file_log`

## Note operative
- Ctrl+C termina il processo cpdf attivo e rimuove la cartella temporanea
- Merge segmentato quando la RAM è limitata; `PROCESSO_ATTIVO` (RAII) per la pulizia
- La GUI (`scan_recapito_gui`) è il calibratore: sincronizza X/Y/W/H in `app.json` e lancia il motore con i flag selezionati (batch `.cmd` opzionale)
- Pubblicazione: repo `scan_recapito` (v0.1.0), licenza MIT, manuali in `docs/` sanificati (esempi fittizi); dati reali (`Manuali_operativi/`, `Compila.cmd`, `.7z`, `pdfium.dll`, CSV CAP) NON committati
