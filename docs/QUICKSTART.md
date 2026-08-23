# ScanRecapito — Quick Start

**2 minuti per iniziare**

---

## Passo 1: Setup cartella di lavoro

Crea una cartella di lavoro e copia al suo interno:

- `scan_recapito.exe` (motore)
- `scan_recapito_gui.exe` (GUI, opzionale ma consigliata)
- `pdfium.dll` (obbligatoria)
- `CAP-CITTA-PROV_ITALIAne.csv` (dizionario CAP/città, obbligatorio)
- `app.json` (configurazione — vedi Passo 2)

Struttura consigliata:

```
lavoro/
├── scan_recapito.exe
├── scan_recapito_gui.exe
├── pdfium.dll
├── CAP-CITTA-PROV_ITALIAne.csv
├── app.json
├── input_pdf/          ← PDF da elaborare
├── output_pdf/         ← PDF generati
└── logs/               ← log di sessione
```

## Passo 2: Configurazione

**Opzione A — con la GUI (consigliata):**

1. Avvia `scan_recapito_gui.exe`
2. Tab **Impostazioni & Percorsi**: imposta `Ancora`, `Multidocumento`, `CercaBollettino` e le cartelle
3. Tab **Disegna Area**: carica un PDF di esempio e disegna il rettangolo sull'area dove inizia ogni anagrafica
4. Clicca **Salva** → la GUI crea/aggiorna `app.json` nella sua cartella

**Opzione B — manuale:**

Copia il file di esempio:

```bash
copy docs\app.example.json app.json
```

e modifica i valori secondo il tuo PDF (vedi `MANUALE_OPERATORE.md`).

## Passo 3: Elaborazione

1. Copia i tuoi PDF in `input_pdf/`
2. Esegui dalla cartella di lavoro:

```bash
scan_recapito.exe
```

oppure con le opzioni:

```bash
scan_recapito.exe --UNICOFILE --FIXBIANCA --ROTAZIONE --COMPRESSIONE
```

> I flag si possono scrivere con o senza `--` (es. `UNICOFILE` equivale a `--UNICOFILE`).

## Passo 4: Risultati

- **PDF elaborati**: `output_pdf/`
- **CSV di tracciatura**: `input_pdf/recapiti_estratti.csv` (UTF-8 con BOM, separatore `;`)
- **Log**: `logs/elaborazione.log`

Apri il CSV in Excel, Google Sheets o editor di testo.

---

## OCR per PDF scansionati

Se i PDF sono immagini (scansionati), attiva l'OCR (richiede [Tesseract](https://digi.bib.uni-mannheim.de/tesseract/tesseract-ocr-w64-setup-5.4.0.20240606.exe), scaricato al primo uso):

```bash
scan_recapito.exe --OCR
```

---

Vedi [MANUALE_OPERATORE.md](MANUALE_OPERATORE.md) per la documentazione completa.
