# R08-REL-01 · Banco v2

La v2 mantiene gli stessi 300 passaggi pubblici e 120 sintetici della [v1](../r08-rel-01/README.md). Tutti gli ID, testi, lingue, posizioni, famiglie e riferimenti alle fonti sono identici. Le modifiche riguardano il giudizio su 32 passaggi e il modo di rappresentare i qualificatori. La v2 è una revisione dello stesso test dopo un riscontro esterno. [Protocollo v2](protocol.json) · [Audit](audit.json) · [Esito B0](../../../../docs/risultati-r08-rel-01-v2-b0.md)

## Annotare un passaggio

**La prova è la frase intera**, con la punteggiatura finale. Si estende al contesto minimo necessario se il referente compare nella frase precedente o se la release compare in un’intestazione. Nei 137 fatti pubblici la prova è una frase in 128 casi, entrambe le frasi per la coreferenza in `lg-126` e il blocco originale con intestazione più voce in otto note di rilascio. Nel banco sintetico una prova può limitarsi alla frase pertinente di un passaggio più lungo. `evidence_bytes` indica l’intervallo semiaperto in byte UTF-8 nell’originale versionato, comprensivo della punteggiatura e dei ritorni a capo interni. L’equivalenza di una forma nominale lascia distinto il controllo sulla citazione.

| Decisione | Convenzione |
|---|---|
| Soggetto e oggetto | Identificare un’entità o un’attività che il passaggio permetta di nominare. Risolvere un’anafora quando la fonte offre un antecedente identificabile. In `sw-002` «the two» designa due chiamate descritte genericamente, senza una menzione nominale autoportante della coppia. Il giudizio è astensione. |
| Condizioni distinte | Usare la più breve espressione sufficiente. Se la fonte impone più condizioni distanti, unire i frammenti letterali in ordine di fonte con ` ∧ ` (spazio, U+2227, spazio). Tutti i frammenti devono valere insieme. Conservare una disgiunzione all’interno della clausola. Un confronto di versione minima si colloca per ultimo. |
| Versione minima | La condizione di un requisito è sempre `>= VERSIONE` quando la fonte dichiara un minimo inclusivo, anche con «almeno», «o superiore», «or later», «+» o «≥». Il riferimento conserva operatore e valore originali in `minimum_version.evidence`. Per `sw-050` l’oggetto è `libcurl`, la condizione è `>= 7.29.0`, la prova del minimo è `almeno libcurl 7.29.0`. La stessa regola produce `>= 1.4.0` in `sw-041`. Una citazione di «12c» senza comparatore resta una versione citata; in `FIXED_IN` la release correttiva è l’oggetto. |
| Vincolo o attivazione | `A REQUIRES B` esprime ciò che è necessario per A, per esempio lo stato in cui la merce deve rientrare per ottenere una franchigia (`lg-071`). `A TRIGGERS B` esprime che al verificarsi di A scatta un’azione o un obbligo B. In `lg-007` l’obbligo di validazione nella norma applicabile attiva il dovere di fornirla elettronicamente. In `lg-020` la domanda dello sviluppatore attiva la valutazione di conformità. Una facoltà può avere un prerequisito senza che si possa affermare che sia stata esercitata. |

In `lg-139` entrambi i requisiti hanno come soggetto «effettuare trasporti di cabotaggio». La licenza riguarda il trasportatore di merci su strada per conto terzi alle condizioni del capo. Il requisito dell’attestato aggiunge la cittadinanza di un paese terzo **del conducente**. Una proposta che renda l’attestato obbligatorio per chiunque altera l’asserzione.

Il formato delle proposte conserva una `condition` di tipo stringa o `null`. `minimum_version` documenta la derivazione del riferimento e il candidato può produrre direttamente la stringa canonica. Il [manifest del valutatore](scoring-manifest.json) identifica insieme il banco congelato e i sorgenti del punteggio. Il rapporto di ogni esecuzione v2 registra entrambi gli SHA-256.

## Come il valutatore attribuisce un punto

