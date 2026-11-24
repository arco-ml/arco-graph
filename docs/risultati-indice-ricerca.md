# Arco Graph · Indice di ricerca persistente

## Ricerca sul corpus reale

Su Apple M2 Pro, il vault Fjall locale `onedrive-s33-doc` era in modalità Buffer. La sessione `catalogo` ha interrogato il ramo 3 alla revisione 232, con 56 documenti elaborati. Il client ha alternato il binario precedente e quello nuovo, invertendo l’ordine a ogni coppia sullo stesso vault già preparato. Il binario precedente ricostruisce l’indice in memoria. Per versione ha avviato 30 processi distinti, misurato la prima richiesta MCP su stdio e inviato altre 30 richieste nello stesso processo. Ha usato `corpus_search` con query `ESP32` e limite predefinito di 50 risultati.

| Misura | p50 prima | p95 prima | p50 dopo | p95 dopo | Soglia p95 |
|---|---:|---:|---:|---:|---:|
| Prima ricerca dopo il riavvio | 429,57 ms | 576,19 ms | 48,05 ms | **63,88 ms** | < 100 ms |
| Ricerca a caldo | 0,552 ms | 1,177 ms | 0,553 ms | **0,745 ms** | < 1 ms |
| Avvio fino alla risposta MCP `ping` | 4,78 ms | 9,13 ms | 4,45 ms | 7,21 ms | — |
| Avvio fino ai primi risultati | 434,81 ms | 580,06 ms | 53,00 ms | 69,09 ms | — |
| Memoria residente dopo le ricerche | 44,16 MiB | 45,36 MiB | 29,84 MiB | 30,91 MiB | — |

La prima ricerca include apertura del vault, caricamento dell’indice e risposta ricevuta e decodificata dal client. La cache del filesystem macOS è rimasta attiva. Il p95 usa il rango più vicino ed è calcolato su 30 riavvii e 900 richieste a caldo per binario. Il precedente valore di 403,47 ms era una singola prima richiesta. In questa prova il valore massimo della prima ricerca scende da 611,10 a 80,48 ms. Un singolo avvio MCP dopo la modifica ha impiegato 467,06 ms, portando il massimo da avvio a primi risultati a 547,54 ms.

La preparazione iniziale del vault esistente ha richiesto **1,66 s** incluso il flush. Lo spazio allocato del vault, misurato con `du -sk`, è passato da **488,46 a 498,89 MiB** subito dopo l’operazione, per un incremento di circa **10,44 MiB**.

## Costo delle scritture

Per ogni combinazione di dimensione, operazione e binario sono state misurate 32 richieste `corpus_import` su documenti sintetici, in vault Fjall temporanei e separati. Ogni documento ha segmenti da 1 KiB. Il test include invio e decodifica MCP e commit in Buffer. Il vault era già montato, i payload erano già serializzati e il flush finale era fuori dalla misura.

| Operazione | p50 prima | p95 prima | p50 dopo | p95 dopo |
|---|---:|---:|---:|---:|
| Import 2 KiB | 0,19 ms | 1,17 ms | 0,45 ms | 3,83 ms |
| Sostituzione 2 KiB | 0,20 ms | 0,62 ms | 0,40 ms | 0,80 ms |
| Import 120 KiB | 6,45 ms | 13,55 ms | 13,39 ms | 24,72 ms |
| Sostituzione 120 KiB | 6,45 ms | 13,20 ms | 13,33 ms | 19,06 ms |

Il costo della costruzione dei trigrammi e dei vettori passa dalla prima ricerca alla scrittura della singola versione. Il ritiro usa la visibilità del nodo documento alla revisione richiesta e conserva i dati derivati per lo storico.

## Equivalenza e riapertura

- Sul ramo 3, sette risposte MCP identiche tra i due binari coprono ricerca esatta, limiti, Unicode, query vuota e similarità. Il confronto include ordine, punteggi, estratti, pagina o riga, documento e revisione.
- Sul corpus reale, nove risposte CLI coincidono byte per byte. Sono state confrontate ricerca `ESP32`, ricerca `OLED` e similarità `ESP32 OLED` sul ramo 3 a revisione 232, sul fork 4 a revisione 234 e sullo stesso fork alla revisione storica 233.
- Le prove di riapertura verificano che l’indice preparato per versioni precedenti sia disponibile su disco e che la preparazione ripetuta lasci invariata la revisione. I test coprono sostituzione, ritiro, merge, fork e revisioni precedenti.
- L’inserimento di un documento Secret in uno scope riservato lascia identiche le risposte di ricerca e similarità di un profilo pubblico riavviato. Il profilo autorizzato trova la fonte riservata con le sue coordinate.

L’indice è archiviato in `ks_corpus`, con chiave derivata dalla stessa versione del documento e con compressione LZ4. Il servizio verifica ramo, revisione e visibilità del nodo prima di caricare l’indice. La migrazione dei vault precedenti è un comando locale di gestione. [Guida operativa](uso-arco-graphd.md)

Verificati 34 test release su tutto il workspace, il formato Rust, Clippy con avvisi trattati come errori, la sintassi della board e i suoi collegamenti.

I campioni e gli script eseguiti sul Mac sono in `/tmp/arco-search-goal`. Le misure delle query sono in `paired.json`, quelle delle scritture in `updates.json` e le verifiche storiche in `history-check.json`.
