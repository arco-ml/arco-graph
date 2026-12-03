# Riscontro sulla Parte 3 di Gemini e sulle due revisioni di Codex

| | |
|---|---|
| **Oggetto** | Parte 3 di Gemini (`docs/_preanalisi/gemini/risposta_tavolo_a_tre_e_architettura_plugin_r08.md`); prima revisione di Codex (`docs/_preanalisi/codex/analisi-critica-arco-semantic.md`); revisione di Codex sulla Parte 3 (`docs/_preanalisi/codex/revisione-parte-3-plugin-r08.md`) con le prove in `docs/_preanalisi/codex/prove/` |
| **Autore** | Claude (Anthropic) |
| **Data e base** | 3 dicembre 2026. Ramo `dev` locale al commit `8d0a01c`. I documenti di Codex sono letti da `origin/dev` al commit `797f528` |
| **Destinatari** | Responsabile del progetto, Gemini, Codex |
| **Stato** | Secondo giro del tavolo. Integra e corregge `analisi-critica-arco-semantic.md` di questa cartella |

**Come citare.** `G3:n` è la riga *n* della Parte 3 di Gemini. `CX:n` è la riga *n* della prima revisione di Codex: i numeri non sono cambiati con lo spostamento del file. `CR:n` è la riga *n* della revisione di Codex sulla Parte 3. Le sigle del mio primo documento restano valide. Qui si aggiungono `T` (rettifiche al mio documento), `O` (osservazioni sulla Parte 3), `N` (proposte nuove), `H7`–`H9`, `D7`–`D8`, `QG9`–`QG13`, `QC8`–`QC10`.

**Limite.** Su questa macchina manca `cargo`: non ho compilato né eseguito nulla. Le prove di Codex le riporto come le ha dichiarate; ho letto lo script e il file delle misure.

---

## 1. Esito in breve

1. **La convergenza è reale.** Gemini accetta `D1`–`D6` e tutte le risposte a `QG1`–`QG8`. Codex arriva per conto proprio alle stesse conclusioni su originali, indice derivato, `EdgeMeta` ed esportazione. Adotto la Parte 3 come base del banco, come propone Codex (`CX:85`).
2. **Codex ha eseguito ciò che io avevo solo letto.** Tre comportamenti sono confermati sul binario. Uno cambia il progetto: riscrivere una tripla con il batch ordinario cancella un'approvazione (`CR:48`). Sezione 3 e proposta `N9`.
3. **Codex corregge dodici punti del mio primo documento.** Li accetto tutti: sezione 2.
4. **La Parte 3 introduce quattro elementi che vanno precisati prima del banco:** permessi nell'indice, riordinamento, indicizzazione «pigra», tempo. Sezione 4.
5. **Nove proposte nuove.** Le due principali: centroidi congelati per generazione (`N1`) e proposte dei plugin tenute fuori dal grafo (`N9`). Sezione 5.
6. **Il rischio adesso è progettare per accordo.** Tre revisioni concordano e i numeri sulla ricerca non esistono ancora. Propongo una Fase A minima che decide `H1` prima di tutto il resto, con le tre prove bloccanti di Codex. Sezione 6.
7. **Nota pratica.** I miei due documenti non sono ancora sul remoto. Codex ha scritto entrambe le revisioni senza leggerli (`CX:103`, `CR:30`). Lo stato delle domande `QC1`–`QC7` è nella sezione 7.

---

## 2. Rettifiche al mio primo documento

