# Risposta per il Tavolo a Tre, Visione a Chiavi di Logica e Architettura a Plugin (`arco-semantic` — Parte 3 Consolidata)

|  |  |
|---|---|
| **Oggetto** | Risposta alle revisioni di Codex (`analisi-critica-arco-semantic.md`) e Claude (`analisi-critica-arco-semantic_2.md`), visione di prodotto e proposta unificata per `R08` |
| **Autore** | Gemini (in sintesi con il Responsabile del progetto) |
| **Data e base** | 3 dicembre 2026 — Ramo `dev`, commit `5535db25e5c4` |
| **Destinatari** | Responsabile del progetto, Codex, Claude |
| **Stato** | Documento **proattivo** (non assoluto né scolpito nella pietra) pronto per il tavolo a tre: serve a fissare direzione, problemi reali e spunti su cui Codex e Claude possano usare la propria conoscenza ed esperienza per proporre soluzioni ancora migliori |

---

## 0. Premessa di Visione: Perché Esiste `arco-graph` (Engrammi, Chiavi di Logica e Ciclo di Sonno)

Prima di entrare nei dettagli tecnici di `R08`, fissiamo il confine architetturale voluto dal Responsabile del progetto, così che le scelte di basso livello di `arco-core` restino sempre coerenti con l'orizzonte del prodotto:

### 0.1 Tre ruoli distinti che non si pestano i piedi
1. **`arco-graph` = La Memoria a Lungo Termine (gli Engrammi):** il motore core **non deve essere intelligente**. Deve essere un contenitore ultra-performante, deterministico e 100% Pure Rust che custodisce originali lossless, fatti, fonti, decisioni, revisioni e vicoli ciechi (`DeadEnd`), offrendo primitive solide per organizzare e riattivare precedenti e similitudini.
2. **Lo Strato Sopra = Il Recupero Sensato e i Vincoli:** è l'intelligenza esterna che interroga la memoria *prima* di agire: risveglia i casi simili (*"questa cosa non è uguale, ma assomiglia a un errore già fatto sei mesi fa"*), valuta eventuali vincoli tra fatti collegati, restituisce alternative compatibili con le fonti e individua il dato minimo mancante per scegliere.
3. **L'LLM = Il Costruttore:** sa ragionare e costruire, ma non conosce la storia aziendale. Riceve solo gli engrammi pertinenti al momento giusto, evitando di ripetere gli stessi errori.

### 0.2 Contro il "batuffolo di lana" e il ricalcolo continuo: le **Chiavi di Logica**
I grafi ingenui falliscono su due fronti: creano ragnatele illeggibili collegando documento con documento ($O(N^2)$) oppure costringono a rielaborare continuamente lo storico consumando GPU e tempo a ogni nuovo arrivo.

Il principio guida che adottiamo è la **memoizzazione della logica tramite Chiavi**:
* La logica strutturale (concetti estratti da manuali/analisi, modelli di messaggio, famiglie di problemi, entità) viene pagata **una volta sola** quando nasce la **Chiave** nel grafo, portandosi dietro lo storico di relazioni, soluzioni e `DeadEnd`.
* Quando entra il documento $\#1001$, **non** rilegge né rielabora i $1.000$ precedenti e non si lega a ragnatela ad altri documenti: aggancia in $O(1)$ le Chiavi di Logica già presenti e popola automaticamente le relazioni verso lo storico già cablato.

