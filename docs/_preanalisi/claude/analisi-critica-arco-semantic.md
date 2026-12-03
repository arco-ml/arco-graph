# Analisi critica e controproposta: lo strato semantico di Arco Graph

| | |
|---|---|
| **Oggetto** | Bozze Gemini in `docs/_preanalisi/gemini/`: Parte 1 e Parte 2 di `arco-semantic` |
| **Autore** | Claude (Anthropic) |
| **Data e base** | 3 dicembre 2026, ramo `dev` al commit `5535db2` |
| **Destinatari** | Responsabile del progetto, Gemini, Codex |
| **Stato** | Bozza per la discussione a tre. Non modifica la cartella `gemini/`, come chiede il suo README |

**Aggiornamento.** Il seguito è in [`riscontro-parte-3-e-revisione-codex.md`](riscontro-parte-3-e-revisione-codex.md). Rettifica i punti `S5`, `E4` ed `E5`, `M8`, `M9`, le sezioni 6.3, 6.4 e 6.5, `C6`, `H1` e la voce DAG-RAG dell'Appendice B. Riporta anche quali domande `QC1`–`QC7` hanno già una risposta di Codex.

**Come citare.** `P1:n` è la riga *n* di `architettura_semantica_e_gerarchica_arco_graph.md`. `P2:n` è la riga *n* di `specifica_integrativa_arco_semantic_parte_2.md`. Gli altri percorsi partono dalla radice del repository. Ogni punto ha una sigla (`S` scostamenti dal motore, `M` merito, `L` lacune, `E` estensioni del motore, `H` ipotesi da misurare, `D` decisioni, `Q` domande): chi risponde può usare la sigla e scrivere *accetto*, *contesto con prova* oppure *propongo altro*.

**Che cosa è stato verificato.** Il codice è stato letto, non compilato né eseguito: su questa macchina `cargo` non è installato. Le affermazioni sul motore riportano file e riga; diciassette di esse sono passate da un controllo indipendente incaricato di smentirle (quattordici confermate, tre precisate, nessuna smentita). Le fonti esterne sono state verificate sul web. Le stime numeriche sono segnate come *stima* e vanno misurate. I dettagli sono nell'[Appendice C](#appendice-c--limiti-di-questa-analisi).

---

## 1. Sintesi

**L'idea di fondo è giusta e va tenuta.** Tutto ciò che non dipende dalla domanda si calcola una volta, in scrittura e fuori dal percorso di lettura: collegamenti fra documenti, ponti fra italiano e inglese, famiglie di messaggi uguali, argomenti. La lettura resta deterministica, economica e senza LLM. È la parte migliore della bozza e la controproposta la conserva.

**La forma proposta non regge su tre piani.**

1. **Motore e specifica.** La bozza si dichiara «compatibile al 100%» con la v1.3 (`P1:4`). Quattordici punti non combaciano con il codice, e quattro regole scritte nella specifica risultano violate (`S1`, `S10`). I più pesanti: i permessi valgono per ramo e non per nodo, quindi i «due emisferi» non possono convivere come compartimenti; un solo arco pesato o `Inferred` oggi fa fallire l'esportazione dell'intera vista; il grado entrante non si legge «in nanosecondi»; cambiare `EdgeMeta` rompe i vault esistenti.
2. **Merito.** La bozza usa come grafo di significato ciò che in letteratura è un indice di ricerca (Vamana, SPANN). Ne derivano soglie di coseno assolute che dipendono dal modello, una regola «ponte» che individua i confini di una partizione, un criterio BIC che così com'è scritto sceglie sempre il massimo, una migrazione di modello decisa su una misura che non dice quale modello ha ragione.
3. **Prodotto.** Mancano il punto d'ingresso della domanda, i nomi dei gruppi, la struttura certa della posta (conversazioni, persone, identificativi), il tempo, e un banco di prova capace di dare torto alle scelte.

**Controproposta in sei righe.**

1. I blocchi di testo sono voci d'indice, non nodi. Nel grafo entrano le cose che vale la pena attraversare: documenti, conversazioni, persone, concetti, argomenti, modelli di messaggio.
2. I vettori e l'indice dei vicini stanno in un archivio derivato e ricostruibile, fuori dal grafo a revisioni. La gerarchia di centroidi di Gemini diventa quell'indice: lì funziona bene.
3. Prima gli agganci certi (identificativi, conversazioni, modelli di messaggio), poi il significato. I concetti nascono dai manuali e dalle analisi, non da un k-means anonimo.
4. Nel grafo si scrivono pochi archi derivati, tipizzati, con stato `Inferred`, punteggio, modello e passaggi di origine. Si promuovono ad `Approved` con una verifica.
5. Il motore non calcola embedding: li riceve, come oggi riceve segmenti e relazioni da un estrattore esterno. Resta puro Rust e agnostico.
6. Ogni scelta passa da un banco di prova con verità di riferimento e confronti di base, definito prima di scrivere codice.

**Prime tre mosse.** Decidere `D1`–`D4` (sezione 9). Costruire il banco v2 e misurare le ipotesi `H1`–`H6` (sezione 8). Far stimare a Codex le estensioni `E1`–`E7` (sezione 6.2).

---

## 2. Che cosa regge e va tenuto

| Idea della bozza | Perché è buona | Dove resta nella controproposta |
|---|---|---|
| Separare il percorso freddo di scrittura da quello caldo di lettura (`P1:16-19`) | Sposta il costo dove non pesa sull'utente e toglie l'LLM dalla lettura | Tutta la sezione 6 |
| Collegare in scrittura mail italiane e manuali inglesi | È il vero vantaggio: una ricerca lessicale italiana arriva al manuale inglese senza modello a tempo di domanda | Ipotesi `H1`, sezione 6.4 |
| Soglie come ipotesi e banco di prova prima del Rust (`P2:11-20`) | È il metodo corretto | Sezione 8, resa più severa |
| `model_id` su ogni dato derivato; mai toccare `Extracted` e `Approved` (`P1:110-112`) | Rende reversibile il cambio di modello | Sezione 6.3, provenienza |
| Aggiornamento locale e grado limitato contro la «palla di pelo» | Obiettivo giusto | Pochi archi tipizzati, sezione 6.3 |
| Scrittura a pacchetti attraverso l'unico scrittore, ripresa dall'ultima revisione indicizzata (`P2:132-137`) | Coincide con il modello del motore: un solo batch atomico per avanti, inverso e indici | Richiede `E1` |
| I centroidi non devono mescolare livelli di permesso (`P1:101-106`, `P2:82-94`) | L'intuizione è esatta. Cambia solo il meccanismo, vedi `S1` | Regole ACL, sezione 6.5 |
| Riconoscere i cloni e il rumore come problema di primo piano nella posta (`P2:36-80`) | Su due milioni di mail è il fattore che decide costo e qualità | Modelli di messaggio deterministici, sezione 6.3 |
| Scartare i riassunti LLM per ogni nodo interno e il PageRank a tempo di domanda (`P2:113-116`) | Scelta di costo sensata | Resta, con la lacuna `L2` sui nomi |
| `ks_vectors` come archivio separato per `Uid` e modello (`P1:131`) | Il testo di un nodo non cambia a parità di `Uid`, quindi la chiave regge fra rami | `E2`, con permessi ed eliminazione |

---

## 3. Dove la bozza non combacia con il motore e con la specifica

### S1 — I permessi valgono per ramo, non per nodo

**La bozza.** I blocchi tecnici e relazionali ricevono due `Scope` diversi, puntano allo stesso `Episode` e gli sviluppatori vedono solo `Scope: Technical` (`P1:46-50`). I centroidi sono calcolati per coppia anello e scope; un nodo `Secret` si aggancia a un centroide `Operational` «grazie a `VisibleMask`» (`P1:104`).

**Il motore e la specifica.**

