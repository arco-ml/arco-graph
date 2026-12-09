# R08-PATH · Dalla domanda alla decisione documentata

Il servizio sperimentale su `dev` ha ritrovato la decisione attesa al primo passaggio per **6 domande italiane su 6**. Le domande riguardano tre casi sintetici, ciascuno con un resoconto e un verbale indipendenti in inglese. Domande, documenti ed esiti attesi sono congelati nel commit `2935511`, prima di misurare il ranking. Il codice del servizio e dei banchi è in `992a2cc`. [Fixture](../crates/arco-bench/fixtures/r08-knowledge-path/cases.json) · [Risposte e misure HTTP](misure-r08-percorso/percorsi.json)

## Un percorso verificabile

Alla domanda «Quale intervento è stato deciso quando gli alimenti freschi sono andati a male durante lo scarico?», E5-base ha selezionato il resoconto della perdita del carico. Arco ha seguito due archi già registrati nella vista pubblica alla revisione 7.

| Passo | Tripla nel grafo | Prova aperta dal servizio |
|---|---|---|
| 1 | `spoiled chilled cargo → assigned_to → unload investigation` | `transport-observation`, documento 1, revisione 1, riga 1. Il resoconto assegna l’incidente all’indagine sullo scarico. |
| 2 | `unload investigation → adopted → book shaded bays` | `transport-minutes`, documento 4, revisione 2, riga 1. Il verbale prescrive di prenotare baie ombreggiate per gli arrivi pomeridiani. |

Il collegamento fra i documenti passa per l’UID 3 dell’indagine. Il collaudo ha confrontato entrambe le citazioni con i byte riletti da `get_raw_blob`. Un settimo documento, di astronomia, era pertinente alla domanda di controllo e privo di asserzioni. È risultato primo con `paths: []`. Il ranking restituisce i passaggi più vicini anche quando una domanda è fuori corpus. Il test di controllo verifica l’assenza di archi privi di fonte. [Esempio JSON integrale](misure-r08-percorso/percorsi.json)

La stessa istanza HTTP ha servito due sessioni. Nel fork riservato il lettore abilitato ha trovato anche una seconda decisione. Dopo questa lettura la risposta pubblica è rimasta identica, inclusi punteggi, ordine e revisione. Dopo il ritiro del verbale, alla revisione 10 è rimasto solo il primo arco. La revisione 7 e il fork hanno conservato il percorso originale anche dopo la riapertura. I test Rust coprono inoltre omonimi, segmenti sulla stessa pagina, un tentativo fallito documentato, predicati dei vecchi vault e ritiro della fonte di un’approvazione con una seconda fonte ancora attiva. [Test del grafo](../crates/arco-core/tests/evidence_paths.rs)

## Verifica dall’importazione di file Markdown

Una prova separata ha usato il comando CLI `import` con il profilo `compatibility` su due file UTF-8. L’estrattore ha prodotto un arco da ciascuna delle due righe.

| File | Riga 1 |
|---|---|
| `sopralluogo.md` | L’attività «Ispezione del tetto bagnato» ha prodotto il documento «Verbale Z». |
| `verbale.md` | Il documento «Verbale Z» propone la soluzione «Sostituire la guaina». |

Alla domanda «Dopo aver ispezionato il tetto bagnato, quale intervento è stato proposto?» il servizio ha restituito per primo il sopralluogo. Il percorso `Ispezione del tetto bagnato → produce → Verbale Z → propone → Sostituire la guaina` conservava il significato di proposta espresso nel verbale. Le citazioni puntavano alla riga 1 dei documenti 1 e 4, alle rispettive revisioni 1 e 2. Gli originali aperti dal lettore sono risultati identici byte per byte ai due Markdown. Questo esempio esercita due formulazioni riconosciute dal profilo e resta fuori dal punteggio sulle sei domande congelate.

## Confronto con il banco pubblico EUR-Lex

Via MCP, sullo stesso binario, una sessione di sola lettura ha interrogato 689 passaggi dei 212 articoli di AI Act e GDPR. I primi dieci ID hanno riprodotto **lo stesso ordine del riferimento per tutte le 32 domande**. Le finestre erano state congelate con giudizi di pertinenza sulla risposta attesa. Nessuna relazione era stata importata in questo banco e tutti i passaggi restituiti avevano zero percorsi.

| Domande italiane | Con almeno una fonte pertinente nei primi 10 | nDCG@10 |
|---|---:|---:|
| Linguaggio comune | 13/16 | 0,553 |
| Con termine tecnico | 15/16 | 0,620 |
| Insieme | 28/32 | 0,587 |

