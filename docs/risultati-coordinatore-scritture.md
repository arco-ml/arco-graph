# Gate 0 · Fork e scarto durante scritture continue

## Risultati a scala piena

Con lo scrittore bulk continuo il p95 del fork e dello scarto scende sotto 1 ms in entrambe le repliche da 256 cicli. Ogni colonna deriva da un vault ricaricato da zero. La [board](board-sviluppo.html) registra la verifica tecnica, mantiene il Gate 0 in revisione per la decisione di rilascio e traccia i batch con destinazioni sparse nella storia B06.

| Scrittore continuo | Prima 1 | Prima 2 | Dopo 1 | Dopo 2 |
|---|---:|---:|---:|---:|
| Fork · p95 ms | 57,992 | 877,670 | 0,527 | 0,656 |
| Scarto · p95 ms | 1.181,386 | 312,055 | 0,534 | 0,764 |
| Attesa del coordinatore nello scarto · p95 ms | 1.133,521 | 307,246 | 0,399 | 0,723 |
| Commit dello scarto · p95 ms | 3,173 | 0,230 | 0,072 | 0,060 |
| Batch da 10.000 archi · p95 ms | 567,879 | 574,387 | 0,940 | 1,360 |
| Scrittura di un originale · p95 ms | 0,332 | 0,672 | 0,593 | 0,848 |
| Intersezione di tre predicati · p95 ms | 0,454 | 0,453 | 0,424 | 0,374 |
| Scarti ≥ 1 ms su 256 | 256 | 256 | 1 | 5 |
| Scarti sovrapposti al bulk su 256 | 256 | 256 | 216 | 222 |
| Batch completati | 515 | 516 | 1.085 | 1.220 |
| Intersezioni verificate | 735.151 | 728.274 | 13.784 | 14.996 |
| Secondi fino all’ultimo scarto | 40,775 | 40,506 | 0,805 | 0,829 |
| Picco RSS processo, MiB | 1.028,81 | 1.097,70 | 924,12 | 987,25 |
| RSS a riposo, MiB | 76,50 | 76,00 | 76,88 | 76,89 |

Il numero di batch e di intersezioni dipende dalla durata dei 256 cicli. Il tempo fino all’ultimo scarto esclude il caricamento iniziale. Il conteggio delle sovrapposizioni usa l’intera chiamata bulk.

| Profilo originario | Prima | Dopo 1 | Dopo 2 |
|---|---:|---:|---:|
| Batch da 10.000 · p95 ms | 23,573 | 1,653 | 1,153 |
| Attraversamento di quattro salti · p95 ms | 0,386 | 0,467 | 0,476 |
| Intersezione di tre predicati · p95 ms | 0,401 | 0,372 | 0,393 |
| Fork · p95 ms | 0,018 | 0,526 | 0,156 |
| Scarto · p95 ms | 0,016 | 0,048 | 0,082 |
| Scrittura di un originale · p95 ms | 0,615 | 1,587 | 1,144 |
| Merge seriale di un delta, secondi (1 misura) | 5,844 | 5,449 | 5,349 |
| Picco RSS processo, MiB | 2.223,03 | 2.246,22 | 2.224,50 |
| RSS a riposo, MiB | 76,06 | 76,89 | 76,42 |

Nel profilo originario la scrittura dell’originale passa da 0,615 ms a 1,587 / 1,144 ms al p95. Anche fork e scarto salgono rispetto alla replica del checkpoint, pur restando entro la soglia. Con 16 campioni il p95 corrisponde al massimo osservato.

Il p95 dello scarto può coesistere con singole richieste più lente. Il JSON conserva tempi di attesa e di commit della stessa chiamata per ciascuno dei 512 scarti, oltre a p50, p95 e p99 per operazione.

## Protocollo

Il riferimento è il commit `71ad0fc`. Ogni esecuzione parte da un vault Fjall sintetico nuovo con 1.000.000 di nodi, 5.000.000 di archi e seed `0xa4c00001`. Il confronto usa lo stesso Mac M2 Pro con 16 GiB, Rust 1.90, Fjall 3.1.13 e persistenza `Buffer`. Il carico e il calcolo dei percentili sono quelli del checkpoint. [Misure precedenti](correzioni-r04-r05-gate0.md) · [Dati e percentili](misure-coordinatore-scritture.json)