- Un lettore apre un ramo solo se possiede **tutti** gli scope richiesti dal ramo: `docs/specifica_tecnica_arco_graph.md:275`, `crates/arco-core/src/acl.rs:15-21`.
- Un ramo accetta solo nodi dentro la propria politica: `acl.rs:11-13`, applicato in scrittura (`crates/arco-core/src/lib.rs:623`) e nell'importazione dei documenti (`crates/arco-core/src/corpus.rs:278`).
- `main` nasce `Public` senza scope (`lib.rs:1038-1053`), quindi accetta solo nodi `Public` con scope 0. La «promozione esplicita» prevista dalla specifica non è nel codice.
- Chi è ammesso a un ramo ne vede tutti i nodi: la maschera diventa la sola maschera d'anello (`acl.rs:164-168`).
- Un ramo figlio vede il padre fermo alla revisione del fork (`crates/arco-core/src/history.rs:255-270`). Il merge va solo dal figlio al padre diretto (`crates/arco-core/src/merge.rs:82-99`). Non esiste riallineamento del figlio: le azioni sui rami sono elenco, fork, merge, scarto, fissaggio, confronto e potatura.
- Precisazione: anello e scope sono memorizzati e filtrati per nodo (`crates/arco-proto/src/lib.rs:100-101`, `acl.rs:23-26`). Sono la regola di ammissione e quella di scrittura a renderli, di fatto, per ramo.

**Conseguenze.**

1. I due emisferi non possono convivere come compartimenti sullo stesso ramo: per contenere entrambi il ramo deve richiedere entrambi gli scope, e lo sviluppatore con il solo `Technical` non lo apre.
2. Come rami fratelli nessun lettore li vede insieme, perché la discendenza ha un solo padre. L'algebra fra emisferi (`P1:52-57`) non è eseguibile.
3. Come rami annidati funziona un solo verso: il ramo riservato vede il pubblico, ma fermo al momento del fork.
4. L'aggancio asimmetrico di `P1:104` è realizzabile, però con la sovrapposizione dei rami e non con la maschera: il nodo riservato vive nel ramo figlio e punta al centroide del padre; i lettori del padre non lo vedono. Il «centroide ombra» è un centroide scritto nel ramo figlio.