Il popolamento del vault ha richiesto 1,04 s. La prima ricerca nel nuovo processo, incluso il calcolo della matrice per 689 passaggi, ha richiesto **34,17 s**. Sulle successive 128 richieste il p50 è **29,33 ms**, il p95 **31,65 ms** e il p99 **32,42 ms**, dal client MCP fino alla lettura della risposta. Le cache del sistema operativo erano libere di riusare i file. [Classifiche, versioni e latenze individuali](misure-r08-percorso/eurlex.json) · [Confronto originario tra C0, C1 e C5](risultati-r08-recupero-eurlex.md)

## Costi e perimetro

Il collaudo usa macOS arm64, CPU, modello `intfloat/multilingual-e5-base` locale e richieste seriali. Su sette passaggi pubblici, la prima ricerca HTTP ha impiegato **4,88 s**. Sulle 24 richieste a caldo il p50 è **22,78 ms** e il p95 **23,53 ms**. La prima ricerca nel fork con un ottavo passaggio ha richiesto 108 ms. Il massimo tra quattro campioni RSS è **1.159,8 MiB** complessivi, dei quali 1.153,5 MiB nel processo E5. Sono campioni dopo le richieste e la somma può contare pagine condivise. [Campioni e impronte](misure-r08-percorso/percorsi.json)

Il runtime semantico è opzionale per vault. Il core Rust conserva identità, storico e visibilità. Un solo worker per vault codifica la domanda e classifica esattamente i segmenti autorizzati. Riusa la matrice quando l’intera sequenza di testi coincide. Un cambio di vista che modifica i testi richiede di ricalcolarla. La scansione dei documenti, il trasferimento dei segmenti a ogni richiesta e il costo degli hub ad alto grado restano da misurare a scala operativa. Il metodo usa gli archi documentali già disponibili e arricchisce la tripla con le eventuali proprietà native citate. La qualità dell’estrazione automatica dalla prosa resta una verifica distinta. [Guida e configurazione](uso-arco-graphd.md#dalla-domanda-alla-fonte-di-una-decisione)

## Replica

Il collaudo successivo misura quanto lavoro si ripete quando, dopo una ricerca, si aggiungono 20 manuali, si ripetono gli stessi import o si modifica una sola riga. La versione successiva del worker riusa i vettori dei passaggi invariati. [Costo sul checkpoint originario](risultati-manutenzione-manuali-r08.md) · [Confronto con il riuso per passaggio](risultati-riuso-embedding-r08.md)

I manifest Cargo e il lockfile sono quelli del checkpoint precedente. La dipendenza operativa aggiunta è l’ambiente Python opzionale con i pesi E5. Il worker conserva in RAM l’ultima matrice usata e la sostituisce alla prima ricerca su una diversa sequenza di passaggi non vuota. Lo smontaggio del vault chiude il worker. Il ritiro verificato riguarda ciò che è consultabile nelle singole viste.

Su macOS arm64 sono passati tutti i **104 test Rust** di `cargo test --locked --workspace --release` e i **78 test Python** di `python3 -m unittest discover -s crates/arco-bench/scripts -p 'test_r08*.py'`. Verificati anche la formattazione, Clippy con warning trattati come errori e la compilazione di `arco-graphd` con `--no-default-features`.

Usare il plugin `arco-e5` (dalla v0.9.0; prima si indicava l’interprete Python con `--python`) e il checkpoint locale con le impronte del banco EUR-Lex. I due comandi creano vault Fjall temporanei, importano rispettivamente la fixture sintetica e i passaggi pubblici e scrivono il rapporto JSON su stdout. Il primo apre una porta assegnata dal sistema sul loopback, il secondo interroga MCP su stdio. [Preparazione dell’ambiente](../crates/arco-bench/fixtures/r08-recupero-eurlex/README.md#replica-dalla-radice-del-clone)

```sh
cargo build --locked --release -p arco-graphd
(cd plugins/arco-e5 && cargo build --locked --release)
python3 crates/arco-bench/scripts/r08_knowledge_path.py target/release/arco-graphd \
  --encoder plugins/arco-e5/target/release/arco-e5 --model /percorso/e5-base
python3 crates/arco-bench/scripts/r08_knowledge_eurlex.py target/release/arco-graphd \
  --encoder plugins/arco-e5/target/release/arco-e5 --model /percorso/e5-base
```