- **Profilo originario.** Otto lettori interrogano il grafo mentre due scrittori alternano batch, scrittura di originali, fork e scarto. Le soglie p95 sono 25 ms per il batch da 10.000 archi, 2 ms per quattro salti, 1,5 ms per l’intersezione di tre predicati e 1 ms per ciascuna operazione sul ramo. La prova comprende 16 batch, 16 fork, 16 scarti e 8 intersezioni per replica. [Profilo del motore](../crates/arco-bench/src/graph.rs)
- **Profilo con scrittura continua.** Uno scrittore invia batch da 10.000 archi, ciascuno con una nuova sorgente, un predicato e le stesse destinazioni consecutive. Il secondo esegue 256 cicli di originale, fork e scarto del figlio, con arrivi sfalsati. Otto lettori verificano ogni intersezione contro la bitmap attesa. Il benchmark controlla lo stato finale di tutti i figli e registra la sovrapposizione di ogni scarto con le chiamate bulk. [Carico concorrente](../crates/arco-bench/src/graph/lifecycle.rs)

## Implementazione e formato persistente

Il coordinatore assegna un turno FIFO prima di aprire lo snapshot di scrittura. Ogni mutazione valida lo stato corrente e pubblica dati, indici, testata del ramo e contatori in un solo batch atomico di Fjall. I lettori continuano a usare uno snapshot. La sola coda FIFO ha lasciato il p95 dello scarto a 737 ms nella prima prova ridotta. Il costo dominante era il lavoro del batch davanti allo scarto.

Il motore riconosce prima di entrare in coda i batch di almeno 128 archi con la stessa sorgente, lo stesso predicato, proprietà predefinite e UID di destinazione consecutivi in ordine crescente. Sorgente e destinazioni devono già esistere nel vault. Sotto il coordinatore verifica la visibilità di **ogni** UID nell’intervallo e l’assenza di uno storico precedente per quella sorgente e quel predicato sul ramo e nelle revisioni ereditate dagli antenati. Batch con citazioni, proprietà personalizzate, destinazioni non contigue o aggiornamenti di serie esistenti seguono il percorso ordinario.

Per un gruppo idoneo, la lista in avanti mantiene la bitmap Roaring versionata. Due famiglie di chiavi in `ks_meta` memorizzano l’intervallo con la sua revisione e l’indice inverso per pagine da 1.024 destinazioni e blocchi da 256 sorgenti. Il primo batch evita una scrittura puntuale dei metadati e una scrittura inversa per ogni arco. Le modifiche successive restano versioni puntuali che prevalgono sulla base compatta. L’export nativo, il diff e il merge ricostruiscono gli archi individuali. L’espansione completa costa tempo e memoria proporzionali al numero di archi da restituire. [Formato](../crates/arco-core/src/compact_fanout.rs) · [Storico](../crates/arco-core/src/history.rs)

**Compatibilità del vault.** Il candidato legge le serie puntuali dei vault precedenti. Dopo la prima scrittura compatta, i binari fino a `71ad0fc` ignorano parte dell’indice inverso e dei metadati. Per tornare a un binario precedente serve una copia del vault presa prima di quella scrittura.

## Controlli su altre forme del grafo

Il servizio MCP viene riaperto prima delle letture. Ogni risposta viene confrontata con gli UID o le proprietà attese. Per i casi densi si misurano 64 chiamate per operazione e per taglia, per i casi sparsi 128. Il confronto alterna i binari nell’ordine ABBA.

| Ricerca inversa · p95 ms | Precedente A1 / A2 | Candidato B1 / B2 |
|---|---:|---:|
| 32 sorgenti su 1.024 destinazioni condivise | 0,0335 / 0,0352 | 0,0363 / 0,0368 |
| 128 sorgenti su 1.024 destinazioni condivise | 0,0454 / 0,0433 | 0,0522 / 0,0550 |
| Pagina con 2 sorgenti corrispondenti su 128 | 0,0397 / 0,0290 | 0,0385 / 0,0387 |
| Pagina presente senza corrispondenze | 0,0305 / 0,0272 | 0,0366 / 0,0370 |
| Pagina assente | 0,0386 / 0,0268 | 0,0260 / 0,0277 |
| Due risultati su predicato ordinario | 0,0344 / 0,0283 | 0,0283 / 0,0292 |

Con 128 sorgenti sovrapposte, il picco del processo lettore è 58,67 / 59,09 MiB sul checkpoint e 6,44 / 6,42 MiB sul candidato. Le scansioni di pagine popolate possono costare di più quando pochi intervalli contengono il target. I risultati numerici completi comprendono anche le letture puntuali dei metadati e le traversate in avanti. [Script delle query](../crates/arco-bench/scripts/fanout_queries.py)

