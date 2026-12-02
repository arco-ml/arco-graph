# Collaudo della memoria dei tentativi e degli archi documentali

**2 dicembre 2026 · candidato locale per la revisione indipendente.** La prova R05 segue un agente che ritrova una strada già scartata. R04 segue una relazione dalla prima asserzione al ritiro dell’ultima fonte. Entrambe usano il servizio pubblico, su nuovi vault Fjall sintetici. Il confronto include il binario precedente, sul quale sono riproducibili gli scostamenti descritti nella [verifica iniziale](verifica-revisione-gemini.md).

**Esito delle prove di logica.** Tutti i 54 test del workspace sono passati in release su macOS ARM64, compresi HTTP e TLS su loopback, recupero dopo arresto forzato, test generativi e round-trip dei dati precedenti. Superati anche il controllo di formato e Clippy su tutti i target Cargo del workspace con gli avvisi trattati come errori. Le due repliche MCP sul candidato hanno superato le verifiche di R05 e R04 a ogni scala. La fase di sviluppo ha intercettato anche un parametro `limit` rifiutato e un predicato documentale lungo che la traversata nativa respingeva. Il collaudo finale esercita entrambi i casi.

La [verifica delle correzioni successive](correzioni-r04-r05-gate0.md) documenta il seguito dei rilievi sul checkpoint.

## Esito della revisione indipendente del candidato

| Area | Rilievo aperto |
|---|---|
| R05 | Con il problema su `main` e il tentativo nel figlio, la guardia rilegge l’esito corrente dopo il riavvio. La richiesta storica su `main` alla revisione del tentativo viene rifiutata finché una scrittura successiva non avanza il padre. Il catalogo MCP dichiara inoltre parametri che alcuni metodi rifiutano. |
| R04 | Il documento e l’arco nativo scritti con il predicato `Alimenta  Ora` usano chiavi diverse. La stessa tripla lessicale sostenuta da fonti con anelli o scope diversi può produrre due coppie di UID, ciascuna con una citazione, anche per il lettore autorizzato a entrambe. |
| Gate 0 | Copilot ha misurato altri tre p95 di scarto sullo stesso binario, pari a 0,013, 0,013 e 0,012 ms. La prima replica del dossier resta oltre soglia a 8,706 ms. Il benchmark registra 16 scarti per replica e misura l’intera operazione. Per stabilire la causa occorrono tempi separati di attesa del coordinatore e di commit. |

Le prove mirate su vault sintetici hanno riprodotto i due rilievi funzionali di R05 e i due di R04. Le misure Gate 0 nella tabella in fondo al documento sono quelle del collaudo originario. Le tre repliche aggiuntive sono riportate dal revisore.

## Prove da ripetere sul binario

| Passaggio | Osservazione richiesta |
|---|---|
| R05 · Scrittura e rilettura | Il commit di un nodo `Inferred` con orizzonte 9 lo rende interrogabile con entrambi i filtri. Un arco conserva stato, costo, confidenza e attributi. La validazione rifiuta l’intero batch in presenza di metadati invalidi. |
| R05 · Modifica e memoria | Cambiare lo stato di un nodo conserva UID, originale e vista precedente. Ripetere la stessa modifica mantiene la revisione corrente. Un fork con ancora su un problema conserva premessa e motivazione dopo scarto e riavvio. Alla revisione prima dello scarto il tentativo risulta attivo. Un lettore escluso dal ramo riceve la stessa risposta sul problema prima e dopo il tentativo. |
| R05 · Motivo | Un cammino nativo visibile può essere indicizzato dal servizio. Il pattern con l’hash restituisce la radice nella revisione in cui il cammino e gli stati dei testimoni corrispondono. Le citazioni riservate del motore non possono essere generate come normali attributi JSON dall’utente. |
| R04 · Fonti e revoca | Due documenti sostengono una tripla. Le query native trovano lo stesso oggetto delle query documentali. Sostituire le fonti una alla volta conduce da due citazioni a una, poi a nessun arco derivato nella vista corrente. Il fork e la revisione iniziale conservano entrambe. Una tripla scritta anche come arco nativo conserva quella testimonianza indipendente. |
| R04 · Interfacce | Attraversamento, ricerca booleana e vicini locali della federazione includono archi documentali visibili. Il vicino e la lettura della tripla esatta espongono le fonti autorizzate con le rispettive coordinate. La ricerca testuale con `include_native` restituisce passaggi e UID nello stesso snapshot. |
| R04 · Aggiornamento di vault precedenti | La prima apertura indicizza le versioni documentali conservate senza cambiare le revisioni. La seconda apertura riusa l’indice. Il collaudo legge il documento corrente, il fork e le citazioni storiche dopo che una fonte è stata ritirata. |

