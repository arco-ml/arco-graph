# R08-INC · Riuso degli embedding per passaggio

> **Storico.** Queste misure sono state fatte con il worker Python di E5, rimosso nella v0.9.0 (oggi E5 è il plugin `arco-e5`, collegato con il [connettore](connettore.md)). Gli script di misura che usavano il worker (`r08_manual_encoder.py`, `r08_persistent_identity.py`, `r08_persistent_reopen.py`) sono nella storia git fino al commit `c13bd27`. Il riuso della cache per passaggio è provato oggi dalle prove di `arco-graphd` (`semantic_encoder::view`, `knowledge_path_only_encodes_visible_segments_and_preserves_cited_source`).

**Dopo la modifica di una riga, il modello codifica un solo passaggio su 664.** La prima domanda successiva è passata da 5,59 s a 53,77 ms sul banco dei 30 manuali. Durante l’import il modello resta inattivo. Il codice e i test sono nel commit `e1bc7dd`. [Banco e misura precedente](risultati-manutenzione-manuali-r08.md) · [Misura con riuso](misure-r08-riuso/encoder.json)

## Confronto sui manuali

Stessi originali, stessa sequenza delle scritture, stessa domanda italiana e stesso checkpoint locale E5-base. I tempi comprendono la chiamata dal client MCP fino alla lettura della risposta, su Apple M2 Pro con 16 GiB, CPU, un lettore e Fjall in modalità `Buffer`. L’inferenza è osservata con la stessa sonda Python del banco precedente. I tempi sono singole esecuzioni per calendario. I conteggi derivano dalle impronte dei testi effettivamente inviati al modello.

| Stato del vault prima della domanda | Codifiche documentali prima → dopo | Tempo prima → dopo |
|---|---:|---:|
| Prime 10 fonti, nuovo processo | 325 → 283 | 8,05 → 11,32 s |
| Altre 20 fonti in un lotto | 664 → 323 | 5,66 → 7,15 s |
| Reimport identico delle 20 fonti | 0 → 0 | 21,94 → 23,62 ms |
| Una riga modificata | **664 → 1** | **5.590,67 → 53,77 ms** |
| Riapertura del processo dopo la modifica | 664 → 606 | 9,74 → 17,37 s |

Con **una domanda dopo ciascuna delle 20 aggiunte**, le letture hanno richiesto **7,64 s** complessivi, contro **75,76 s** prima. Le codifiche sono scese da **8.707 a 323**. Tutti i 323 testi erano nuovi rispetto alla vista precedente. In una seconda prova, con le stesse venti domande tutte dopo il lotto, i tempi sono passati da 6,12 a 7,56 s. Le due sequenze di operazioni restituiscono la stessa risposta finale. [Rilevazioni per ogni inserimento](misure-r08-riuso/encoder.json) · [Venti domande sul lotto completo](misure-r08-riuso/encoder-lotto-20-domande.json)

Il p95 delle otto domande successive alla modifica è stato 24,86 ms, contro 23,21 ms prima. Il massimo RSS osservato del solo worker nel calendario che include il riavvio è sceso da 1.448,50 a 1.181,52 MiB. Le letture a vista stabile continuano a codificare la domanda, a scorrere i testi visibili e a calcolare il coseno.

## Comportamento del worker

Il worker mantiene in RAM una riga di matrice per ogni testo distinto dell’ultima vista. Calcola SHA-256 sui byte UTF-8 esatti e riusa il vettore quando il testo è ancora visibile. Il modello, il tokenizer e il prefisso E5 restano quelli della stessa istanza. La mappa dalle occorrenze ai vettori viene ricostruita sulla vista corrente. Due documenti con la stessa frase condividono il calcolo e conservano i propri UID, estratti, posizioni, fonti e ACL. Il servizio ricava i percorsi dal grafo nella revisione richiesta. Worker E5 (`semantic_worker.py`, rimosso nella v0.9.0; nella storia git fino a `c13bd27`) · [Ricerca sullo snapshot](../crates/arco-graphd/src/knowledge_path.rs)

