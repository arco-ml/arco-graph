# B06 · Fork e scarto durante batch con destinazioni sparse

## Risultati a scala piena

Con destinazioni sparse il p95 del fork e dello scarto scende sotto 1 ms in due repliche per ciascuna delle due distribuzioni. Le misure usano lo stesso carico prima e dopo per ogni colonna.

| Misura | 20 pagine · prima | 20 pagine · dopo 1 / 2 | 977 pagine · prima | 977 pagine · dopo 1 / 2 |
|---|---:|---:|---:|---:|
| Fork · p95 ms | 2.185,502 | 0,384 / 0,314 | 389,450 | 0,372 / 0,606 |
| Scarto · p95 ms | 2.171,586 | 0,253 / 0,259 | 398,121 | 0,433 / 0,338 |
| Attesa del coordinatore nello scarto · p95 ms | 2.171,480 | 0,199 / 0,187 | 398,092 | 0,351 / 0,296 |
| Commit dello scarto · p95 ms | 0,093 | 0,066 / 0,058 | 0,091 | 0,064 / 0,061 |
| Batch da 10.000 · p95 ms | 2.179,727 | 1,340 / 1,271 | 392,879 | 1,419 / 1,503 |
| Scrittura di un originale · p95 ms | 225,385 | 0,655 / 0,367 | 250,073 | 0,779 / 0,394 |
| Intersezione di tre predicati · p95 ms | 0,437 | 0,428 / 0,444 | 0,442 | 0,481 / 0,455 |
| Lettura inversa dopo il carico · p95 ms | 0,191 | 0,254 / 0,244 | 0,190 | 0,626 / 0,612 |
| Scarti ≥ 1 ms su 256 | 255 | 0 / 0 | 254 | 2 / 2 |
| Scarti sovrapposti al bulk su 256 | 255 | 216 / 218 | 256 | 212 / 214 |
| Batch completati | 540 | 1.016 / 1.007 | 534 | 939 / 922 |
| Secondi fino all’ultimo scarto | 222,072 | 0,777 / 0,760 | 111,678 | 0,792 / 0,780 |
| Picco RSS processo, MiB | 1.269,30 | 965,27 / 956,36 | 886,08 | 976,31 / 1.003,30 |
| RSS a riposo, MiB | 75,67 | 76,53 / 76,56 | 75,66 | 76,81 / 76,55 |

Nelle quattro repliche finali 4 scarti su 1.024 hanno raggiunto o superato 1 ms. Il profilo con insiemi diversi per sorgente aumenta il picco di memoria rispetto al riferimento e completa più batch prima dell’ultimo scarto.

Per i gruppi distribuiti il p95 della fase che prepara le posting list è passato da 381,077 ms a 0,065 / 0,067 ms. Questo tempo comprende la preparazione degli indici sotto il coordinatore. Il commit del batch è passato da 14,497 ms a 0,145 / 0,158 ms. I percentili delle due fasi possono riferirsi a chiamate diverse.

Nel controllo ridotto su 30.000 nodi, 75.000 archi iniziali e 64 cicli con UID dispari, il p95 del fork è passato da 415,481 a 0,029 ms e quello dello scarto da 371,690 a 0,099 ms.

Nel controllo consecutivo a scala piena il p95 è 0,873 ms per il fork e 0,636 ms per lo scarto. Nel profilo Gate 0 originario i p95 sono 1,895 ms per il batch, 0,507 ms per l’attraversamento a quattro salti e 0,347 ms per l’intersezione. Il p95 di fork e scarto è rispettivamente 0,807 e 0,040 ms.

## Come leggere le prove

Il confronto del 2–3 dicembre 2026 parte dal commit `b0c5a9b`. Il benchmark aggiunge due profili al carico con scrittore continuo. Per la baseline abbiamo compilato il motore del checkpoint con gli stessi sorgenti di misura del candidato. I processi usano vault Fjall sintetici separati e il medesimo seed `0xa4c00001`, su un Mac M2 Pro con 16 GiB, Rust 1.90 e Fjall 3.1.13. [Carico ripetibile](../crates/arco-bench/src/graph/lifecycle.rs) · [Dati e impronte degli eseguibili](misure-fanout-sparsi.json)

