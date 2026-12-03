# R01 · Merge, diff e cancellazione su un grafo versionato

Su 100 archi modificati, il p95 del merge a tre vie passa da **6.177,222 ms a 4,067 ms**. Durante i 64 merge di questa taglia il massimo RSS osservato è **2.335,9 MiB prima e 988,4 MiB dopo**. I dati grezzi comprendono le 1.152 chiamate cronometrate dei due profili, prima e dopo. [Misure complete](misure-r01.json)

## Prima e dopo

In ogni cella i due valori si riferiscono rispettivamente al commit `989d93c` e al candidato R01. Ogni percentile usa 64 campioni per eseguibile, ordinati per durata con il metodo del rango superiore. Ogni valore RSS è il massimo campionato nelle 64 operazioni della riga.

| Operazione e dimensione | p50 prima / dopo, ms | p95 prima / dopo, ms | p99 prima / dopo, ms | Picco RSS prima / dopo, MiB |
|---|---:|---:|---:|---:|
| Merge · 100 archi | 4.892,841 / 3,771 | 6.177,222 / 4,067 | 7.531,182 / 4,506 | 2.335,9 / 988,4 |
| Merge · 10.000 archi | 4.998,397 / 314,001 | 7.326,948 / 324,594 | 9.283,991 / 339,203 | 2.334,4 / 988,4 |
| Diff sullo stesso ramo · 100 archi | 3.206,549 / 1,992 | 3.918,872 / 2,351 | 6.181,470 / 3,392 | 2.335,9 / 988,4 |
| Diff sullo stesso ramo · 10.000 archi | 3.216,083 / 166,751 | 4.775,989 / 175,456 | 6.341,622 / 213,957 | 2.312,7 / 988,4 |
| Cancellazione del nodo · 74 archi | 1.223,768 / 16,545 | 1.384,319 / 17,638 | 2.292,581 / 19,472 | 2.335,5 / 988,4 |
| Diff padre → figlio · 100 archi | 3.154,924 / 2,532 | 3.259,546 / 2,752 | 3.333,082 / 4,536 | 1.924,5 / 984,7 |
| Diff padre → figlio · 10.000 archi | 3.159,084 / 165,988 | 3.212,696 / 179,208 | 3.223,443 / 199,691 | 1.867,1 / 984,7 |
| Cancellazione del nodo · 5 archi | 1.204,586 / 3,003 | 1.238,557 / 3,352 | 1.245,079 / 4,591 | 1.867,1 / 984,7 |
| Cancellazione del nodo · 1.000 archi | 1.359,573 / 114,352 | 1.399,352 / 124,172 | 1.456,964 / 127,800 | 1.867,1 / 984,7 |

A 64 campioni, il p95 corrisponde al 61º tempo ordinato e il p99 al 64º. Nei primi 8 o 16 campioni entrambi coincidono con il massimo del prefisso. Il JSON riporta p95 e p99 ricalcolati sui primi 8, 16 e su tutti i 64 campioni per ciascuna operazione.

## Dataset, modifiche e prove

Il generatore Gate 0 carica 1.000.000 di nodi e 5.000.000 di archi su 20 scenari di ramo con seed `0xa4c00001`. Nella radice condivisa si trovano 999.980 nodi e 2.500.000 archi. Il ramo usato dalla prova eredita la radice e aggiunge un nodo e 125.000 archi. I fork di misura derivano da questa vista di 999.981 nodi e 2.625.000 archi. Per le due cancellazioni a grado controllato si parte da un suo discendente contenente i due nodi e 1.005 archi aggiuntivi. Ogni round lavora su diramazioni fresche. [Generatore](../crates/arco-bench/src/graph.rs)

- **Diff.** Il figlio aggiunge 100 archi da una sorgente o 10.000 archi da cento sorgenti verso gli stessi cento destinatari, in un solo batch, con predicato dedicato. Il confronto tra la vista del figlio prima e dopo il batch deve contare esattamente gli archi aggiunti e zero altre modifiche.
- **Merge.** Prima della fusione il padre scrive un arco indipendente, successivo al fork. Il merge deve conservare entrambi i contributi. Il controllo successivo legge tutte le liste uscenti e tutte le liste entranti interessate, oltre alla vista storica del padre e al figlio fissato.
- **Cancellazione.** In un altro fork fresco si elimina un nodo ereditato con 74 archi incidenti, conteggiando una sola volta gli eventuali cappi. Il controllo successivo cerca il nodo e i riferimenti in entrambe le direzioni su tutti e tre i predicati della fixture. La revisione precedente deve ancora contenere il nodo.
- **Diff tra rami.** Il padre introduce un arco dopo il fork, mentre il figlio ne aggiunge 100 o 10.000. Confrontando dal padre corrente verso il figlio si devono osservare rispettivamente 100 o 10.000 aggiunte e un arco rimosso.
- **Cancellazione a gradi controllati.** Una diramazione aggiunge due nodi con esattamente 5 e 1.000 archi incidenti, in entrata e in uscita, comprendendo un cappio per nodo. Il grado viene ricontato sulla vista prima del test. Ogni cancellazione avviene in un nuovo fork della fixture e verifica anche tutte le liste dei nodi adiacenti.

