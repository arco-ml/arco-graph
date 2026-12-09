# R08 · Costo incrementale di un corpus di manuali

> **Storico.** Queste misure sono state fatte con il worker Python di E5, rimosso nella v0.9.0 (oggi E5 è il plugin `arco-e5`, collegato con il [connettore](connettore.md)). Gli script di misura che usavano il worker (`r08_manual_encoder.py`, `r08_persistent_identity.py`, `r08_persistent_reopen.py`) sono nella storia git fino al commit `c13bd27`. Il riuso della cache per passaggio è provato oggi dalle prove di `arco-graphd` (`semantic_encoder::view`, `knowledge_path_only_encodes_visible_segments_and_preserves_cited_source`).

**Sul grafo il lavoro è già in gran parte incrementale. Il costo ripetuto maggiore è nella ricerca semantica.** Su questo banco l’inserimento dei 20 documenti con rinvii già estratti ha richiesto 13,05 ms via MCP. Il reimport identico ha prodotto zero nuove revisioni. Modificare una riga ha richiesto una sola scrittura documentale, ma alla prima domanda E5 ha ricalcolato anche i 663 passaggi invariati. Con i PDF completi, il reimport identico ha inoltre ripetuto il percorso di estrazione prima del controllo di identità.

## Domanda e protocollo

Queste misure descrivono il checkpoint precedente al riuso degli embedding per singolo passaggio. Il nuovo collaudo ripete inserimento, modifica e riapertura sugli stessi 30 manuali. [Confronto prima e dopo](risultati-riuso-embedding-r08.md)

Quanto costa aggiungere 20 documenti con rinvii a un vault che ne contiene già 10? La prova usa il binario release di `arco-graphd` misurato nel pilota precedente, alla revisione di `dev` `d3b5013`, su Apple M2 Pro con 16 GiB di RAM e macOS arm64. Ogni esecuzione parte da un vault Fjall temporaneo con durabilità `Buffer`. Il download dei manuali avviene prima del cronometro.

| Passo | Cosa verificare |
|---|---|
| Caricare i primi 10 documenti | Stabilire revisioni, identità delle entità, archi già consultabili e costo della prima domanda. |
| Aggiungere i successivi 20 | Contare le nuove versioni, i rinvii verso i primi 10 e i passaggi precedenti che il modello codifica di nuovo. |
| Ripresentare gli stessi 20 file | Confrontare revisioni, identità, archi e invocazioni dell’encoder. Misurare il tempo richiesto anche quando la scrittura viene evitata. |
| Ritirare un rinvio da un solo file | Confrontare i risultati correnti con la revisione precedente, verificare gli altri documenti e contare i passaggi ricodificati. |

Il dato di interesse è il costo osservato dal client, comprensivo dei passaggi effettivamente richiesti dall’interfaccia usata. Le scritture documentali e le domande semantiche hanno cronometri separati. La sonda dell’encoder conta separatamente testi dei documenti e domande.

## Inserimento e modifica del grafo

I 30 file Markdown pubblici contengono **40.245 byte e 664 righe non vuote**. Comprendono 26 schede brevi su grafica, audio/video e dati tabellari, due capitoli Data Carpentry sui dati ecologici e due capitoli del manuale di Obsidian. La selezione privilegia i documenti con rinvii testuali verificabili. [Origini, revisioni e distribuzione dei file](../crates/arco-bench/fixtures/r08-incremental-manuals/README.md)

Tempi mediani dell’intero lotto su **tre vault indipendenti** per modalità, in millisecondi. La CLI comprende l’avvio di un processo per file e l’estrazione dall’originale. Le chiamate MCP usano un unico processo montato e comprendono la serializzazione della richiesta e la risposta. Gli input per MCP sono già segmentati in memoria.