Il valutatore integra il [commit di Claude](https://github.com/arco-ml/arco-graph/commit/3804ce00e6697ec4fa552458fb02ab361d0da5a4). Predicato, modalità e verso devono coincidere. Per `CONFLICTS_WITH` sono ammissibili entrambi gli ordini. La forma più corta di ciascun estremo deve comparire come sequenza contigua nella più lunga. Sono ammessi al massimo quattro token di contorno in più in totale, prima e dopo la sequenza, con almeno una parola piena condivisa e senza assorbire parole piene dell’altro estremo. Per esempio, «il possesso di una licenza» può corrispondere a «licenza». Il confronto v2 protegge anche gli identificativi tecnici e la polarità. Un’aggiunta nominale sostanziale deve essere attestata intorno all’estremo nella prova. Il metodo rimane un’approssimazione lessicale.

Il confronto della condizione applica la tolleranza ai contorni grammaticali di ciascun qualificatore. Conserva tutte le parti della congiunzione, nell’ordine della fonte. Per i minimi richiede lo stesso operatore inclusivo e lo stesso valore completo. `>= 7.29.0`, `= 7.29.0` e `>= 7.29` indicano condizioni diverse. Ogni citazione deve includere la frase annotata completa o una prova alternativa registrata, avere confini UTF-8 validi e appartenere allo stesso passaggio e revisione.

* `tp` conta le asserzioni complete accettate. L’assegnazione massimizza in ordine i riscontri complessivi e quelli esatti. Ogni asserzione proposta e ogni riferimento ricevono credito al più una volta; le copie in eccesso sono FP.
* `exact_tp` conta i TP con estremi e condizioni letterali (incluse le alternative annotate) e intervallo di prova esatto.
* `diagnosis_pairs.found` conta i riferimenti pubblici per i quali si ritrovano gli estremi, il predicato, il verso e la modalità, prescindendo da condizione e citazione. È una diagnosi separata dalla precisione delle asserzioni complete.

## Riproduzione

Dalla radice del repository, con la toolchain Rust del progetto e Python 3, eseguire:

```sh
cargo build --release --locked -p arco-graphd
python3 crates/arco-bench/scripts/r08_relations.py --bank crates/arco-bench/fixtures/r08-rel-01-v2 verify
python3 crates/arco-bench/scripts/r08_relations.py --bank crates/arco-bench/fixtures/r08-rel-01-v2 inputs /tmp/arco-r08-v2-inputs.json
python3 crates/arco-bench/scripts/r08_relations.py --bank crates/arco-bench/fixtures/r08-rel-01-v2 positive-control target/release/arco-graphd
python3 crates/arco-bench/scripts/r08_relations.py --bank crates/arco-bench/fixtures/r08-rel-01-v2 b0 target/release/arco-graphd /tmp/arco-r08-v2-b0.json
python3 -m unittest discover -s crates/arco-bench/scripts -p 'test_r08*.py'
```

Per PowerShell:

```powershell
$bank = 'crates/arco-bench/fixtures/r08-rel-01-v2'
$runner = 'crates/arco-bench/scripts/r08_relations.py'
cargo build --release --locked -p arco-graphd
py -3 $runner --bank $bank verify
py -3 $runner --bank $bank inputs "$env:TEMP/arco-r08-v2-inputs.json"
py -3 $runner --bank $bank positive-control target/release/arco-graphd.exe
py -3 $runner --bank $bank b0 target/release/arco-graphd.exe "$env:TEMP/arco-r08-v2-b0.json"
```

Per un’annotazione indipendente aprire inizialmente solo l’esportazione `inputs`. I casi che hanno già guidato lo sviluppo di un candidato servono per regressione. Per una stima indipendente della generalizzazione occorrono nuove famiglie di fonti. Le fonti, licenze e procedure di campionamento sono descritte nella [documentazione della v1](../r08-rel-01/README.md).

## Riesame indipendente prima di B2

Claude ha confermato con il metodo originale l’impronta `d38ceb40` del campione sigillato. Comprende 20 passaggi software, 20 di logistica e 20 di stress. Il comando accetta i 60 ID distinti del banco forniti dal titolare, comprese le astensioni, nel formato `{"pipeline": "...", "passages": [...]}`. Verifica ciascun ID e lo SHA-256 del testo e registra lo SHA-256 del file delle proposte sottoposto al valutatore. L’impronta del campione resta quella verificata dal titolare.

```powershell
py -3 $runner --bank $bank review60 proposte-claude.json esito-claude.json
```

Consultare `quality.total` per l’intero campione, `quality.public` per la prosa pubblica e `quality.by_group.stress` per la parte sintetica. Ogni sezione contiene il numero di passaggi, TP, FP, FN, precisione micro e riscontri esatti. Il totale somma TP, FP e FN di tutti i gruppi prima di calcolare la precisione.

Il titolare ha scelto la **microprecisione sui 40 pubblici**, con soglia stretta **> 0,90**, per il passaggio a B2. Le misure complessiva e sintetica servono alla diagnosi. Per 20 passaggi per gruppo, `review_gate.threshold_met` confronta `10 × TP` con `9 × (TP + FP)` sui pubblici. Vale `false` se la precisione è indefinita e `null` con un mix diverso. Il comando diagnostico restituisce sempre `review_gate.passed: null`.

Per riprodurre il verdetto storico, il titolare fornisce separatamente un file JSON con `ids` (lista dei 60 ID sigillati, in qualunque ordine) e `submission_sha256` (SHA-256 dei byte del file originale delle proposte). Il titolare verifica l’elenco con il proprio metodo per l’impronta `d38ceb40`. Si passa il file con `--sealed-sample sigillo-claude.json`. Un ID sostituito o un digest diverso fa fallire il comando. Un sigillo con il solo campo `ids` verifica l’appartenenza e lascia il verdetto `null`. Solo con entrambi i confronti riusciti e la composizione 20/20/20, `review_gate.passed` riporta l’esito storico della soglia. Il rapporto registra i controlli in `review_identity` insieme allo SHA-256 del file di sigillo.

Claude ha valutato le proposte originali citando ogni passaggio per intero. Riporta **26/33** su 60 passaggi e **5/12** sui 40 pubblici. **B2 è fermo.** Le proposte originali sono l’unica misura cieca per questo campione. Una nuova misura indipendente richiede nuovi casi. [Esito e sette falsi positivi](../../../../docs/risultati-r08-rel-01-v2-b0.md#integrazione-e-passaggio-a-b2)