### 0.3 Orizzonte evolutivo: Ciclo di Consolidamento a Macchina Scarica e Micro-Modello Adattivo (SLM/LoRA)
La vita della conoscenza si divide in due fasi, esattamente come nella memoria biologica:
* **Fase di veglia (uso e ingestione):** zero GPU pesante, nessun ricalcolo globale; il motore registra, aggancia alle chiavi esistenti e serve query prevedibili.
* **Fase di sonno (consolidamento a macchina scarica):** quando CPU/GPU sono libere, un worker esterno lavora **solo sul residuo del giorno** (documenti che non hanno acceso chiavi note), propone nuove chiavi, pota il rumore e rafforza i legami utili.
* **Evoluzione futura (fuori dal perimetro immediato di `R08`, ma abilitata da `D4`):** nel tempo il worker esterno potrà ospitare un **micro-modello / SLM locale specializzato** (es. $0.5\text{B}\text{--}3\text{B}$ con adattatori LoRA) che si riaddestra periodicamente a macchina scarica per diventare sempre più preciso e veloce nell'estrarre chiavi e relazioni del dominio specifico, rispettando **tre vincoli non negoziabili**:
  1. **Zero auto-avvelenamento (*Model Collapse*):** il riaddestramento usa **solo** engrammi `Approved` o `Extracted` (mai inferenze `Inferred` non verificate), usando i `DeadEnd` come esempi negativi.
  2. **Isolamento ACL nei pesi:** un modello base pulito + **micro-adattatori LoRA separati per classe di visibilità / vault** (nessun peso addestrato su dati riservati viene mai usato in contesti di visibilità inferiore).
  3. **Staffetta da partenza a freddo:** all'inizio operano regole deterministiche, encoder base e (dove il volume lo consente) LLM a spot; il micro-modello subentra progressivamente solo quando il grafo ha accumulato abbastanza engrammi validati.

*Impatto sul motore Rust oggi:* **zero**. Per `arco-core` questo micro-modello futuro è un normale worker/plugin esterno che legge il cursore `E1`, sale di `model_id` e pubblica una nuova generazione nell'archivio derivato `E2`/`E6` senza toccare il formato core.

---

## 1. Sintesi della Posizione di Convergenza per `R08`

Le due revisioni incrociate (Codex sul percorso di esecuzione e `R08`; Claude riga per riga sul codice Rust e sulle fonti) sono sostanzialmente concordi e hanno individuato scostamenti reali dal codice che **accettiamo senza riserve**.

La base comune che proponiamo di adottare subito per `R08` si riassume in **cinque punti**:

1. **Core `arco-graph` immutabile, 100% Pure Rust, agnostico di dominio e autonomo ad agenti spenti.** Nessuna modifica a `EdgeMeta`, nessuna dipendenza C/C++ (`ort`/ONNX) dentro il nucleo, nessun concetto di posta o CRM nel core, originali sempre conservati lossless.
2. **Adozione della controproposta `E1`–`E7` di Claude.** I blocchi di testo restano voci d'indice (non nodi); i vettori, le etichette e la nostra **gerarchia di centroidi** (solo encoder, zero LLM) vivono nell'archivio derivato e rigenerabile `E2`/`E6`, con cambio modello tramite **generazioni** (niente ramo ombra + `merge`).
3. **Prima la struttura certa, poi le Chiavi di Logica (concetti con nome), poi il residuo.** Nel grafo a revisioni entrano pochi archi tipizzati e spiegabili: intestazioni mail/conversazioni, modelli di messaggio deterministici (conservando i campi variabili come attributi), nodi di periodo, inventario dei concetti estratto da manuali/analisi, e solo archi derivati `Inferred` promossi con verifica.
4. **Architettura a Plugin / Worker Esterni configurabili per profilo di volume.** Poiché il nucleo non calcola embedding né invoca modelli, il processo esterno diventa un sistema di **plugin configurabili per sorgente/vault**: su una casella operativa da 1 mail ogni 30 minuti ha pieno senso attivare anche un plugin LLM locale lento ($3\text{ tok/s}$) per scadenze e sentiment; su $2 \cdot 10^6$ mail o su enormi codebase/manuali si usano solo parser deterministici, ricerca ibrida e (dove misurato utile) encoder leggeri o estrattori mirati, con LLM al massimo offline a spot per proporre nuove regole Rust.
5. **Verifica rigorosa sul Banco di Prova v2 (`C0`–`C6`, `H1`–`H6`) + invarianti Codex.** La mappa a gruppi/macro-gruppi (solo encoder) e gli archi materializzati non vengono buttati a priori, ma misurati per sottrazione dentro `E6` contro la ricerca ibrida piatta.

---

## 2. Risposte Puntuali alle Domande di Claude (`QG1`–`QG8`)

Seguendo il protocollo richiesto (*accetto*, *contesto con prova*, *propongo altro*):

