# Correzioni dopo la revisione di R04 e R05

Il checkpoint `4b44941` registra il candidato esaminato da Copilot. Sul candidato successivo passano 59 test del workspace in release, il controllo di formato e Clippy con gli avvisi trattati come errori. R04 e R05 sono pronte per la revisione successiva. Il Gate 0 resta aperto. [Prima revisione](collaudo-r05-r04.md) · [Board](board-sviluppo.html) · [Misure complete](misure-correzioni-r04-r05-gate0.json)

## Cosa può verificare un lettore

- **Memoria di un tentativo.** Il problema è pubblico su `main` alla revisione 1. Uno scrittore apre un ramo riservato, registra l’ipotesi e scarta il ramo. Dopo la riapertura, il titolare ottiene premessa ed esito dalla guardia corrente sul problema. Su `main` alla revisione dell’ipotesi vede `Active` anche se il padre è rimasto fermo. Lo stesso numero di revisione dà al lettore escluso la stessa risposta prima e dopo le scritture private. Le normali letture storiche restano legate al ramo e alla ritenzione. [Prova di servizio](../crates/arco-graphd/tests/transports.rs)
- **Contratto MCP.** Il catalogo descrive gli argomenti per ciascun metodo e le varianti di `branch_control`. I test controllano anche che `graph_get_node` non proponga `subject` e che la guardia non proponga `limit`. [Catalogo](../crates/arco-graphd/src/transport.rs)
- **Predicati e vault esistenti.** `Alimenta  Ora` identifica lo stesso predicato in un’asserzione documentale e in un arco nativo. Maiuscole e spazi distinguono i nomi. Le forme Unicode canonicamente equivalenti coincidono. All’apertura, il motore riporta in NFC i nomi dell’indice precedente. La grafia che il vecchio writer aveva già perso resta irrecuperabile dai soli indici. Il reimport esplicito della fonte registra la grafia fornita in una nuova revisione. Il secondo invio identico è idempotente. Il test copre anche il carattere composto `ǰ`, il fork e le revisioni precedenti. Nella prova sul binario reale del checkpoint il documento è alla revisione 1, l’arco nativo alla 2 e la correzione alla 4. Dopo la riapertura il fork conserva la grafia storica. [Migrazione e test](../crates/arco-core/src/projection.rs)
- **Due fonti con permessi diversi.** Una guida pubblica e una scheda riservata citano gli stessi due UID. Il titolare conferma gli UID all’import della scheda con `entity_refs`. Nel ramo riservato vede un arco con due citazioni. Il lettore pubblico vede lo stesso arco con una citazione su `main`. Il ritiro della scheda lascia la fonte pubblica e la revisione precedente conserva entrambe. Una nuova versione ordinaria della stessa scheda mantiene la conferma. Un omonimo privo di conferma resta distinto. La correzione funziona anche reimportando una scheda già scritta dal vecchio motore. [Uso dei riferimenti](uso-arco-graphd.md) · [Prova a due lettori](../crates/arco-graphd/tests/transports.rs)
- **Portabilità.** Il formato snapshot v2 ricrea le entità alla classificazione del documento. L’esportazione rifiuta i nuovi riferimenti tra classificazioni diverse. L’importazione di un pacchetto v2 che li contiene si ferma prima di creare il ramo. Il trasferimento completo di queste identità rimane in R07. [Test di portabilità](../crates/arco-doc/tests/pipeline.rs)

## Costi del servizio

Quattro esecuzioni MCP stdio in ordine checkpoint, corretto, corretto, checkpoint sullo stesso Mac M2 Pro, con vault Fjall sintetici nuovi in Buffer. Ogni cella contiene i due p95 di 200 richieste per esecuzione, in millisecondi. Ogni sostituzione scrive una nuova versione della stessa chiave, con contenuto e posizione della citazione distinti. Le letture controllano UID, chiave, ramo, revisione e posizione della fonte. [Script ripetibile](../crates/arco-bench/scripts/review_corrections.py)

| Operazione | Checkpoint A1 / A2 | Corretto B1 / B2 |
|---|---:|---:|
| Guardia corrente | 0,0399 / 0,0261 | 0,0252 / 0,0415 |
| Guardia storica su padre fermo | richiesta rifiutata | 0,0282 / 0,0442 |
| Sostituzione ordinaria del documento | 0,2159 / 0,1865 | 0,2235 / 0,1772 |
| Sostituzione con due UID confermati | campo assente | 0,1462 / 0,1786 |
| Lettura dell’arco con due citazioni, titolare sul figlio | operazione assente | 0,0826 / 0,0929 |
| Lettura con una citazione, lettore escluso su main dopo la conferma | scenario assente | 0,0605 / 0,0690 |

Con due UID confermati il picco RSS del processo di scrittura è 7,02 / 7,08 MiB e quello del processo di lettura autorizzato 6,34 / 6,41 MiB. Il carico usa una sola tripla sostituita 200 volte. Nella prova separata su 5.000 documenti e 25.000 asserzioni, la traversata documentale di quattro salti impiega 0,0822 ms al p95 a caldo. L’import di un documento con cinque relazioni impiega 0,2264 ms al p95. I picchi RSS del processo di caricamento e del processo di interrogazione del grafo sono rispettivamente 86,27 e 85,52 MiB.