Il worker codifica ciascun testo nuovo con un batch di dimensione uno. Questo mantiene uguali il padding e la forma degli input, sia quando il passaggio arriva da solo sia quando una nuova vista lo presenta insieme ad altri documenti. Le risposte risultano riproducibili anche dopo aver interrogato una vista privilegiata o riaperto il processo. La scelta riduce il throughput rispetto alla precedente inferenza in batch quando molti testi sono nuovi insieme. I tempi di avvio, aggiunta in blocco e riapertura in tabella includono questo costo.

I vettori che escono dalla vista sono scartati al cambio di banca. Una lettura senza passaggi svuota la matrice di un worker attivo. Un vault appena aperto e vuoto restituisce subito zero risultati. Dopo un riavvio, uno smontaggio o un errore del worker, la prima ricerca ricodifica tutti i testi distinti visibili. Le scritture continuano a seguire il percorso documentale precedente.

## Verifiche di parità

Il comportamento al riavvio qui misurato riguarda il checkpoint con cache in RAM. Il successivo collaudo confronta la stessa ricerca dopo la chiusura del processo e la riapertura di un vault con vettori persistenti. [Risultati R08 sulla persistenza](risultati-persistenza-embedding-r08.md)

Il confronto HTTP con il precedente binario ha eseguito sette domande su nove stati. In **63 coppie di risposte, tutti i 490 risultati** hanno conservato lo stesso ordine, gli UID, le fonti e i percorsi. Lo scarto assoluto massimo del coseno è stato **1,19 × 10⁻⁷**, entro la tolleranza di 10⁻⁵ fissata prima della misura. All’interno del candidato, la risposta completa alla stessa vista è rimasta identica dopo una lettura privilegiata, il ritiro di una fonte, la lettura storica e il riavvio. Il banco include la stessa frase in due documenti pubblici e in un terzo riservato. [Rapporto sui nove stati](misure-r08-riuso/parita.json) · [Test del worker su duplicati, ordine, testi Unicode e vista vuota](../crates/arco-bench/scripts/test_r08_passage_cache.py)

Su AI Act e GDPR, le **32 domande** hanno conservato lo stesso ordine dei primi dieci passaggi sui 689 disponibili. L’nDCG@10 è rimasto 0,5866 e le domande con almeno un passaggio giudicato pertinente sono rimaste 28/32. La prima ricerca nel processo riaperto è passata da 34,17 a 38,93 s. Il p95 delle 128 letture a caldo è passato da 31,65 a 30,47 ms. [Risultati EUR-Lex del candidato](misure-r08-riuso/eurlex.json) · [Classifiche del servizio precedente](misure-r08-percorso/eurlex.json)

## Replica

Preparare i manuali e l’ambiente locale come nella guida al banco R08-MAN. Il confronto con il servizio precedente richiede un secondo binario compilato da `0cf0b83`. Gli script scrivono i rapporti su stdout e usano vault Fjall temporanei. [Acquisizione dei manuali](../crates/arco-bench/fixtures/r08-incremental-manuals/README.md) · [Versioni e impronte di E5](../crates/arco-bench/fixtures/r08-recupero-eurlex/README.md)

```sh
cargo build --locked --release -p arco-graphd
binary=target/release/arco-graphd
previous=/percorso/al/binario-0cf0b83/arco-graphd
manuals=/percorso/ai/manuali
model_python=/percorso/venv/bin/python
model=/percorso/e5-base
scripts=crates/arco-bench/scripts
python3 "$scripts/r08_manual_encoder.py" "$binary" "$manuals" --python "$model_python" --model "$model" --require-incremental
python3 "$scripts/r08_manual_encoder.py" "$binary" "$manuals" --python "$model_python" --model "$model" --require-incremental --batch-20-queries-only
python3 "$scripts/r08_passage_parity.py" "$previous" "$binary" --python "$model_python" --model "$model"
python3 "$scripts/r08_knowledge_eurlex.py" "$binary" --python "$model_python" --model "$model"
```