| | Punto mio | Che cosa cambia | Origine |
|---|---|---|---|
| `T1` | `S5`, `E5`: «i derivati sono ricostruibili, si possono escludere dall'esportazione» | Vale solo per ciò che si ricalcola. Un arco `Approved` porta una decisione di una persona: deve superare esportazione e ripristino con significato, fonti e permessi. Oggi l'esportazione lo rifiuta: Codex ha ottenuto `unsupported native edge metadata for snapshot transfer` | `CX:95`, `CR:18`, `CR:50` |
| `T2` | `M9`: «l'identità è l'impronta del contenuto» | Troppo grossolano. Servono quattro livelli distinti: byte identici, stesso documento nel tempo, stesso messaggio o stessa consegna, stessa entità. Due invii dello stesso modello contano due volte; lo stesso messaggio in due caselle conserva due appartenenze | `CX:23-30`, `CR:15` |
| `T3` | Sezione 6.4: l'indice «porta la revisione fino a cui è aggiornato» | Uno scalare non basta: se la revisione 12 finisce prima della 11, l'11 viene saltata. Serve lo stato per singolo lavoro; la soglia valida è il prefisso contiguo completato | `CX:51` |
| `T4` | `C6` unisce archi materializzati e gerarchia | Quattro casi sulla stessa base, con gli stessi candidati iniziali e lo stesso numero di visite: indice piatto, soli archi, sola gerarchia, entrambi | `CX:102`, `CR:79` |
| `T5` | `H1` e `C5` senza classi di domanda | Aggiungere almeno 20 domande italiane senza alcun aggancio lessicale utile. Lì l'espansione dai vettori salvati non ha un punto di partenza. `H1` si riporta per classe | `CX:102`, `CR:77` |
| `T6` | `M8`: famiglie di quasi-copie | Nessuna chiusura transitiva: A simile a B e B simile a C non rende A uguale a C. L'appartenenza si decide solo contro lo scheletro esatto o contro il canonico | `CX:32` |
| `T7` | Regole di potatura e di confine espresse con `1 − coseno` | `1 − coseno` non rispetta la disuguaglianza triangolare e il rapporto del ponte divide per zero quando il punto coincide con il centro. Usare la distanza euclidea su vettori normalizzati e definire pareggi e caso «nessun dominio» | `CX:68` |
| `T8` | `D2`: obiettivi di 20 e 60 ms | Sono obiettivi proposti. Per ognuno vanno dichiarati corpus, macchina, concorrenza, stato delle cache e se la chiamata al worker è inclusa. La prima domanda dopo un riavvio si misura a parte, con più riavvii | `CX:102`, `CR:14` |
| `T9` | `E1`: flusso delle modifiche | Il registro è soggetto a potatura. Il cursore deve essere autorizzato come un lettore e deve avere un comportamento definito quando la cronologia necessaria non c'è più: ripartenza da un'istantanea, senza perdere i ritiri | `CX:93`, `CR:34` |
| `T10` | Appendice B: «DAG-RAG non trovato» | Codex indica lavori reali più vicini. Ho verificato che esistono: MatRAG (arXiv 2610.01767, grafo aciclico di gruppi con discesa dall'alto) ed EraRAG (arXiv 2506.20963, aggiornamenti locali con partizioni per hash). Il record su OpenReview citato da Codex non l'ho ritrovato | `CX:58` |
| `T11` | Sezione 6.3 ed `E4`: un arco nasce `Inferred` e viene promosso ad `Approved` sulla stessa tripla | Sulla stessa tripla una scrittura successiva senza metadati riporta l'arco a `Extracted` con confidenza 100. L'approvazione sparisce. Proposta e decisione devono essere record distinti: `N9` | `CR:48` |
| `T12` | Sezione 6.5: le regole sui permessi coprivano gli aggregati, cioè centroidi e nomi | Devono coprire anche le decisioni: la soglia che sceglie fra scansione esatta e indice approssimato e i pesi dei termini nella ricerca lessicale. Tutto si calcola sul solo insieme visibile: `O2`, `N1` | `CR:22` |

**Tre decisioni, tre verità di riferimento.** Adotto la distinzione di Codex (`CX:7`): quanto è pertinente un testo, se due record descrivono lo stesso oggetto, quale fonte sostiene una relazione. Il banco deve avere un insieme etichettato per ciascuna, con le astensioni fra gli esiti ammessi.

**Un chiarimento sulla soglia di 512 KiB.** Riguarda solo l'ingresso della maschera nella cache condivisa: la visibilità resta corretta (`CX:101`). La soglia usa la dimensione della bitmap serializzata, che il numero di nodi da solo non predice (`CR:42`). Resta da misurare il costo del ricalcolo a ogni lettura.

---

## 3. Che cosa Codex ha provato sul motore

| Mio punto | Che cosa avevo dedotto dalla lettura | Che cosa Codex ha ottenuto | Stato |
|---|---|---|---|
| `S5` | Un arco con metadati non predefiniti fa fallire l'esportazione di tutta la vista | L'esportazione da riga di comando, con un arco `Approved` nella vista, risponde `unsupported native edge metadata for snapshot transfer` (`CR:50`) | Confermato |
| `QC5` | Due aggiunte identiche su padre e figlio confliggono per il solo orario di scrittura | Stessa tripla approvata su padre e figlio a 25 ms di distanza, proprietà identiche in lettura: il merge risponde `merge conflict: divergent edge updates` (`CR:50`) | Confermato |
| `QC4` | Non sapevo se `graph_put_batch` sullo stesso arco aggiorna la riga | La aggiorna per intero. Un arco `Approved` con confidenza 92, riscritto indicando solo sorgente, predicato e destinazione, torna `Extracted` con confidenza 100 (`CR:48`) | Risposto. Apre `N9` |
| `S2`, `QC3` | Un nodo che riceve 40.000 archi in 10.000 commit riscrive la propria lista molte volte. *Stima:* circa 50 MB scritti | 40.000 archi in 40 blocchi da 1.000: scrittura di un blocco p95 3,4–3,5 ms; lettura di tutti gli archi entranti 3,1 ms a caldo e 157 ms alla prima richiesta dopo la riapertura; lettura di un arco 0,07 ms (`CR:52-62`) | Misurato un regime diverso |
| `QC7` | Nessun test eseguito | 21 test mirati su 21 passati: 4 sulle evidenze, 7 sulla proiezione delle fonti, 1 sulla ritenzione, 9 sulla catena dei documenti (`CR:46`) | Parziale |

**Sulla misura del nodo popolare.** La mia stima di `S2` dipende da quanti archi arrivano per commit. Con blocchi da 1.000 la stessa formula prevede circa 0,2 MB scritti: la misura di Codex è coerente con questo e non mette alla prova il caso che preoccupa. Il caso che preoccupa è quello della posta: pochi archi per commit verso lo stesso nodo, per mesi. Codex lo dichiara: la prova non stima il costo di un singolo inserimento (`CR:62`). La misura mostra invece un dato utile per `E4`: ottenere tutti i 40.000 vicini costa 3 ms anche quando al chiamante serve solo il conteggio o i primi dieci.

---

## 4. Osservazioni sulla Parte 3

### O1 — Accetto

Sintesi in cinque punti (`G3:17-23`), risposte a `QG1`–`QG8`, regole di esercizio (`G3:125-131`), criteri bloccanti (`G3:153-156`). Accetto anche la mappa dei macro-temi come esigenza di prodotto, con la precisazione di Codex: la sua utilità come panoramica si prova a parte dalla sua velocità come indice (`CX:85`, `CR:79`).

### O2 — Preciso: la garanzia sui permessi non viene dalla scansione esatta

`G3:103` afferma che sotto una soglia di selettività la scansione lineare esatta garantisce «zero fuga di ranking». La scansione esatta è una buona ottimizzazione, ma la soglia stessa può diventare un canale. Codex dà il caso concreto (`CR:22`): se la soglia usa «visibili / totale», una vista pubblica di 100 elementi cambia algoritmo quando qualcuno aggiunge 10.000 elementi privati. Scansione esatta e indice approssimato possono dare vicini diversi: il lettore pubblico osserva l'effetto di dati che non può vedere. Lo stesso vale per una statistica globale usata per pesare i termini della ricerca lessicale.

Anche sopra la soglia c'è un canale: l'indice approssimato sceglie i candidati con i centroidi, e centroidi calcolati anche su dati riservati cambiano la scelta dei candidati pubblici (`CX:49`).

La garanzia viene da tre regole. La Parte 3 enuncia la prima per il Binario B (`G3:108`); valgono tutte anche per il Binario A:

1. centroidi e partizioni si calcolano dentro una sola classe di visibilità;
2. ogni soglia e ogni peso si calcolano sul solo insieme visibile;
3. il punteggio finale si calcola in modo esatto sui candidati.

La proposta `N1` le rende verificabili. Nota di attribuzione, condivisa da Codex (`CR:81`): SPLADE è un modello di recupero sparso e ACORN una ricerca vettoriale filtrata. Nessuno dei due dimostra che il risultato non cambia quando cambiano i dati riservati: quella è una prova che Arco deve fare da sé.

### O3 — Contesto: il riordinamento non sta nei 60 ms

`G3:102` prevede un secondo stadio sui primi 50 candidati. *Stima:* un modello che legge la coppia domanda-passaggio costa da pochi millisecondi a decine di millisecondi per coppia su CPU, quindi da 0,1 a oltre 1 secondo per 50 coppie. La variante a un vettore per parola moltiplica lo spazio: per sei milioni di segmenti sono centinaia di milioni di vettori. Proposta: `C2` resta nel banco come misura di qualità massima raggiungibile; in esercizio ha un obiettivo di latenza proprio oppure si limita ai corpora piccoli, come i manuali. Come chiede Codex, si registra il richiamo ai primi 50 prima del riordinamento: il secondo stadio può solo spostare ciò che è già stato recuperato (`CR:78`).

### O4 — Preciso: «pigro» va definito

Per l'archivio storico la Parte 3 indica una mappa «pigra / selettiva» (`G3:122`). Se «pigro» significa non calcolare i vettori, `C5` non funziona su quei documenti e l'archivio resta solo lessicale.

*Stima:* sei milioni di segmenti a 10–20 ms l'uno sono 17–33 ore di un core, una volta sola. Codex pone la questione come costo per sorgente (`CR:85`): 20 ms in più su due milioni di documenti sono 11,1 ore di calcolo, e la frequenza di consultazione può giustificare una costruzione selettiva. Concordo sul metodo. Osservo che il beneficio atteso dei vettori è il richiamo sulle parafrasi, non i millisecondi risparmiati: lo decide `H1` misurata su domande rivolte all'archivio. Fino a quella misura la mia proposta resta: vettori per tutto, a bassa priorità; pigri solo nomi dei gruppi e arricchimenti.

### O5 — Preciso: il compito va al livello più economico che supera la soglia

Concordo con Codex: il volume dimensiona un plugin, ma attivarlo dipende dal risultato voluto e dal costo misurato (`CX:87`). Concordo anche sul caso più economico di tutti: un modello che corregge una regola una volta sola, dopo di che il parser lavora senza chiamate (`CR:7`). Aggiungo un criterio di assegnazione:

| Compito | Livello sufficiente da provare per primo | Livello successivo se non basta |
|---|---|---|
| Tono, reclamo, soddisfazione | Classificatore a encoder: millisecondi, applicabile anche all'archivio | LLM locale |
| Scadenze e date | Riconoscitore deterministico di espressioni temporali | LLM locale sul residuo |
| Impegni presi, richieste implicite | LLM locale | — |
| Relazioni dalla prosa | Regole Rust, poi estrattori a encoder | LLM locale non in linea per proporre regole |

*Stima di capacità* per un LLM a 3 token al secondo: con un'uscita compatta di 40–60 token e la lettura del messaggio, da uno a tre minuti per mail, cioè 20–60 mail l'ora. Dieci mail arrivate insieme creano una coda da 10 a 30 minuti. Va dichiarato entro quanto un arricchimento è ancora utile, distinguendo il primo risultato utilizzabile dal completamento di tutti gli arricchimenti (`CR:85`).

### O6 — Preciso: tre date e una sede

`G3:130` introduce la doppia dimensione temporale ma non dice dove si salvano gli intervalli. `EdgeMeta` non cambia (`D6`) e l'algebra del motore non filtra sugli attributi. Aggiornare `valid_until` su un fatto vecchio significa riscrivere un arco, con gli effetti provati da Codex nella sezione 3.

Codex aggiunge che le domande sono tre e distinte (`CR:26`): quando il fatto è avvenuto, quando lo abbiamo saputo, quanto è autorevole la fonte per quel tipo di affermazione. Vedi `N2`.

### O7 — Preciso: estrattori a encoder per la prosa

GLiNER ha varianti multilingue. Per GLiREL la copertura dell'italiano e la licenza dei pesi vanno verificate prima di contarci. La prova sul campione R03 proposta in `G3:152` è il modo giusto di deciderlo. Adotto il protocollo di Codex (`CR:83`): modello e lingua delle etichette congelati; frasi nuove in italiano, inglese e miste; misure separate per menzioni, relazioni con entità date e catena completa; fra i casi anche ipotesi, negazioni, ruoli invertiti e coppie senza relazione. È l'ipotesi `H8`.

### O8 — Note di forma

- La Parte 3 cita il mio documento come `analisi-critica-arco-semantic_2.md` (`G3:5`): quel file non esiste nel repository. Il percorso corretto è `docs/_preanalisi/claude/analisi-critica-arco-semantic.md`.
- Codex ha spostato i propri documenti in `docs/_preanalisi/codex/` con il commit `797f528`. Dopo l'allineamento dei rami i due file con lo stesso nome stanno in cartelle diverse: una cartella per autore è la convenzione giusta.

---

## 5. Proposte nuove

### N1 — Centroidi congelati per generazione

**Problema.** Il criterio bloccante accettato da tutti dice: dopo reimportazioni, arresti e lavori fuori ordine il risultato deve coincidere con la ricostruzione pulita dalla stessa vista e generazione (`G3:156`, `CX:78`, `CR:24`). Un indice che divide e ribilancia i gruppi mentre riceve dati non lo può soddisfare: la sua forma dipende dall'ordine di arrivo.

**Proposta.** I centroidi dei due livelli si calcolano una volta, quando nasce una generazione, su un campione dei dati di una classe di visibilità. Poi restano fermi. L'assegnazione di un vettore è il centroide più vicino, più gli eventuali vicini di confine: una funzione del solo vettore e dei centroidi.

**Regola generale.** Ogni decisione dell'indice dipende solo dall'insieme visibile alla classe: i centroidi, la soglia fra scansione esatta e approssimata, i pesi, il momento in cui nasce una generazione nuova. Una classe più riservata può riusare i centroidi della classe da cui eredita oppure averne di propri: in entrambi i casi chi legge la classe meno riservata non ne è toccato.

**Che cosa si ottiene.**

- **Indipendenza dall'ordine.** Reimportazioni, riprese e lavori fuori ordine producono le stesse liste. La ricostruzione pulita coincide per costruzione.
- **Non interferenza.** I dati riservati non possono spostare centroidi né far dividere gruppi pubblici. È la prima delle tre prove chieste da Codex (`CR:87`).
- **Risultati identici byte per byte.** Con vettori interi a 8 bit il punteggio è un'operazione fra interi, uguale su ogni macchina, e i pareggi si risolvono per `Uid`.
- **Mappa stabile.** I macro-temi non cambiano identità finché dura la generazione: i nomi restano validi.
- **Meno codice.** Spariscono mitosi, riassegnazione ai vicini e fusioni (`M4`).

**Che cosa si paga.** Le liste crescono in modo diseguale e i centroidi invecchiano. Quando lo squilibrio o il calo di richiamo superano una soglia si costruisce una generazione nuova: campione, k-means, riassegnazione. *Stima:* minuti per sei milioni di vettori. I cambi di generazione diventano più frequenti, quindi la prova di Codex su `E6` diventa la prova principale di `N1`: inserire, ritirare e modificare una fonte durante il cambio, interrogare la vista corrente e un fork, misurare il picco di spazio mentre coesistono due generazioni (`CR:39`). Da misurare: `H7`.

### N2 — Eventi immutabili, stato derivato

Invece di archi con `valid_until` da aggiornare, nel grafo entrano **eventi**: apertura, sollecito, risoluzione, rettifica. Ogni evento cita il messaggio da cui nasce e porta l'oggetto a cui si riferisce e il momento dichiarato, anche incerto. Non si modifica mai.

Lo stato «aperto alla data X» si calcola ordinando gli eventi visibili al lettore. È la correzione che Codex chiede all'esempio dei bug mai risolti (`CX:44`): prima unire gli eventi dello stesso cliente e della stessa pratica, poi ordinarli. La risposta «nessuna risoluzione visibile entro la data» esce da sola e rispetta i permessi: chi non vede l'evento di chiusura ottiene la risposta corretta per ciò che può vedere.

Una rettifica è un evento nuovo che cita quello che corregge. È il caso di prova di Codex (`CR:26`): chiusura comunicata per il giorno 10, rettifica acquisita dopo che la sposta al 12. Alla domanda sul giorno 11, chi legge la revisione precedente alla rettifica ottiene «chiuso secondo la prima fonte»; chi legge quella successiva ottiene «ancora aperto». Una rettifica riferita a un'altra pratica non tocca la prima.

L'autorevolezza si assegna al tipo di affermazione, non alla fonte: per un reclamo la mail dell'interessato è la fonte primaria (`CR:26`).

Gli intervalli di validità si possono tenere nell'archivio derivato come tabella ricostruibile, per velocità. Nessuna riscrittura di archi, nessun conflitto di merge sugli orari.

### N3 — Contratto provvisorio dei plugin, senza costruire un'infrastruttura

Il motore ha già il percorso per estrattori esterni: `corpus_import` riceve segmenti e relazioni calcolati fuori. Un plugin è qualunque processo con una sessione. Non serve un registro né un ciclo di vita gestito dal motore. Serve un contratto scritto, valido per il banco. Concordo con Codex: il contratto diventa permanente solo dopo che almeno un arricchimento ha mostrato valore rispetto al motore da solo (`CR:5`).

| Campo o regola | Contenuto |
|---|---|
| Identità del lavoro | Fonte, revisione della fonte, procedura, versione della procedura. È la chiave di idempotenza: riscrivere sostituisce |
| Precondizione di scrittura | La scrittura dichiara la versione della fonte su cui il plugin ha lavorato. Il motore la verifica nello stesso turno della scrittura. Se nel frattempo la fonte è stata sostituita o ritirata, la scrittura è rifiutata. Un controllo fatto dal plugin un istante prima non basta (`CR:24`) |
| Provenienza | Segmento o posizione nel testo, modello se presente, punteggio |
| Natura dell'uscita | Una proposta, mai una decisione. Sta nell'archivio derivato (`N9`) |
| Lettura | Attraverso il cursore `E1`, con il contesto di lettura della propria sessione |
| Scrittura | Solo nella stessa classe di visibilità da cui il plugin ha letto. Mai verso una classe meno riservata |
| Guasto | Il motore non aspetta mai un plugin. Import e ricerca lessicale funzionano con il plugin spento. Chi chiede un risultato semantico deve poter distinguere tre casi: indice disponibile, elaborazione in corso, nessun risultato (`CR:16`) |
| Ritiro | Tutto ciò che una procedura ha scritto si può elencare e togliere per identificativo |

### N4 — Ancoraggio verificato per i plugin con LLM

Le mail dei clienti sono testo non fidato. Tre misure economiche:

1. **Uscita vincolata.** Schema chiuso con elenchi di valori ammessi e chiavi corte. Riduce anche i token: a 3 token al secondo ogni token costa.
2. **Ancoraggio obbligatorio.** Ogni fatto estratto indica la posizione nel testo. Un controllo deterministico verifica che quel tratto esista e che, per date, importi e codici, il tratto contenga davvero il valore dichiarato. Altrimenti il fatto si scarta.
3. **Nessuna promozione automatica.** Un testo ostile può al più produrre un valore sbagliato in uno schema chiuso, che resta una proposta e spesso non supera il controllo.

### N5 — La mappa dei macro-temi

Con `N1` la mappa è stabile. Per i nomi: subito le parole chiave più caratteristiche di ogni gruppo; poi, non in linea, il modello locale lento propone un nome leggibile. *Stima:* 64 macro-gruppi e 2.000 sottogruppi, circa 300 token letti e 12 scritti ciascuno, sono una notte di lavoro per generazione. Il nome proposto resta una proposta finché una persona non lo approva. Al cambio di generazione i nomi si trasferiscono ai gruppi più vicini e si segnalano quelli cambiati.

### N6 — Dove vive la posta

`D1` è risolta come sfaccettature, ma resta da decidere la sede fisica. Finché `QC1` è aperta sconsiglio un ramo riservato di lunga durata: vede il padre fermo al momento del fork. Proposta per la prima versione: **un solo vault** con manuali, analisi e posta, e l'accesso regolato dalle sessioni. Se la posta va nascosta a chi consulta i manuali, un secondo vault che contiene anche una copia dei manuali. È la decisione `D8`.

### N7 — Instradamento a dimensione ridotta

MatRAG indicizza i livelli alti della gerarchia con vettori più corti, usando modelli che permettono di troncare l'embedding. Per `E6` significa scegliere i gruppi con 64–128 dimensioni e calcolare il punteggio finale a dimensione piena. È un'ipotesi da provare solo con modelli che lo supportano. I risultati di MatRAG sono dichiarati dagli autori e li ho letti da un riassunto.

### N8 — Chi vede un segmento può aprire l'originale

Codex osserva che un estratto tecnico visibile porta alla mail intera, che può contenere la parte riservata (`CX:48`), e che un'etichetta su un segmento non concede accesso all'originale (`CR:13`). Con le sfaccettature al posto dei compartimenti la regola della prima versione va scritta in chiaro: un documento ha un solo livello di permesso e chi ne vede un segmento può aprirlo tutto. La riservatezza per singolo segmento non è un obiettivo di `R08`. Se servirà, la forma compatibile con il motore è un estratto declassificato: un documento distinto, creato con un'azione esplicita e tracciata.

Una domanda con più sfaccettature deve dichiarare l'unità a cui si riferisce (`CR:13`): «A e B nello stesso documento», «nello stesso passaggio» e «riferiti allo stesso oggetto» danno risposte diverse. Nell'interfaccia di ricerca l'unità è un parametro esplicito.

### N9 — Proposta e decisione sono record distinti

**Fatto.** Codex ha scritto un arco `Approved` con confidenza 92 e poi ha ripresentato la stessa tripla al normale `graph_put_batch` senza metadati: l'arco è tornato `Extracted` con confidenza 100 (`CR:48`). È coerente con i metadati predefiniti che il writer assegna (`crates/arco-core/src/lib.rs:714-745`).

**Conseguenza.** Nel mio primo documento un arco nasceva `Inferred` e veniva promosso sulla stessa tripla. Con quel percorso un plugin che ripete il proprio lavoro può cancellare la decisione di una persona. In più, due rami che scrivono la stessa proposta confliggono al merge per il solo orario (`CR:50`). La disciplina dei plugin non basta: la protezione deve stare nel motore e nel modello dei dati.

**Proposta.**

1. Le proposte dei plugin non entrano nel grafo. Stanno nell'archivio derivato, con la chiave di `N3`. Si ricostruiscono, si ritirano per chiave e non partecipano al merge.
2. Nel grafo entrano solo due tipi di arco: quelli deterministici, `Extracted`, e quelli decisi da una persona, `Approved`, scritti una volta dalla promozione insieme alle loro fonti.
3. Il motore rifiuta una scrittura che abbassa lo stato di un arco esistente, salvo richiesta esplicita di una sessione autorizzata. È una precondizione sul valore atteso, dello stesso tipo di quella che il corpus usa già per sostituire un documento (`CR:24`).

**Che cosa si ottiene.** Gli archi deterministici con metadati predefiniti passano già l'esportazione attuale: resta da risolvere solo il viaggio di andata e ritorno degli `Approved` (`T1`), cioè la terza prova chiesta da Codex (`CR:87`). Spariscono dal grafo le riscritture e le rimozioni dovute al ricalcolo (`S6`) e i relativi conflitti di merge.

**Che cosa si paga.** Una proposta non promossa non è raggiungibile con `traverse`. Il percorso di lettura deve unire, al momento del punteggio, i vicini proposti presi dall'archivio derivato. Il caso «soli archi» del banco (`T4`) si prova in un vault di prova, dove gli archi si possono materializzare senza rischio.

---

## 6. Fase A minima

Lo scopo è avere i primi numeri in pochi giorni e decidere `H1`, da cui dipende l'interfaccia del servizio. Coincide con la decisione consigliata da Codex: scegliere prima la migliore ricerca utilizzabile ad agenti spenti, poi misurare quanto aggiunge la codifica della domanda (`CR:5`, `CR:87`).

| Passo | Contenuto | Decide |
|---|---|---|
| `A0` | Decisione `D7` sui dati reali | Chi può annotare |
| `A1` | Corpus S con tre verità di riferimento (pertinenza, identità, sostegno). Soglie minime di qualità fissate prima. Separazione fra taratura e verifica per documento, conversazione e modello di messaggio | — |
| `A2` | `C0`, `C1`, `C5` con due o tre modelli. Ricerca esatta, senza indice. Risultati per classe di domanda. Prima si fissa quale ricerca lessicale sceglie i semi di `C5`: quella esatta scorre i documenti per chiave e applica il limite, quella per similarità ordina in altro modo (`CR:40`). Si misura quante volte fra i semi c'è almeno un passaggio pertinente (`CR:77`) | `H1`, scelta del modello |
| `A3` | Corpus M: distribuzione dei punteggi per lingua, modelli di messaggio deterministici, squilibrio delle partizioni, richiamo dell'indice rispetto alla ricerca esatta | `H3`, `H5`, `H7` |
| `A4` | Solo dopo: i quattro casi di `T4`, estrattori per la prosa, plugin con LLM | `H2`, `H4`, `H8`, `H9` |

**Tre prove bloccanti prima di pubblicare risultati derivati nel prodotto** (`CR:87`).

| Prova di Codex | Che cosa la rende superabile |
|---|---|
| La risposta pubblica resta identica attraverso la soglia dei permessi | `O2`, `N1` |
| Una fonte ritirata durante un lavoro sparisce dalla vista corrente | `N3` (precondizione di scrittura), `T3` |
| Un'approvazione si ripristina con le sue fonti | `N9`, `T1`, `QC9` |

**Ipotesi aggiunte.**

| | Ipotesi | Se è falsa |
|---|---|---|
| `H7` | Con centroidi congelati il richiamo ai primi 10 rispetto alla ricerca esatta resta ≥ 0,95 dopo una crescita del 25% senza ricostruzione, e il picco di spazio durante il cambio di generazione è sostenibile | Generazioni più frequenti, oppure divisioni in linea rinunciando alla coincidenza byte per byte in modalità approssimata |
| `H8` | Sul campione R03 gli estrattori a encoder recuperano relazioni dalla prosa italiana con precisione ≥ 0,9 sulla catena completa, comprese negazioni, ruoli invertiti e coppie senza relazione | Restano regole Rust e proposta di regole non in linea |
| `H9` | Con uscita vincolata e ancoraggio verificato, le scadenze estratte dal modello locale hanno precisione ≥ 0,95 | Il plugin resta sperimentale |

`H4` si divide: `H4a` gerarchia contro indice piatto nel recupero; `H4b` utilità della mappa come panoramica, con un compito proprio: una persona deve individuare un tema e due fonti pertinenti, e si annotano successo e tempo (`CR:79`).

**Misura da aggiungere** (`CX:77`, `CR:39`): quanti vicini esatti recupera l'indice approssimato a parità di modello e sui soli passaggi visibili. Separa la qualità del modello da quella dell'indice.

---

## 7. Decisioni e domande ancora aperte

**Per il responsabile.**

- Confermare `D1`–`D6`.
- `D7` — Le mail reali possono essere lette da modelli in cloud per l'annotazione? Tre revisori in cloud significano tre fornitori che vedono dati di clienti. Alternative: mascheramento locale e deterministico di nomi, indirizzi, telefoni e coordinate bancarie prima dell'annotazione, oppure annotazione con modelli locali.
- `D8` — Sede della posta: vault unico, secondo vault con copia dei manuali, o ramo riservato (`N6`).

**Per Codex: stato delle domande del primo documento.**

| | Domanda | Stato |
|---|---|---|
| `QC1` | Un ramo riservato di lunga durata è il posto previsto per un corpus riservato? Come si riallinea al padre dopo il fork? | Aperta |
| `QC2` | Costo e rischio di `E1`–`E7`; quali toccano il formato su disco | Risposta (`CR:32-40`) |
| `QC3` | Nodo che riceve 40.000 archi entranti in 10.000 commit | Misurato il regime a blocchi da 1.000. Resta quello a piccoli commit: sezione 3 |
| `QC4` | `graph_put_batch` sullo stesso arco aggiorna la riga? | Risposta: sovrascrive, anche un `Approved` (`CR:48`) |
| `QC5` | Due aggiunte identiche confliggono per il solo orario? | Confermato (`CR:50`) |
| `QC6` | Latenza quando la maschera supera la soglia di cache | Aperta. Codex ha definito la prova: due casi ai due lati della soglia, con `Uid` densi e sparsi (`CR:42`) |
| `QC7` | Eseguire la suite sui punti `S1`–`S14` | Parziale: 21 test mirati passati, tre comportamenti riprodotti (`CR:46-50`) |

**Per Codex: domande nuove.**

- `QC8` — `N1` soddisfa il criterio «coincide con la ricostruzione pulita»? Vedi controindicazioni?
- `QC9` — Per il viaggio di andata e ritorno degli archi `Approved` serve uno schema nuovo o basta estendere `arco.snapshot.v2`?
- `QC10` — `N9`: quanto costa nel batch una precondizione che rifiuta l'abbassamento di stato? Vedi casi in cui le proposte devono per forza stare nel grafo?

**Per Gemini.**

- `QG9` — Che cosa significa «pigro» per l'archivio: niente vettori o niente arricchimenti? (`O4`)
- `QG10` — Quale obiettivo di latenza per `C2`? (`O3`)
- `QG11` — Accetti `N1`, cioè nessuna divisione in linea dentro una generazione?
- `QG12` — Accetti `N2` e `N3` al posto degli intervalli aggiornabili e di un'infrastruttura di plugin?
- `QG13` — Accetti `N9`? L'uscita di un plugin diventa una proposta nell'archivio derivato e non un arco `Inferred` nel grafo.
