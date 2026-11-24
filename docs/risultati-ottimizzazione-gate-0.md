# Arco Graph · Ottimizzazione del Gate 0

**Gate 0 in revisione.** Il confronto parte dal motore con l’indice versionato per predicato già attivo. I target si applicano al p95 del carico misto e alla RSS a riposo.

## Interventi mantenuti

- I batch riusano dizionario dei predicati e metadati dell’arco. Per UID contigui la ricostruzione delle posting list usa una scansione per livello del ramo. I delta piccoli identici riusano la rappresentazione già calcolata.
- L’attraversamento legge direttamente le bitmap archiviate e riusa la visibilità per la stessa genealogia di revisioni, anello e scope. Una cache occupata viene saltata.
- Le bitmap ACL e delle sorgenti per predicato ripartono da checkpoint locali versionati. L’intersezione conserva la verifica della copertura ACL e il percorso esatto per destinazione quando la visibilità è parziale o l’indice è disallineato.

## Latenza prima e dopo

| Operazione | Campioni per build | p50 prima → dopo (ms) | p95 prima → dopo (ms) | p99 prima → dopo (ms) |
|---|---:|---:|---:|---:|
| Batch da 10.000 archi | 16 | 126.179 → 54.904 | 3851.921 → 107.755 | 3851.921 → 107.755 |
| Attraversamento a quattro salti | 96 | 7.395 → 4.871 | 28.780 → 24.385 | 98.102 → 66.381 |
| Intersezione di tre predicati | 8 | 18.219 → 2.603 | 36.844 → 14.469 | 36.844 → 14.469 |
| Lettura originale | 96 | 0.720 → 0.670 | 2.512 → 1.973 | 5.271 → 3.242 |
| Scrittura originale | 16 | 0.071 → 0.080 | 0.960 → 0.946 | 0.960 → 0.946 |
| Fork | 16 | 0.015 → 0.012 | 0.041 → 0.020 | 0.041 → 0.020 |
| Discard | 16 | 0.010 → 0.010 | 0.017 → 0.018 | 0.017 → 0.018 |
| Primo attraversamento dopo riapertura | 1 | 41.813 → 16.785 | 41.813 → 16.785 | 41.813 → 16.785 |
| Merge seriale | 1 | 7343.691 → 7581.789 | 7343.691 → 7581.789 | 7343.691 → 7581.789 |

## Profilo delle scritture

| Fase del batch | p50 prima → dopo (ms) | p95 prima → dopo (ms) |
|---|---:|---:|
| Attesa del coordinatore | 59.643 → 26.869 | 1981.500 → 54.713 |
| Preparazione e validazione | 14.297 → 3.818 | 36.041 → 7.070 |
| Posting list e indici secondari | 36.726 → 15.175 | 1958.398 → 41.600 |
| Commit Fjall | 8.784 → 9.534 | 10.347 → 13.910 |

La baseline mostra 1.982 ms di attesa e 1.846 ms di posting list nello stesso batch da 3.852 ms. Il commit di quel batch dura 9,4 ms. Il campionamento di una build intermedia riconduce il costo alle ricerche Fjall ripetute durante la costruzione del checkpoint su UID contigui. Il benchmark stampa su stderr le fasi del singolo batch più lento per correlare i costi.

## Memoria

| Metrica | Prima | Dopo |
|---|---:|---:|
| RSS a riposo in un processo appena aperto | 17.8 MiB | 19.8 MiB |
| Picco RSS campionato nel carico misto | 502.5 MiB | 331.8 MiB |

Il picco campionato usa `ps` a intervalli di circa 50 ms, con 81 rilevazioni prima e 9 dopo. La finestra va dalla prima misura dopo riapertura alla fine del carico misto e precede il merge seriale.

## Replica indipendente

Entrambi i vault sono stati rigenerati dallo stesso seed e sottoposti allo stesso profilo.

| Metrica | Prima | Dopo |
|---|---:|---:|
| Batch da 10.000 archi p95 | 3733.989 ms | 112.385 ms |
| Attraversamento a quattro salti p95 | 28.752 ms | 30.088 ms |
| Intersezione di tre predicati p95 | 38.494 ms | 19.384 ms |
| Fork p95 | 0.020 ms | 0.027 ms |
| Discard p95 | 0.013 ms | 0.018 ms |
| RSS a riposo | 17.7 MiB | 17.9 MiB |
| Picco RSS campionato | 609.0 MiB | 563.7 MiB |

La replica conferma la riduzione del p95 dei batch e dell’intersezione. L’attraversamento migliora al p50 e al p99 in entrambe le prove, mentre il p95 migliora nel primo confronto e sale di 1,3 ms nella replica. I picchi RSS sono osservazioni da 79 campioni prima e 9 dopo.

## Riesame delle soglie

| Metrica di Gate 0 | Dopo, due esecuzioni | Soglia | Esito |
|---|---:|---:|---|
| Batch da 10.000 archi | 107.755–112.385 ms | < 25 ms | Oltre soglia |
| Attraversamento | 24.385–30.088 ms | < 2 ms | Oltre soglia |
| Intersezione | 14.469–19.384 ms | < 1.5 ms | Oltre soglia |
| Fork | 0.020–0.027 ms | < 1 ms | Entro soglia |
| Discard | 0.018 ms | < 1 ms | Entro soglia |
| RSS a riposo | 17.9–19.8 MiB | < 150 MB | Entro soglia |

## Metodo e correttezza

MacBook Pro con Apple M2 Pro, 16 GiB di RAM, SSD Apple AP1024Z e macOS 26.3. Rust 1.90.0, Fjall 3.1.13, lsm-tree 3.1.10 e dipendenze dal lockfile.

Due vault temporanei generati dal seed `0xa4c00001`, ciascuno con 1.000.000 di nodi, 5.000.000 di archi e 20 rami. Caricamento e flush in 93.5 s e 77.3 s. Il carico Buffer parte da una barriera con otto lettori e due scrittori. Ciascun lettore esegue 12 attraversamenti, 12 letture originali e un’intersezione. Ciascuno scrittore esegue otto batch da 10.000 archi e le operazioni di lifecycle. Le durate delle operazioni vanno dalla chiamata al risultato, inclusa l’attesa del coordinatore.

Il profilo misura operazioni concorrenti finite, con durate dei flussi che possono differire. p95 e p99 coincidono con il massimo con 8 o 16 campioni. Il primo accesso dopo riapertura parte con una nuova istanza Fjall e la cache del sistema operativo lasciata nello stato in cui si trova dopo la preparazione del vault.

Sulla baseline e sulla build ottimizzata i test di integrazione verificano entrambi gli indici degli archi, permessi e visibilità delle destinazioni, fork dopo modifiche del padre, revisioni storiche, rimozioni prima e dopo checkpoint e dopo riapertura. La suite release verifica anche simmetria sotto concorrenza, atomicità del merge e ripristino dopo arresto forzato.

Una prova di compatibilità ha creato un vault sintetico con la baseline, lo ha aggiornato con la build ottimizzata e l’ha riaperto con la baseline. I risultati ACL e delle intersezioni coincidono per il ramo attivo, la revisione prima della rimozione e il fork bloccato a quella base. Superati 15 test release, Clippy e il controllo di compilazione per macOS Intel, Linux GNU x86_64 e Windows MSVC x86_64.

```sh
cargo test --locked --workspace --release
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo run --locked --release -p arco-bench -- --graph-buffer 1000000 5000000
```
