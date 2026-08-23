# ScanRecapito — Manuale Operatore

**Versione 1.0** | Elaborazione massiva di PDF: estrazione anagrafiche da aree a coordinate, OCR e composizione PDF

---

## Indice

1. [Configurazione iniziale](#configurazione-iniziale)
2. [Calibrazione dell'area di estrazione](#calibrazione-dellarea-di-estrazione)
3. [Avvio dell'elaborazione](#avvio-dellelaborazione)
4. [Output CSV](#output-csv)
5. [Opzioni avanzate](#opzioni-avanzate)
6. [Troubleshooting](#troubleshooting)

---

## Configurazione iniziale

### Requisiti di sistema

- **Windows** con `pdfium.dll` (obbligatoria, nella stessa cartella dell'exe)
- **`CAP-CITTA-PROV_ITALIAne.csv`** — dizionario CAP/città (obbligatorio, nella cartella di lavoro)
- **cpdf** (opzionale: compressione e creazione pagine bianche)
- **Tesseract** (opzionale: OCR con il flag `--OCR`; scaricato automaticamente al primo uso — [portable UB Mannheim](https://digi.bib.uni-mannheim.de/tesseract/tesseract-ocr-w64-setup-5.4.0.20240606.exe))

### Setup cartella

L'applicazione usa la seguente struttura (creata automaticamente all'avvio):

```
.
├── app.json                   ← Configurazione (vedi sotto)
├── input_pdf/                 ← Cartella con i PDF da elaborare
├── output_pdf/                ← Cartella di output (PDF generati)
├── logs/
│   └── elaborazione.log       ← Log dell'elaborazione
├── CAP-CITTA-PROV_ITALIAne.csv  ← Dizionario indirizzi (obbligatorio)
├── pdfium.dll                 ← Libreria PDF (obbligatoria)
├── scan_recapito.exe          ← Motore CLI
└── scan_recapito_gui.exe      ← GUI (calibrazione e avvio)
```

### Configurazione `app.json`

Il file di configurazione è **`app.json`** (nella cartella di lavoro). Deve esistere prima dell'avvio:
- lo crea la **GUI** (`scan_recapito_gui.exe`) al primo salvataggio, oppure
- si copia da `docs/app.example.json`.

Contenuto di default:

```json
{
  "X": 305.0,
  "Y": 576.0,
  "W": 273.0,
  "H": 81.0,
  "Ancora": "FATTURA N.",
  "Multidocumento": true,
  "CercaBollettino": true,
  "StringaBollettino": "PAGAMENTO",
  "cartella_input_pdf": "./input_pdf",
  "cartella_output_pdf": "./output_pdf",
  "percorso_file_log": "./logs/elaborazione.log",
  "stringa_bollettino": "PAGAMENTO",
  "CampiAggiuntivi": []
}
```

---

## Calibrazione dell'area di estrazione

### Concetto

L'area di estrazione è la **zona del PDF** da cui leggere il testo per individuare le anagrafiche (nomi, indirizzi). È definita da quattro parametri in **punti PDF** (1 pt = 1/72 pollice), con origine **basso-sinistra** della pagina:

- **X**: distanza dal bordo sinistro
- **Y**: distanza dal bordo inferiore
- **W**: larghezza dell'area
- **H**: altezza dell'area

### Con la GUI (consigliato)

1. Avvia `scan_recapito_gui.exe`
2. Tab **Disegna Area** → **Carica File PDF**
3. Seleziona l'area con il rettangolo (8 maniglie per il ridimensionamento)
4. Le coordinate X/Y/W/H vengono salvate automaticamente in `app.json`
5. Tab **Controllo Avvio** → **Avvia Elaborazione Documentale**

### Manualmente

Modifica i valori in `app.json`:

| Parametro | Descrizione |
|-----------|-------------|
| `X` | Distanza dal bordo sinistro del PDF (pt) |
| `Y` | Distanza dal bordo inferiore del PDF (pt) |
| `W` | Larghezza dell'area (pt) |
| `H` | Altezza dell'area (pt) |

### Ancora testuale

Il parametro **`Ancora`** è la stringa che identifica la **riga di inizio** di ogni anagrafica:

```json
"Ancora": "FATTURA N."
```

Modifica questo valore se la struttura del tuo PDF è diversa. Ad esempio:

```json
"Ancora": "Egregio Sig."
"Ancora": "Destinatario:"
```

### Multidocumento

Se un singolo PDF contiene **più documenti/lettere** con anagrafiche diverse:

```json
"Multidocumento": true
```

L'applicazione cerca **tutte le occorrenze** dell'ancora nel PDF. Se `false`, estrae solo la prima.

---

## Avvio dell'elaborazione

### Procedura standard

1. **Copia i file PDF** nella cartella `input_pdf/`
2. **Esegui l'applicazione** dalla cartella di lavoro:
   ```bash
   scan_recapito.exe
   ```
3. **Attendi il completamento** (scansione → estrazione → composizione)
4. **Controlla i risultati** in `output_pdf/`

### Opzioni a riga di comando

I flag si possono scrivere con o senza `--` (es. `--UNICOFILE` = `UNICOFILE`). Il nome dei flag è **case-sensitive**.

| Flag | Effetto |
|------|---------|
| `--UNICOFILE` | Merge di tutti i PDF in un unico file |
| `--FIXBIANCA` | Inserimento pagine bianche per il fronte-retro |
| `--ROTAZIONE` | Rotazione condizionale Landscape → Portrait |
| `--COMPRESSIONE` | Compressione finale (richiede `cpdf`) |
| `--ESTERO` | Gestione indirizzi esteri (colonna `Estero` nel CSV) |
| `--OCR` | OCR delle pagine scansionate (richiede Tesseract) |
| `--SILENT` | Output minimo a schermo |
| `--test-lopdf-merge f1 f2 out` | Test di merge (solo sviluppo) |
| `--help` / `-h` | Aiuto |

**Esempi:**

```bash
# Elabora con OCR e compressione
scan_recapito.exe --OCR --COMPRESSIONE

# Unico file senza output console
scan_recapito.exe --UNICOFILE --SILENT

# Con rotazione e indirizzi esteri
scan_recapito.exe --ROTAZIONE --ESTERO

# Tutto insieme
scan_recapito.exe --UNICOFILE --FIXBIANCA --ROTAZIONE --COMPRESSIONE --ESTERO --OCR
```

---

## Output CSV

### Formato e contenuto

Il CSV generato ha **una riga per ogni anagrafica** estratta. Separatore: `;` (punto e virgola), encoding **UTF-8 con BOM** (apre correttamente in Excel).

**File**: `input_pdf/recapiti_estratti.csv` (viene rigenerato a ogni sessione).

**Colonne standard:**

```csv
nome_file;Destinatario;Indirizzo;Cap-Loc-Prv;CAP_E;LOCALITA_E;PROV_E;Da_Pag;A_Pag;TotPag;Bollettino
```

| Colonna | Significato |
|---------|-------------|
| `nome_file` | Nome del PDF originale |
| `Destinatario` | Testo estratto dall'area di estrazione |
| `Indirizzo` | Indirizzo estratto automaticamente |
| `Cap-Loc-Prv` | CAP, località e provincia (da dizionario) |
| `CAP_E` / `LOCALITA_E` / `PROV_E` | Dati esteri (se riconosciuti) |
| `Da_Pag` / `A_Pag` / `TotPag` | Pagine di inizio/fine e totale per anagrafica |
| `Bollettino` | Pagine contenenti bollettini (es: `B3B,B5B`) |

Con il flag `--ESTERO` compare anche la colonna `Estero`.

### Esempio output

```csv
nome_file;Destinatario;Indirizzo;Cap-Loc-Prv;CAP_E;LOCALITA_E;PROV_E;Da_Pag;A_Pag;TotPag;Bollettino
lettera_001.pdf;ROSSI MARIO;VIA ROMA 100;00010 ROMA RM;;;1;1;1;B1B
lettera_001.pdf;BIANCHI GIULIA;CORSO MILANO 45;20121 MILANO MI;;;2;3;2;B2B,B3B
lettera_002.pdf;VERDI LUCA;PIAZZA DUOMO 78;50100 FIRENZE FI;;;1;2;2;
```

### Colonne aggiuntive

Se nella configurazione attivi **campi aggiuntivi**, il CSV includerà colonne extra:

```json
"CampiAggiuntivi": [
  {
    "NomeCampo": "NumeroDocumento",
    "Attivo": true,
    "Strategia": "ancorastessariga",
    "AncoraOPattern": "Documento n.",
    "LineOffset": 0
  },
  {
    "NomeCampo": "ImportoTotale",
    "Attivo": false,
    "Strategia": "ancorarigasuccessiva",
    "AncoraOPattern": "Importo",
    "LineOffset": 1
  }
]
```

#### Strategie di estrazione campi:

1. **`ancorastessariga` (0)**: estrae il testo **dopo** l'ancora sulla stessa riga
   - Ancora: `"Documento n."` → estrae: `2024-001`

2. **`ancorarigasuccessiva` (1)**: estrae il testo su una riga successiva
   - Ancora: `"Importo"`, `LineOffset: 1` → salta 1 riga, estrae il valore

3. **`regexglobale` (2)**: applica una regex personalizzata al testo intero
   - Ancora: `"(?P<val>€ [\d,]+)"` → estrae solo il valore in euro

---

## Opzioni avanzate

### Ricerca bollettino

Se i PDF contengono **bollettini di pagamento**, l'applicazione può rilevarli:

```json
"CercaBollettino": true,
"StringaBollettino": "PAGAMENTO"
```

L'output CSV segna le pagine che contengono la stringa cercata nella colonna **`Bollettino`** (formato `B{n}B`, es. `B3B`).

### Percorsi personalizzati

```json
"cartella_input_pdf": "C:/dati/lettere_2024",
"cartella_output_pdf": "D:/elaborazioni/risultati",
"percorso_file_log": "C:/log/app.log"
```

### GUI (scan_recapito_gui)

La GUI è il calibratore grafico del progetto:

- **Disegna Area**: carica un PDF, disegna/ridimensiona il rettangolo di estrazione (8 maniglie), salva X/Y/W/H in `app.json`
- **Impostazioni & Percorsi**: ancora, multidocumento, bollettino, cartelle
- **Campi Dinamici**: gestione dei campi aggiuntivi
- **Controllo Avvio**: selezione flag, anteprima comando, generazione batch `.cmd`, avvio/interruzione della pipeline, log a schermo

La GUI rileva `scan_recapito.exe` nella sua stessa cartella e lo lancia con i flag selezionati.

---

## Troubleshooting

### Errore: "pdfium.dll non presente"

**Causa**: libreria PDF mancante.

**Soluzione**:
- Copia `pdfium.dll` nella stessa cartella di `scan_recapito.exe` (è inclusa nella release)

### Errore: "CAP-CITTA-PROV_ITALIAne.csv non trovato"

**Causa**: manca il dizionario degli indirizzi italiani.

**Soluzione**:
- Verifica che il file sia nella cartella di lavoro (è incluso nella release)

### Errore: "FILE DI CONFIGURAZIONE MANCANTE"

**Causa**: manca `app.json` nella cartella di lavoro.

**Soluzione**:
- Crea `app.json` dalla GUI (salva le impostazioni) oppure copia `docs/app.example.json` → `app.json`

### Nessuna anagrafica estratta

**Cause possibili**:
1. **Parametri X, Y, W, H errati** → ricalibrare con la GUI o manualmente
2. **Ancora testuale non corretta** → controllare il PDF e aggiornare il valore
3. **PDF scansionato** → attivare OCR con `--OCR`
4. **Testo corrotto o in immagine** → nessuna soluzione (PDF non text-based)

**Azione**:
```bash
scan_recapito.exe --OCR
```

Controlla il log in `logs/elaborazione.log` per messaggi di errore dettagliati.

### Caratteri speciali o accentati illeggibili

**Causa**: encoding CSV non corretto.

**Soluzione**:
- Il CSV è UTF-8 con BOM: in Excel si apre direttamente; con altri editor seleziona UTF-8

### OCR lento

**Causa**: Tesseract elabora pagine intere.

**Soluzione**:
- Attiva `--OCR` solo se necessario
- Riduci il numero di pagine o la risoluzione PDF
- Usa PDF già text-based quando possibile

### Out of memory o crash

**Causa**: PDF molto grandi o troppe anagrafiche.

**Soluzione**:
- Dividi l'input in più batch
- Riduci il flag `Multidocumento` a `false`
- Aumenta la memoria disponibile

---

## Log e debug

### File log

Ogni elaborazione genera un log in:

```
logs/elaborazione.log
```

**Contenuti tipici**:

```
[2024-01-15 10:23:45] AVVIO SESSIONE == FILE NAME TIPO: lettera_001.pdf
[2024-01-15 10:23:45] Documenti rilevati: 15
[2024-01-15 10:23:46] SCANSIONE COMPLETATA: 15 record estratti, 0 file falliti
[2024-01-15 10:23:47] SESSIONE COMPLETATA: tempo totale 1.23 secondi
```

### Modalità silent

Per test automatici, usa il flag `--SILENT`:

```bash
scan_recapito.exe --SILENT
```

Nessun output a schermo; controlla il log per lo stato.

---

## FAQ

**D: Posso usare cartelle con spazi nel percorso?**
R: Sì, la configurazione supporta percorsi con spazi. Usa path assoluti o relativi ben formati.

**D: Quanti PDF posso elaborare contemporaneamente?**
R: Non c'è limite, ma dipende dalla memoria disponibile. Per batch molto grandi, dividi l'input.

**D: I file originali vengono modificati?**
R: No, i PDF di input rimangono intatti. Gli output sono sempre in `output_pdf/` e il CSV in `input_pdf/recapiti_estratti.csv`.

**D: Posso esportare in formato diverso da CSV?**
R: Attualmente solo CSV. Puoi convertirlo con Excel, Google Sheets o strumenti di conversione.

**D: Come configuro l'OCR per lingue diverse dall'italiano?**
R: Tesseract supporta molte lingue. Il motore OCR è configurabile in `src/ocr.rs`; apri una issue se ti serve una lingua specifica.

---

**Versione manuale**: 1.0
**Contatti/Support**: [Issues su GitHub](https://github.com/oraziog/scan_recapito/issues)