| Operazione | CLI su file, profilo nativo | MCP, solo testi | MCP, testi e rinvii espliciti |
|---|---:|---:|---:|
| Prime 10 fonti | 1.116,71 | 15,96 | 17,12 |
| Altre 20 fonti | 263,14 | 12,55 | **13,05** |
| Stesse 20 fonti ripresentate | 190,30 | 4,85 | **4,77** |
| Una riga modificata in una fonte | 13,11 | 0,23 | **0,28** |

- **Copertura.** L’import nativo ha creato i 30 nodi documento e ha riconosciuto **0 rinvii** con queste convenzioni editoriali. Un adattatore esterno del banco ha letto nomi di manuali citati, collegamenti Markdown e wikilink presenti negli originali. Con il catalogo dei nomi già noto, le triple dirette sono passate da 6 a **25**, con 28 citazioni e 11 collegamenti dai nuovi documenti ai primi 10. Ciascuna tripla attesta una menzione. Le identità dei 30 manuali citati e le 30 versioni documentali occupano **60 nodi**.
- **Costo dei rinvii.** Per i 20 file, preparare i dati in RAM ha richiesto altri 0,59 ms con i rinvii e 0,24 ms con la sola segmentazione, mediane di dieci ripetizioni. Il p95 per singolo import MCP con rinvii è stato 1,03 ms su 60 inserimenti. Gli stessi 20 file su un vault inizialmente vuoto hanno richiesto 15,42 ms di mediana, con repliche tra 7,46 e 20,44 ms. La variabilità e la diversa allocazione delle identità impediscono di isolare da questa differenza una penalità per la presenza dei primi 10.
- **Idempotenza e storico.** Ripresentando i 20 originali si sono evitate tutte e 20 le nuove revisioni. Ritirare il riferimento a `magick` dalla riga 4 di `convert` ha creato una sola nuova versione. Sono rimasti 24 archi e 27 citazioni. Tutti i 30 UID concettuali sono rimasti uguali. La revisione precedente ha restituito sia il riferimento ritirato sia i byte originali. [Risultati completi](misure-r08-manuali/scritture.json)

### Quando i nuovi documenti portano nomi prima sconosciuti

Nel secondo esperimento, l’adattatore ha potuto risolvere i rinvii solo verso i titoli già consegnati. All’inizio ha trovato 2 archi. Dopo l’arrivo degli altri 20, gli archi erano 21. Quattro rinvii scritti nelle fonti iniziali avevano ora una destinazione disponibile. Per esempio, la riga 4 di `vlc` rimandava a `mpv`, appena aggiunto.

Su tre repliche, rileggere i dieci originali in RAM per individuare quelli interessati è costato **1,04 ms** di mediana. Solo tre fonti richiedevano una nuova versione, per **1,80 ms** di scritture via MCP. Il risultato ha raggiunto le stesse 25 triple e 28 citazioni del banco con catalogo noto. Ventisette versioni documentali e tutti i 30 UID concettuali sono rimasti uguali. Questo recupero dei rinvii è stato eseguito dall’adattatore del banco. Per un corpus grande, contano sia il costo di individuare le fonti interessate sia quello di aggiornarle. [Fonti aggiornate, righe recuperate e tempi](misure-r08-manuali/catalogo.json)

## Costo del modello dopo le scritture

Una sonda di laboratorio ha contato le chiamate effettive a `SentenceTransformer.encode` su CPU. Per ogni passaggio ha confrontato l’impronta del testo con le occorrenze presenti prima della scrittura. Il cronometro del client MCP include questa strumentazione. Nell’intero lotto da 20 l’hashing della sonda è costato circa 0,32 ms alla prima domanda.

| Operazione prima della domanda | Passaggi visibili | Passaggi codificati | Di cui già presenti con testo identico | Prima domanda | p95 delle 8 successive |
|---|---:|---:|---:|---:|---:|
| Prime 10 fonti | 325 | 325 | 0 | 8,05 s | 23,36 ms |
| Aggiunta delle altre 20 | 664 | 664 | 325 | **5,66 s** | 24,01 ms |
| Reimport identico delle 20 | 664 | 0 | 0 | **21,94 ms** | 22,09 ms |
| Cambio di una riga | 664 | 664 | **663** | **5,59 s** | 23,21 ms |
| Riapertura del processo | 664 | 664 | 664 | **9,74 s** | 24,04 ms |

