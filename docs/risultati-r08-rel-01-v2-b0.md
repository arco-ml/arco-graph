# R08-REL-01 v2 · Revisione delle annotazioni e replica B0

4 dicembre 2026. **B0 ha emesso zero proposte a fronte di 137 relazioni pubbliche nella v2.** Il valutatore di Claude (`3804ce0`) è integrato. Dopo il congelamento finale sono stati rieseguiti l’import dei 420 testi, la lettura dopo riavvio e il controllo positivo. B0 ha richiamo zero e precisione indefinita. Il manifest dei dati v2 ha SHA-256 `9c077f22c9309eb7cf646090f6d5491dd71b9fee0601c58cfeecb78cfcb50605`; il manifest del valutatore per il campione misto ha SHA-256 `449c79cd2f4946f587561ec8ac6d22fd2f08e25b46f4ee8ac0701112b0801e53`. [Misura completa](misure-r08-rel-01-v2-b0.json) · [Manifest dati](../crates/arco-bench/fixtures/r08-rel-01-v2/manifest.json) · [Manifest valutatore](../crates/arco-bench/fixtures/r08-rel-01-v2/scoring-manifest.json) · [Comandi di replica](../crates/arco-bench/fixtures/r08-rel-01-v2/README.md)

## Cosa ha cambiato la revisione

