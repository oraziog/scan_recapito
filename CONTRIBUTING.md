# Contribuire a ScanRecapito

Grazie per il tuo interesse! Questo documento raccoglie le linee guida per
contribuire al progetto: build, verifica, stile del codice e processo di
pull request.

## Requisiti

- **Rust** (stable, toolchain recente) e **Cargo**
- **Windows** per la build con icone (i `build.rs` embeddano i `.ico` tramite
  `embed-resource`; su altri sistemi la build dell'icona potrebbe non essere
  disponibile)
- Per eseguire l'applicazione servono `pdfium.dll` e `CAP-CITTA-PROV_ITALIAne.csv`
  (vedi [README](README.md) → Requisiti)

## Struttura del progetto

Workspace Cargo con due crate:

```
├── src/          ← motore CLI scan_recapito (main, scanner, composer, address, ocr, pdf_merge, config, utils)
├── gui/          ← crate scan_recapito_gui (eframe/egui)
├── Ico/          ← icone embeddate negli exe in build (servono i .ico, non i jpg/png sorgente)
└── docs/         ← documentazione pubblica (QUICKSTART, MANUALE_OPERATORE, app.example.json)
```

## Build

**Build di sviluppo** (rapida, profilo configurato per PC con poche risorse):

```bash
cargo build --workspace
```

**Verifica rapida** (senza produrre i binari):

```bash
cargo check --workspace
```

**Build di produzione** (usata per le release):

```bash
cargo build --release --workspace
```

⚠️ Il profilo release usa LTO "fat" e `codegen-units = 1`: richiede ~1.5 GB di
RAM e 10–20 minuti su PC con poche risorse. Usalo solo per la build finale.

I binari prodotti: `target/release/scan_recapito.exe` (motore) e
`target/release/scan_recapito_gui.exe` (GUI).

## Test

Il motore ha una suite di **unit test** nei moduli `src/address.rs`,
`src/config.rs`, `src/scanner.rs`, `src/composer.rs` e `src/utils.rs`:
parsing del CSV di riferimento, validazione CAP e provincia,
`parse_anagrafica_csv`, valutazione italiano/estero, strategie di estrazione
campi, configurazione `app.json` e generazione righe/header CSV. Per
eseguirli (solo motore, rapido):

```bash
cargo test -p scan_recapito
```

I test usano il dizionario `CAP-CITTA-PROV_ITALIAne.csv` committato nel repo.
La GUI (crate `gui/`) non ha ancora test automatici: `cargo test --workspace`
compila comunque anche la GUI, quindi per iterare sul motore usa `-p scan_recapito`.

La CI esegue i test automaticamente a ogni push su `main`, tag e pull request
(job `test` in `.github/workflows/release.yml`).

Prima di aprire una pull request, verifica manualmente:

1. `cargo check --workspace` senza errori
2. `cargo build --release --workspace` senza errori
3. **Smoke test**: in una cartella pulita con `app.json`, `pdfium.dll`,
   `CAP-CITTA-PROV_ITALIAne.csv` e qualche PDF in `input_pdf/`, lancia
   `scan_recapito.exe` e verifica che l'elaborazione parta e produca
   `input_pdf/recapiti_estratti.csv`

## Stile del codice

- **Commenti e messaggi in italiano**: il progetto usa commenti, log e output
  CLI in italiano — mantieni la convenzione
- **Flag CLI in MAIUSCOLO**: i flag della CLI si scrivono con o senza `--`
  (es. `UNICOFILE`, `OCR`) e sono case-sensitive
- Formatta con `rustfmt` prima di committare: `cargo fmt --check`
- Modifiche minime e mirate: meglio un piccolo cambiamento chiaro che una
  riscrittura ampia

## Commit

- Messaggi chiari in italiano, che spieghino il **perché** oltre al cosa
- Un commit per argomento (es. una funzionalità, un fix, un aggiornamento docs)
- Non committare: `dist/`, `*.dll`, `*.7z`, `Compila.cmd`, `Manuali_operativi/`,
  i jpg/png delle icone (vedi `.gitignore`)

## Pull request

1. Crea un **branch** dal `main` con nome descrittivo (es. `fix/rotazione` o `feat/campi-extra`)
2. Committa le modifiche con i criteri sopra
3. **Pusha** il branch sul tuo fork (o sul repo se hai accesso)
4. Apri la **pull request** su https://github.com/oraziog/scan_recapito/compare
5. Nella descrizione della PR indica: cosa cambia, perché, e come è stata
   verificata (build + smoke test)

Se la PR cambia il comportamento osservabile (flag, formato CSV, configurazione),
aggiorna anche [README](README.md) e i manuali in `docs/`.

⚠️ Il branch `main` è **protetto**: i push diretti sono bloccati per chi non è
admin. Le modifiche passano obbligatoriamente da una PR con lo status check CI
`test` verde; per gli amministratori il bypass resta disponibile.

## Release

Le release vengono generate automaticamente da GitHub Actions a ogni tag `v*`
(vedi `.github/workflows/release.yml`): build, smoke test e pubblicazione dello
zip con gli asset. Non serve gestirle a mano.

## Issue e supporto

- Segnala bug e richieste su https://github.com/oraziog/scan_recapito/issues
- Il progetto è distribuito con licenza **MIT** (vedi [LICENSE](LICENSE))
