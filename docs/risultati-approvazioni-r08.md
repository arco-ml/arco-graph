# R08-N9 · Conservare un arco approvato e la sua fonte

4 dicembre 2026. **Il collaudo di `Approved/92` passa in release come test ordinario.** Sul checkpoint `862583e`, una riscrittura con proprietà predefinite portava l’arco a `Extracted/100`. L’esportazione di un’approvazione con citazione terminava con `unsupported native edge metadata for snapshot transfer`. Il candidato `553eb60` conserva la decisione, le righe citate e l’originale attraverso replay, riapertura e ripristino in un altro vault. [Test del motore](../crates/arco-core/tests/evidence.rs) · [Test del pacchetto](../crates/arco-doc/tests/pipeline.rs) · [Misure e interoperabilità](misure-approvazioni-r08.json)

## Scritture e prove

| Operazione | Risultato verificato |
|---|---|
| Promozione di una tripla citata | La scrittura ordinaria `graph_put_batch` può impostare `Approved/92`. La citazione continua a puntare allo stesso documento, ramo, revisione e intervallo di righe. |
| Replay ordinario e da fonte | Le proprietà predefinite di un replay conservano l’approvazione esistente. Un batch composto solo da replay equivalenti mantiene la revisione. Nel batch misto vengono pubblicati i nuovi archi. Il replay da fonte conserva il riferimento originario e una ripetizione esatta restituisce la sua ricevuta. |
| Proposta in conflitto | Una richiesta di sostituire le proprietà approvate o una citazione con documento o righe differenti fa fallire l’intero batch. Una revisione anteriore alla promozione continua a mostrare lo stato precedente. |
| Reimportazione di Markdown | Il reimport dello stesso documento mantiene UID e revisione. Dopo il trasferimento, l’arco approvato conserva la riga 3 e i byte del documento citato. |
| Visibilità e ripristino | Il ramo riservato resta accessibile al titolare. Il pacchetto esportato dal lettore pubblico dalla vista originaria resta identico al v2 congelato. In un vault con un UID già occupato il ripristino rimappa documento ed estremi da 1/2/3 a 2/3/4. Dopo la riapertura si recuperano dalla revisione locale citata i byte originali con CRLF. |

L’aggiornamento riguarda il replay di un arco approvato. Le operazioni esplicite di ritiro e i limiti di portabilità dei nodi con metadati personalizzati hanno un perimetro distinto. Le eventuali approvazioni già sovrascritte da un vecchio binario richiedono una prova conservata, per esempio una revisione storica leggibile. [Contratto per i consumatori](contratto-consumatori.md)

## Compatibilità tra binari

Sul pacchetto v2 prodotto dal checkpoint, la nuova CLI legge e riesporta gli stessi 771 byte. La vecchia CLI legge quella copia e la riesporta ancora identica (SHA-256 `88f0b2bab6d92f10d5592a493e0f452a64252e287326ae7573d33b7d2b07265e`). Un vault con un arco approvato scritto dal checkpoint conserva `Approved/92` al primo replay eseguito dal nuovo servizio.

L’esportazione di archi con proprietà estese usa `arco.snapshot.v3`. La vecchia CLI rifiuta quel pacchetto prima dello staging, con lo stesso elenco di rami prima e dopo. Il nuovo lettore valida proprietà e citazioni prima dello staging e rifiuta anche due voci per la stessa tripla con grafie Unicode equivalenti del predicato. [Controllo tra CLI](../crates/arco-bench/scripts/r08_approved_interop.py) · [Validazione della v3](../crates/arco-doc/tests/pack_edge_metadata.rs)

## Costo delle scritture

Un processo `arco-graphd` locale su macOS arm64, Fjall Buffer, un solo scrittore via MCP stdio. Ogni replica apre un vault temporaneo sintetico, esegue un ciclo di riscaldamento e misura 64 gruppi nuovi. Ogni gruppo scrive 128 archi, promuove un arco e ripete l’intero batch. Per ogni gruppo si rileggono l’arco promosso e un vicino ordinario. Quattro repliche per binario in ordine alternato bilanciato. La tabella mostra il valore minimo e massimo dei p95 delle repliche, in millisecondi, e il picco di memoria residente del processo. [Dati per replica con p50, p95 e p99](misure-approvazioni-r08.json)

| Operazione | Checkpoint | Candidato |
|---|---:|---:|
| Batch di 128 archi nuovi · p95 ms | 0,409–0,676 | 0,575–0,671 |
| Promozione di un arco · p95 ms | 0,086–0,111 | 0,109–0,121 |
| Replay dei 128 archi · p95 ms | 3,186–3,208 | 3,156–3,204 |
| Picco RSS del servizio · MiB | 9,67–9,80 | 9,66–9,73 |

In queste quattro repliche il p95 del replay resta intorno a 3,2 ms. La promozione puntuale raggiunge 0,121 ms sul candidato, contro 0,111 ms al massimo sul checkpoint. Il confronto riguarda la latenza osservata dal client locale su questo carico. Sul checkpoint l’ultimo batch perde l’approvazione, sul candidato la conserva. La verifica del documento citato e della sua revisione avviene separatamente nei test di correttezza. [Banco delle scritture](../crates/arco-bench/scripts/r08_approved_replay.py)

La verifica sul commit del motore ha superato 96 test Rust in release con zero ignorati e 78 test Python R08. Anche la formattazione e Clippy su tutti i target del workspace sono passati.

## Replica

Usare due eseguibili release di `arco-graphd`, compilati con Rust 1.90 e `cargo build --locked --release -p arco-graphd` dai rispettivi commit. I percorsi `$baseline` e `$candidate` indicano i due binari. I programmi creano i propri vault di prova temporanei.

```sh
cargo test --locked --workspace --release
python -m unittest discover -s crates/arco-bench/scripts -p 'test_r08*.py'
python3 crates/arco-bench/scripts/r08_approved_interop.py "$baseline" "$candidate"
python3 crates/arco-bench/scripts/r08_approved_replay.py "$baseline" --expect baseline
python3 crates/arco-bench/scripts/r08_approved_replay.py "$candidate" --expect candidate
```