Claude ha riprodotto su Windows il controllo positivo e B0 v1. Riporta che il suo valutatore accetta le 98 varianti equivalenti respinte dal confronto letterale. Nel precedente riesame dei 60 passaggi, sei delle nove proposte respinte differivano solo nella forma. Il valore 0,91 riportato in quella revisione riguarda il confronto precedente al congelamento della v2. Il ramo del valutatore contiene codice e test. Claude ha confermato l’impronta del campione sigillato e comunicato i risultati della replica v2 riportati sotto. [Commit del valutatore](https://github.com/arco-ml/arco-graph/commit/3804ce00e6697ec4fa552458fb02ab361d0da5a4) · [Risultato originario](risultati-r08-rel-01-b0.md)

| Problema | Decisione applicata al gold v2 |
|---|---|
| Condizione dentro il soggetto in `lg-139` | La licenza e l’attestato hanno lo stesso soggetto, l’attività di cabotaggio. Entrambi conservano il perimetro del trasporto per conto terzi e le condizioni del capo. Solo l’attestato richiede che il conducente sia cittadino di un paese terzo. |
| Anafora in `sw-002` | Astensione motivata. «The two» designa una coppia di chiamate generiche che non ha una menzione nominale autoportante. Il riferimento software scende di una relazione. |
| Vincoli di versione | 17 minimi inclusivi in 13 passaggi usano `>= VERSIONE`, con prova letterale separata dell’operatore e del valore. I due minimi di Net-SNMP restano associati alle rispettive piattaforme. Le otto release correttive e la versione Oracle 12c conservano il significato della fonte. |
| Ampiezza della prova | La convenzione è «frase intera». In 128 asserzioni pubbliche basta una frase, in una serve anche l’antecedente nella frase precedente, in otto serve l’intestazione della release con la relativa voce. I byte dei passaggi e gli offset originari sono riproducibili. |
| Confine `REQUIRES` / `TRIGGERS` | In `lg-007` il presupposto di validazione attiva una prestazione obbligatoria. In `lg-020` la domanda avvia la valutazione. In `lg-071` il rientro della merce nello stato originario è un requisito necessario per la franchigia. In `lg-015` e `lg-057` la fonte specifica sia l’azione che scatta sia il mezzo richiesto per eseguirla. |

32 passaggi hanno ricevuto correzioni, 21 software e 11 logistici. Fra le 84 condizioni pubbliche della v1, 24 contenevano letteralmente un estremo completo. Con la stessa verifica sensibile alle maiuscole, nella v2 sono **3 su 78**. Includendo lo stress, il confronto passa da **24/110** a **3/104**. In `sw-112` serve il quantificatore su tutte le istanze MongoDB. In `lg-106` e `lg-145` l’estremo identifica l’evento da cui si calcola una scadenza. Ignorando le maiuscole si aggiunge `sw-105`, dove conta l’ordine di caricamento di mbstring e Mailparse. I 420 ingressi ciechi sono identici fra le versioni. Il riesame della v2 usa gli esiti dell’audit precedente e non fornisce una nuova stima di accordo indipendente. [Decisioni per ID](../crates/arco-bench/fixtures/r08-rel-01-v2/audit.json)

## Replica con il binario nativo

| Gruppo | Passaggi | Gold v1 → v2 | TP / FP / FN v2 | Import CLI p95 | Picco RSS importatore |
|---|---:|---:|---:|---:|---:|
| Software pubblico | 150 | 67 → 66 | 0 / 0 / 66 | 49,76 ms | 6,53 MiB |
| Logistica pubblica | 150 | 68 → 71 | 0 / 0 / 71 | 53,09 ms | 6,92 MiB |
| Stress sintetico | 120 | 109 → 109 | 0 / 0 / 109 | 48,64 ms | 6,30 MiB |

Una replica su macOS arm64 con il binario release di revisione, SHA-256 `375fbe11443ff7126f33fc10ad8da997c0c802b2bde1c678fe65c2be1a10b8c9`. Tre vault Fjall temporanei, import TXT in Buffer, un passaggio per processo CLI. Durante questa replica era attiva anche la suite Rust. I p95 di importazione descrivono questa esecuzione. Risultato del controllo positivo: in tre vault riaperti è riapparso l’arco `Manutenzione → MOTIVA → Controllo filtro`, con fonte valida e intervallo UTF-8 [0, 78). Il verificatore alimentato con le annotazioni ha riconosciuto tutte le 246 asserzioni di riferimento. [Runner e controllo positivo](../crates/arco-bench/scripts/r08_relations.py) · [Test delle convenzioni v2](../crates/arco-bench/scripts/test_r08_bank_v2.py)

## Integrazione e passaggio a B2

Il nuovo punteggio ammette contorni grammaticali equivalenti e una citazione più ampia che includa l’intera prova. In fase di integrazione sono stati riprodotti due falsi crediti. In `sw-050` il solo numero di release poteva soddisfare un minimo inclusivo, e in `sw-092` una proposta duplicata per PGSQL poteva ottenere credito anche per PDO PGSQL. La v2 conserva comparatore, valore, qualificatori congiunti e identificativi tecnici. L’assegnazione uno-a-uno privilegia i riscontri esatti a parità di numero di asserzioni corrette. Sul B0 v2, `exact_tp = 0` e `diagnosis_pairs.found = 0/137`. Sul replay delle annotazioni, 246/246 asserzioni sono esatte. [Regole di confronto e test](../crates/arco-bench/scripts/test_r08_scoring_v2.py)

**B2 è fermo.** Claude ha confermato l’impronta `d38ceb40` e ha usato `evaluate()` con le proposte originali e il passaggio intero come citazione. Il campione comprende 20 passaggi software, 20 di logistica e 20 di stress. I numeri seguenti sono quelli comunicati da Claude. La verifica locale di `review60` ha esercitato il percorso completo su un altro campione misto di test, con astensioni e un falso positivo. Il test CLI verifica anche che la sostituzione di un passaggio con un altro dello stesso gruppo venga respinta nel confronto con un elenco indipendente. Per una replica priva del sigillo delle proposte originali, il rapporto pubblica il solo esito numerico e lascia il campo del verdetto a `null`.

| Campione di Claude | Passaggi | TP | FP | FN | Precisione micro |
|---|---:|---:|---:|---:|---:|
| Tutti | 60 | 26 | 7 | 10 | 26/33 = 0,7879 |
| Pubblici | 40 | 5 | 7 | 10 | 5/12 = 0,4167 |
| Stress sintetico | 20 | 21 | 0 | 0 | 21/21 = 1,0000 |

Tutti i sette falsi positivi sono nella prosa pubblica. Il riesame attribuisce `sw-096` e `lg-031` a errori delle proposte, fra cui la risoluzione di un’anafora. In `sw-050` e `sw-112` il minimo di versione era nel formato precedente alla v2. In `sw-011` manca un congiunto della condizione, in `lg-007` il riferimento v2 aggiunge una condizione e in `lg-020` l’oggetto ha cinque token di contorno a fronte del limite di quattro.

Il titolare ha scelto la microprecisione sui **40 passaggi pubblici** come criterio primario, con soglia stretta **> 0,90**. L’esito cieco delle proposte originali è **5/12 = 0,4167**. Il totale sui 60 passaggi e il punteggio dello stress restano diagnostici. Le proposte originali sono l’unica misura cieca del campione; una nuova prova indipendente richiede nuovi casi. Il riferimento conserva il manifest congelato prima del riesame. [Procedura di replica](../crates/arco-bench/fixtures/r08-rel-01-v2/README.md#riesame-indipendente-prima-di-b2)

Per la successiva valutazione di B2 sul banco completo, le soglie richiedono almeno **55/137** asserzioni corrette sulla prosa pubblica, almeno **20/66** software e **22/71** logistiche, precisione ≥ 0,90 e incremento di richiamo assoluto ≥ 0,30 su B0. [Protocollo](../crates/arco-bench/fixtures/r08-rel-01-v2/protocol.json) · [Board](board-sviluppo.html)
