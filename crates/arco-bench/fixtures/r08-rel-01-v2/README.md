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

Il formato delle proposte conserva una `condition` di tipo stringa o `null`. `minimum_version` documenta la derivazione del riferimento e il candidato può produrre direttamente la stringa canonica. Le regole di confronto delle forme equivalenti e la diagnosi coppia/verso sono il lavoro assegnato al valutatore. Prima di misurare B2, registrare il commit del valutatore e usare lo stesso valutatore per le due pipeline.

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
