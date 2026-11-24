# Arco Graph · Prova RFID con provenienza

**Gate 0 in revisione.** La prova usa un documento già importato nel vault Fjall locale autorizzato. Il ramo `rfid-evidence-pilot` (ID 2) deriva dal ramo del corpus (ID 1). Il ramo di prova vede 177 nodi, di cui 172 ereditati e 5 generati dalla prova. Il nodo `Orologio RFID` ha UID 173.

## Risultato della query

La fonte è `ESP32_RFID_Clock_System_Complete_Documentation.md`, UID 159. Le citazioni puntano alla vista del documento nel ramo 2 alla revisione 174. Gli archi sono visibili a partire dalla revisione 175.

| Sorgente | Predicato | Destinazione | Righe |
|---|---|---|---:|
| Orologio RFID | `usa` | ESP32 DevKit | 24 |
| ESP32 DevKit | `pilota_via_i2c` | OLED SH1106 | 92–93 |
| ESP32 DevKit | `comunica_via_spi` | MFRC522 | 99–101 |
| ESP32 DevKit | `pilota_via_gpio` | KY-012 | 104 |

La query parte dal progetto, attraversa gli archi e risolve le citazioni dal vault. Il risultato è vuoto quando si cerca il progetto nel ramo del corpus. Il ramo di prova richiede il contesto riservato del corpus.

## Tempi misurati

Build release in Buffer su Apple M2 Pro e SSD locale. Ogni esecuzione riapre il vault prima di misurare 100 query. Il tempo della query comprende snapshot, attraversamento, lettura delle etichette e risoluzione delle citazioni. Il tempo di formattazione dell’output è fuori dalla misura.

| Operazione | Primo import | Ripetizione |
|---|---:|---:|
| Lettura del Markdown dal vault | 0,728 ms | 0,131 ms |
| Estrazione e preparazione | 0,045 ms | 0,017 ms |
| Scrittura del batch o recupero ricevuta | 0,332 ms | 0,015 ms |
| Flush persistente del primo import | 367,464 ms | — |
| Query p50 | 0,612 ms | 0,619 ms |
| Query p95 | 1,168 ms | 0,899 ms |
| Query p99 | 1,562 ms | 1,118 ms |

Il comando di sola interrogazione ha impiegato 11,1 ms di mediana su sette avvii del processo, inclusi apertura del vault e output. Tutti gli avvii hanno restituito le stesse quattro relazioni.

Sono misure della prova documentale da 177 nodi. Il confronto prestazionale a scala piena è nel [report del Gate 0](risultati-ottimizzazione-gate-0.md).

## Correttezza e perimetro

Superati 19 test release e Clippy con warning trattati come errori.

- Il batch pubblica nello stesso commit nodi, archi, citazioni e ricevuta. Ripetere lo stesso input sullo stesso ramo restituisce la ricevuta esistente. Nella prova reale UID, conteggi, relazioni e revisione coincidono dopo la riapertura.
- I test verificano ripetizioni concorrenti, intervalli di righe invalidi, letture da revisioni storiche e fork dopo cancellazione dell’arco nel padre. Il merge verifica l’accesso alla vista storica citata anche quando gli endpoint sono pubblici. Il test del lettore ristretto confronta risultati, conteggi impliciti nelle bitmap e revisione prima e dopo il tentativo di promozione.
- L’estrattore usa regole specifiche per lo schema Markdown RFID. I campi della citazione sono memorizzati in `EdgeMeta.attrs_json` con formato versionato. La gestione di archi citati richiede una build che applichi i relativi controlli durante il merge. Revisioni citate e ricevute rientrano in `FullHistory` nel Gate 0.
- L’identità della ricevuta riguarda il batch esatto sul ramo. L’aggiornamento incrementale di un documento modificato e la risoluzione di identità tra documenti sono casi successivi.

## Riproduzione

Per leggere la prova già eseguita nel ramo 2 e ripetere la verifica di idempotenza, indicare il percorso del vault locale autorizzato.

```sh
cargo test --locked --workspace --release
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo run --locked --release -p arco-bench -- --rfid-query "$arco_rfid_vault" 2 173
cargo run --locked --release -p arco-bench -- --rfid-graph "$arco_rfid_vault" 2 159
```

Il parametro opzionale `--fork` crea un nuovo ramo dal ramo indicato. Per ripetere lo stesso import si usa l’ID del ramo già creato.
