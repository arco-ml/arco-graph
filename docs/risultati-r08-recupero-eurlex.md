# R08 Fase A · Primo confronto sul recupero di passaggi reali

4 dicembre 2026. **In questo pilota bilingue si mantiene C1 in entrambe le classi di domanda.** Con E5-base e la codifica della domanda, almeno un passaggio giudicato pertinente compare fra i primi dieci per 13 domande ordinarie su 16 e per 15 domande con termine tecnico su 16. L’espansione dei tre semi lessicali C5-base raggiunge rispettivamente 0/16 e 1/16. Il risultato riguarda il recupero dei testi e lascia aperta la qualità dell’estrazione degli archi. [Risultati per domanda e misure](misure-r08-recupero-eurlex/measures.json) · [Riesame separato delle relazioni](risultati-r08-rel-01-v2-b0.md)

## Banco e regola di decisione

Il commit `d9a084c` congela 689 passaggi dei 212 articoli in inglese di AI Act e GDPR, 32 domande italiane e le soglie. Le 16 domande ordinarie e le 16 con termine tecnico provengono da un precedente esperimento con giudizi sull’articolo. Prima di calcolare le nuove classifiche sono stati giudicati i passaggi degli articoli bersaglio, con 59 associazioni domanda-passaggio. Il grado 2 indica la risposta centrale, il grado 1 un sostegno parziale. Un altro articolo potrebbe contenere sostegno aggiuntivo. Il banco valuta il testo degli articoli delle edizioni originali della Gazzetta ufficiale e serve a misurare il recupero bilingue. Il corpus operativo S e le sue domande indipendenti restano una prova successiva. [Protocollo, fonti e replica](../crates/arco-bench/fixtures/r08-recupero-eurlex/README.md) · [Giudizi con motivazioni](../crates/arco-bench/fixtures/r08-recupero-eurlex/questions.json)

Per ciascun encoder e ciascuna classe C5 sostituisce C1 se raggiunge nDCG@10 ≥ 0,50 **e** il limite inferiore al 95% del rapporto C5/C1 è ≥ 0,95. Il confronto appaia le stesse domande con 10.000 ricampionamenti. Ogni classe comprende 16 domande. Il controllo riporta anche recall@50 e la frequenza di almeno un risultato pertinente nei primi dieci. [Protocollo congelato](../crates/arco-bench/fixtures/r08-recupero-eurlex/protocol.json)

## Qualità e tempo della domanda

| Metodo | Classe | nDCG@10 | Recall@50 | Domande con riscontro @10 | p95 a caldo |
|---|---|---:|---:|---:|---:|
| C0 lessicale nativo | Ordinaria | 0,000 | 0,156 | 0/16 | 0,13 ms |
| C1 E5-small | Ordinaria | 0,382 | 0,688 | 11/16 | 9,90 ms |
| C5 E5-small | Ordinaria | 0,000 | 0,021 | 0/16 | 0,81 ms |
| C1 E5-base | Ordinaria | 0,553 | 0,906 | 13/16 | 26,87 ms |
| C5 E5-base | Ordinaria | 0,000 | 0,021 | 0/16 | 1,32 ms |
| C0 lessicale nativo | Termine | 0,095 | 0,375 | 3/16 | 0,13 ms |
| C1 E5-small | Termine | 0,570 | 0,854 | 15/16 | 9,97 ms |
| C5 E5-small | Termine | 0,063 | 0,188 | 2/16 | 0,84 ms |
| C1 E5-base | Termine | 0,620 | 0,917 | 15/16 | 27,21 ms |
| C5 E5-base | Termine | 0,030 | 0,250 | 1/16 | 1,35 ms |