## Gate 0 sotto scrittura concorrente

Il profilo originario parte da 1 milione di nodi e 5 milioni di archi, in Buffer, con 8 lettori e 2 scrittori. Nella replica finale di questo profilo i p95 sono 23,573 ms per il batch da 10.000 archi, 0,386 ms per la traversata di quattro salti, 0,401 ms per l’intersezione, 0,018 ms per il fork e 0,016 ms per lo scarto. Ci sono 16 scarti e 8 intersezioni. Il merge seriale di un delta è durato 5,844 s. Il picco RSS dell’intera esecuzione è 2.223,03 MiB, con 76,06 MiB a riposo all’apertura.

Il nuovo profilo riparte dallo stesso dataset e seed in un vault separato. Un solo scrittore invia batch continui da 10.000 archi, l’altro invia 256 sequenze di scrittura di un originale, fork e scarto, con arrivi sfalsati. Gli otto lettori interrogano in continuazione gli stessi tre predicati e confrontano ogni risultato con la bitmap iniziale. Il benchmark verifica lo stato finale di ciascuno dei 256 rami. Il cronometro del lock copre l’acquisizione del mutex prima dello snapshot, quello del commit misura la sola chiamata a Fjall. Il tempo totale comprende anche il lavoro tra queste fasi. La durata del profilo e il numero di batch dipendono dal tempo necessario a completare i 256 scarti. [Carico](../crates/arco-bench/src/graph/lifecycle.rs) · [Misurazione del motore](../crates/arco-core/src/merge.rs)

| Misura | Diagnostica intermedia | Finale 1 | Finale 2 |
|---|---:|---:|---:|
| Batch da 10.000, p95 ms | 517,361 | 567,879 | 574,387 |
| Intersezione, p95 ms | 0,543 | 0,454 | 0,453 |
| Fork, p95 ms | 128,425 | 57,992 | 877,670 |
| Scarto, p95 ms | 152,866 | 1.181,386 | 312,055 |
| Scrittura originale, p95 ms | 0,237 | 0,332 | 0,672 |
| Scarti ≥ 1 ms su 256 | 114 | 256 | 256 |
| Acquisizioni del coordinatore ≥ 1 ms su 256 | 113 | 256 | 256 |
| Commit ≥ 1 ms su 256 | 7 | 13 | 9 |
| Batch completati | 238 | 515 | 516 |
| Intersezioni controllate | 280210 | 735151 | 728274 |
| Picco RSS intero processo, MiB | 952,22 | 1.028,81 | 1.097,70 |

Le ultime due colonne provengono dallo stesso eseguibile. Nella prima replica finale lo scarto numero 167 determina il p95. Dei suoi 1.181,386 ms totali, 1.173,286 ms sono trascorsi prima di acquisire il coordinatore e 8,051 ms nel commit. Nella seconda replica lo scarto numero 24 ha richiesto 312,055 ms, di cui 307,246 ms per acquisire il coordinatore e 4,781 ms per il commit. I percentili delle singole fasi, riportati nel JSON, possono appartenere a chiamate diverse. Il primo esperimento diagnostico ha usato una build intermedia, identificata separatamente.

**Decisione.** Il Gate 0 resta aperto. Con batch continui occorre intervenire sul coordinatore di scrittura. Il prossimo intervento deve limitare l’attesa delle operazioni brevi e preservare la validazione sulla base corrente e il commit atomico cross-keyspace. Il criterio di chiusura richiede la ripetizione del profilo originario e di quello supplementare, insieme alle prove di aggiornamento concorrente, recupero dopo arresto, revisioni e ACL. Il singolo scarto storico di 8,706 ms era cronometrato soltanto a livello di chiamata.

Il [confronto successivo del coordinatore](risultati-coordinatore-scritture.md) riprende queste due repliche come riferimento.

## Riproduzione

Usare Rust 1.90, il Cargo.lock del checkout e Python 3. Gli eseguibili per il confronto vanno compilati in release dal checkpoint e dal candidato corretto. La suite del workspace usa porte HTTP/TLS di loopback. Il microbenchmark usa processi MCP stdio e directory temporanee.

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --release --workspace
cargo build --locked --release --workspace
python3 -B crates/arco-bench/scripts/review_corrections.py target/review-candidate/arco-graphd --expect checkpoint --samples 200
python3 -B crates/arco-bench/scripts/review_corrections.py target/release/arco-graphd --expect revised --samples 200
target/release/arco-bench --graph-buffer 1000000 5000000
target/release/arco-bench --graph-lifecycle 1000000 5000000
```

Per replicare l’ordine ABBA si ripete la coppia di prove MCP in ordine inverso. Il benchmark scrive i percentili aggregati su stdout e una riga per ciascun `discard` su stderr. Su macOS, `/usr/bin/time -l` misura anche il picco RSS dell’intero processo. Il comando usa vault diversi per le due modalità e riparte dallo stesso seed.