Un solo client esegue le operazioni in modalità `Buffer`, senza lettori o scrittori concorrenti. Questa prova isola latenza e memoria di una singola operazione. I profili concorrenti del Gate 0 misurano il comportamento sotto carico. Ciascuna versione ha completato 64 giri per profilo, su vault Fjall sintetici creati da zero. Nel primo profilo ogni giro esegue diff e merge per entrambe le taglie, poi la cancellazione del nodo ereditato. Nel secondo confronta padre e figlio per entrambe le taglie, poi elimina i nodi di grado controllato. Per ciascun confronto è stato congelato lo stesso codice di misura prima e dopo. Le verifiche logiche si svolgono fuori dal cronometro. Le quattro prove a scala piena sono state eseguite in sequenza sulla macchina di sviluppo. Durante parte della raccolta sul riferimento si sono svolte anche compilazioni e verifiche ridotte. La macchina è un Apple M2 Pro con 16 GiB, macOS 26.3, Rust 1.90.0 e Fjall 3.1.13. [Operazioni e controlli](../crates/arco-bench/src/graph/revisions.rs)

## Come leggere la memoria

Un processo separato legge la memoria residente corrente del worker prima e dopo ogni chiamata e mira a un campionamento ogni 5 ms durante l’esecuzione. Il tempo della singola chiamata è misurato nel worker con un orologio monotono. La sincronizzazione col campionatore avviene fuori dal cronometro.

Nel merge da 100 modifiche la crescita del picco rispetto alla RSS di inizio chiamata ha p95 82,1 MiB sul riferimento e 0,0 MiB sul candidato. Il processo ha già caricato il dataset e può riutilizzare pagine già residenti. Il picco include il motore, le cache, l’allocatore e il lavoro di Fjall. Le allocazioni trattenute da una prova possono contribuire alle prove successive nello stesso processo. Per le operazioni più brevi dell’intervallo di campionamento si osservano soprattutto gli estremi. Un picco transitorio fra due letture può sfuggire. Il JSON riporta anche RSS all’inizio e alla fine, numero di campioni di memoria e crescita rispetto all’inizio dell’operazione. Le soglie del Gate 0 riguardano il diverso indicatore RSS a riposo.

## Riproduzione

Su macOS o Linux si può ripetere la misura del candidato dalla radice del progetto.

```sh
cargo build --locked --release -p arco-bench
python3 -B crates/arco-bench/scripts/revision_profile.py target/release/arco-bench > r01.json
python3 -B crates/arco-bench/scripts/revision_profile.py target/release/arco-bench --branches > r01-rami.json
```

Per ripetere il riferimento, partire da una copia di `989d93c`, portare dal candidato `crates/arco-bench/src/main.rs`, `crates/arco-bench/src/graph.rs`, `crates/arco-bench/src/graph/revisions.rs`, `crates/arco-bench/src/graph/revisions/branches.rs` e lo script Python. Compilare il benchmark in release e lanciare lo stesso comando. Per un controllo rapido aggiungere `--nodes 30000 --edges 75000 --trials 2` al comando Python. Il file dei risultati qui allegato registra le impronte SHA-256 degli eseguibili e dei sorgenti di misura. [Campionatore esterno](../crates/arco-bench/scripts/revision_profile.py)

## Quali dati legge il motore

Ogni scrittura registra nello stesso commit gli UID e le triple native toccati. Una voce occupa 8 byte per nodo e 20 byte per arco puntuale, oltre alle chiavi dei blocchi. Per una nascita compatta sono sufficienti predicato e sorgente, 12 byte oltre alla chiave. Il registro fa riferimento all’insieme immutabile delle destinazioni. Quando si confrontano due viste, il motore legge le voci nelle parti divergenti delle rispettive catene di rami. I valori esatti e i metadati vengono verificati ai tagli richiesti.