Il 95% bootstrap del rapporto C5/C1 è [0,000; 0,000] sulle ordinarie con entrambi gli encoder. Per i termini è [0,000; 0,282] con small e [0,000; 0,149] con base. C0 fornisce tre semi per ciascuna domanda. Fra i primi tre compare un passaggio giudicato pertinente per **0/16** ordinarie e **2/16** con termine tecnico. La sola disponibilità di tre semi è quindi un criterio insufficiente per avviare l’espansione su questi testi. Anche C1-small sulle ordinarie si ferma a 0,382. [Classifica C0](misure-r08-recupero-eurlex/c0.json) · [C1 small](misure-r08-recupero-eurlex/small-c1.json) · [C5 small](misure-r08-recupero-eurlex/small-c5.json) · [C1 base](misure-r08-recupero-eurlex/base-c1.json) · [C5 base](misure-r08-recupero-eurlex/base-c5.json)

C0 usa la similarità lessicale nativa su uno snapshot pubblico Fjall riaperto. Su macOS arm64, l’importazione fino al flush e alla chiusura ha richiesto 1,409 s, la riapertura con caricamento dell’indice 62,72 ms. Due esecuzioni del comando hanno restituito classifiche identiche. C1 include inferenza CPU locale e scansione esatta. Per C5 il tempo somma la misura nativa C0 della medesima domanda all’espansione esatta senza inferenza. C0 ha una lettura a caldo per domanda, C1 e C5 hanno quattro ripetizioni, con ordine alternato. Su tutte le domande le classifiche individuali dei primi 50 coincidono con quelle usate dal valutatore. [Tempi grezzi, p50, p95 e controllo degli ordini](misure-r08-recupero-eurlex/measures.json)

Il processo che carica il modello e codifica i passaggi e le 32 domande impiega 16,02 s per small e 35,28 s per base, con picco RSS rispettivamente di 1,34 e 1,82 GiB. La matrice dei passaggi serializzata in formato NumPy FP32 occupa 1.058.432 byte (384 dimensioni) e 2.116.736 byte (768 dimensioni). Le misure usano un lettore, CPU e quattro thread PyTorch. [Misure complete](misure-r08-recupero-eurlex/measures.json)

## Prove bloccanti

- C0 gestisce pareggi, ID duplicati, limite dei risultati e domande prive di token. La classifica pubblica conserva ordine, punteggi e conteggi dopo l’aggiunta di 32 quasi-duplicati su un ramo Secret e la riapertura. Il lettore con anello e scope corretti li recupera. [Test della CLI](../crates/arco-bench/tests/r08_c0.rs) · [Test del motore](../crates/arco-core/tests/r08_retrieval.rs)
- Dopo il ritiro di una fonte, il motore respinge l’import condizionato al vecchio UID. Il risultato sparisce dalla vista corrente e resta riproducibile nel fork e nella revisione storica. L’isolamento di un indice vettoriale servito a più lettori e la pubblicazione tardiva di un futuro job richiedono ancora una prova sul worker. [Test del ritiro](../crates/arco-core/tests/r08_retrieval.rs)
- **Sul checkpoint del pilota il gate delle approvazioni era rosso.** Il replay ordinario di un arco `Approved/92` lo riporta a `Extracted/100`. L’export di un’approvazione con citazione si ferma prima del ripristino, mentre il controllo positivo con `Extracted/100` mantiene identità rimappate, citazione e originale. Il test di rilascio si esegue esplicitamente con `cargo test --locked --release -p arco-doc --test pipeline r08_approved_edge_and_its_source_survive_pack_restore -- --ignored --exact` ed esce con errore sul checkpoint `4c2d24d`. Il successivo collaudo del replay e del ripristino è registrato in [R08-N9](risultati-approvazioni-r08.md). [Test del pacchetto](../crates/arco-doc/tests/pipeline.rs) · [Probe del replay](./_preanalisi/claude/prove/r08_approvazione_merge_export.py)

La prima misura favorisce C1-base per approfondire il recupero fra lingue diverse. Prima di scegliere il percorso operativo servono domande nuove su documenti e conversazioni indipendenti, comprese coppie domanda/testo nella stessa lingua. [Board di sviluppo](board-sviluppo.html)
