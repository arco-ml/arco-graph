# R08-REL-01 v2 · Revisione delle annotazioni e replica B0

4 dicembre 2026. **B0 ha emesso zero proposte a fronte di 137 relazioni pubbliche nella v2.** Sono stati rieseguiti l’import dei 420 testi, la lettura dopo riavvio e il controllo positivo. La precisione di B0 è indefinita. Il manifest dei dati v2 ha SHA-256 `7941a79fa45b969630a16310b8638ec559be76bdd36e9918f0735c7a4f3018b0`. L’equivalenza delle forme e la diagnosi coppia/verso aspettano il commit di Claude; il punteggio eseguito qui è quello letterale. [Misura completa](misure-r08-rel-01-v2-b0.json) · [Manifest v2](../crates/arco-bench/fixtures/r08-rel-01-v2/manifest.json) · [Replica e convenzioni](../crates/arco-bench/fixtures/r08-rel-01-v2/README.md)

## Cosa ha cambiato la revisione

La revisione esterna segnala che il valutatore v1 rifiuta 98 varianti equivalenti su 98 e che sul campione cieco, delle nove proposte respinte, sei esprimono una relazione corretta e differiscono nella forma. Claude riporta precisione 0,73 con confronto letterale e 0,91 con il giudizio sulle equivalenze. Questi numeri provengono dalla sua revisione. Per riprodurli servono le proposte del campione, le varianti e il nuovo valutatore. B0, in questo collaudo, ha emesso zero proposte già nelle ricevute e dopo il riavvio. [Risultato originario](risultati-r08-rel-01-b0.md)

| Problema | Decisione applicata al gold v2 |
|---|---|
| Condizione dentro il soggetto in `lg-139` | La licenza e l’attestato hanno lo stesso soggetto, l’attività di cabotaggio. Entrambi conservano il perimetro del trasporto per conto terzi e le condizioni del capo. Solo l’attestato richiede che il conducente sia cittadino di un paese terzo. |
| Anafora in `sw-002` | Astensione motivata. «The two» designa una coppia di chiamate generiche che non ha una menzione nominale autoportante. Il riferimento software scende di una relazione. |
| Vincoli di versione | 17 minimi inclusivi in 13 passaggi usano `>= VERSIONE`, con prova letterale separata dell’operatore e del valore. I due minimi di Net-SNMP restano associati alle rispettive piattaforme. Le otto release correttive e la versione Oracle 12c conservano il significato della fonte. |
| Ampiezza della prova | La convenzione è «frase intera». In 128 asserzioni pubbliche basta una frase, in una serve anche l’antecedente nella frase precedente, in otto serve l’intestazione della release con la relativa voce. I byte dei passaggi e gli offset originari sono riproducibili. |
| Confine `REQUIRES` / `TRIGGERS` | In `lg-007` il presupposto di validazione attiva una prestazione obbligatoria. In `lg-020` la domanda avvia la valutazione. In `lg-071` il rientro della merce nello stato originario è un requisito necessario per la franchigia. In `lg-015` e `lg-057` la fonte specifica sia l’azione che scatta sia il mezzo richiesto per eseguirla. |

32 passaggi hanno ricevuto correzioni, 21 software e 11 logistici. Fra le 84 condizioni pubbliche della v1, 24 contenevano letteralmente un estremo completo. Con la stessa verifica sensibile alle maiuscole, nella v2 sono **3 su 78**. In `sw-112` serve il quantificatore su tutte le istanze MongoDB. In `lg-106` e `lg-145` l’estremo identifica l’evento da cui si calcola una scadenza. Ignorando le maiuscole si aggiunge `sw-105`, dove conta l’ordine di caricamento di mbstring e Mailparse. I 420 ingressi ciechi sono identici fra le versioni. Il riesame della v2 usa gli esiti dell’audit precedente e non fornisce una nuova stima di accordo indipendente. [Decisioni per ID](../crates/arco-bench/fixtures/r08-rel-01-v2/audit.json)

## Replica con il binario nativo

| Gruppo | Passaggi | Gold v1 → v2 | TP / FP / FN v2 | Import CLI p95 | Picco RSS importatore |
|---|---:|---:|---:|---:|---:|
| Software pubblico | 150 | 67 → 66 | 0 / 0 / 66 | 25,75 ms | 6,55 MiB |
| Logistica pubblica | 150 | 68 → 71 | 0 / 0 / 71 | 23,10 ms | 6,84 MiB |
| Stress sintetico | 120 | 109 → 109 | 0 / 0 / 109 | 24,68 ms | 6,20 MiB |

Una replica su macOS arm64 con il binario release di revisione, SHA-256 `6b17f5671f2ff1b6d1145b86ed13064b68ef878b015d15316450c4bc24f6c543`. Tre vault Fjall temporanei, import TXT in Buffer, un passaggio per processo CLI. Risultato del controllo positivo: in tre vault riaperti è riapparso l’arco `Manutenzione → MOTIVA → Controllo filtro`, con fonte valida e intervallo UTF-8 [0, 78). Il verificatore alimentato con le annotazioni ha riconosciuto tutte le 246 asserzioni di riferimento. [Runner e controllo positivo](../crates/arco-bench/scripts/r08_relations.py) · [Test delle convenzioni v2](../crates/arco-bench/scripts/test_r08_bank_v2.py)

## Integrazione e passaggio a B2

Al ricevimento del ramo di Claude, applicare equivalenza, diagnosi e test al banco `r08-rel-01-v2`. Verificare che un cambio di verso, operatore di versione, negazione o qualificatore obbligatorio resti un errore, e che una differenza di forma ammessa riceva un unico credito. Riprodurre il controllo positivo e B0 con quel commit, quindi misurare B2 usando lo stesso valutatore. Le soglie in vigore, applicate ai nuovi denominatori, richiedono almeno **55/137** asserzioni corrette sulla prosa pubblica, almeno **20/66** software e **22/71** logistiche, precisione ≥ 0,90 e incremento di richiamo assoluto ≥ 0,30 su B0. [Protocollo](../crates/arco-bench/fixtures/r08-rel-01-v2/protocol.json) · [Board](board-sviluppo.html)