### Batch con destinazioni non contigue

La prova ridotta usa 30.000 nodi, 75.000 archi iniziali, 8 lettori e 2 scrittori. L’unica variazione al profilo di stress oltre al numero di cicli (64) è la scelta dei 10.000 UID dispari da 1 a 19.999. Una replica per binario con misura della memoria permette il confronto a parità di protocollo. La patch della fixture e le impronte del motore sono nel JSON.

| p95 in ms | Precedente | Candidato |
|---|---:|---:|
| Fork | 191,182 | 423,290 |
| Scarto | 308,502 | 360,308 |
| Batch da 10.000 | 271,409 | 394,686 |
| Intersezione | 0,208 | 0,200 |

Nel controllo sparso superano la soglia 64 scarti su 64 sul checkpoint e 64 su 64 sul candidato. Dei 360,308 ms dello scarto al p95 sul candidato, 360,282 ms sono trascorsi in attesa del coordinatore e 0,018 ms nel commit. Il picco RSS è passato da 405,13 a 377,64 MiB. Rimane aperta la riduzione del lavoro sotto il coordinatore per gruppi di destinazioni sparse.

Un’esecuzione aggiuntiva dello stesso candidato ha registrato uno scarto p95 di 342,977 ms e 64 superamenti su 64. In quella esecuzione il sistema ha impedito la misura RSS.

Il [collaudo B06 sulle destinazioni sparse](risultati-fanout-sparsi.md) riprende questo caso e aggiunge gruppi diversi per sorgente distribuiti sull’intero milione di nodi.

## Prove di correttezza

La suite completa conta **64 test superati in release**. Sono passati anche il controllo di formato e Clippy con gli avvisi trattati come errori.

| Caso | Verifica |
|---|---|
| Due scrittori bulk e un terzo chiamante che apre e scarta rami | Ogni fork cattura un prefisso di batch interi. Nessuno scrittore riapre un ramo scartato. Revisioni, UID e autorizzazioni coincidono dopo il riavvio. |
| Archi sovrapposti, intervalli e rimozioni | Le due direzioni, le proprietà, i testimoni di un motivo, il merge e il diff concordano dopo override puntuali, eliminazione di un nodo, checkpoint, ritenzione e riapertura. Un UID cancellato all’interno dell’intervallo fa fallire l’intero batch. |
| Permessi | Il lettore ammesso al ramo riservato trova la sorgente protetta. Sul padre il lettore pubblico vede solo la sua relazione, anche dopo aver interrogato il ramo riservato. |
| Arresto forzato | Con `SyncData` e `SyncAll`, un processo conferma un primo gruppo da 1.024 archi e annuncia il successivo. Il padre invia `SIGKILL` e riapre il vault. Ogni revisione recuperata contiene un gruppo intero, con archi, proprietà e contatori coerenti. La scrittura successiva lascia invisibili i gruppi interrotti prima del commit. |

[Concorrenza sui fork](../crates/arco-core/tests/concurrent_forks.rs) · [Storico, ACL e rimozioni](../crates/arco-core/tests/compact_fanout.rs) · [Interruzione e riapertura](../crates/arco-bench/tests/recovery.rs)

Sul vault persistente scritto dal servizio del commit `71ad0fc`, il candidato ha restituito le stesse 100 risposte JSON distribuite su cinque coppie ramo/revisione, anche dopo aver aggiunto gruppi da 256 e 128 archi. La prova esegue le due rimozioni direttamente con il core del checkpoint. Dopo la riapertura, due riletture di otto viste hanno confermato risultati e testate.

## Riproduzione

Dalla radice del repository, con il toolchain Rust 1.90 e il lockfile del candidato, eseguire le prove in sequenza sulla macchina libera. Su macOS il picco RSS dell’intero processo è riportato da `/usr/bin/time -l`. Il benchmark misura separatamente la memoria residente di un nuovo processo con il vault aperto e a riposo.

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --release --workspace
cargo build --locked --release --workspace
shasum -a 256 target/release/arco-bench
/usr/bin/time -l target/release/arco-bench --graph-buffer 1000000 5000000
/usr/bin/time -l target/release/arco-bench --graph-lifecycle 1000000 5000000
```

Ripetere ciascun profilo con lo stesso eseguibile. Ogni lancio crea un nuovo vault temporaneo. Le prove MCP si eseguono con `python3 -B crates/arco-bench/scripts/fanout_queries.py PERCORSO_ARCO_GRAPHD` nell’ordine precedente, candidato, candidato, precedente.