- **Dispari.** Ogni sorgente scrive 10.000 archi verso gli UID dispari da 1 a 19.999. Le destinazioni occupano 20 pagine logiche da 1.024 UID. È la stessa geometria che aveva portato il p95 dello scarto a 360,308 ms nella prova ridotta precedente. [Confronto storico](risultati-coordinatore-scritture.md#batch-con-destinazioni-non-contigue)
- **Distribuiti.** Il benchmark divide gli UID pubblici in 10.000 fasce disgiunte. Ogni sorgente sceglie in ciascuna fascia un UID deterministico che dipende dalla sorgente stessa. A scala piena i destinatari coprono 977 pagine. Questo carico misura il costo di registrare insiemi distinti.
- **Concorrenza.** La modalità è `Buffer`. Otto lettori confrontano l’intersezione di tre predicati con il risultato atteso. Uno scrittore invia batch senza pausa e l’altro registra un originale, apre un ramo e lo scarta. Dopo la finestra cronometrata, il benchmark verifica tutti i 10.000 destinatari di ogni sorgente e confronta le liste inverse di UID campionati con le sorgenti attese, comprese le esclusioni.
- **Ambiente della misura.** I profili a scala piena sono eseguiti in sequenza sulla macchina di sviluppo. Durante la raccolta del riferimento sono state eseguite anche brevi verifiche di sviluppo, fra cui una prova ridotta durante il caricamento del dataset. Le repliche finali sono partite dopo la suite release.
- **Campionamento.** Ogni replica a scala piena parte da 1 milione di nodi e 5 milioni di archi e comprende 256 cicli. La fine del lavoro sui rami determina la durata della prova e il numero di batch completati. Il p95 è il percentile per rango nell’esecuzione. Il picco RSS include il caricamento e i controlli finali.

Il primo candidato con indice sparso manteneva il calcolo della visibilità nella sezione serializzata. Le due repliche distribuite rispettavano la soglia. Con gli UID dispari, nella seconda replica il fork raggiungeva 1,187 ms e lo scarto 1,243 ms al p95. L’attesa del coordinatore aveva un p95 di 1,032 ms. Il JSON conserva le misure di quel candidato, distinte da quelle del binario consegnato.

## Cosa scrive il motore

Per il primo gruppo di almeno 128 destinazioni distinte già presenti nel vault, con una sola sorgente, un predicato e proprietà predefinite, il motore costruisce l’insieme esatto dei destinatari prima di richiedere il turno di scrittura. Accetta anche input fuori ordine e duplicati. Prima del turno prepara anche la prima modifica della lista in avanti e verifica su uno snapshot la visibilità della sorgente e di ogni destinatario. Conserva un esito positivo insieme all’identità e alla revisione del ramo e degli antenati letti. Sotto il coordinatore verifica che il ramo sia attivo e che manchi uno storico precedente per quella sorgente e quel predicato. Riutilizza la verifica dei permessi solo se l’intera sequenza di rami e revisioni corrisponde allo snapshot corrente. In ogni altro caso ricalcola l’appartenenza di tutti gli endpoint prima di pubblicare. Un UID mancante fra due destinazioni valide può rimanere un buco nella sequenza. Un UID mancante o fuori dai permessi **incluso** nel batch fa fallire l’intera scrittura.

Il formato esistente continua a rappresentare gli intervalli consecutivi. Per i gruppi sparsi, una bitmap identifica i destinatari. Il suo BLAKE3 consente a più sorgenti dello stesso ramo e predicato di condividere la rappresentazione. L’indice inverso divide gli UID in regioni da 65.536 valori e usa al massimo 32 partizioni per gruppo. Oltre le 32 regioni registra gli UID completi nella partizione scelta, così la verifica distingue destinazioni lontane anche quando finiscono nello stesso contenitore. Per ogni sorgente salva la revisione di nascita. Lista in avanti, indice inverso, proprietà, revisione e testata del ramo diventano visibili nello stesso commit. [Formato e scrittura](../crates/arco-core/src/compact_fanout.rs) · [Indice sparso](../crates/arco-core/src/compact_fanout/sparse.rs)

Le modifiche successive a una serie esistente e i batch con proprietà personalizzate o citazioni continuano a usare record puntuali. Una rimozione successiva prevale sui dati del primo gruppo nelle revisioni in cui è visibile. La ritenzione preserva la base immutabile che serve a ricostruire gli archi.

**Compatibilità.** Il candidato legge le serie puntuali e i gruppi consecutivi scritti da `b0c5a9b`. Per riutilizzare quel binario dopo la prima scrittura nel formato sparso occorre ripristinare una copia del vault precedente alla scrittura.

## Costo delle scritture e delle letture inverse

Il controllo MCP usa 128 sorgenti con 512 destinazioni distinte per ciascuna. A parità di numero di archi varia il numero di pagine lungo cui sono distribuiti i destinatari. Dopo la riapertura del servizio si verificano la lista in avanti, una lettura inversa positiva e la lista inversa dell’UID adiacente per ogni sorgente. Ogni cella indica due p95 su 128 richieste. Il confronto alterna i binari nell’ordine ABBA e include il trasporto MCP stdio. [Script del confronto](../crates/arco-bench/scripts/sparse_fanout_pages.py)

| Pagine | Scrittura prima, ms | Scrittura dopo, ms | Inversa positiva prima, ms | Inversa positiva dopo, ms |
|---|---:|---:|---:|---:|
| 1 | 4,0549 / 4,0406 | 1,0394 / 1,0452 | 0,0498 / 0,0430 | 0,1273 / 0,1264 |
| 16 | 3,5297 / 3,1206 | 1,0460 / 1,0337 | 0,0447 / 0,0367 | 0,0610 / 0,0633 |
| 128 | 2,5802 / 2,4798 | 1,0490 / 1,0961 | 0,0371 / 0,0338 | 0,0577 / 0,0519 |
| 512 | 2,2239 / 2,2205 | 1,0842 / 1,1256 | 0,0345 / 0,0330 | 0,0540 / 0,0535 |

La lettura inversa verifica le forme candidate nella regione e raccoglie le sorgenti visibili alla revisione richiesta. Numerosi insiemi distinti che toccano la stessa regione fanno aumentare il costo della lettura anche se il risultato è piccolo. Il numero di sorgenti nel profilo a scala piena varia con il numero di batch completati. La tabella MCP isola il confronto a cardinalità fissa.

## Verifiche di correttezza e aggiornamento

70 test del workspace sono passati in release, insieme al controllo del formato e a Clippy con gli avvisi trattati come errori. Le prove confrontano gli archi con un insieme calcolato indipendentemente e coprono forme riutilizzate, UID fuori ordine e duplicati, sovrapposizioni, ACL, fork, merge, modifiche puntuali, rimozioni, checkpoint, ritenzione e riapertura. Due prove deterministiche fanno cambiare gli endpoint fra il controllo preliminare e il turno di scrittura. La rimozione di un destinatario invalida il permesso precedente. La creazione di un destinatario inizialmente mancante consente il batch. Il test di arresto forzato verifica in `SyncData` e `SyncAll` che dopo un gruppo consecutivo e uno sparso già confermati sopravvivano solo revisioni complete. I test del formato controllano il confine array/bitmap e le collisioni fra partizioni fino a `u64::MAX`. [Prove del grafo](../crates/arco-core/tests/sparse_fanout.rs) · [Recupero](../crates/arco-bench/tests/recovery.rs)

Su un vault sintetico persistente creato dal binario `b0c5a9b` in `SyncAll`, il candidato ha restituito le stesse 120 risposte su 3 viste di ramo e revisione. Il confronto è stato ripetuto dopo due scritture sparse e dopo il riavvio. La vecchia lista puntuale e il gruppo consecutivo continuano a convivere con l’indice sparso.

## Riproduzione

Dalla radice del repository, compilare la release con il lockfile e ripetere i due profili sparsi a scala piena sullo stesso eseguibile. Ogni comando crea il proprio vault temporaneo.

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --release --workspace
cargo build --locked --release --workspace
target/release/arco-bench --graph-lifecycle-odd 30000 75000 64
/usr/bin/time -l target/release/arco-bench --graph-lifecycle-odd 1000000 5000000
/usr/bin/time -l target/release/arco-bench --graph-lifecycle-spread 1000000 5000000
/usr/bin/time -l target/release/arco-bench --graph-lifecycle 1000000 5000000
/usr/bin/time -l target/release/arco-bench --graph-buffer 1000000 5000000
python3 -B crates/arco-bench/scripts/sparse_fanout_pages.py target/release/arco-graphd
```

Per ricostruire l’eseguibile di riferimento in un checkout di `b0c5a9b`, usare dal candidato i soli `crates/arco-bench/src/main.rs`, `crates/arco-bench/src/graph.rs` e `crates/arco-bench/src/graph/lifecycle.rs`, quindi compilare `arco-bench` in release. Per le misure MCP si usa il servizio del checkpoint compilato senza modifiche.
