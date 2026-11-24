# Arco Graph — Ottimizzazione di pattern_intersect

Confronto eseguito il 24 novembre 2026 su Apple M2 Pro con macOS 26.3, 16 GiB di RAM e Rust 1.90.0. Le due build hanno caricato in processi separati lo stesso dataset sintetico da 1.000.000 di nodi e 5.000.000 di archi con seed `0xa4c00001` e 20 rami. Le misure qui sotto usano il profilo Buffer del runner, con 8 lettori e 2 scrittori.

## Profilo CPU

Il campionamento del binario precedente con `sample` ha isolato il percorso `pattern_intersect → evaluate → sources_with_visible_targets`. Le pile mostrano l'iterazione delle posting list tramite Fjall e LSM-tree, la ricostruzione delle liste per sorgente e la decodifica delle bitmap Roaring. Il campionamento diagnostico è durato circa due secondi con intervallo di 1 ms su 350.020 nodi e 1.750.000 archi, in un'esecuzione separata dalle misure.

## Confronto

| Operazione | Campioni per build | Prima p50 | Dopo p50 | Prima p95 | Dopo p95 |
|---|---:|---:|---:|---:|---:|
| Intersezione di tre predicati | 8 | 3068,413 ms | 18,157 ms | 3103,048 ms | 29,323 ms |
| Batch da 10.000 archi | 16 | 158,419 ms | 135,368 ms | 4054,134 ms | 3651,028 ms |
| Scrittura di un originale | 16 | 0,055 ms | 0,058 ms | 0,914 ms | 1,020 ms |

Il p95 dell'intersezione è sceso di **105,8×**. La tappa di 340 ms è raggiunta.
La soglia della specifica è 1,5 ms. Gli otto campioni per la query descrivono questa esecuzione. Le latenze di scrittura includono l'attesa del coordinatore e la contesa con i lettori.

| Memoria (RSS) | Prima | Dopo |
|---|---:|---:|
| A riposo, vault aperto in un processo nuovo | 17,5 MiB | 17,5 MiB |
| Picco campionato nel tratto Buffer del carico misto | 563,6 MiB | 602,2 MiB |

Picco osservato con `ps` ogni circa 50 ms tra il primo accesso dopo la riapertura e la fine del carico misto, 88 campioni prima e 77 dopo. Il merge seriale si svolge fuori da questa finestra.

## Correttezza e compatibilità

L'indice registra i delta delle sorgenti con almeno un arco in uscita per predicato e ramo. Le posting list e l'indice entrano nello stesso commit. La query risolve gli antenati al punto di fork e applica le revisioni richieste. L'intersezione diretta è abilitata dopo aver verificato che tutti i nodi risultano visibili. Se la visibilità è parziale o l'indice è assente o disallineato, la query verifica le destinazioni sulle posting list. I vault preesistenti conservano il percorso di lettura esistente senza migrazione automatica.

Le prove coprono ACL a due scope, rimozione del primo e dell'ultimo arco di un predicato, fork annidato, merge, negazione e letture storiche dopo riapertura. La stessa fixture a tre predicati restituisce gli stessi UID con l'indice e con il percorso precedente. Suite release e Clippy superati.

Comando usato su entrambe le build release.

```sh
arco-bench --graph 1000000 5000000
```
