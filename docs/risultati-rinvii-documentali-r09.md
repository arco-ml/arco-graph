# R09-LINK · Quanto costa aggiungere un manuale che gli altri citano?

Con 10 manuali nel vault, due coppie di documenti erano già collegate. Dopo l’import dei successivi 20 sono diventate consultabili **25 coppie direzionali, con 28 citazioni di riga**. Quattro rinvii provenivano da tre manuali già presenti. L’import ha scritto 20 documenti e le tre fonti precedenti hanno conservato UID e revisione.

| Operazione | Revisioni documentali scritte | Revisione del vault | Coppie visibili | Citazioni |
|---|---:|---:|---:|---:|
| Primi 10 manuali | 10 | 10 | 2 | 2 |
| Aggiunta di 20 manuali | 20 | 30 | 25 | 28 |
| Ripetizione degli stessi 20 file | 0 | 30 | 25 | 28 |
| Ritiro di un rinvio da `convert` alla riga 4 | 1 | 31 | 24 | 27 |

## Dove sono comparsi i quattro rinvii

| Fonte originaria | Destinazione arrivata nel secondo lotto | Riga della fonte |
|---|---|---:|
| `magick` | `convert` | 4 |
| `magick` | `mogrify` | 5 |
| `magick-convert` | `convert` | 4 |
| `vlc` | `mpv` | 4 |

Ogni import è passato dalla CLI ordinaria. Il motore ha ricevuto un originale e la sua chiave logica per volta. Il banco ha eliminato la copia di input dopo ciascuna chiamata e ha confrontato separatamente i risultati con le 28 righe attese. Il profilo editoriale tldr spiega 23 coppie, un link Markdown di Data Carpentry e un wikilink di Obsidian ne spiegano una ciascuno. I 30 originali congelati occupano **40.245 byte** e contengono 664 righe non vuote. [Originali e procedura](../crates/arco-bench/fixtures/r08-incremental-manuals/README.md)

## Quale lavoro viene ripetuto

Durante l’import il motore registra nella transazione del documento le sue destinazioni letterali, le righe e i suoi alias. Quando arriva il destinatario sono necessarie **zero riletture di altre fonti per riconciliare il rinvio**. Il test del motore rende illeggibili i metadati di una fonte estranea e verifica sia l’import sia la ricerca inversa. Il replay deve comunque leggere i 20 file presentati e confrontarli con la rispettiva versione corrente. [Test del motore](../crates/arco-core/src/document_links.rs)

Il costo della risoluzione si paga in lettura. Una domanda sui rinvii entranti di `mpv` usa l’indice inverso e verifica i candidati nella vista richiesta. Un titolo con due destinazioni visibili resta in sospeso. Il collaudo ha confrontato gli UID e le revisioni di ogni citazione, le risposte storiche dopo il ritiro e i percorsi a uno o due salti con i rispettivi permessi. L’estratto che accompagna un percorso deriva dalla riga fisica anche quando il segmento indicizzato dal chiamante è una parafrasi. [Test su rami e revisioni](../crates/arco-core/tests/document_references.rs) · [Test sui percorsi citati](../crates/arco-core/tests/evidence_paths.rs)

La sintassi Markdown viene letta da `pulldown-cmark 0.13.6` con le funzionalità predefinite disattivate. Il lock aggiunge questo parser e la dipendenza transitiva `unicase`. La risoluzione delle chiavi, l’indice persistente, i filtri di visibilità e le sonde restano nel progetto. La procedura funziona senza un modello AI. [Parser e casi di prova](../crates/arco-doc/tests/document_links.rs)

## Tempi e memoria

Il confronto usa `c38b6a2` come base e `0e8d1f5` per R09-LINK. Entrambi leggono gli stessi file in un vault Fjall temporaneo con durabilità `Buffer`. Ogni chiamata avvia un nuovo processo CLI. Sono inclusi lettura, estrazione, apertura del vault e risposta. La preparazione dei file e il confronto con le attese sono esterni al cronometro. La base produceva zero rinvii nativi sui manuali.

Mediane di cinque repliche per versione su macOS 26.3 arm64, alternando l’ordine dei due binari. Il primo lotto include la creazione del vault. Per la memoria, ogni replica registra il picco RSS massimo di un singolo processo di import nel lotto.

| Operazione | Prima, ms | Con rinvii, ms | RSS prima, MiB | RSS con rinvii, MiB |
|---|---:|---:|---:|---:|
| Primi 10 manuali | 1.184,73 | 1.184,06 | 6,83 | 7,31 |
| Aggiunta di 20 | 378,51 | 385,35 | 7,27 | 7,83 |
| Ripetizione di 20 | 291,95 | 299,95 | 6,94 | 7,50 |
| Modifica di una riga | 17,36 | 17,31 | 6,69 | 7,23 |

Per aggiungere i 20 file, la differenza tra mediane è **+6,84 ms sull’intero lotto (+1,8%)**. Le cinque misure vanno da 374,44 a 394,37 ms per la base e da 380,90 a 396,65 ms con i rinvii. Gli intervalli osservati si sovrappongono. Lo spazio occupato dai file del vault dopo l’ultima modifica è passato da 439.385 a 457.800 byte (+18.415 byte).

Dopo l’aggiunta, elencare tutte le 28 citazioni ha richiesto **15,41 ms**. Dopo la correzione, chiedere chi cita `mpv` ha richiesto **8,74 ms** e seguire `references_document` da `vlc` con `graph_traverse` ha richiesto **8,75 ms**. Sono mediane comprensive dell’avvio del processo. Cinque repliche su schede brevi con un solo scrittore descrivono questo carico. Scala Gate 0, concorrenza e import di PDF lunghi richiedono misure dedicate. [Dati grezzi, impronte e repliche](misure-rinvii-documentali-r09.json)

## Riproduzione e perimetro

Dalla radice del repository, dopo aver preparato gli originali con `prepare.py` e compilato i due binari in release, eseguire il banco passando i rispettivi percorsi.

```sh
python3 crates/arco-bench/scripts/r09_manual_links.py /percorso/r09/arco-graphd /percorso/manuali \
  --baseline-binary /percorso/c38b6a2/arco-graphd --repeats 5
```

Il commit del motore ha superato **116 test Rust in release** e **83 test Python R08**, oltre a Clippy su tutti i target e alla compilazione di `arco-graphd` senza le feature predefinite. La board distingue R09-LINK dalla sincronizzazione di intere cartelle. Restano aperti frontmatter, rinomine ed eliminazioni da filesystem, e trasferimento dei selettori tramite `.arcopack`. [Board](board-sviluppo.html) · [Contratto consumatori](contratto-consumatori.md)