Durante le scritture sono stati codificati **zero** passaggi e i pesi del modello sono stati caricati una sola volta per processo. È la prima domanda successiva che paga la ricostruzione della matrice. Nella prova della singola modifica, la sola codifica dei passaggi ha occupato 5,57 s. Il picco RSS del worker E5 è arrivato a 1.448,5 MiB. Le letture sono seriali, nello stesso vault pubblico. Il p95 su otto letture coincide con il massimo osservato.

In un secondo vault, una domanda dopo ognuna delle 20 aggiunte ha richiesto **75,76 s** complessivi, con **8.707 passaggi codificati**, di cui **8.368** già presenti alla lettura precedente. La sola inferenza sui passaggi ha occupato 75,29 s, quella sulle 20 domande 0,44 s. I due calendari hanno restituito la stessa risposta alla fine del lotto. [Conteggi, tempi e impronte del modello](misure-r08-manuali/encoder.json)

**A parità di venti domande**, eseguirle tutte dopo l’inserimento dei venti manuali ha richiesto **6,12 s** complessivi in una replica dedicata, 5,68 s per la prima e 0,45 s in totale per le successive diciannove. Con le domande intercalate il tempo cumulativo di lettura è stato **12,37 volte maggiore**. Le letture intermedie permettono di consultare subito ogni nuova fonte. Le letture a lotto osservano tutte il corpus finale. Le scritture sono cronometrate separatamente e questi tempi riguardano un singolo lettore su questa macchina. [Venti domande sul lotto completo](misure-r08-manuali/encoder-lotto-20-domande.json)

## Reimport di due manuali PDF completi