**Correzione.** Tecnico e relazionale sono **sfaccettature** (etichette sul segmento, anche più d'una), non compartimenti di sicurezza. I compartimenti veri restano i rami o i vault. I dati derivati da un solo documento seguono quel documento; gli aggregati si calcolano dentro una sola discendenza (sezione 6.5). Se serve un compartimento vivo e laterale sullo stesso ramo, è una modifica al modello di permessi del motore e va decisa a parte: `D1`.

### S2 — Il grado entrante non si legge «in nanosecondi»

**La bozza.** La cardinalità degli archi entranti «è già memorizzata nella `RoaringTreemap` di `ks_post_rev` ed è leggibile in nanosecondi tramite `bitmap.len()`» (`P2:109`).

**Il motore.** Una lista di adiacenza è una serie di patch per ramo, predicato, nodo e revisione. Ogni otto patch viene scritto un checkpoint cumulativo, ogni sedici nel percorso per intervalli densi (`crates/arco-core/src/history.rs:15-19`, `647-727`). Leggere significa scandire all'indietro fino al checkpoint, riapplicare le patch, ripetere per ogni strato della discendenza, poi intersecare con la visibilità (`history.rs:287-353`). Non esiste un contatore di grado. Il grado è per predicato, per ramo e, con un contesto di lettura, è quello visibile al lettore.

**Conseguenze.**

- La penalità di popolarità (`P2:110`) richiede una ricostruzione per ogni vicino candidato, più costosa proprio sui nodi più popolari.
- Un nodo che riceve archi nel tempo riscrive l'intera lista ogni otto scritture. *Stima:* per *N* archi entranti arrivati in *N/b* commit i byte scritti crescono come *N²/(16·b)* per il costo di un elemento; con 40.000 archi, quattro per commit e due byte per elemento sono circa 50 MB per un solo nodo. Il motore conserva ogni revisione finché non si pota in modo esplicito (`crates/arco-core/src/retention.rs:84-85`).
- La forma compatta esistente copre il caso opposto: una sorgente che scrive almeno 128 archi in un solo batch, senza pesi (`crates/arco-core/src/compact_fanout.rs:42-62`).

**Correzione.** Tenere i gradi in un contatore derivato del worker, calcolato per discendenza. Evitare nodi collettori alimentati un arco alla volta: `INSTANCE_OF` verso il canonico, `IN_CLUSTER` verso il macro-centroide, `Unclassified`. Vanno nell'archivio derivato (sezione 6.2), non nelle liste a revisioni.

### S3 — I pesi si possono scrivere ma nessuna lettura li usa

**La bozza.** In lettura il motore usa «le `RoaringTreemap` e i pesi già salvati in `EdgeMeta`» (`P1:19`).

**Il motore.** `traverse` segue un predicato e restituisce un insieme non ordinato (`crates/arco-core/src/query.rs:11-113`). Nessun operatore ordina o filtra per `weight_cost`. Leggere un peso richiede una lettura puntuale per arco (`crates/arco-core/src/evidence.rs:258-291`). I filtri per stato, orizzonte e testo scandiscono tutti i candidati (`query.rs:130-150`, `254-271`).

**Correzione.** Serve un operatore nuovo, piccolo: vicini di un nodo ordinati per peso con limite, più l'insieme delle sorgenti che puntano a un nodo dato (`E4`). Con al massimo 24 vicini sono 24 letture puntuali: resta sotto il millisecondo.

### S4 — Aggiungere campi a `EdgeMeta` «subito» rompe i vault esistenti

**La bozza.** Aggiungere ora `model_id: u32` e `polarity: i8`, «+5 B» (`P1:135`, `P2:147`).

**Il motore.** `EdgeMeta` è un record rkyv senza etichetta di versione (`crates/arco-proto/src/lib.rs:111-116`). Cambiarne i campi cambia il formato su disco di ogni riga di `ks_edge_meta`. Per i dati derivati il codice segue un'altra regola: formato nuovo, etichetta nuova, riempimento a posteriori (`corpus.rs:144`).

**Inoltre** `polarity` duplica un'informazione che la bozza esprime già con tre predicati distinti (`P1:91`).

**Correzione.** Nessuna modifica a `EdgeMeta`. La provenienza va in `attrs_json`, che è già un vettore di byte e oggi accetta JSON libero sugli archi senza citazione (`lib.rs:732-744`). Se serve su archi con citazione, si estende il record di citazione con una versione 2 (`E3`).

### S5 — Un solo arco semantico fa fallire l'esportazione dell'intera vista

**Il motore.** `native_snapshot` rifiuta la vista se un arco visibile ha stato diverso da `Extracted`, confidenza diversa da 100, peso diverso da zero oppure attributi senza citazione (`merge.rs:237-250`). L'esportazione `.arcopack` passa da lì (`crates/arco-doc/src/pack.rs:104-109`).

**Conseguenza.** Ogni arco proposto dalla bozza è `Inferred` e pesato. Il primo che entra in un ramo ne blocca l'esportazione.

**Correzione.** Decidere la politica (`E5`): esportare i derivati con la loro provenienza, oppure escluderli per spazio di nomi del predicato e ricostruirli a destinazione. Consiglio la seconda: i derivati sono ricostruibili per definizione.

### S6 — Rimuovere e sostituire archi è quasi impossibile oggi

**La bozza.** Aggiornare o cancellare un documento ricalcola gli archi dei vicini «in pochi millisecondi» (`P1:76`). La mitosi riassegna gli `IN_CLUSTER` «in un unico write-batch atomico» (`P1:96-99`). La potatura α-RNG toglie archi a ogni inserimento.

**Il motore.** La rimozione pubblica è un arco per commit (`lib.rs:463-487`). Un batch è di sole aggiunte o di sole rimozioni (`lib.rs:511-518`). Il servizio non espone né rimozione di archi né cancellazione di nodi: nessuno dei suoi metodi lo fa (`crates/arco-graphd/src/service.rs:300-512`).

**Correzione.** Batch misti e rimozione a blocchi nel servizio (`E4`). Soprattutto: tenere fuori dal grafo le strutture che cambiano di continuo.

### S7 — Il ramo ombra per la migrazione non scala

**La bozza.** Rigenerare gli archi con il nuovo modello su `migration-m2`, poi `merge` atomico (`P1:117`).

**Il motore.** Il merge è tutto o niente, sotto il blocco dell'unico scrittore, lineare nelle chiavi toccate. La misura disponibile è un p95 di 324,594 ms per 10.000 archi (`docs/risultati-revisioni-r01.md:12`). Oltre non ci sono misure: l'estrapolazione lineare a decine di milioni di archi dà decine di minuti di scritture ferme. Una qualsiasi modifica concorrente alle stesse chiavi nel padre annulla tutto (`crates/arco-core/src/merge/delta.rs:95-110`). Il ramo ombra non vede le mail arrivate dopo il fork.

**Correzione.** Generazioni nell'archivio derivato: si costruisce la generazione nuova accanto alla vecchia e si sposta un puntatore. Nessun merge. Vedi sezione 6.6.

### S8 — Prove e citazioni: che cosa si può già fare

- Un arco nativo con fonte porta una sola citazione a un solo documento, e i suoi attributi sono riservati alla citazione (`evidence.rs:177-184`, `lib.rs:732-737`).
- Il servizio non espone la scrittura con fonte: un processo esterno ha `graph_put_batch` e `corpus_import`.
- Un arco fra due nodi documento è visibile solo a chi vede entrambi: la visibilità congiunta è già garantita dagli estremi.
- Le relazioni dichiarate nei documenti (`Claim`, `corpus.rs:80-85`) non hanno peso, confidenza né stato, e reimportare un documento con relazioni diverse crea una nuova versione (`corpus.rs:270`, `300-304`).

**Conseguenza utile.** Un worker esterno può già scrivere archi `Inferred`, pesati, con la provenienza in `attrs_json`, senza cambiare formato. Mancano esportazione, rimozione e lettura pesata (`S3`, `S5`, `S6`).

### S9 — Numerazione e piano già esistente

- I keyspace aperti sono quattordici (`crates/arco-core/src/storage.rs:22-37`), non dodici. La numerazione «#13, #14, #15» di `P2:143-150` è da rifare.
- La Fase 3 della specifica prevede già «vettori quantizzati sotto `VisibleMask`» (`docs/specifica_tecnica_arco_graph.md:352`).
- La storia `R08` della board prevede già embedding locali e indice dei vicini, dopo `R02` (`docs/analisi-scostamenti-e-riallineamento.md:200`). La bozza non le cita: va presentata come progetto di `R08`.

### S10 — Tre invarianti toccate

| Invariante | Dove | Punto della bozza | Esito |
|---|---|---|---|
| 100% Rust, niente C o C++ | `docs/specifica_tecnica_arco_graph.md:39` | Encoder «ModernBERT / ONNX INT8» nel percorso freddo (`P1:44`) | ONNX Runtime è una libreria C++. Dentro il motore viola l'invariante. Vedi `D4` |
| Niente concetti di dominio nel nucleo | `docs/specifica_tecnica_arco_graph.md:37` e precedente `D01` | `EventUid` da `Message-ID`, `ActorId`, emisferi, keyspace dedicati agli eventi (`P2:50-80`) | Sono concetti di posta e di assistenza clienti. Vanno in un profilo esterno, come le regole spostate in `arco-extract-profiles` |
| Originali senza perdita | `docs/specifica_tecnica_arco_graph.md:17`, `45` | Il rumore ripetitivo «non deve nemmeno entrare in `ks_blobs`» e il testo delle mail di sistema «viene scartato» (`P2:46`, `P2:66`) | Contraddice l'invariante e anche `P1:45`, dove il testo resta recuperabile. Vedi `M9` |

### S11 — Il worker non ha un flusso di modifiche da seguire

Il giornale delle modifiche esiste ma è interno al crate (`crates/arco-core/src/change_log.rs:137-149`). Fuori dal crate `diff` restituisce solo conteggi (`merge.rs:198-209`). Il nucleo non ha thread né codice asincrono. «Riprendere dall'ultima `RevSeq` indicizzata» (`P2:136-137`) richiede un'interfaccia pubblica nuova: `E1`.

### S12 — L'idempotenza dell'importazione esiste già

Reimportare lo stesso documento con la stessa chiave è già un'operazione nulla (`corpus.rs:300-304`). I blob sono deduplicati per BLAKE3 dei byte. `ks_seen_events` (`P2:56-60`) serve solo a ricordare ciò che si è deciso di non conservare, cioè il caso che `S10` sconsiglia.

### S13 — Blocchi come nodi: tre-sei volte la scala misurata

Ogni nodo porta un originale in `ks_blobs` (`lib.rs:641-654`). Oggi il testo di un documento è già memorizzato fino a quattro volte: blob, vista normalizzata, segmenti, passaggi dell'indice. I segmenti non sono nodi (`corpus.rs:40-43`). *Stima:* due milioni di mail con due o tre blocchi utili danno da quattro a sei milioni di nodi blocco, più `PART_OF`, `IN_CLUSTER` e fino a 24 archi semantici ciascuno. Le misure del motore arrivano a un milione di nodi e cinque milioni di archi (`docs/whitepaper.md:68`).

### S14 — Il punto d'ingresso testuale oggi non scala

La similarità attuale conta parole in 128 caselle e scandisce tutti i passaggi visibili (`crates/arco-core/src/search.rs:9`, `218-245`). L'indice carica in memoria ogni documento visibile (`search.rs:160-190`). Il servizio tiene in cache otto indici assemblati per ramo, revisione e contesto: ogni nuova revisione obbliga a ricaricare tutto alla ricerca successiva (`crates/arco-graphd/src/service.rs:98-130`). Con un flusso continuo di mail ogni ricerca ricaricherebbe l'intero indice. Le misure sono su 56 documenti (`docs/whitepaper.md:86`). Senza `R02` non c'è modo di entrare in due milioni di mail partendo da un testo.

---

## 4. Dove la bozza è debole nel merito

### M1 — «Lettura sotto 1 ms senza matematica vettoriale» vale solo partendo da un nodo

Se l'agente è già su un nodo, leggere vicini precalcolati costa poco. Se parte da una domanda in testo libero servono un ingresso lessicale, oppure l'embedding della domanda e una ricerca fra i centroidi: cioè un modello e calcolo vettoriale in lettura. La bozza non descrive questo passo.

Il traguardo «< 1 ms» ottimizza la cosa sbagliata. Un agente impiega secondi nella propria chiamata al modello. Propongo: p95 sotto 20 ms senza modello a tempo di domanda, sotto 60 ms con embedding della domanda. Vedi `D2`.

### M2 — Un grafo di navigazione non è un grafo di significato

In Vamana la potatura α-RNG serve a rendere navigabile un indice: si cerca partendo da un punto d'ingresso e a ogni passo si calcolano distanze dalla domanda. La bozza la combina con una soglia stretta di similarità (`P1:72`) e promette «scorciatoie a lungo raggio» con «meno di 3 salti garantiti» (`P2:123-127`). Le due cose si escludono: la soglia elimina proprio gli archi lunghi. E senza vettore della domanda in lettura i «salti» non sono più quelli dell'articolo. L'articolo di DiskANN, inoltre, non garantisce un numero di salti: afferma una convergenza in un numero logaritmico di passi solo per una costruzione ideale e riporta, come dato sperimentale, «2–3 volte meno salti» di altri indici. È probabile che i «3 salti» vengano da lì.

**Che cosa resta di buono.** Come regola di *diversificazione* dei vicini la potatura è utile: evita di elencare cinque quasi-copie. Va chiamata così.

**Correzione.** Due strutture distinte: un indice dei vicini, derivato e ricostruibile, per generare candidati; pochi archi di significato nel grafo, scelti e verificati.

### M3 — Le soglie assolute di coseno non si trasportano

`τ_edge ≈ 0,86` (`P2:13`) non ha significato senza il modello. Nella famiglia E5 il coseno fra testi qualunque cade di norma fra 0,7 e 1,0, come spiega la scheda del modello; in altri modelli testi non correlati stanno sotto 0,5. Le coppie italiano-inglese ottengono punteggi più bassi delle coppie nella stessa lingua, e un identificatore nudo come `OverdueInvoiceLockException` si confronta male con una frase (`P1:13`): conviene confrontare la sua *descrizione* nel manuale.

**Correzione.** Soglie per modello e per fascia di lingua, tarate su coppie etichettate (sezione 8). Decisione finale affidata a un secondo controllo sui soli candidati.

### M4 — La gerarchia cresce ma non si riequilibra

- Dopo una divisione vanno riassegnati anche i punti dei gruppi **vicini**: alcuni ora sono più prossimi a uno dei nuovi centri. È il motivo per cui esiste il protocollo LIRE di SPFresh. La mitosi di `P1:96-99` riassegna solo i membri del gruppo diviso: il richiamo degrada nel tempo.
- Non sono previste fusioni né ribilanciamenti quando un gruppo si svuota. L'albero diventa sbilanciato e la «complessità sempre limitata a O(log N)» (`P1:99`) non è garantita.
- `τ_domain < 0,45` verso `Unclassified` (`P1:65`) è un'altra soglia assoluta.

### M5 — GMM e BIC: la formula scritta sceglie sempre il massimo

`P2:32` scrive `BIC(k) = k·ln(n) − 2·ln(L̂_k)` con *k* numero di figli. Nel BIC il primo termine moltiplica il numero di **parametri liberi**, non di componenti: nella formula di RAPTOR, da cui la bozza la riprende, *k* è appunto il numero di parametri del modello. Con *k* fino a 6 e *n* di qualche migliaio la penalità vale poche decine, mentre la verosimiglianza migliora di migliaia a ogni componente in più: il minimo cade quasi sempre su *K_max*.

Con il conteggio corretto il problema si rovescia. In 384–1024 dimensioni una gaussiana a covarianza piena ha decine di migliaia di parametri per componente e con 1.500–4.096 punti è singolare. Per questo RAPTOR riduce la dimensione prima del GMM. La bozza scarta la riduzione perché globale (`P2:115`), ma ne basta una **locale**: analisi delle componenti principali sul solo gruppo da dividere, 16–32 dimensioni.

**Correzione.** K-means sferico bisecante con vincolo di equilibrio delle dimensioni, oppure riduzione locale più GMM diagonale con BIC corretto. Si sceglie sul banco.

### M6 — Il «ponte» è l'assegnazione ai confini di SPANN

La regola `(d_i − d_1)/d_1 ≤ ε` (`P1:86`) equivale a `d_i ≤ (1+ε)·d_1`: è l'assegnazione multipla ai gruppi vicini che SPANN usa per non perdere richiamo ai bordi di una partizione, con un tetto di otto repliche e una regola che salta i gruppi ridondanti. Il ponte di HiRAG è un'altra cosa: un insieme di cammini fra entità chiave, calcolato a tempo di domanda. In alta dimensione molti punti sono quasi equidistanti da più centri. Etichettarli `SEMANTIC_BRIDGE` trasforma un artefatto geometrico in un'affermazione di significato.

**Correzione.** La regola resta, nell'indice, per il suo scopo. Il ponte vero si riconosce dal contenuto: un documento i cui segmenti cadono in argomenti diversi, o che cita gli identificativi di due ambiti.

### M7 — Polarità e contraddizioni non escono dagli embedding

I codificatori di frasi sono poco sensibili alla negazione: «funziona» e «non funziona» restano vicini. Il banco NevIR mostra che la maggior parte dei modelli di recupero ordina due testi che differiscono per la sola negazione come farebbe il caso, o peggio; si salvano i modelli che leggono la coppia insieme. Le regole lessicali di `P1:91` sono fragili in due lingue; un classificatore di implicazione su ogni coppia costa troppo su milioni di coppie.

**Correzione.** Restringere il campo. La contraddizione interessa fra fonti normative (manuale contro analisi) e nel tempo (una versione che sostituisce l'altra). Fra mail di clienti non è un dato utile. Le varianti di versione si riconoscono bene con le ancore esatte, come la bozza intuisce.

### M8 — Collassare i cloni per coseno butta via la parte preziosa

Una soglia di 0,97 (`P2:40`) unisce «stesso modello, numero d'ordine diverso», che è ciò che si vuole, ma scarta proprio le parti variabili: numero d'ordine, importo, cliente. Sono gli agganci esatti più utili.

**Correzione.** Estrazione deterministica dei modelli di messaggio: si mascherano numeri, date e codici, si calcola l'impronta dello scheletro, e i campi variabili diventano attributi. È puro Rust, spiegabile, senza modello. Gli embedding restano per il testo davvero libero.

**Permessi.** Il canonico deve appartenere allo stesso compartimento dell'istanza, altrimenti l'arco è invisibile e l'istanza resta senza contenuto semantico, oppure il conteggio rivela dati riservati.

### M9 — Il filtro alla porta: perdita di dati e nuova superficie d'attacco

- **`Message-ID`.** La RFC 5322 (paragrafo 3.6.4) raccomanda la presenza del campo e chiede a chi genera l'identificativo di garantirne l'unicità, ma chi riceve non può verificarla. Molti messaggi non hanno il campo, e la stessa mail arriva in più copie con lo stesso identificativo. Un mittente difettoso o ostile può far scartare un messaggio vero inviandone prima uno con lo stesso identificativo.
- **Scarto irreversibile.** La decisione «è rumore» la prende un classificatore. Se sbaglia, il dato non c'è più.
- **Registro delle occorrenze.** `ks_event_occurrences` conserva chi ha scritto e quando, fuori da rami, permessi, ritenzione e pacchetti. È un dato personale che sopravvive alla cancellazione della mail e un canale laterale fra compartimenti.

**Correzione.** Conservare tutto; decidere per ogni documento solo se indicizzarlo. L'identità è l'impronta del contenuto, con il `Message-ID` come indizio. Le occorrenze nel tempo si rappresentano nel grafo con nodi di periodo (sezione 6.3), che ereditano rami e permessi.

### M10 — La penalità di popolarità dipende dal lettore

`P2:111` precisa che il grado è «visibile o locale al ramo». Allora il peso effettivo cambia da lettore a lettore e non si può salvare; calcolato su tutti gli archi diventa un canale laterale, perché un inserimento riservato sposta un punteggio pubblico. Nota di attribuzione: la specificità dei nodi è definita nel primo HippoRAG, dove pesa solo i nodi di partenza della domanda; non è uno smorzamento di ogni nodo intermedio. HippoRAG 2, inoltre, chiama un LLM a tempo di domanda per filtrare le triple: non è un esempio di lettura senza modello.

### M11 — Il cambio di modello è deciso sulla misura sbagliata

- La sovrapposizione dei vicini fra due modelli (`P1:115-116`) non dice quale dei due ha ragione. Una sovrapposizione bassa può essere un miglioramento o un peggioramento. Serve una verità di riferimento.
- Non c'è evidenza che due modelli di famiglie diverse condividano l'85% dei vicini: la soglia va misurata prima di adottarla.
- Procuste ortogonale richiede la stessa dimensione nei due spazi e si stima su coppie di testi, non sui soli centroidi, che sono meno delle dimensioni.
- Il lavoro Drift-Adapter misura proprio questo caso: con adattatori stimati su circa 20.000 coppie si recupera il 95–99% del richiamo fra modelli di famiglie simili, ma solo il 59–72% dopo un cambio radicale di architettura. Gli autori lo presentano come ponte durante il passaggio e avvertono che il ricalcolo completo alla fine serve.

### M12 — Sicurezza: tre punti assenti

1. **I vettori valgono quanto il testo.** Esistono tecniche che ricostruiscono i testi dagli embedding: su testi di 32 token il lavoro di riferimento ne recupera esattamente il 92%. I testi brevi, come oggetti e frasi, sono il caso peggiore. Vettori e centroidi vanno protetti, esportati e cancellati come gli originali.
2. **Interferenza attraverso le strutture.** Se un nodo riservato può far potare un arco fra due nodi pubblici, o far scattare la divisione di un gruppo pubblico, il lettore pubblico osserva un effetto dei dati riservati. È il problema che la ricerca filtrata risolve potando un arco solo se il nodo intermedio porta tutte le etichette comuni ai due estremi (Filtered-DiskANN), e che i lavori sul controllo d'accesso negli indici vettoriali affrontano partizionando l'indice per ruolo (HoneyBee). Regola: ogni struttura aggregata si calcola dentro una sola classe di visibilità.
3. **Avvelenamento.** Le mail dei clienti sono testo non fidato. Collegate ai manuali diventano contesto per gli agenti. Servono livelli di fiducia per fonte, visibili nelle risposte.

### M13 — Il classificatore a tre fasce

- ModernBERT è un modello solo inglese. Esiste un successore multilingue che copre l'italiano (mmBERT), ma un codificatore non è ancora un modello di embedding per frasi: serve un derivato addestrato allo scopo.
- «1–3 ms per blocco» (`P1:44`) è plausibile solo per modelli piccoli. Un produttore dichiara meno di 10 ms a lotto singolo per modelli piccoli e medi quantizzati, su un server a 56 core. Va misurato sull'hardware reale.
- Un classificatore richiede esempi etichettati che oggi non esistono.
- La partizione è troppo rigida: «sono furioso, l'esportazione dà errore da tre giorni» è insieme sfogo e segnalazione. E l'esempio guida della bozza attraversa gli emisferi: la fattura bloccata è amministrativa (`P1:47`), l'eccezione è tecnica (`P1:46`), e i vettori dei due emisferi «non si mescolano mai» (`P1:50`).

**Correzione.** Prima le regole strutturali della posta, che tolgono la maggior parte del rumore senza modello: citazioni della risposta precedente, firme, avvisi legali, risposte automatiche riconoscibili dalle intestazioni. Poi etichette multiple sul segmento e un solo spazio vettoriale.

### M14 — Le fonti citate

L'esito completo è nell'[Appendice B](#appendice-b--verifica-delle-fonti-citate). In breve: non risulta pubblicato alcun lavoro chiamato «DAG-RAG» con le caratteristiche descritte; gli 850 ms di HiRAG sono un dato degli autori su un solo insieme di dati, non di «benchmark indipendenti»; i «3 salti garantiti» non sono un risultato di DiskANN; la regola del ponte coincide con SPANN e non con HiRAG; la riduzione di dimensione in RAPTOR è funzionale al GMM.

Le valutazioni indipendenti più recenti indicano inoltre che un grafo aiuta sulle domande a più passi e di sintesi, mentre sul recupero di un fatto semplice il sistema senza grafo è pari o migliore. È il motivo della scala di confronti della sezione 8.

### M15 — Il banco proposto non può dare torto alla bozza

Con 200–500 mail (`P2:160-166`) si ottengono al più 1.500 blocchi: meno della soglia di divisione (1.500–4.096), nessun nodo popolare, pochi cloni. Mitosi, penalità di popolarità e collasso non scattano mai. I criteri sono «a occhio» (`P2:171`) e chiedono «almeno 3 coppie opposte». Mancano verità di riferimento, confronti di base e prove di permesso.

---

## 5. Che cosa manca

| | Lacuna | Perché conta |
|---|---|---|
| `L1` | **Ingresso della domanda e contratto per gli agenti.** Quali operazioni, con quali filtri, che cosa restituiscono | Senza questo non si può misurare nulla |
| `L2` | **Nomi dei gruppi.** `Rabbia`, `Bug`, `Risolti` (`P1:54`) presuppongono classi con un nome; i centroidi sono anonimi | Le interrogazioni di esempio non sono eseguibili |
| `L3` | **Struttura certa della posta.** Conversazioni (`In-Reply-To`, `References`), persone e organizzazioni, allegati, identificativi. Oggi `arco-doc` legge Markdown, testo, PDF e fogli di calcolo, non la posta (`crates/arco-doc/src/extract.rs:12-28`) | Sono collegamenti a precisione quasi piena e costo quasi nullo |
| `L4` | **Tempo.** Validità, sostituzione, stato di una segnalazione. «Risolto» è uno stato di una conversazione nel tempo, non un gruppo semantico. Riferimento utile: gli archi con intervallo di validità, dove un fatto superato si invalida e non si cancella (Graphiti) | Senza tempo il grafo mescola il vero di ieri e di oggi |
| `L5` | **Relazioni tipizzate dalla prosa.** Oggi 11 relazioni su 11 dalle tabelle e 0 su 31 dalla prosa (`README.md:9`) | Gli archi di similarità non sostituiscono le relazioni con un verbo |
| `L6` | **Scala dei prerequisiti.** Ricerca (`S14`), maschera di visibilità oltre la soglia di cache di 512 KiB (`acl.rs:80`, `113-118`), testo duplicato | Vanno risolti prima |
| `L7` | **Cancellazione.** Che cosa succede a vettori, centroidi, conteggi e canonici quando una mail va eliminata | Obbligo verso le persone e coerenza degli aggregati |
| `L8` | **Esercizio.** Tempo di prima indicizzazione, memoria, riprese dopo un arresto, distribuzione del modello | Decide se il prodotto resta «locale» |
| `L9` | **Appartenenza materializzata sul documento.** L'algebra di `P1:54` è veloce solo se l'appartenenza alla classe è sull'episodio; passando dai blocchi servono centinaia di migliaia di letture | Le interrogazioni analitiche dipendono da questo |

---

## 6. Controproposta: indice derivato, archi promossi

### 6.1 Cinque proprietà che lo strato semantico deve garantire

Sono le qualità che distinguono Arco Graph. Ogni scelta si giudica su queste.

1. **Spiegabile.** Ogni risultato porta i passaggi di origine, il modello, il punteggio.
2. **Esatto sui permessi.** Nessun dato derivato cambia ciò che un lettore meno autorizzato può osservare.
3. **Riproducibile.** Una lettura fissata a ramo e revisione dà lo stesso risultato.
4. **Reversibile.** Un modello o una regola si sostituiscono senza riscrivere la storia.
5. **Locale e sobrio.** Nucleo in puro Rust, senza concetti di dominio, con memoria contenuta.

### 6.2 Architettura

```
 Adattatori di dominio (fuori dal nucleo)
   posta: MIME, conversazioni, citazioni e firme, modelli di messaggio, identificativi
   manuali e analisi: sezioni, glossario, catalogo errori  ->  inventario dei concetti
        |  documenti, segmenti, relazioni certe
        v
 Motore (arco-core + arco-index), puro Rust, agnostico
   grafo a revisioni: documenti, conversazioni, persone, concetti, argomenti, modelli
   archivio derivato: vettori per segmento, etichette, indice dei vicini a centroidi
   flusso pubblico delle modifiche
        ^                                   |
        | vettori, etichette, archi         | modifiche da elaborare
        |                                   v
 Worker semantico (processo esterno)
   embedding  -  aggancio ai concetti  -  argomenti sul residuo  -  proposta di archi
        
 Lettura (arco-graphd)
   ricerca ibrida  ->  vicini dall'indice sotto la maschera  ->  espansione nel grafo
   ogni risultato con citazione, punteggio, modello
```

**Estensioni generiche del motore.** Nessuna contiene concetti di posta o di modelli.

| | Estensione | Risolve |
|---|---|---|
| `E1` | Flusso pubblico delle modifiche con cursore: nodi, archi e documenti cambiati dopo una revisione | `S11` |
| `E2` | Archivio derivato per versione di documento: vettori ed etichette per segmento, chiave con proprietario e identificativo della procedura. Eredita permessi e ciclo di vita dal proprietario, come già fa `DOCUMENT_INDEX` | `S13`, `M12` |
| `E3` | Record di prova versione 2 in `attrs_json`: fino a due passaggi di origine, visibilità congiunta, procedura, modello, punteggio | `S4`, `S8` |
| `E4` | Operazioni sugli archi: batch misti, rimozione a blocchi esposta dal servizio, vicini ordinati per peso, insieme delle sorgenti che puntano a un nodo | `S3`, `S6`, `L9` |
| `E5` | Politica di esportazione per i dati derivati | `S5` |
| `E6` | Indice dei vicini in `arco-index`: centroidi in memoria e liste su Fjall, interrogato con un vettore o con un `Uid`, filtrato dalla maschera del lettore | `M2`, `R08` |
| `E7` | Ricerca lessicale che non carica tutto in memoria, con ordinamento per rilevanza | `S14`, `R02` |

**Dove finisce la gerarchia di Gemini.** In `E6`. Centroidi a due livelli, assegnazione multipla ai confini, divisione dei gruppi troppo grandi: sono esattamente gli ingredienti di un indice a partizioni su disco. Lì hanno una letteratura, delle misure e un criterio di successo (il richiamo). Si realizza in puro Rust sopra Fjall: una lista è una scansione di intervallo. In alternativa va valutata la riscrittura in Rust di DiskANN pubblicata da Microsoft, verificando che non porti dipendenze C o C++. *Stima:* sei milioni di vettori a 384 dimensioni in interi a 8 bit sono circa 2,3 GB su disco; i centroidi in memoria pochi megabyte.

**Il motore non calcola embedding.** Li riceve dal worker, come oggi `corpus_import` riceve segmenti e relazioni già calcolati. Per l'embedding della domanda il servizio chiama un processo locale configurato; se manca, lavora in modalità lessicale e lo dichiara. Per un eventuale runtime interno esistono motori in puro Rust (candle, tract); la libreria `ort` è invece un involucro di ONNX Runtime, scritto in C++.

### 6.3 Che cosa entra nel grafo

Pochi archi, ognuno con un tipo e una prova.

| Arco | Come nasce | Stato |
|---|---|---|
| Messaggio → conversazione, messaggio → persona, persona → organizzazione | Intestazioni della posta | `Extracted` |
| Documento → identificativo citato (codice errore, numero d'ordine, versione, nome di classe) | Espressioni regolari e dizionario ricavato dai manuali | `Extracted` |
| Messaggio → modello di messaggio, con i campi variabili come attributi | Estrazione deterministica dello scheletro | `Extracted` |
| Documento → periodo (giorno o settimana) | Data dell'evento | `Extracted` |
| Sezione di manuale → concetto definito | Titoli, glossario, catalogo errori | `Extracted`, poi `Approved` |
| Documento → concetto trattato | Vicinanza fra il segmento e la **descrizione** del concetto, più coincidenza lessicale, sopra soglia tarata | `Inferred`, con punteggio e segmento |
| Documento → argomento scoperto | Raggruppamento periodico dei segmenti rimasti senza concetto | `Inferred`; l'argomento diventa concetto solo se approvato |
| Sostituisce, contraddice | Solo fra fonti normative, con ancore di versione e verifica | `Inferred`, bassa priorità |

**I concetti partono dalla documentazione.** I manuali e le analisi contengono già una tassonomia scritta da persone: capitoli, sezioni, glossari, codici d'errore. Diventa l'inventario dei concetti. Le mail si agganciano a quell'inventario. Il raggruppamento automatico serve per ciò che resta fuori: propone argomenti nuovi, con parole chiave come nome provvisorio, che una persona approva o scarta. Così i gruppi hanno un nome (`L2`), gli stati `Inferred`, `Approved` e `DeadEnd` trovano il loro uso, e l'esempio guida si risolve: la mail sulla fattura bloccata si aggancia al concetto definito nella sezione che descrive `OverdueInvoiceLockException`. Un'avvertenza: l'identità di un'entità dipende da anello, scope e ramo (`corpus.rs:156-158`, `179-189`), quindi i concetti vanno creati nel ramo più alto in cui sono leggibili, di norma `main`.

**I nodi di periodo** rendono eseguibili i picchi nel tempo con l'algebra esistente: l'insieme dei messaggi di un modello intersecato con quello di un giorno. Ereditano rami, permessi, ritenzione ed esportazione, a differenza di un keyspace a parte.

**I vicini per similarità non si materializzano.** Si leggono dall'indice al momento della richiesta, sotto la maschera del lettore: sempre aggiornati, esatti sui permessi, senza milioni di righe a revisioni. Si materializzano solo se `H2` mostra che la latenza lo richiede.

### 6.4 Lettura

1. **Ingresso.** Ricerca lessicale; in aggiunta, se disponibile, il vettore della domanda.
2. **Espansione semantica senza modello.** Per ogni risultato lessicale si usa il **suo** vettore già salvato per interrogare l'indice. Una domanda in italiano trova mail italiane, e da quelle il manuale inglese. È il «RAG invertito» della bozza, senza archi materializzati.
3. **Espansione nel grafo.** Concetti, conversazioni, identificativi, argomenti.
4. **Fusione e risposta.** Ogni voce con documento, righe, punteggio, modello, stato.

**Coerenza con le revisioni.** L'indice porta la revisione fino a cui è aggiornato, come gli indici derivati che il motore ha già. Per un lettore più avanti si aggiunge la scansione diretta dei soli documenti cambiati dopo quella revisione; per un lettore fissato nel passato si scartano i documenti nati dopo.

### 6.5 Regole sui permessi per i dati derivati

1. Un dato derivato da un solo documento ne eredita permessi e ciclo di vita: si salva per identità immutabile e si filtra per vista. È lo schema che il motore usa già per blob, indice lessicale e relazioni dei documenti.
2. Un aggregato (centroide, argomento, modello di messaggio, conteggio) si calcola dentro una sola classe di visibilità: oggi una discendenza di rami. Un ramo figlio può usare i dati del padre, mai il contrario.
3. Nessuna statistica calcolata su più classi viene scritta dove una classe inferiore può leggerla: gradi, soglie di divisione, potature, scelta del canonico.
4. I centroidi del padre sono immutabili per i figli, che si agganciano in sovrapposizione. È l'intuizione di `P1:104`, realizzata con i rami.
5. I vettori si trattano come il testo.
6. **Prova obbligatoria.** Si inseriscono documenti riservati con parole spia e quasi-copie di documenti pubblici. Ogni lettura pubblica e ogni struttura derivata pubblica devono restare identiche byte per byte.

### 6.6 Cambio di modello

Ogni dato derivato porta l'identificativo della procedura e del modello. Una generazione nuova si costruisce accanto alla vecchia nell'archivio derivato; il passaggio è lo spostamento di un puntatore, il ritorno indietro anche. Si adotta se migliora sulla verità di riferimento e supera la prova dei permessi. Gli archi promossi sono pochi e si rivalidano uno a uno. Durante il passaggio un adattatore fra spazi può tenere utilizzabile il vecchio indice per le domande nuove.

---

## 7. Piano a cancelli

| Fase | Contenuto | Cancello per proseguire |
|---|---|---|
| **A. Misura** | Banco v2, verità di riferimento, confronti di base fuori dal prodotto, scelta del modello, distribuzione dei punteggi | Numeri per `H1`–`H6`; decisioni `D1`–`D4` |
| **B. Prerequisiti del motore** | `E7` (cioè `R02`), `E1`, `E4`, `E5` | Ricerca su 100.000 documenti entro la soglia; esportazione con archi derivati; prova dei permessi |
| **C. Struttura certa** | Adattatore posta, modelli di messaggio, identificativi, nodi di periodo, inventario dei concetti dai manuali | Precisione degli agganci certi ≥ 0,98 sul campione etichettato |
| **D. Indice semantico** | `E2`, `E6`, worker di embedding, ricerca ibrida | Guadagno sul confronto lessicale; latenza; prova dei permessi |
| **E. Archi promossi** | Aggancio ai concetti, argomenti sul residuo con approvazione, `E3` | Precisione per fascia di punteggio; carico di approvazione sostenibile |
| **F. Solo se misurato utile** | Materializzazione dei vicini, contraddizioni e sostituzioni, gerarchia di argomenti per la panoramica | Guadagno dimostrato su una classe di domande del prodotto |

Le fasi B e C non dipendono dal modello di embedding e portano valore da sole. La fase A può partire subito e in parallelo.

---

## 8. Banco di prova v2

**Tre corpora.**

| | Contenuto | A che cosa serve |
|---|---|---|
| **S** | 300–500 mail reali, 10 pagine di manuale, 3 analisi | Verità di riferimento e ispezione |
| **M** | 50.000–100.000 mail reali non etichettate, tutti i manuali e le analisi | Soglie, nodi popolari, cloni, divisioni, tempi. Senza questo i meccanismi di scala non scattano |
| **L** | Un archivio pubblico: Enron (circa mezzo milione di messaggi, in inglese) oppure gli archivi di liste di discussione, che hanno conversazioni reali. Non risulta un archivio pubblico di posta in italiano; il sostituto più vicino è una raccolta di Usenet italiano. Poi l'archivio completo | Portata, spazio, latenza, ricostruzione |

**Verità di riferimento.**

- 120–150 domande con i passaggi rilevanti: almeno 30 fra lingue, 20 su identificativi, 20 a più passi.
- 300 coppie etichettate (stesso problema, correlato, estraneo, contraddittorio, variante di versione), campionate per fascia di punteggio.
- 200 mail etichettate per rumore, sistema, famiglia di modello.
- 50 conversazioni etichettate risolte o aperte.
- Almeno 50 contraddizioni vere, non 3.

**Scala dei confronti.** Ogni gradino deve ripagare la propria complessità.

| | Sistema |
|---|---|
| `C0` | Solo lessicale |
| `C1` | Lessicale più vettori a tempo di domanda |
| `C2` | `C1` più riordinamento dei primi 50 |
| `C3` | `C0` più agganci certi |
| `C4` | `C3` più aggancio ai concetti |
| `C5` | `C0` più espansione dai vettori salvati, senza modello in lettura |
| `C6` | Bozza Gemini: archi materializzati e gerarchia |

**Ipotesi con regola di decisione, fissata prima di misurare.**

| | Ipotesi | Se è falsa |
|---|---|---|
| `H1` | `C5` raggiunge almeno il 95% della qualità di `C1` | Serve il modello a tempo di domanda |
| `H2` | Materializzare i vicini abbassa la latenza in modo utile per l'agente rispetto alla lettura dall'indice | Non si materializza |
| `H3` | Una soglia unica separa «stesso problema» da «correlato» con precisione ≥ 0,9 in italiano, in inglese e fra lingue | Soglie per fascia e secondo controllo |
| `H4` | La gerarchia migliora il recupero rispetto ai vicini piatti | Resta solo come indice e come panoramica |
| `H5` | Il collasso per coseno eguaglia l'estrazione deterministica dei modelli su precisione e completezza | Si usa l'estrazione deterministica |
| `H6` | Regole più verifica raggiungono precisione ≥ 0,9 sulle contraddizioni vere | La funzione si rimanda |

**Misure.** Qualità del recupero ai primi 10 e ai primi 20; precisione degli archi per fascia; purezza e completezza delle famiglie; frazione di punti che la regola del ponte marcherebbe; differenze nella prova dei permessi (devono essere zero); latenza p50 e p95; documenti al secondo; byte per mail; tempo di ricostruzione completa.

---

## 9. Decisioni e domande aperte

### Decisioni per il responsabile del progetto

| | Decisione | Proposta |
|---|---|---|
| `D1` | Tecnico e relazionale sono compartimenti di sicurezza o sfaccettature? Dove vivono le mail riservate: vault dedicato, ramo riservato, o serve un compartimento vivo sullo stesso ramo? | Sfaccettature. Per la riservatezza usare ciò che il motore fa oggi. Il compartimento vivo è una modifica al modello di permessi, da specificare a parte |
| `D2` | «Sotto 1 ms» è un requisito? | No. p95 sotto 20 ms senza modello in lettura, sotto 60 ms con |
| `D3` | Si può non conservare una mail? | No come regola del motore. Si conserva tutto e si sceglie che cosa indicizzare |
| `D4` | Dove gira il modello di embedding? | Processo esterno. Il nucleo resta puro Rust. Un runtime in puro Rust si valuta dopo |
| `D5` | Dove vivono i dati derivati? | Archivio derivato; nel grafo solo gli archi promossi |
| `D6` | Si cambia `EdgeMeta`? | No |

### Domande per Gemini

- `QG1` Come entra una domanda in testo libero, e con quale costo? (`M1`)
- `QG2` La soglia stretta e le scorciatoie a lungo raggio valgono per gli stessi archi? Se no, quali archi sono esenti dalla soglia? (`M2`)
- `QG3` Chi dà un nome a `Rabbia`, `Bug`, `Risolti`? (`L2`)
- `QG4` La fattura bloccata dell'esempio è tecnica o relazionale? Come si collega all'eccezione se i vettori non si mescolano? (`M13`)
- `QG5` Nel BIC, *k* è il numero di parametri o di componenti? Con quale forma di covarianza? (`M5`)
- `QG6` `P1:45` conserva il rumore in `ks_blobs`, `P2:46` no. Quale vale? (`S10`)
- `QG7` Qual è la fonte del lavoro «DAG-RAG», dei «3 salti garantiti» e degli 850 ms di HiRAG? (`M14`)
- `QG8` Accetti di spostare la gerarchia di centroidi nell'indice (`E6`)? Se no, quale misura del banco la difenderebbe come grafo?

### Domande per Codex

- `QC1` Un ramo riservato di lunga durata è il posto previsto per un corpus riservato? Se sì, come si riallinea al padre dopo il fork? (`S1`)
- `QC2` Costo e rischio di `E1`–`E7`. Quali toccano il formato su disco?
- `QC3` Misura con `arco-bench`: un nodo che riceve 40.000 archi entranti in 10.000 commit; lettura e scrittura di archi pesati a confronto con quelli predefiniti. (`S2`)
- `QC4` `graph_put_batch` sullo stesso arco con proprietà nuove aggiorna la riga? Serve per promuovere un arco da `Inferred` ad `Approved`.
- `QC5` Due aggiunte identiche dello stesso arco su padre e figlio confliggono per il solo `updated_at_ms`? È una deduzione da `merge/delta.rs:95-110`: serve un test.
- `QC6` Con milioni di nodi la maschera di visibilità supera la soglia di cache di 512 KiB. Che cosa succede alla latenza?
- `QC7` Esegui la suite e conferma o smentisci i punti `S1`–`S14`: qui il codice è stato solo letto.

### Come proseguire in tre

Ognuno risponde per sigla. I disaccordi che restano si trasformano in un'ipotesi `H` con regola di decisione e si chiudono sul banco. Le correzioni puntuali alle bozze si aprono come issue, come chiede il README della cartella `gemini/`.

---

## Appendice A — Esito proposta per proposta

| Proposta | Dove | Esito | Motivo in breve |
|---|---|---|---|
| Materializzare in scrittura | `P1:16-19` | **Tieni** | Idea portante; cambia che cosa si materializza |
| Compatibilità al 100% con la v1.3 | `P1:4` | **Correggi** | `S1`, `S4`, `S5`, `S9`, `S10` |
| Radice unica conservata una volta | `P1:43` | **Tieni** | Coincide con il motore |
| Classificatore a tre fasce | `P1:44-47` | **Correggi** | Regole strutturali prima, etichette multiple (`M13`) |
| Due emisferi come scope | `P1:46-50` | **Scarta** | Impossibile per la regola dei rami (`S1`) |
| Algebra fra emisferi in microsecondi | `P1:52-57` | **Correggi** | Servono classi con nome e appartenenza sul documento (`L2`, `L9`) |
| Tre livelli di centroidi | `P1:61-67` | **Sposta** | Nell'indice `E6` |
| Soglia e potatura α-RNG, grado ≤ 24 | `P1:72` | **Correggi** | Due funzioni diverse (`M2`); soglie per modello (`M3`) |
| `weight_cost` come distanza | `P1:74` | **Tieni** | Con lettura pesata `E4` ed esportazione `E5` |
| Aggiornamento in pochi millisecondi | `P1:76` | **Correggi** | Rimozione oggi non praticabile (`S6`) |
| Ponte geometrico | `P1:82-87` | **Sposta** | È l'assegnazione ai confini dell'indice (`M6`) |
| Tre predicati di polarità | `P1:89-94` | **Rimanda** | Campo ristretto e misura `H6` (`M7`) |
| Mitosi | `P1:96-99` | **Sposta e correggi** | Nell'indice, con riassegnazione ai vicini (`M4`) |
| Centroidi puri per permesso | `P1:101-106` | **Tieni l'intuizione** | Meccanismo: discendenza dei rami (`S1`, sezione 6.5) |
| Verifica di deriva e Procuste | `P1:108-116` | **Correggi** | Verità di riferimento; generazioni (`M11`) |
| Ramo ombra e merge | `P1:117` | **Scarta** | `S7` |
| «Non va riscritto nulla» | `P1:123` | **Correggi** | Servono `E1`–`E7` |
| `ks_vectors` | `P1:131` | **Tieni** | Con permessi, cancellazione, granularità per segmento |
| `model_id` e `polarity` in `EdgeMeta` | `P1:135`, `P2:147` | **Scarta** | `S4` |
| Soglie come ipotesi | `P2:11-20` | **Tieni** | |
| GMM e BIC | `P2:26-34` | **Correggi** | Formula e dimensione (`M5`) |
| Collasso dei cloni per coseno | `P2:36-42` | **Sostituisci** | Modelli di messaggio deterministici (`M8`) |
| Filtro alla porta, `EventUid`, `ks_seen_events` | `P2:44-60` | **Scarta** | Perdita di dati, ridondanza (`S10`, `S12`, `M9`) |
| `ActorId` e `ks_event_occurrences` | `P2:62-80` | **Sostituisci** | Persone e periodi come nodi (`M9`, sezione 6.3) |
| Foreste per scope, centroidi ombra | `P2:82-94` | **Tieni l'intuizione** | Come sopra |
| Più padri nella gerarchia | `P2:100-103` | **Sposta** | Assegnazione multipla nell'indice |
| Penalità di popolarità | `P2:105-111` | **Correggi** | Contatore derivato per discendenza (`S2`, `M10`) |
| Scarto della riduzione di dimensione | `P2:113-116` | **Correggi** | Basta una riduzione locale (`M5`) |
| «Meno di 3 salti garantiti» | `P2:123-130` | **Scarta l'affermazione** | `M2` |
| Buffer di consolidamento | `P2:132-137` | **Tieni** | Con `E1` |
| Schema fisico, keyspace #13–#15 | `P2:141-150` | **Correggi** | `S9`; un solo archivio derivato |
| Banco di prova | `P2:156-175` | **Rifai** | Sezione 8 |

---

## Appendice B — Verifica delle fonti citate

Verifica svolta il 3 dicembre 2026 su fonti primarie. «Parziale» indica che una parte della risposta viene da riassunti e non dal testo aperto.

**Fonti citate nella bozza.**

| Fonte | Che cosa ne ricava la bozza | Esito | Riferimento |
|---|---|---|---|
| DAG-RAG (`P1:29`, `P2:100`) | Gerarchia a DAG con instradamento dal generale al particolare | **Non trovato.** Nessun lavoro pubblicato con questo nome e queste caratteristiche. I lavori reali con un DAG lo usano per pianificare il ragionamento sulla domanda (LogicRAG, Plan*RAG). Le gerarchie a più granularità sono alberi o comunità (RAPTOR, HiRAG) | arXiv 2508.06105, 2410.20753 |
| HippoRAG 2 (`P2:105-111`) | Penalità di popolarità «a costo zero» | Archi di sinonimia in indicizzazione con soglia 0,8: confermato. HippoRAG 2 chiama un LLM a tempo di domanda. La specificità dei nodi è del primo HippoRAG e pesa solo i nodi di partenza. Il PageRank gira su un grafo sparso | arXiv 2405.14831, 2502.14802 |
| RAPTOR (`P2:113-116`) | GMM e BIC senza riduzione di dimensione | Riduce la dimensione prima del GMM perché l'alta dimensione lo mette in difficoltà. Nella sua formula *k* è il numero di parametri del modello | arXiv 2401.18059 |
| HiRAG (`P2:118-121`) | «Benchmark indipendenti», circa 850 ms, milioni di token | Il ponte è un insieme di cammini minimi fra entità chiave, calcolato a tempo di domanda. 0,85 s è un dato degli autori per un solo insieme di dati; sugli altri tre 1,17–2,04 s. Nessuna misura indipendente trovata. I token di indicizzazione, da 22 a 106 milioni, sono confermati dall'articolo | arXiv 2503.10150 |
| DiskANN, Vamana (`P1:33`, `P2:123-130`) | α ≥ 1,2 «per garantiti meno di 3 salti»; grado 24 | Convergenza logaritmica affermata solo per una costruzione ideale. Per l'indice reale c'è il solo dato sperimentale «2–3 volte meno salti» di altri indici. Negli esperimenti α = 2 e grado da 64 a 128 | NeurIPS 2019 |
| FreshDiskANN (`P2:132`) | Consolidamento differito | Confermato nelle linee generali: inserimenti in un indice in memoria, cancellazioni differite, fusione in secondo piano. Parziale | arXiv 2105.09613 |
| ModernBERT (`P1:44`) | Codificatore leggero locale | Solo inglese. mmBERT è il successore multilingue e copre l'italiano | arXiv 2412.13663, 2509.06888 |
| Procuste ortogonale (`P1:115`) | Allineamento dei centroidi fra modelli | Richiede la stessa dimensione. Drift-Adapter: 95–99% del richiamo recuperato fra famiglie simili, 59–72% dopo un cambio radicale | arXiv 2509.23471 |
| `Message-ID` (`P2:55`) | Chiave unica dell'evento | Presenza raccomandata, unicità a carico di chi genera, non verificabile da chi riceve | RFC 5322, paragrafo 3.6.4 |
| Filtri di Bloom di Fjall (`P2:60`) | Controllo in memoria | Filtri per keyspace, istantanee e batch atomici fra keyspace esistono nella versione 3.1.13. Il codice del motore non li configura in modo esplicito | docs.rs/fjall |

**Fonti a sostegno di questa analisi.**

| Tema | Che cosa mostra | Riferimento |
|---|---|---|
| Assegnazione ai confini | `Dist(x, c_j) ≤ (1+ε)·Dist(x, c_1)`, al più otto repliche, per il richiamo dei vettori sul bordo | SPANN, arXiv 2111.08566 |
| Divisione e riassegnazione | Dopo una divisione vanno riesaminati anche i gruppi vicini; in media 5.094 vettori valutati e 79 riassegnati per volta | SPFresh, arXiv 2410.14452 |
| Ricerca filtrata e permessi | Potatura consapevole delle etichette; partizioni per ruolo | Filtered-DiskANN (WWW 2023, parziale); HoneyBee, arXiv 2505.01538 |
| Inversione degli embedding | 92% di ricostruzioni esatte su testi di 32 token | arXiv 2310.06816 |
| Negazione | Modelli di recupero al livello del caso su coppie che differiscono per la negazione | NevIR, arXiv 2305.07614 |
| Grafo contro recupero semplice | Senza grafo pari o meglio sui fatti semplici; il grafo aiuta su ragionamento e sintesi | arXiv 2506.05690, 2502.11371 |
| Indicizzazione a basso costo | Grafo di concetti da sola analisi linguistica, senza LLM in indicizzazione | LazyGraphRAG, Microsoft Research. Parziale |
| Tempo | Archi con validità e invalidazione | Graphiti, arXiv 2501.13956. Parziale |

**Modelli di embedding multilingue da provare sul banco.** Elenco indicativo, da ricontrollare sulle schede prima di decidere: BGE-M3 (1.024 dimensioni, 8.192 token, licenza MIT), multilingual-e5 small, base e large (384, 768, 1.024 dimensioni, 512 token, MIT), gte-multilingual-base (768, 8.192 token, Apache 2.0), EmbeddingGemma (768 riducibili, 2.048 token, licenza Gemma), Qwen3-Embedding-0.6B (1.024 riducibili, Apache 2.0). I modelli Jina recenti hanno licenza non commerciale.

---

## Appendice C — Limiti di questa analisi

- **Controllo indipendente.** Diciassette affermazioni sul codice sono state affidate a un agente con il compito di smentirle: quattordici confermate, tre precisate (intervallo dei checkpoint, condizioni dell'idempotenza, contenuto del confronto fra rami), nessuna smentita. Le precisazioni sono nel testo. Le fonti esterne sono state verificate da tre agenti con accesso al web.
- **Nessuna compilazione e nessun test.** `cargo` non è installato su questa macchina. Il comportamento è dedotto dalla lettura. Per questo `QC7`.
- **Lettura.** Letti per intero dall'autore: le due bozze Gemini, `crates/arco-proto/src/lib.rs`, e in `arco-core` `lib.rs`, `history.rs`, `acl.rs`, `storage.rs`, `writer.rs`, `search.rs`, `evidence.rs`, `query.rs`; in parte `corpus.rs`, `change_log.rs`, `merge.rs`. Per il resto del nucleo l'analisi si appoggia a due mappe prodotte da agenti di lettura, ricontrollate a campione sulle righe citate.
- **Non letti a fondo:** `crates/arco-doc`, `crates/arco-graphd/src/federation.rs`, `crates/arco-bench`, i test.
- **Stime.** Tutte le cifre marcate *stima* sono ordini di grandezza con ipotesi dichiarate. Vanno sostituite da misure.
- **Duplicati nella cartella `gemini/`.** `Specifica Tecnica arco-graph.md` e `Direttiva Architetturale Arcoken vs arco-graph.md` sono identici byte per byte e contengono la Parte 2 esportata con le formule come immagini. Il confronto con la Parte 2 pulita è stato fatto a campione: le differenze viste riguardano solo la resa delle formule.