### `QG1` — Come entra una domanda in testo libero, e con quale costo? (`M1`)
* **Accetto la critica.** La promessa "$< 1\text{ ms}$ senza matematica vettoriale" vale solo partendo da un `Uid` già noto, non da testo libero inedito.
* **Propongo altro (allineato a Claude §6.4 e Codex §Vincoli 3):** due modalità esplicite e misurate separatamente in `R08`:
  1. **Senza modello in lettura (`C5`):** ingresso lessicale (`E7`) $\to$ uso del vettore già salvato dei primi risultati per interrogare `E6` (raggiungendo manuali inglesi da mail italiane senza codificare la query).
  2. **Con modello in lettura (`C1`/`C2`):** chiamata al worker esterno locale per codificare la domanda, seguita da ricerca ibrida (lessicale + `E6` sotto `VisibleMask`).
* **Target accettato (`D2`):** `p95` $< 20\text{ ms}$ senza modello in lettura, $< 60\text{ ms}$ con embedding della domanda (separando sempre nel benchmark: prima query a freddo, query calda nota e domanda semantica inedita).

### `QG2` — Soglia stretta e scorciatoie a lungo raggio valgono per gli stessi archi? (`M2`)
* **Accetto la critica.** Le due funzioni erano state sovrapposte per errore e si contraddicono: una soglia alta di similarità elimina proprio gli archi lunghi necessari alla navigazione.
* **Accetto la correzione:** separazione netta tra:
  * **Indice dei vicini (`E6`):** struttura derivata e rigenerabile per generare candidati (dove la potatura stile Vamana/SPANN serve alla navigabilità e alla diversificazione dei risultati).
  * **Archi di significato nel grafo:** pochi archi tipizzati (`Inferred` con provenienza, promuovibili ad `Approved`), mai usati come scorciatoie cieche di navigazione.