Il merge verifica la proposta contro base e padre e controlla i nodi estremi delle relazioni coinvolte. La cancellazione consulta le adiacenze native entranti e uscenti del nodo per ogni predicato registrato. Il costo cresce anche con il numero di predicati. Il diff applica la visibilità a entrambe le viste e considera anche gli archi resi visibili o nascosti da un cambio di ACL. Nei gruppi con molti destinatari della stessa sorgente il motore verifica quali rami abbiano una lista a quella revisione e usa solo quelli per le successive letture di metadati. [Merge, diff e cancellazione](../crates/arco-core/src/merge/delta.rs)

Il contributo della selezione dei rami è stato misurato anche separatamente su 30.000 nodi e 75.000 archi, con 12 campioni per eseguibile. Per 10.000 modifiche il p95 del diff è passato da 69,30 a 18,59 ms e il merge da 112,86 a 31,98 ms rispetto al primo candidato che già usava il registro. I due profili sono inclusi nel JSON.

La potatura rimuove le voci del registro fino alla nuova soglia. Se un intervallo comprende revisioni anteriori alla soglia o alla prima apertura con il nuovo binario, il motore scorre le chiavi dei rami interessati e le nascite compatte, e conserva in memoria gli identificativi candidati. Anche un intervallo che comprende una scrittura eseguita con il binario precedente usa questo percorso. La latenza su quelle revisioni può dipendere dalla dimensione dello storico del ramo. [Registro delle modifiche](../crates/arco-core/src/change_log.rs)

## Controllo concorrente e decisione sul Gate 0

Il candidato è stato eseguito due volte per carico su vault sintetici nuovi con 1 milione di nodi, 5 milioni di archi, 8 lettori e 2 scrittori in Buffer. Ogni cella di latenza contiene il p95 in millisecondi delle due repliche. La memoria è la RSS a riposo dopo riapertura, in MiB.

| Carico | Batch 10.000 | Traversal 4 | Intersezione 3 | Fork | Scarto | RSS a riposo |
|---|---:|---:|---:|---:|---:|---:|
| Profilo originario | 1,343 / 1,195 | 0,550 / 0,516 | 0,472 / 0,434 | 0,146 / 0,116 | 0,365 / 0,164 | 76,9 / 76,7 |
| Profilo esteso | 1,107 / 1,077 | 0,248 / 0,277 | 0,421 / 0,458 | 0,118 / 0,114 | 0,148 / 0,088 | 76,7 / 76,7 |
| Scrittura continua consecutiva | 1,335 / 1,450 | — | 0,415 / 0,391 | 0,761 / 0,701 | 0,427 / 0,545 | 76,8 / 76,7 |
| Scrittura continua su 20 pagine | 1,415 / 1,434 | — | 0,497 / 0,462 | 0,415 / 0,548 | 0,621 / 0,282 | 78,3 / 76,8 |
| Scrittura continua su 977 pagine | 1,671 / 1,501 | — | 0,393 / 0,431 | 0,610 / 0,595 | 0,551 / 0,357 | 76,7 / 76,7 |

Il profilo originario raccoglie 8 intersezioni e 16 batch, fork e scarti per replica. Quello esteso ripete lo stesso rapporto di operazioni e raccoglie 64 intersezioni e 128 batch, fork e scarti. Con scrittura continua, ogni replica registra 256 cicli sul ramo e verifica le intersezioni durante il carico. Il JSON contiene i percentili, i picchi di memoria di processo e le singole latenze degli scarti.

**Esito favorevole, 3 dicembre 2026.** Il Gate 0 di Arco Graph è superato per il passaggio alle fasi successive del piano locale. I p95 e la memoria a riposo sono sotto le soglie nelle due repliche del profilo originario e i controlli estesi rispettano i relativi limiti.

Sono passati 77 test in release, Clippy con avvisi trattati come errori e il controllo del formato. Il collaudo con il vecchio binario sullo stesso vault Fjall sintetico in SyncAll ha confrontato 175 risposte di 7 viste pubbliche e 208 di 8 viste privilegiate, sia dopo l’aggiornamento sia dopo merge e riavvio (766 confronti). Il merge fra dati precedenti e nuovi ha aggiunto i 151 archi attesi. Un’ulteriore scrittura del vecchio binario dopo l’aggiornamento è stata riletta correttamente. [Prova di aggiornamento](../crates/arco-bench/scripts/r01_upgrade.py)

Per replicare i carichi concorrenti, eseguire in release ciascuna modalità con gli argomenti `1000000 5000000` usando `--graph-buffer`, `--graph-buffer-extended`, `--graph-lifecycle`, `--graph-lifecycle-odd` e `--graph-lifecycle-spread`.
