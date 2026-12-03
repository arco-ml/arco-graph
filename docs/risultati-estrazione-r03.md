# R03 · Quanto estrae Arco Graph su documenti di domini nuovi?

**3 dicembre 2026.** Il binario di partenza ha recuperato **11 relazioni su 42**, tutte dichiarate in quattro tabelle tipizzate e tutte citate alla riga corretta. Nei 15 documenti in prosa ha estratto **0 delle 31 relazioni attese**. Il precedente 11/11 nei tre ambiti del pilota descrive quindi l’efficacia delle regole sugli esempi coperti. Per un nuovo dominio, chi vuole usare oggi le relazioni nel grafo deve fornire le triple strutturate o un estrattore adatto alla sua prosa. [Campione e inventario del pilota](risultati-estrazione-multi-ambito.md) · [Misure R03](misure-estrazione-r03.json)

## Campione e criterio di valutazione

Un agente separato dallo sviluppo ha scelto i testi e annotato soggetto tipizzato, predicato diretto, oggetto tipizzato, documento e riga prima di vedere codice o risultati dell’estrattore. Abbiamo congelato le annotazioni con SHA-256 `6909e945fded7af937d33c5b8590d3345061e45a6ae535b34e7f7b748373a7de`. La prova ha usato il binario release di `3679113` e vault Fjall temporanei. Gli input del parser comprendevano solo nome file e testo. Gli estratti e gli adattamenti hanno un riferimento verificabile alla fonte nella fixture. [Corpus e protocollo congelati](../crates/arco-bench/fixtures/r03-blind.json)

| Materiale presentato al parser | Documenti | Relazioni annotate | Ritrovate con fonte e riga | Falsi positivi |
|---|---:|---:|---:|---:|
| Estratti letterali brevi da fonti pubbliche | 5 | 7 | 0 | 0 |
| Prosa originale adattata da fonti pubbliche | 7 | 19 | 0 | 0 |
| Prosa di prova scritta per R03 | 3 | 5 | 0 | 0 |
| Tabelle Markdown di prova con estremi già tipizzati | 4 | 11 | 11 | 0 |
| **Totale** | **19** | **42** | **11** | **0** |

Il recupero micro è **26,19%**. La precisione micro è **100% sulle 11 risposte emesse**. Per la sola prosa la precisione è indefinita, perché il numeratore e il denominatore sono entrambi zero. La media del recupero per documento è 22,22% sui 18 documenti con almeno una relazione attesa. Il diciannovesimo contiene solo trappole negative. Nessuna delle 14 relazioni proibite è comparsa. Controlliamo separatamente identità della tripla e provenienza della citazione. Per gli esempi presenti, i due conteggi coincidono. [Valutatore riproducibile](../crates/arco-bench/scripts/r03_evaluate.py)

Per esempio, nella prova in italiano il grafo ha attribuito correttamente l’acqua all’aiuola Lunga tramite la riga 5 della tabella di `r03-18-giornale-di-campo.md`. Nella prosa di `r03-13-laboratorio.md` ha perso il legame fra la ceramista Ada Verri e il servizio Nebbia, dichiarato alla riga 3. Nella prosa inglese di `r03-01-ceres.md` ha perso anche la scoperta di Cerere da parte di Giuseppe Piazzi, dichiarata alla prima riga.

I 19 input contengono complessivamente 3.887 byte UTF-8. Gli esempi sono brevi, l’annotazione ha un solo autore e i testi pubblici sono estratti o adattamenti. I risultati misurano il recupero dei fatti nel vocabolario annotato su questo campione. Una stima per il corpus OneDrive o per documenti lunghi richiede un campione separato. Dopo la pubblicazione, questi esempi servono come regressione per i futuri estrattori.

## Profili e compatibilità dei vault