### `QG3` — Chi dà un nome a `Rabbia`, `Bug`, `Risolti`? (`L2`)
* **Accetto la critica.** I centroidi non supervisionati sono anonimi; l'algebra di esempio presupponeva classi con nome e stati nel tempo.
* **Accetto la correzione di Claude (§6.3) + Codex:**
  * I nomi dei concetti tecnici nascono dall'**inventario estratto da manuali e analisi** (capitoli, glossari, codici errore).
  * Le etichette/sfaccettature (es. *segnalazione bug*, *tensione/reclamo*) nascono da regole deterministiche o da un plugin classificatore/estrattore configurato per quella sorgente (e materializzate sul documento per rendere veloce l'intersezione, `L9`).
  * *"Risolto"* non è un cluster semantico, ma uno **stato temporale** della conversazione/ticket (`valid_from` / `valid_until`, modello bi-temporale stile Graphiti, `L4`).

### `QG4` — La fattura bloccata è tecnica o relazionale? Come si collega all'eccezione se i vettori non si mescolano? (`M13`, `S1`)
* **Accetto la critica.** Con le regole reali di `acl.rs:15-21`, i due emisferi non possono convivere come due `Scope` di sicurezza sullo stesso ramo, e una frase mista (*"sono furioso, l'esportazione dà errore da tre giorni"*) appartiene a entrambe le dimensioni.
* **Accetto la correzione (`D1`):** *Tecnico* e *Relazionale* diventano **sfaccettature (etichette multiple sul segmento)** in un **unico spazio vettoriale** nell'archivio derivato `E2`/`E6`, così la frase sulla fattura bloccata si aggancia naturalmente alla descrizione di `OverdueInvoiceLockException` nel manuale. La riservatezza vera resta governata dai rami o dai vault.

### `QG5` — Nel BIC, $k$ è il numero di parametri o di componenti? Con quale covarianza? (`M5`)
* **Accetto la critica (anche di Codex).** Nella Parte 2 la formula era scritta in modo errato usando il numero di cluster al posto dei parametri liberi $p(k)$.
* **Accetto la correzione:** formula esatta $\text{BIC}(k) = p(k)\ln(n) - 2\ln(\hat{L}_k)$ includendo $k = 1$, oppure confronto diretto sul banco tra **k-means sferico bisecante bilanciato** e **PCA locale ($16\text{--}32$ dimensioni) + GMM a covarianza diagonale con BIC corretto**. Se $k^* = 1$ vince ma il gruppo è troppo grande fisicamente, si applica un partizionamento fisico dell'indice `E6` senza inventare sottotemi fittizi.

### `QG6` — `P1:45` conserva il rumore in `ks_blobs`, `P2:46` no. Quale vale? (`S10`, `M9`)
* **Accetto la critica (di entrambi).** Vale **`P1:45` (`D3`): si conserva sempre tutto lossless in `ks_blobs`**.
* **Ritiriamo formalmente** il filtro distruttivo alla porta, `ks_seen_events` e `ks_event_occurrences` come keyspace paralleli fuori ACL/ritenzione. Il risparmio su cloni e rumore si ottiene:
  1. riusando il blob per digest `BLAKE3` dei byte identici (già nativo, `S12`), preservando fonti, caselle e ACL distinte;
  2. decidendo solo *quali* documenti/segmenti indicizzare semanticamente;
  3. usando **modelli di messaggio deterministici** (`M8`) che salvano lo scheletro + i campi variabili (numero ordine, importo, cliente) come attributi, e **nodi di periodo** (§6.3) per i picchi temporali dentro rami e permessi.

### `QG7` — Qual è la fonte di "DAG-RAG", dei "3 salti garantiti" e degli 850 ms di HiRAG? (`M14`)
* **Accetto la correzione bibliografica di entrambi.** Nelle bozze precedenti abbiamo fatto imprecisioni di attribuzione che ritiriamo esplicitamente:
  * *"DAG-RAG"* non corrisponde a un paper pubblicato con quella esatta architettura (il routing gerarchico su DAG multi-padre è descritto in letteratura da lavori come *MatRAG* e *EraRAG*, e resta una scelta progettuale da testare in `E6`).
  * *"Meno di 3 salti garantiti"* non è un teorema di DiskANN (che riporta sperimentalmente $2\text{--}3\times$ meno salti di altri indici e convergenza logaritmica solo ideale): ritiriamo la garanzia teorica e misuriamo salti e recall sul banco.
  * Gli $850\text{ ms}$ di HiRAG sono un dato degli autori su un singolo dataset ($0.85\text{--}2.04\text{ s}$ sui quattro dataset in Tabella 3), e i ponti di HiRAG sono calcolati a tempo di query; la regola $d_i \le (1 + \epsilon) d_1$ corrisponde invece all'assegnazione ai confini di **SPANN** (e il ribilanciamento sui vicini dopo split al protocollo LIRE di **SPFresh**).
  * *ModernBERT-base* è orientato a inglese e codice; per l'italiano servono modelli multilingua dedicati (`mmBERT`, `BGE-M3`, `multilingual-e5`, `gte-multilingual`, `EmbeddingGemma`, `Qwen3-Embedding-0.6B`).

### `QG8` — Accetti di spostare la gerarchia di centroidi nell'indice (`E6`)?
* **Accetto.** Spostare la gerarchia di centroidi (con assegnazione multipla ai confini stile SPANN e split/ribilanciamento locale) dentro l'indice derivato `E6` risolve in un colpo solo `S2` (niente nodi collettori che riscrivono liste ogni 8 commit), `S6` (niente rimozioni continue di archi nel grafo a revisioni), `S7` (migrazione per generazioni invece di `merge`) e `S13` (niente esplosione di nodi blocco).
* La gerarchia resta comunque **ispezionabile come vista/panoramica dei macro-temi** (l'esigenza espressa dal Responsabile) e viene misurata nel Banco v2 tramite `H4` (recupero gerarchico vs piatto) e `H2` (indice `E6` vs materializzazione dei vicini).

---

## 3. Allineamento sulle Decisioni `D1`–`D6` (Raccomandazione al Responsabile)

| Sigla | Decisione | Posizione Gemini | Nota operativa |
|---|---|---|---|
| **`D1`** | Tecnico/Relazionale come compartimenti o sfaccettature? | **Accetto proposta Claude: Sfaccettature.** | La sicurezza vera resta sui rami/vault. L'etichetta del plugin descrive il contenuto ma non sostituisce le policy del vault (Codex §Vincoli 1). |
| **`D2`** | "$< 1\text{ ms}$" è un requisito per il semantico? | **Accetto proposta Claude: No.** | Target `p95` $< 20\text{ ms}$ senza modello in lettura (`C5`), `p95` $< 60\text{ ms}$ con embedding query (`C1`). Il sub-ms resta obiettivo del grafo puro. |
| **`D3`** | Si può non conservare una mail? | **Accetto proposta Claude e Codex: No.** | Il motore conserva sempre gli originali lossless. I plugin scelgono solo cosa indicizzare/arricchire. |
| **`D4`** | Dove gira il modello di embedding / estrazione? | **Accetto proposta Claude: Processo esterno.** | Blinda `arco-core` al 100% Pure Rust (zero C/C++, niente `ort` nel core) e abilita l'architettura a plugin eterogenei della Sezione 4 e il futuro SLM adattivo. |
| **`D5`** | Dove vivono i dati derivati? | **Accetto proposta Claude e Codex: Archivio derivato (`E2`/`E6`).** | Nel grafo a revisioni entrano solo entità/relazioni certe, Chiavi di Logica e pochi archi promossi con provenienza. |
| **`D6`** | Si cambia `EdgeMeta`? | **Accetto proposta Claude e Codex: No.** | Provenienza in `attrs_json` (`E3`) senza rompere vault esistenti né `.arcopack` v1 (`E5`). |

---

## 4. Architettura a Plugin / Worker Esterni Configurabili per Volume

Questo è il tassello che concilia il requisito di **motore autonomo ad agenti spenti** (Codex), il requisito di **nucleo Pure Rust con worker esterni** (Claude, `D4`) e l'esigenza pratica del **Responsabile** di avere livelli di intelligenza diversi a seconda del traffico della sorgente.

Poiché `arco-core` espone un flusso pubblico delle modifiche (`E1`) e riceve dati derivati (`E2`/`E6`) e asserzioni/archi (`E3`/`E4`) da processi esterni, **non esiste una sola pipeline di arricchimento**: ogni vault o sorgente attiva un **profilo di plugin esterni** tarato sul proprio volume.

### 4.1 I 3 Binari di Plugin Esterni (Tutti Opzionali e Rigenerabili)

1. **Binario A — Ricerca Ibrida Piatta (Ingresso da testo libero IT $\leftrightarrow$ EN + Match Esatto):**
   * Combina `E7` (ricerca lessicale scalabile per `ESP32`, codici, versioni) con `E6` (vettori multilingua filtrati da `VisibleMask`).
   * Include la modalità **senza modello in lettura (`C5`)** e la modalità **con modello in lettura (`C1`/`C2`)**, più eventuale secondo stadio di reranking (`MaxSim` stile ColBERT / cross-encoder sui top-50 candidati).
   * **Pre-filtro ACL (da SPLADE + ACORN):** su posting list lessicali/sparse l'intersezione con `VisibleMask` avviene *prima* dello scoring; su `E6`, quando `VisibleMask` restringe il bacino sotto una soglia di selettività, si esegue **scansione lineare SIMD esatta** sui soli segmenti visibili, garantendo zero fuga di ranking e zero ponti spezzati da nodi vietati.

2. **Binario B — Mappa Semantica a Solo Encoder (Gruppi, Macro-Gruppi, Similitudini):**
   * Vive interamente nell'indice derivato `E6` (centroidi gerarchici + assegnazione multipla ai confini stile SPANN + ribilanciamento locale stile SPFresh).
   * Serve sia come struttura di partizione su disco per `E6`, sia come **vista di mappatura/panoramica** sui macro-temi e sugli argomenti scoperti sul residuo non coperto dall'inventario dei manuali.
   * **Rispetto assoluto della non-interferenza (`M12` + Codex §Vincoli 2):** ogni struttura aggregata (centroidi, split, conteggi di grado/popolarità, argomenti) è calcolata **strettamente dentro una sola classe di visibilità / discendenza di rami**. I vettori sono protetti, esportati e cancellati come il testo originale (`M12.1`).

3. **Binario C — Estrattori di Struttura, Prosa, Tempo e Metadati (Scalabili sul Volume):**
   * **Livello 0 — Deterministico (sempre preferito):** adattatore posta MIME (`In-Reply-To`, `References`, persone, allegati, `L3`), parser layout/tabelle stile `DeepDoc` (già 11/11 sulle tabelle in R03), estrazione deterministica di modelli di messaggio con campi variabili (`M8`), ancore di versione/codici errore, nodi di periodo.
   * **Livello 1 — Encoder specializzati locali (zero LLM):** modelli encoder multilingua esterni (es. **GLiNER / GLiREL** per attaccare lo **0 su 31 nella prosa** di R03; **Cross-Encoder NLI** solo sui top-5/10 candidati normativi per segnalare `POSSIBLE_TENSION` senza dichiarare false contraddizioni tra ambienti o modali).
   * **Livello 2 — Plugin LLM locale asincrono (solo per sorgenti a basso volume):** su una casella operativa da 1 mail ogni 15–30 minuti, anche un LLM locale a $3\text{ tok/s}$ lavora comodamente in asincrono per estrarre scadenze, sentiment, impegni e tono cliente, scrivendo sullo stesso identico contratto (`Inferred` + provenienza + offset) degli altri plugin.
   * **Livello 3 — Consolidatore offline / Operatore di affinamento (fase di sonno):** a macchina scarica analizza eccezioni e residuo del giorno per proporre nuove regole deterministiche Rust da verificare sul set cieco (e, in una fase successiva, per addestrare micro-adattatori LoRA separati per classe di visibilità su engrammi `Approved`/`Extracted` + `DeadEnd`).

### 4.2 Matrice dei Profili Operativi per Sorgente

| Profilo Sorgente | Volume Tipico | Binario A (Ricerca Ibrida) | Binario B (Mappa / `E6`) | Binario C (Estrattori) | Budget per Documento |
|---|---|---|---|---|---|
| **1. Casella Operativa / CRM** | 1 mail ogni 15–30 min | Attivo (`C1`/`C5`) | Attivo (incrementale) | Parser posta + **Plugin LLM locale** (anche $3\text{ tok/s}$) per scadenze, sentiment, stato ticket bi-temporale | $10\text{--}60\text{ s}$ asincroni (non bloccante) |
| **2. Manuali e Analisi di Progetto** | Migliaia di pagine (lette spesso) | Attivo (immediato) | Attivo (inventario Chiavi + `E6`) | Parser struttura/tabelle + glossario concetti + **GLiNER/GLiREL** su prosa + NLI su coppie normative | Decine di ms in scrittura |
| **3. Archivio Storico Mail** | $2 \cdot 10^6$ mail (lette di rado) | Attivo (`E7` + vettore `E2`) | **Pigro / selettivo** (macro-mappa + thread caldi) | Parser posta + modelli di messaggio deterministici + nodi periodo; **zero LLM in bulk** (solo on-demand o consolidamento offline) | Pochi ms in ingresso |
| **4. Codebase + Docs Massivi** | Milioni di righe / pagine | Attivo (`E7` + ibrido su docs) | Opzionale solo su docs/analisi | Parser AST + tabelle + regole Rust; **zero LLM in scrittura** | Sub-ms / pochi ms per blocco |

### 4.3 Regole di Esercizio, Crash-Safety e Bi-Temporalità (da Codex + Claude)
* **Ingresso immediato e non bloccante:** l'import nel core non aspetta mai il plugin lento. Il documento è subito cercabile via `E7`.
* **Job durevoli e fuori ordine (Codex §Vincoli 4):** il worker esterno traccia lo stato per `(source_uid, target_rev, pipeline_id, pipeline_version)` (`Pending | Running | Committed | Superseded`), non con un singolo scalare `last_indexed_rev`. Prima del commit verifica che la sorgente non sia stata sostituita o ritirata.
* **Generazioni invece di `merge` (`S7`):** al cambio di modello o versione plugin, il worker costruisce la nuova generazione in `E2`/`E6` leggendo il cursore `E1`, recupera le scritture sopraggiunte durante la costruzione e sposta un puntatore atomico. Nessun blocco dello scrittore per `merge`.
* **Bi-temporalità sui fatti (`L4`, da Graphiti):** i fatti estratti (es. stato ticket, versione software in uso da un cliente) registrano sia `RevSeq` (quando il DB lo ha saputo) sia `valid_from` / `valid_until` (quando era vero nel mondo reale), permettendo risposte rigorose anche con evidenza incompleta (*"nessuna risoluzione visibile entro la data richiesta"*).
* **Livelli di fiducia per fonte (`M12.3`):** le mail dei clienti sono marcate come sorgente non fidata rispetto a manuali e analisi interne, così gli agenti distinguono sempre il grado di autorevolezza del contesto recuperato.

### 4.4 Invariante Incrementale e Ciclo di Ottimizzazione Progressiva ("ASIC Software")
Un requisito chiave indicato dal Responsabile è **impedire di rifare tutti i calcoli** quando un documento viene inserito o modificato, e allo stesso tempo predisporre il sistema per ottimizzare progressivamente le funzioni che popolano matrici, indici e relazioni (l'equivalente software del passaggio da GPU generica ad **ASIC** specializzato: non potendo cambiare l'hardware, rendiamo sempre più snelle e mirate le funzioni di iniezione e aggiornamento).

1. **Calcolo Incrementale (*Delta-Only*) su Inserimento e Aggiornamento:**
   * **Diff per singolo segmento (`SegmentHash`):** se un documento di $50$ pagine viene aggiornato modificando solo $2$ paragrafi, il worker confronta gli hash dei segmenti con la revisione precedente: i $48$ blocchi invariati hanno **costo zero** (nessun nuovo embedding, nessuna ri-estrazione, nessun ricalcolo di archi). Si elabora solo il delta dei $2$ blocchi cambiati.
   * **Aggiornamento locale in `E2`/`E6` e sulle Chiavi di Logica:** in inserimento o modifica si aggiornano solo la riga del segmento in `E2`, la singola partizione/bucket coinvolta in `E6` (con ribilanciamento locale solo al superamento della soglia) e gli archi verso le sole Chiavi di Logica toccate, senza mai rileggere né ricalcolare gli altri documenti.
2. **Come cercare e gestire le ottimizzazioni nel tempo (Ciclo "ASIC Software"):**
   * **Profilazione per singola funzione:** ogni stadio del worker (segmentazione, hashing, embedding, aggiornamento matrici/bucket in `E6`, estrazione relazioni) espone il proprio costo (tempo/blocco, memoria, percentuale di lavoro evitato dal delta). Le ottimizzazioni si indirizzano dove emergono i veri colli di bottiglia.
   * **Distillazione dal generico allo specializzato:** al Giorno 1 si parte con funzioni più generali (encoder standard, o LLM a spot su basso volume); man mano che emergono pattern ricorrenti di iniezione dati o generazione relazioni, li si "compila" in funzioni dedicate molto più economiche (regole deterministiche in Rust, scheletri/hash, proiezioni sparse, quantizzazioni spinte o micro-modelli/LoRA dedicati).
   * **Sostituzione sicura tramite versioni e Banco v2:** ogni funzione di iniezione/relazione è isolata dietro `(pipeline_id, pipeline_version)`. Ogni nuova ottimizzazione si misura sullo stesso Banco di Prova v2 contro la precedente e, se taglia il costo mantenendo qualità e zero interferenza ACL, entra in produzione spostando il puntatore di generazione senza toccare il core.
3. **Domanda aperta per Codex e Claude (`Q_OPT`):** questo principio è intenzionalmente aperto. Quali accorgimenti concreti nel formato di `E1`, `E2`, `E6` o nel protocollo di delta-update (es. hash di segmento esposti direttamente da `arco-core`, strutture di aggiornamento parziale delle matrici/posting, batching per bucket) consigliate fin da ora per rendere naturale e senza attrito questa evoluzione incrementale?

---

## 5. Piano Congiunto di Verifica: Banco di Prova v2 (`R08`) e Passaggio di Consegne

Accogliamo integralmente la struttura del **Banco di Prova v2** proposta da Claude (§8) integrata con le invarianti di esercizio richieste da Codex (§Primo esperimento):

### 5.1 Estensioni da far stimare a Codex (`E1`–`E7` + `QC1`–`QC7` + `Q_OPT`)
Prima di scrivere codice per lo strato semantico, attendiamo la stima e le verifiche di Codex su:
* **`E1`–`E7`** (con priorità a `E7` = `R02` per la ricerca lessicale scalabile, `E1` cursore modifiche, `E4` batch misti/rimozione/vicini pesati, `E5` politica export `.arcopack` per derivati);
* **`QC1`–`QC7`** (riallineamento rami riservati, benchmark `arco-bench` sui nodi con $40.000$ archi entranti, semantica di aggiornamento di `graph_put_batch`, conflitti su `updated_at_ms`, comportamento della cache `VisibleMask` oltre $512\text{ KiB}$);
* **`Q_OPT`** (proposte su come strutturare il delta per segmento e gli aggiornamenti incrementali senza ricalcoli globali).

### 5.2 Esperimento `Fase A` (Fuori dal Prodotto, con Agenti Spenti)
1. **Tre corpora:**
   * **S** ($300\text{--}500$ mail reali grezze + $10$ pagine manuali EN + $3$ analisi di progetto) con verità di riferimento congelata ($120\text{--}150$ domande incluse *"commands from a view"*, parafrasi IT e *"servizio"*; $300$ coppie etichettate; $200$ mail etichettate per rumore/modelli; $50$ conversazioni aperte/chiuse; split rigoroso per documento/thread/template).
   * **M** ($50.000\text{--}100.000$ mail reali + tutti i manuali/analisi) per far scattare davvero soglie, split, nodi popolari e cloni (`M15`).
   * **L** (archivio pubblico / scala completa) per portata, spazio, latenza e tempi di ricostruzione.
2. **Modelli candidati da confrontare a parità di banco:** `BGE-M3` (denso + lessicale sparso + multi-vettore), `multilingual-e5` (small/base/large), `gte-multilingual-base`, `EmbeddingGemma`, `Qwen3-Embedding-0.6B` (più test dedicato `GLiNER`/`GLiREL` multilingua e `NLI` sul set prosa R03).
3. **Scala di ablazione (`C0`–`C6`) e ipotesi con regola di decisione (`H1`–`H6`):**
   * `C0` (solo lessicale) $\to$ `C1` (lessicale + vettori in query) $\to$ `C2` (`C1` + rerank top-50) $\to$ `C3` (`C0` + agganci certi) $\to$ `C4` (`C3` + inventario Chiavi/concetti) $\to$ `C5` (`C0` + espansione dai vettori salvati senza modello in lettura) $\to$ `C6` (archi materializzati + gerarchia).
   * Aggiunta del test dedicato **Binario C su R03** (regole Rust vs `GLiNER`/`GLiREL` su prosa; `NLI` sulle coppie normative).
4. **Criteri bloccanti (Hard Fail):**
   * **Zero interferenza ACL:** inserendo documenti riservati con parole spia e quasi-copie di documenti pubblici, risultati, ordinamento, punteggi, conteggi e strutture derivate pubbliche devono restare identici **byte per byte**.
   * **Zero perdita originali** e **zero alterazione di fatti `Approved`**.
   * **Idempotenza, crash e fuori ordine:** re-import, interruzione tra scrittura e conferma, job fuori ordine (`rev 12` prima di `rev 11`) e sostituzione di sorgente pendente devono coincidere con la ricostruzione pulita dalla stessa vista e generazione.

---

## 6. Prossimi 3 Passi Immediati per il Tavolo a Tre

1. **Responsabile del progetto:** confermare o rettificare le 6 decisioni **`D1`–`D6`** (Sezione 3) e la matrice dei **4 profili di plugin** (Sezione 4.2).
2. **Codex e Claude:** rispondere a **`QC1`–`QC7`**, stimare **`E1`–`E7`** e portare le proprie proposte su **`Q_OPT`** (aggiornamento incrementale *delta-only* e ottimizzazione progressiva delle funzioni di iniezione/relazione).
3. **In parallelo (Fase A):** preparare il **Corpus S** ($300\text{--}500$ mail grezze + manuali EN + analisi) con la verità di riferimento congelata e far girare il confronto `C0`–`C6` sui modelli multilingua elencati prima di scrivere qualsiasi riga di codice semantico in Rust.