### Comandi

Dal repository, con Rust 1.90 e Python 3, eseguire i comandi seguenti. La suite HTTP/TLS richiede permesso di aprire porte di loopback. Il benchmark MCP crea e chiude processi del servizio con directory temporanee distinte per ciascuna prova.

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --release --workspace
cargo build --locked --release --workspace
python3 crates/arco-bench/scripts/review_service.py target/release/arco-graphd --expect candidate
```

In questo checkout una copia del binario precedente si trova in `target/review-baseline/`. Chi ripete la prova su un altro computer può indicare il percorso della propria release precedente, compilata per quella piattaforma. I comandi per confronto, upgrade e controllo del motore sono i seguenti.

```sh
python3 crates/arco-bench/scripts/review_service.py target/review-baseline/arco-graphd --expect baseline
python3 crates/arco-bench/scripts/review_service.py target/release/arco-graphd --expect candidate --legacy-binary target/review-baseline/arco-graphd
target/review-baseline/arco-bench --graph-buffer 1000000 5000000
target/release/arco-bench --graph-buffer 1000000 5000000
```

Per ripetere un solo blocco usare `--block r05` o `--block r04`. Come controllo della prova, eseguire entrambi i blocchi con `--expect candidate` sul vecchio binario. R05 deve rilevare l’ancora mancante. R04 deve rilevare l’assenza dell’arco dalla traversata nativa dopo il ritiro della prima di due fonti. [Script del collaudo](../crates/arco-bench/scripts/review_service.py) · [Guida alle API](uso-arco-graphd.md)

## Latenza e memoria del servizio

Quattro esecuzioni in ordine baseline, candidato, candidato, baseline, sullo stesso Mac Apple M2 Pro con 16 GB, macOS 26.3 e Rust 1.90. Ciascuna usa un vault temporaneo nuovo, modalità Buffer e un client MCP stdio. Le celle riportano l’intervallo dei due p95 per binario, in millisecondi. Ci sono 24 campioni a caldo per query e un campione di import per documento. La cache del filesystem resta attiva. Le impronte dei binari e dello script, i p50, p95 e p99 per replica e i tempi dopo riapertura sono nei [risultati completi](misure-r04-r05.json).

| Operazione | Prima, p95 ms | Dopo, p95 ms |
|---|---:|---:|
| Traversata documentale a quattro salti, 100 documenti | 0,679–0,715 | 0,090–0,118 |
| Stessa traversata, 1.000 documenti | 4,961–5,909 | 0,0980–0,0982 |
| Stessa traversata, 5.000 documenti | 31,583–32,978 | 0,078–0,099 |
| Relazioni di un soggetto, 5.000 documenti | 31,892–32,449 | 0,036–0,039 |
| Elenco delle prime 50 relazioni, 5.000 documenti | 32,500–33,018 | 0,370–0,379 |
| Import di un documento con cinque relazioni nel carico da 5.000 | 0,226–0,236 | 0,223–0,239 |
| Ricerca di passaggi e nodi testuali, 5.000 documenti | 114,03–116,05 | 66,14–74,34 |
| Batch con nodo e arco cognitivi | 0,124–0,171 | 0,179–0,241 |
| Fork con richiesta di ancora | 0,071–0,078 | 0,142–0,152 |
| Guardia dopo il riavvio | 0,036–0,054 | 0,047–0,062 |

Il carico più grande comprende 25.000 asserzioni, cinque per documento. La traversata selezionata raggiunge quattro destinazioni. Entrambi i binari restituiscono lo stesso risultato tramite la traversata documentale, con le citazioni. La traversata nativa del candidato raggiunge a sua volta i quattro UID, mentre la baseline ne restituiva zero. Anche il batch cognitivo, il fork e la guardia eseguono più lavoro utile sul candidato. La baseline ignorava i metadati e l’ancora, e la guardia restituiva zero tentativi. La ricerca combinata richiede due chiamate sulla baseline e una sul candidato.

| Picco RSS a 5.000 documenti, processo dedicato | Prima, MiB | Dopo, MiB |
|---|---:|---:|
| Query del grafo | 101,53–102,89 | 84,88–84,91 |
| Caricamento | 59,95–60,08 | 85,42–85,45 |
| Ricerca testuale | 74,42–74,44 | 99,80–99,84 |

Il processo delle query grafiche usa meno memoria. L’import e il processo che esegue le ricerche testuali hanno entrambi un picco superiore di circa 25 MiB. Si tratta del massimo osservato dall’avvio alla chiusura del singolo processo, inclusi apertura del vault e cache. Sul vecchio vault sintetico da 5.000 documenti, `vault_mount` ha richiesto 406,5 ms al primo aggiornamento e 392,7 ms alla successiva apertura. Sono due singole osservazioni.

## Controllo del motore a scala piena

Due esecuzioni per ciascun binario sul dataset sintetico del Gate 0, con 1.000.000 di nodi, 5.000.000 di archi, 8 lettori e 2 scrittori in Buffer. Ogni esecuzione ricrea il vault con il seed `0xa4c00001`. Le colonne sono le singole repliche a cache calda. Le impronte di `arco-bench` e i risultati completi sono nella sezione `gate_0` del [file delle misure](misure-r04-r05.json).

| Operazione | Baseline 1 / 2 | Candidato 1 / 2 | Soglia |
|---|---:|---:|---:|
| Batch da 10.000 archi, p95 ms | 22,050 / 21,608 | 21,995 / 22,301 | < 25 |
| Attraversamento a quattro salti, p95 ms | 0,566 / 0,505 | 0,486 / 0,512 | < 2 |
| Intersezione di tre predicati, p95 ms | 0,444 / 0,344 | 0,442 / 0,473 | < 1,5 |
| Fork, p95 ms | 0,019 / 0,018 | 0,030 / 0,015 | < 1 |
| Discard, p95 ms | 0,030 / 0,014 | **8,706** / 0,018 | < 1 |
| RSS a riposo del processo appena avviato, MiB | 76,27 / 76,30 | 78,00 / 76,20 | < 150 MB |

**Il Gate 0 resta in revisione.** Nella prima replica del candidato lo scarto supera la soglia. La seconda esecuzione con la stessa impronta rientra. Ogni replica misura 16 scarti, quindi il p95 è il massimo della serie. Nel primo giro la mediana dello scarto era 0,009 ms. Il benchmark misura l’intera operazione e questi dati non distinguono l’attesa del coordinatore dal commit dello scarto. Per l’accettazione prestazionale resta da verificare la coda delle latenze con più osservazioni sotto scrittura concorrente. Le prove funzionali di scarto, storico e visibilità sono passate.

Il merge seriale di un ramo con un delta è durato 5,71 / 5,82 s sulla baseline e 5,87 / 5,86 s sul candidato. È una sola osservazione per replica. La scheda R01 comprende il lavoro sul costo del merge.

## Perimetro per la revisione

- Lo scarto qualifica il ramo e conserva la causa. L’agente assegna esplicitamente `DeadEnd` ai singoli nodi interessati prima di chiudere il ramo. La guardia lavora sull’UID del problema nel vault richiesto.
- Una proiezione documentale ha fonti e posizioni. Le proprietà cognitive di un arco e i testimoni di `MotifHash` richiedono un arco nativo. Il pacchetto snapshot attuale continua a rifiutare i metadati che il suo formato non può ripristinare. La relativa evoluzione è R07.
- L’indice conserva supporti immutabili per versione. L’occupazione cresce con le versioni mantenute. La selezione delle fonti attive rispetta la revisione e le ACL. La prova su 5.000 documenti distinti misura un carico diverso dalla sostituzione di uno stesso documento migliaia di volte.
- La federazione usa i supporti documentali nel vault di partenza. Il collaudo HTTP/TLS usa processi locali. La convalida su due macchine fisiche resta F43. Gli esiti di R05 e R04 sono registrati in verifica per la revisione esterna. [Board](board-sviluppo.html)

## Consegna al revisore

Riparti dalle storie R05 e R04 della board e dalla specifica v1.3. Compila il candidato dal checkout ed esegui le prove sopra su vault temporanei. Includi un tentativo fallito che il lettore ristretto non deve vedere e una tripla sostenuta sia da un documento sia da un arco nativo. Verifica gli esiti prima e dopo riavvio, fork e ritiro dell’ultima fonte. Confronta le latenze soltanto fra operazioni che restituiscono lo stesso risultato. Per ogni scostamento indica comando, revisione, permessi, risultato atteso e risultato osservato.
