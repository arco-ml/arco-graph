# R08-REL-01 · Quante relazioni trova oggi Arco nella prosa?

**B0 ha proposto 0 delle 135 relazioni annotate in 300 passaggi pubblici di software e logistica.** Anche le ricevute di import riportano zero asserzioni. Un controllo positivo nello stesso formato TXT ha prodotto l’arco atteso, con fonte e intervallo corretti dopo il riavvio. Il risultato individua un limite delle regole di estrazione attuali su questa prosa. [Misura completa](misure-r08-rel-01-b0.json) · [Banco, fonti e comandi di replica](../crates/arco-bench/fixtures/r08-rel-01/README.md)

## Qualità sul banco congelato

| Campione | Passaggi IT / EN | Passaggi con relazioni | Relazioni attese IT / EN | Corrette / attese | Richiamo |
|---|---:|---:|---:|---:|---:|
| Software pubblico | 75 / 75 | 58 | 37 / 30 | 0 / 67 | 0% |
| Logistica pubblica | 75 / 75 | 58 | 32 / 36 | 0 / 68 | 0% |
| **Totale pubblico** | **150 / 150** | **116** | **69 / 66** | **0 / 135** | **0%** |
| Stress sintetico, separato | 60 / 60 | 94 | 56 / 53 | 0 / 109 | 0% |

I 184 passaggi pubblici senza asserzioni ammissibili hanno una motivazione individuale. B0 ha emesso zero proposte anche fuori vocabolario. La precisione è quindi indefinita. Il ricampionamento del richiamo per famiglia restituisce l’intervallo empirico [0, 0] su questo campione, dove ogni singola osservazione ha zero veri positivi. Il risultato riguarda i testi e il formato provati. [Misure per dominio, lingua, predicato e passaggio](misure-r08-rel-01-b0.json)

**Copertura.** Le fonti software sono il manuale e le note di rilascio PHP. Le fonti logistiche sono sei atti UE su merci e procedure di trasporto, compresi i diritti dei passeggeri ferroviari. Abbiamo ricontrollato tutti i 300 testi rispetto al paragrafo o alle righe della fonte indicata. Delle 135 asserzioni, 100 sono requisiti, 84 hanno una condizione e 10 esprimono una negazione. Le otto correzioni associate a una release sono in inglese. Nessun passaggio logistico reale documenta una causa o la soluzione di un incidente nei termini di `CAUSED_BY` e `RESOLVED_BY`. Le rispettive cinque prove sintetiche per classe esercitano il comportamento atteso. Per stimare il rendimento sugli incidenti servono anche fonti operative con esiti osservati. [Software](../crates/arco-bench/fixtures/r08-rel-01/software.json) · [Logistica](../crates/arco-bench/fixtures/r08-rel-01/logistics.json) · [Stress](../crates/arco-bench/fixtures/r08-rel-01/stress.json)

**Attendibilità del riferimento.** Due annotazioni indipendenti assistite da agenti concordavano sulla presenza o assenza di relazioni in **18/24** passaggi selezionati prima della misura. Sul giudizio completo, comprese le forme letterali, l’accordo era **13/24**. Per esempio, entrambi riconoscevano che l’opzione `--enable-zstd` richiede `libzstd`. Il primo annotatore includeva la versione minima nel nome della libreria, il secondo la registrava come condizione. L’arbitraggio conserva `libzstd` e valuta separatamente `version >= 1.4.0`. L’audit conserva entrambi i giudizi originali e la motivazione finale. È stata fatta anche una seconda lettura dei restanti 276 passaggi dai rispettivi annotatori. Manca una misura indipendente con revisori umani. Questa incertezza pesa nel confronto fra candidati vicini alle soglie. [Audit e correzioni precedenti a B0](../crates/arco-bench/fixtures/r08-rel-01/audit.json)

## Tempi e memoria

Una passata in release su macOS 26.3 arm64 con profilo `compatibility`. Tre vault Fjall temporanei, modalità Buffer, import seriale di un passaggio TXT per comando CLI. Il p95 comprende apertura, estrazione, scrittura e chiusura del processo. La colonna di lettura misura una sola chiamata MCP all’elenco delle relazioni dopo la riapertura di ciascun vault. [Configurazione e runner](../crates/arco-bench/scripts/r08_relations.py)

| Campione | Import p50 | p95 | p99 | Picco RSS importatore | Lettura dopo riavvio |
|---|---:|---:|---:|---:|---:|
| Software | 19,31 ms | 21,41 ms | 35,76 ms | 6,48 MiB | 13,45 ms |
| Logistica | 20,12 ms | 21,47 ms | 37,77 ms | 6,83 MiB | 12,31 ms |
| Stress sintetico | 18,39 ms | 20,40 ms | 26,98 ms | 6,13 MiB | 12,36 ms |

Il controllo positivo esterno al banco ha importato la dichiarazione già supportata dal prodotto `L’argomento «Manutenzione» ha motivato l’attività «Controllo filtro».` Le tre verifiche separate hanno recuperato `Manutenzione → MOTIVA → Controllo filtro` con l’intervallo UTF-8 [0, 78). Il verificatore, alimentato con le annotazioni di riferimento, assegna 135/135 ai passaggi pubblici e 109/109 allo stress. I test coprono anche verso invertito, polarità, versione omessa, citazione errata, simmetria, duplicati e astensione. [Test del punteggio](../crates/arco-bench/scripts/test_r08_relations.py)

Misura del 3 dicembre 2026 sul checkout locale `dev` a partire da `3982255`, con modifiche di lavoro presenti. Il binario misurato ha SHA-256 `6c6309fde0f0af591291c84af9e8677b67eff241c96be1f55283409bcc56f1fa`. Il manifest, congelato prima della misura, ha SHA-256 `cf479247dd60c16f78c39cbc81b7b8c06382ed31609e1dcb26289be8de10e3ab`. [Manifest](../crates/arco-bench/fixtures/r08-rel-01/manifest.json)

## Decisione per B2

1. **Partire dall’identificazione degli estremi nel testo.** Preparare sviluppo e calibrazione su altre famiglie documentali, annotando menzioni e identità anche nei passaggi senza relazione. Conservare casi con nomi nuovi, alias e omonimi. Il banco v1 misura forme letterali e provenienza per passaggio. Per valutare l’univocità logica tra fonti bisogna disporre di coppie con identità documentata. Per cause e rimedi logistici occorre includere resoconti operativi in una raccolta indipendente.
2. **Cronometrare due esecuzioni.** Eseguire B2 dapprima dal testo, poi con le menzioni corrette fornite su una raccolta annotata per questo controllo. Confrontare coppie candidate ritrovate, verso, condizioni e prova. Riportare latenza e memoria di riconoscimento, collegamento e classificazione. Il modello lavora in osservazione. L’esportazione degli ingressi del test esclude giudizi e motivi di astensione.
3. **Applicare le soglie già deliberate.** Sul banco pubblico servono almeno **54/135** asserzioni complete, di cui almeno **21/67** nel software e **21/68** nella logistica, con precisione ≥ 0,90 e guadagno assoluto di richiamo ≥ 0,30 su B0. Pubblicare anche i risultati per predicato: la frequenza dei requisiti permette di superare una soglia aggregata pur mancando intere classi. Lo script confronta il candidato con B0 sugli stessi passaggi e calcola l’intervallo appaiato per famiglie. Costo di revisione umana, Gate 0 sotto carico del worker, ACL e integrità delle approvazioni restano prove successive per la promozione. [Soglie congelate del banco](../crates/arco-bench/fixtures/r08-rel-01/protocol.json) · [Board](board-sviluppo.html)