Il test complementare usa gli originali PDF del manuale introduttivo QGIS 3.40 e del manuale PGFPlotsTable. In ciascuno di tre nuovi vault, la CLI ha importato i due documenti e poi li ha riletti identici. Le misure includono lettura, estrazione, apertura del vault e chiamata al motore. I PDF sono un banco separato per l’ingresso da file. [Manuale QGIS](https://docs.qgis.org/3.40/pdf/en/QGIS-3.40-GentleGISIntroduction-en.pdf) · [Manuale PGFPlotsTable](https://mirrors.ctan.org/graphics/pgf/contrib/pgfplots/doc/pgfplotstable.pdf)

| PDF | Pagine | Byte | Primo import, mediana | Reimport identico, mediana | Picco RSS CLI nei reimport |
|---|---:|---:|---:|---:|---:|
| QGIS · introduzione alla cartografia | 107 | 17.175.830 | 1,65 s | **645 ms** | 671 MiB |
| PGFPlotsTable · tabelle di dati | 72 | 630.800 | 621 ms | **601 ms** | 98 MiB |

Entrambi i reimport hanno restituito lo stesso UID e la stessa revisione con `written: false`. Il profilo nativo ha prodotto zero asserzioni su questi due manuali. Il costo osservato dimostra che evitare un nuovo commit lascia ancora da sostenere il lavoro preliminare della CLI. Questi tempi misurano il percorso completo. Per attribuirli ai singoli stadi servirebbe una sonda fra parser, preparazione della richiesta e controllo dell’identità. [Tre repliche, impronte, ricevute e RSS](misure-r08-manuali/pdf.json)

## Come leggere la ripetizione del lavoro

L’import CLI legge il file, estrae segmenti e asserzioni e chiama il motore. Il motore calcola l’impronta dell’input completo e, se coincide con la versione attiva per quella chiave, restituisce la versione esistente. Quando cambia la fonte, conserva gli UID delle entità ancora valide e scrive una nuova versione del documento, compresi l’indice testuale e le asserzioni di quella fonte. Le versioni precedenti consentono le letture storiche. Quindi un reimport identico ha un costo di lettura e confronto, mentre una modifica comporta anche lavoro sulle parti invariate di quel documento. [Import CLI](../crates/arco-graphd/src/main.rs) · [Scrittura documentale](../crates/arco-core/src/corpus.rs) · [Proiezione degli archi](../crates/arco-core/src/projection.rs)

E5 usa pesi locali già addestrati. Alla domanda, il worker confronta l’impronta dell’intera sequenza dei testi visibili con quella dell’ultima matrice in memoria. Se l’impronta cambia, una sola chiamata a `encode` può contenere tutti i passaggi del vault visibili a quel lettore. Per questo la prova conteggia i passaggi effettivamente inviati al modello e quelli già presenti alla lettura precedente. Worker C1 (`semantic_worker.py`, rimosso nella v0.9.0; nella storia git fino a `c13bd27`) · [Collaudo precedente dei percorsi con fonti](risultati-percorso-conoscenza-r08.md)

## Prossima ottimizzazione da verificare

1. **Riusare gli embedding per passaggio.** A parità di modello, tokenizer, prefisso e regole di codifica, l’edit di una riga dovrebbe richiedere al massimo una nuova codifica documentale. Il controllo di accettazione confronta ordine, punteggi e citazioni con il ricalcolo completo e ripete le prove con due lettori, ritiro e storico. Le fonti autorizzate vanno selezionate separatamente per ogni vista.
2. **Anticipare il controllo dei file identici.** Il reimport di un PDF può evitare il parser quando coincidono originale e tutti gli input che determinano la derivazione, incluso il profilo e la sua versione. Un cambio delle regole o una richiesta esplicita di ricalcolo deve ancora poter aggiornare le asserzioni.
3. **Conservare i rinvii in attesa di destinazione.** Un indice dei riferimenti non ancora risolti permetterebbe di individuare direttamente le fonti da riesaminare all’arrivo del relativo titolo. Il collaudo con catalogo crescente identifica le tre fonti che un indice di questo tipo dovrebbe selezionare. [Board di sviluppo](board-sviluppo.html)

## Replica

Eseguire i comandi dalla radice del clone su una macchina POSIX, con gli stessi pesi E5 e le versioni Python del pilota. Usare una directory locale per i documenti pubblici e sostituire i due percorsi del modello e del suo interprete. I cinque rapporti sono scritti su stdout. Per i PDF il banco verifica gli SHA-256 prima della misura. Se un editore aggiorna il file allo stesso URL, la replica esatta richiede l’edizione con l’impronta indicata. [Ambiente E5](../crates/arco-bench/fixtures/r08-recupero-eurlex/README.md)

```sh
cargo build --locked --release -p arco-graphd
manuals=$(mktemp -d)
scripts=crates/arco-bench/scripts
binary=target/release/arco-graphd
model_python=/percorso/venv/bin/python
model=/percorso/e5-base
python3 crates/arco-bench/fixtures/r08-incremental-manuals/prepare.py "$manuals"
python3 "$scripts/r08_manual_writes.py" "$binary" "$manuals"
python3 "$scripts/r08_manual_catalog.py" "$binary" "$manuals"
python3 "$scripts/r08_manual_encoder.py" "$binary" "$manuals" --python "$model_python" --model "$model"
python3 "$scripts/r08_manual_encoder.py" "$binary" "$manuals" --python "$model_python" --model "$model" --batch-20-queries-only
curl -fL 'https://docs.qgis.org/3.40/pdf/en/QGIS-3.40-GentleGISIntroduction-en.pdf' -o "$manuals/gis-introduction.pdf"
curl -fL 'https://mirrors.ctan.org/graphics/pgf/contrib/pgfplots/doc/pgfplotstable.pdf' -o "$manuals/pgfplotstable.pdf"
python3 "$scripts/r08_manual_pdfs.py" "$binary" "$manuals"
```
