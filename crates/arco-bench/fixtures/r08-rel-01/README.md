# Banco di relazioni dalla prosa · R08-REL-01 v1

Il compito è estrarre tutte le asserzioni esplicite del vocabolario di dominio da un passaggio versionato. B0 è il profilo nativo di compatibilità. Gli ingressi dei candidati contengono solo ID del passaggio, dominio, lingua, testo e SHA-256 dei suoi byte UTF-8. Il dizionario esterno iniziale è vuoto. Il banco valuta gli estremi espressi nel passaggio. Per misurare anche il collegamento a entità persistenti servirà una raccolta con identità e alias verificati fra documenti.

## Fonti e campionamento

* **Software.** 150 passaggi, 75 IT e 75 EN, scelti per includere dipendenze, sostituzioni, incompatibilità, correzioni, fallimenti e prosa fuori vocabolario. 142 provengono dal manuale del PHP Documentation Group e dei contributori, 8 dalle note di rilascio del PHP Group. Il manuale è estratto da DocBook, con i tag rimossi e gli spazi normalizzati. Le note conservano le righe originali. Ogni riga del JSON indica fonte, revisione, posizione e licenza. [Manuale PHP e licenza](https://www.php.net/manual/en/copyright.php) · [Creative Commons Attribution 3.0](https://creativecommons.org/licenses/by/3.0/) · [Licenza e attribuzione delle note PHP](LICENSE-PHP-NEWS.txt)
* **Logistica.** 150 passaggi dell'Unione europea, 25 per ognuno di sei atti della Gazzetta ufficiale, tre in italiano e tre in inglese. I temi sono informazione elettronica sul trasporto merci, dogana, trasporto ferroviario di merci e passeggeri, interfaccia unica marittima e autotrasporto internazionale. La selezione include frasi con indizi di condizioni e obblighi e altre frasi degli stessi atti. Ogni testo riporta edizione, articolo, paragrafo HTML e frase. Le etichette descrivono ciò che prescrive quella versione della fonte. Da una prescrizione non si può dedurre che un operatore l'abbia eseguita. [Avviso di riutilizzo EUR-Lex](https://eur-lex.europa.eu/content/legal-notice/legal-notice.html)
* **Stress.** 120 passaggi sintetici scritti in 60 coppie minime. Ogni coppia appartiene allo stesso dominio e alla stessa lingua. I nomi, gli eventi e le condizioni sono costruiti per isolare il fenomeno annotato in `challenge`. Questi risultati hanno un denominatore separato.

Tutti i 300 testi pubblici sono riservati al test. L'annotazione e il riesame sono avvenuti prima di interrogare B0. Gli atti, le pagine del manuale nelle due lingue e le note di rilascio hanno una chiave `family` per escludere traduzioni e riedizioni di queste fonti dallo sviluppo e dalla calibrazione. Un candidato futuro congela modello, dizionario, soglie, fonti e data di addestramento prima della misura. Se i risultati di questo banco guidano modifiche a un candidato, per provarne la generalizzazione occorre un nuovo test cieco. Eventuali esposizioni durante il preaddestramento di un modello esterno vanno dichiarate.

## Giudizio di riferimento

* `A REQUIRES B` significa che B è necessario per A. `A SUPERSEDES B` identifica il sostituto A. `A CONFLICTS_WITH B` è simmetrico. `A FIXED_IN B` identifica problema e versione della correzione. `A FAILED_DUE_TO B` collega un fallimento alla sua causa esplicita.
* `A BLOCKED_BY B` identifica l'attività impedita e il vincolo che la blocca. `A TRIGGERS B` va dall'innesco all'effetto o all'adempimento prescritto. `A CAUSED_BY B` va dall'effetto alla causa. `A RESOLVED_BY B` collega il problema al rimedio attestato. Una sequenza temporale, un obiettivo, la facoltà di intervenire e l'esito ipotizzato richiedono giudizi distinti.
* Ogni asserzione ha due estremi letterali e una citazione presente nel passaggio. La modalità è `affirmed` o `negated`. Il campo `condition` è nullo oppure contiene un qualificatore letterale. Una domanda irrisolta può avere zero asserzioni. Le alternative letterali giudicate equivalenti prima del congelamento sono accettabili. Il punteggio richiede estremi, verso, modalità, condizione, identità della fonte e citazione corretti insieme. Il predicato simmetrico si conta una volta. Si confrontano i nomi con distinzione fra maiuscole e minuscole, spazi esterni rimossi e normalizzazione Unicode NFC. La prova è un intervallo semiaperto in byte UTF-8 del passaggio, escluso il terminatore di riga.
* La prosa è stata annotata per dominio senza le uscite di B0. Per il secondo giudizio si ordinano gli ID per SHA-256 del prefisso pubblicato in `protocol.json` concatenato all'ID. Si prendono i primi sei per ciascuna combinazione dominio/lingua. Il secondo annotatore riceve solo i testi e gli ID. Il file `audit.json` conserva i due giudizi originari, la decisione e l'impronta del testo per ciascuno dei 24 casi.
* `precision = TP / (TP + FP)`, `recall = TP / (TP + FN)`. Un'astensione su un caso positivo produce un FN per asserzione. La precisione è indefinita quando nessuna proposta rientra nel vocabolario. Le uscite native fuori vocabolario sono rendicontate a parte. Una proposta duplicata produce un FP. Il ricampionamento del richiamo è stratificato per dominio con reinserimento di famiglie intere, 2.000 repliche e seme 18031. Un intervallo empirico degenere va letto insieme al numeratore e alla composizione del campione.

## Riproduzione

Dalla radice del checkout, esportare prima i passaggi in cieco. Per la lettura indipendente aprire soltanto il file di ingressi esportato. Contiene ID, dominio, lingua, testo e SHA-256. Dopo avere registrato i giudizi si possono consultare le annotazioni e l’audit.

**Windows PowerShell** (Rust del repository e Python 3):

```powershell
py -3 crates/arco-bench/scripts/r08_relations.py verify
py -3 crates/arco-bench/scripts/r08_relations.py inputs "$env:TEMP/r08-inputs.json"
cargo build --release --locked -p arco-graphd
py -3 crates/arco-bench/scripts/r08_relations.py positive-control target/release/arco-graphd.exe
py -3 crates/arco-bench/scripts/r08_relations.py b0 target/release/arco-graphd.exe "$env:TEMP/r08-b0.json"
```

**macOS e Linux**:

```sh
python3 crates/arco-bench/scripts/r08_relations.py verify
python3 crates/arco-bench/scripts/r08_relations.py inputs /tmp/r08-inputs.json
cargo build --release --locked -p arco-graphd
python3 crates/arco-bench/scripts/r08_relations.py positive-control target/release/arco-graphd
python3 crates/arco-bench/scripts/r08_relations.py b0 target/release/arco-graphd /tmp/r08-b0.json
```

Il comando `positive-control` verifica l’arco MOTIVA e la sua citazione dopo la riapertura di tre vault sintetici. Verifica anche il punteggio atteso riproducendo le annotazioni di riferimento. Per confrontare B0 fra macchine, confrontare `manifest_sha256` e l’intera sezione `quality` con il [JSON della misura originaria](../../../../docs/misure-r08-rel-01-b0.json). Tempi, picco di memoria e impronta del binario dipendono da macchina e build. La RSS è disponibile sui sistemi con `wait4`.

B0 importa ogni passaggio come TXT con chiave opaca e accesso pubblico. Usa un vault Fjall temporaneo in modalità Buffer per ciascun gruppo. Dopo il riavvio legge le relazioni con un lettore pubblico e verifica le citazioni rispetto alle ricevute. La latenza di import include l'avvio e la chiusura del processo CLI. La RSS è il picco del processo importatore. Il comando `verify` controlla impronte, conteggi, citazioni letterali, coppie di stress e campione sottoposto a secondo giudizio.

Il candidato B2 riceve solo l'esportazione `inputs`. Restituisce un oggetto JSON con `pipeline` (versione precisa), `passages` (un record per ID), `sha256` del testo per ogni record e `proposals`. Ogni proposta ha `subject`, `predicate`, `object`, `modality`, `condition` e `evidence_bytes` (due interi). Per un'astensione indicare `proposals: []` e `reason`. La versione della fonte originale è risolvibile dall'ID nel manifest del banco. Esempio di confronto appaiato:

```sh
python3 crates/arco-bench/scripts/r08_relations.py score /tmp/r08-b2.json /tmp/r08-score.json --against /tmp/r08-b0.json
```

Per diagnosticare B2 si confrontano separatamente l'ingresso di solo testo e il controllo con le menzioni corrette fornite. Quest'ultimo misura un limite a valle del riconoscitore. L'approvazione di un arco, le ACL fra lettori, la gestione del ritiro e il costo del worker sul Gate 0 hanno prove dedicate nella [board di sviluppo](../../../../docs/board-sviluppo.html).