Il parser di `arco-doc` si occupa di segmenti, coordinate e tabelle esplicite. Le regole di elettronica, software e banche del pilota sono nel crate opzionale `arco-extract-profiles`. La scelta è persistente nella configurazione di ciascun vault. Un’app Rust può aggiungere regole sugli eventi tramite `extract_with_rules`. Un processo esterno può presentare asserzioni e segmenti attraverso `corpus_import`. L’integrazione con un modello AI per proporre relazioni da prosa libera resta un lavoro distinto. [Guida alla selezione dei profili](uso-arco-graphd.md#scegliere-le-regole-di-estrazione) · [Eventi disponibili](../crates/arco-proto/src/extraction.rs)

Come controllo positivo separato abbiamo usato quattro documenti sintetici dei domini già coperti. La versione precedente, il candidato predefinito e il candidato con `compatibility` esplicito hanno recuperato le stesse **10 citazioni su 10** in otto round ciascuno. Con `structural` è rimasta **1 su 10**, l’unica tripla dichiarata nella tabella tipizzata. Sul campione cieco tutti e quattro i modi hanno prodotto le stesse 11 risposte. [Controlli storici riproducibili](../crates/arco-bench/fixtures/r03-compatibility.json)

Abbiamo preparato un vault con il binario precedente in modalità `SyncAll`, con un Markdown BOM/CRLF, un TXT, un PDF testuale di due pagine e un XLSX. Il candidato ha riaperto il vault e reimportato le quattro fonti sia con la configurazione precedente sia con `compatibility` esplicito. Originali, UID, revisioni, relazioni e citazioni coincidevano e nessuna reimportazione ha scritto una revisione.

| Sullo stesso originale | Markdown | TXT | PDF | XLSX | Triple distinte nel vault |
|---|---:|---:|---:|---:|---:|
| Asserzioni prima, o con profilo compatibile | 3 | 3 | 3 | 2 | 10 |
| Asserzioni dopo reimportazione con profilo strutturale | 1 | 0 | 1 | 1 | 2 |

Le due triple distinte correnti hanno ancora tre citazioni. Il fork aperto prima del cambio e la precedente revisione di `main` hanno continuato a restituire l’intero risultato originario. La configurazione da sola lascia disponibili le vecchie prove, mentre una reimportazione esplicita ricalcola le asserzioni. Abbiamo ripetuto l’aggiornamento su una copia classificata `Secret`, scope 2, nel suo ramo riservato. L’operatore abilitato ha ritrovato le citazioni precedenti nella revisione storica. La sessione pubblica ha mantenuto la stessa risposta su `main` e ha ricevuto un errore interrogando il ramo riservato. Il collaudo ha esercitato anche `derive`, `sync`, la ripetizione idempotente e il rifiuto della scrittura per una sessione di sola lettura. [Prova di passaggio fra release](../crates/arco-bench/scripts/r03_upgrade.py)

## Latenza e memoria

Abbiamo alternato l’ordine delle quattro configurazioni in quattro round sul campione cieco, creando un nuovo vault Fjall in modalità `Buffer` per ogni esecuzione. Ogni import comprende avvio del processo CLI, apertura e scrittura del vault, e uscita. Per `corpus_relations` il cronometro parte dopo l’inizializzazione MCP su stdio. Una prima query apre il vault nel processo, seguita da dieci letture nello stesso processo. La cache del sistema operativo resta attiva. Le colonne del candidato usano **lo stesso eseguibile** con tre configurazioni.

| Misura sul campione cieco | Prima | Candidato, default | Candidato, `compatibility` | Candidato, `structural` |
|---|---:|---:|---:|---:|
| Primo import con creazione del vault, p95 ms (4) | 1.070 | 1.081 | 1.092 | 1.252 |
| Import successivo con riapertura, p50 ms (72) | 19,660 | 20,081 | 20,030 | 20,663 |
| Import successivo con riapertura, p95 ms (72) | 31,356 | 36,664 | 33,651 | 36,453 |
| Prima query dopo riapertura, p95 ms (4) | 10,743 | 11,297 | 10,415 | 10,846 |
| Query a caldo, p95 ms (40) | 0,153 | 0,167 | 0,149 | 0,156 |
| Picco RSS processo di import, MiB | 5,84 | 5,88 | 5,86 | 5,78 |
| Picco RSS processo di query, MiB | 5,55 | 5,78 | 5,73 | 5,67 |

Il p95 dell’import su vault esistente è salito di **5,31 ms** fra versione precedente e candidato predefinito. Il p50 è salito di 0,42 ms. Il profilo compatibile esplicito esegue le stesse regole del default e ha misurato un p95 intermedio, 33,65 ms. Con quattro round, il p95 sul primo import e sulla prima query è il massimo osservato. Queste latenze includono il lavoro del servizio e del filesystem. Il tempo CPU del parser è solo una componente del costo misurato. Sui quattro controlli storici il p95 degli import successivi è passato da 38,43 a 40,10 ms e il p95 della query a caldo da 0,210 a 0,212 ms, mantenendo le stesse dieci citazioni. [Campioni grezzi, ordine e memoria per processo](misure-estrazione-r03.json)

## Ripetere le verifiche

La suite Rust release del workspace ha superato 81 test. Sono passati anche i quattro test del valutatore, il controllo dei due profili per vault nella build senza feature predefinite, `cargo fmt --all -- --check` e Clippy con i warning trattati come errori. La board registra R03 come completata. [Board di sviluppo](board-sviluppo.html)

Compilare in release la revisione `3679113d50fe2a3df6540f2f173aa4cfafb97a13` e il candidato in due checkout con Rust 1.90. Impostare `BASELINE` e `CANDIDATE` sui rispettivi eseguibili. Dalla radice del candidato si possono ripetere il confronto a quattro configurazioni, i controlli storici e il collaudo di aggiornamento con questi comandi.

```sh
python3 crates/arco-bench/scripts/r03_evaluate.py "$CANDIDATE" crates/arco-bench/fixtures/r03-blind.json \
  --compare-baseline "$BASELINE" --rounds 4 --sha256 6909e945fded7af937d33c5b8590d3345061e45a6ae535b34e7f7b748373a7de
python3 crates/arco-bench/scripts/r03_evaluate.py "$CANDIDATE" crates/arco-bench/fixtures/r03-compatibility.json \
  --compare-baseline "$BASELINE" --rounds 8 --sha256 aebdb0609568a0b6eb0190ef435ef59d4b9eeeff59be39a0c11a8521fead1f8e
python3 crates/arco-bench/scripts/r03_upgrade.py "$BASELINE" "$CANDIDATE"
cargo test --locked --release --workspace
cargo test --locked --release -p arco-graphd --no-default-features --test transports \
  import_selects_the_configured_profile_for_each_vault -- --exact
```
