# Arco Graph · Analisi degli scostamenti, verifiche e piano di riallineamento

**Data:** 2 dicembre 2026

**Perimetro esaminato:** preanalisi iniziale (`docs/preanalisi/Guida ai Database a Grafi.pdf`), specifica tecnica canonica v1.3 (`docs/specifica_tecnica_arco_graph.md`), evidenze e piani successivi (`docs/risultati-*.md`, `docs/piano-federazione.md`, `docs/whitepaper.md`, `docs/uso-arco-graphd.md`, `docs/board-sviluppo.html`) e stato effettivo del codice nel workspace Rust (`crates/`).

Questo documento raccoglie in un unico riferimento:

1. cosa è **migliorato** rispetto alla preanalisi e va preservato come invariante;
2. quali **parti previste si sono perse o sono rimaste incomplete**, con il percorso tecnico per recuperarle anche in fasi future;
3. quali **aspetti sono peggiorati o introducono rischi**, con **procedure di verifica replicabili** e criteri di rientro;
4. la mappatura operativa sulla **Fase 5 (`Riallineamento`)** della [board di sviluppo](board-sviluppo.html).

---

## 1. Evoluzione del progetto: dal grafo cognitivo al grafo documentale

La preanalisi in `docs/preanalisi/Guida ai Database a Grafi.pdf` nasce con un obiettivo preciso: progettare un **Grafo Cognitivo e Temporale (“Second Brain” universale e “Git del pensiero”)** per persone e agenti multi-thread. I suoi pilastri erano:

* tracciare il *come si è ragionato* (stati epistemici `Extracted`, `Inferred`, `Approved`, `DeadEnd`, `RolledBack`, orizzonti `0..255`, costi/confidenza degli archi, rami paralleli con premesse ortogonali e guardia negativa);
* scoprire analogie **senza conoscere lo schema** tramite doppio indice (embedding semantici locali + impronta topologica `MotifHash`);
* montare e interrogare **più vault in parallelo** (es. personale, impresa, progetto) con non-interferenza bidimensionale (4 anelli + compartimenti);
* fondere ecosistemi nati su macchine diverse tramite identità **content-addressable** (`GlobalNodeId` / Merkle-DAG) e pacchetti `.arcopack`;
* mantenere il motore **100% Pure Rust** e **totalmente agnostico di dominio**.

Nel passaggio dalla specifica v1.0 alla v1.3 e nello sviluppo successivo, il baricentro si è spostato verso un **grafo documentale con originali lossless e citazioni verificabili** (`arco-doc`, `ks_corpus`, `corpus_*`, prove sul corpus OneDrive da 56 documenti) e verso un primo pilota di **federazione HTTPS**. Il motore di persistenza ne è uscito molto più solido, ma diversi mattoni della visione cognitiva originaria non sono stati collegati al servizio e alcune scorciatoie applicative hanno introdotto rischi tecnici da verificare e correggere.

---

## 2. Parti migliorate rispetto alla preanalisi (da preservare)

| Area | Preanalisi (v1.0) | Stato attuale verificato | Riferimenti |
|---|---|---|---|
| **Correttezza MVCC, fork e merge** | Fork non ancorato a revisione persistente; nessun controllo di conflitto nodo–arco; RMW concorrente esposto a *lost update* | Chiavi versionate con `RevSeq`, `VaultWriteCoordinator` serializzato per vault, letture lock-free su `fjall::Snapshot`, checkpoint cumulativi locali non distruttivi, merge a tre vie con parità ACL, `proptest` e crash test `SIGKILL` (`proof_01`–`proof_05`) | `docs/specifica_tecnica_arco_graph.md`, `docs/risultati-gate-0.md`, `crates/arco-core/src/lib.rs` |
| **Non-interferenza ACL (Anelli + Scope)** | Filtro sulla sola radice esposto a canali laterali via `MotifHash` e guardia | Verifica bidimensionale su nodi, rami, guardia e cammini testimoni `MotifHash` alla revisione interrogata; quarantena scope in `.arcopack` | `crates/arco-core/src/acl.rs`, `crates/arco-core/src/motif.rs`, `crates/arco-doc/src/pack.rs` |
| **Originali lossless e provenienza** | `NodeRecord` misto con payload compresso/normalizzato; nessuna citazione strutturata | Separazione `ks_blobs` (byte esatti, `BLAKE3` pre-compressione, LZ4 Fjall, BOM/CRLF intatti) e `ks_norm_text`; citazioni versionate a riga, pagina PDF o foglio/riga con supporto multi-fonte | `crates/arco-core/src/evidence.rs`, `crates/arco-core/src/corpus.rs`, `docs/risultati-prova-rfid.md` |
| **Prestazioni sul motore verificato** | Soglie teoriche non misurate su motore reale | Tutte le soglie di latenza 0B rispettate su 1M nodi / 5M archi (Buffer, 8R+2W): batch 10k `21,3–21,5 ms` (< 25 ms), 4-hop `0,60–0,82 ms` (< 2 ms), intersezione 3 predicati `0,33–0,36 ms` (< 1,5 ms), fork/discard `< 0,03 ms` | `docs/risultati-quattro-blocchi.md` |
| **Pure Rust end-to-end (incluso TLS 1.3)** | Solo motore locale; rischio dipendenze C/C++ su Windows | `#![forbid(unsafe_code)]`, Rust 1.90, `fjall` puro e TLS 1.3 con `rustls-pure`; compilazione verificata su macOS, Linux x86_64 e Windows MSVC | `Cargo.toml`, `crates/arco-graphd/Cargo.toml`, `docs/piano-federazione.md` |
| **Realismo su `MotifHash`** | Presentato come analogia cross-dominio automatica | Trattato come ipotesi sperimentale con misura di veri positivi e falsi positivi strutturali | `docs/risultati-quattro-blocchi.md`, `crates/arco-bench/src/motif_cases.rs` |

---

## 3. Parti perse o incomplete e come recuperarle

Ogni voce elenca cosa prevedeva la preanalisi/specifica, cosa risulta oggi nel codice, i passi concreti per recuperarla e la storia corrispondente in Fase 5 della board.

### `P01` · Metadati cognitivi non scrivibili via API (`EpistemicStatus`, `horizon`, `weight_cost`, `confidence`)

* **Previsto in preanalisi / v1.3:** distinguere fatti estratti (`Extracted`), ipotesi (`Inferred`), regole approvate (`Approved`), vicoli ciechi (`DeadEnd`) e scelte annullate (`RolledBack`), con orizzonte `0..255` e peso/confidenza/attributi sugli archi.
* **Stato attuale nel codice:** i campi esistono nelle strutture interne `NodeEnvelope` ed `EdgeMeta` (`crates/arco-proto/src/lib.rs:70-107`), ma i DTO di scrittura `NewNode` e `NewEdge` (`crates/arco-proto/src/lib.rs:124-156`) non li espongono. `crates/arco-core/src/lib.rs` imposta valori fissi (`horizon: 0`, `status: EpistemicStatus::Extracted`, `weight_cost: 0.0`, `confidence: 100`).
* **Come recuperarla (`R05`):**
  1. Estendere `NewNode` con campi opzionali retrocompatibili (`#[serde(default)]`): `horizon: u8` (default `0`) e `status: EpistemicStatus` (default `Extracted`).
  2. Estendere `NewEdge` con campi opzionali retrocompatibili: `status: EpistemicStatus`, `weight_cost: f32`, `confidence: u8` (default `100`, validato `0..=100`), `attrs_json: Option<Vec<u8>>` (riservando il namespace interno per le citazioni di `evidence.rs`).
  3. Aggiornare `apply_edges` in `crates/arco-core/src/lib.rs` affinché persista tali valori e aggiungere un’operazione di aggiornamento di stato/promozione del nodo senza duplicarne il blob.
  4. Validare il round-trip su `graph_pattern_intersect` (`Pattern::Status`, `Pattern::Horizon`), su `merge` (conflitto su `status`/`weight_cost`/`confidence` divergenti) e su CLI/MCP/HTTP.

### `P02` · `graph_orthogonal_guard` inutilizzabile da `arco-graphd` e `index_motif` non esposto

* **Previsto in preanalisi / v1.3:** aprire rami ipotesi ancorati a un nodo contesto/problema così che `graph_orthogonal_guard` restituisca premesse già tentate e `DeadEnd`; indicizzare e interrogare `MotifHash` dal servizio.
* **Stato attuale nel codice:**
  * `Vault::fork_for_node` esiste in `crates/arco-core/src/lib.rs:274`, ma `BranchAction::Fork` in `crates/arco-graphd/src/service.rs:582-624` accetta solo `branch`, `name`, `premise`, `policy` e chiama `vault.fork_with_policy(...)`, lasciando `anchor_uid = None`. Di conseguenza nessun ramo aperto tramite MCP, HTTP o CLI può mai essere ritrovato da `graph_orthogonal_guard`.
  * `Vault::index_motif` (`crates/arco-core/src/motif.rs:32`) non è esposto in `service.rs` né nel catalogo MCP (`crates/arco-graphd/src/transport.rs`).
* **Come recuperarla (`R05`):**
  1. Aggiungere `anchor_uid: Option<Uid>` a `BranchAction::Fork` in `crates/arco-graphd/src/service.rs`, verificando che il nodo ancora sia visibile al `ReadContext` della sessione prima di invocare `Vault::fork_for_node`.
  2. Esporre il metodo `graph_index_motif` in `service.rs` e `transport.rs` (sotto permesso `write` e verifica di visibilità del cammino), oppure integrare l’indicizzazione esplicita in `graph_put_batch`.
  3. Aggiungere test end-to-end in `crates/arco-graphd/tests/transports.rs` su `fork(anchor_uid)` → `discard(outcome)` → `graph_orthogonal_guard(anchor_uid)` sia per lettore autorizzato sia per lettore ristretto (non-interferenza).

### `P03` · `GlobalNodeId` (`ks_dict_g2u`) inattivo e limiti di `.arcopack`

* **Previsto in preanalisi / v1.3:** identità globale `GlobalNodeId [32B]` mappata bidirezionalmente in `ks_dict_g2u` per deduplicare nodi tra vault nati separatamente con regola conservativa $\max(\text{ring}_A, \text{ring}_B)$; `.arcopack` incrementale firmato, capace di esportare anche sottografi selettivi o rami con storico.
* **Stato attuale nel codice:**
  * `ks_dict_g2u` è aperto in `crates/arco-core/src/storage.rs:24`, ma non esiste alcun codice che lo legga o lo scriva.
  * `crates/arco-doc/src/pack.rs` serializza uno snapshot piatto JSON (`arco.snapshot.v2`), **rifiuta** nodi con `status != Extracted` o `horizon != 0` (`pack.rs:84`) e archi con `confidence != 100` o `weight_cost != 0.0` (`merge.rs`), non fonde per `GlobalNodeId` e non supporta la selezione a richiesta di un sottografo né il trasferimento di rami/revisioni.
* **Come recuperarla (`R06`, `R07`):**
  1. **(`R06`)** Definire in `arco-core` il calcolo canonico di `GlobalNodeId` (separato dal puro `RawBlobId` del contenuto quando serve distinguere istanze o ancorato a `(kind, raw_blob_id)` / chiave canonica) e popolare atomicamente `ks_dict_g2u` (`g→u` e `u→g`) nel `VaultWriteCoordinator`, con comando di backfill per vault esistenti.
  2. **(`R06`)** Implementare la risoluzione di collisioni `GlobalNodeId` in importazione: anello risultante $\max(\text{ring}_A, \text{ring}_B)$ e isolamento in rami/compartimenti distinti se gli scope differiscono.
  3. **(`R07`)** Evolvere il formato `.arcopack` (`arco.snapshot.v3` o bundle incrementale firmato) per: (a) conservare `status`, `horizon`, `weight_cost`, `confidence` e metadati arco; (b) supportare un selettore di esportazione per nodi, documenti, predicati o distanza `k` che chiuda automaticamente estremi e fonti autorizzate; (c) opzionalmente esportare un intervallo di revisioni/rami e firmare il pacchetto.

### `P04` · Ricerca semantica con embedding locali assente

* **Previsto in preanalisi / v1.3:** ricerca di similitudini concettuali senza conoscere lo schema né i termini esatti, usando embedding locali quantizzati (es. `int8`/binari + HNSW) filtrati da `VisibleMask`.
* **Stato attuale nel codice:** `corpus_similar` (`crates/arco-core/src/search.rs:58-78`) costruisce un vettore di `128` bucket con `blake3(token) % 128` (feature hashing puramente lessicale) e confronta linearmente tutti i passaggi visibili. Non trova sinonimi né corrispondenze multilingue.
* **Come recuperarla (`R08`):**
  1. Definire un trait/contratto di embedder pluggabile fuori dal core deterministico (es. adattatore locale HTTP/IPC o runtime ONNX opzionale in crate dedicato, così da non rompere la build 100% Pure Rust di `arco-core` e `arco-graphd` base).
  2. Salvare i vettori quantizzati (`int8` o binari) per versione di documento/nodo in un keyspace dedicato, versionati e indicizzati con HNSW o IVF compatibile con `VisibleMask` (pre-filtraggio o post-filtraggio che garantisca stretta non-interferenza).
  3. Verificare la non-interferenza su `corpus_similar` (l’aggiunta di passaggi `Secret` o fuori scope non deve cambiare risultati, punteggi o ordinamento del lettore ristretto) e misurare latenza e qualità su query multilingue e sinonimi.

### `P05` · Sync Markdown ridotto a singolo file senza `[[wikilink]]` né frontmatter YAML

* **Previsto in preanalisi (Fase 3):** watcher bidirezionale su una **cartella** di note Markdown (es. LLMwiki / Second Brain), con estrazione automatica di `[[wikilink]]`, frontmatter YAML e storico delle modifiche.
* **Stato attuale nel codice:** `crates/arco-doc/src/sync.rs` sincronizza un solo file alla volta con stato `.sync.json` e invoca solo `extract.rs` (che non gestisce né `[[wikilink]]` né frontmatter YAML).
* **Come recuperarla (`R09`):**
  1. Aggiungere un parser Markdown generico (agnostico di dominio) per frontmatter YAML (titolo, tag, classificazione opzionale verificata contro il contesto, alias) e collegamenti `[[wikilink]]` / link relativi tra file, traducendoli in relazioni con citazione di riga.
  2. Estendere `sync` a una directory radice (mappando percorso relativo → chiave documento, con gestione di creazioni, rinomine, eliminazioni e conflitti senza loop circolari).
  3. Mantenere i round-trip byte-for-byte su BOM e CRLF già verificati.

### `P06` · Query trasversale multi-vault locale e completamento della federazione

* **Previsto in preanalisi:** interrogare in una sola chiamata più vault locali montati nello stesso processo (`personale + impresa + progetto`) mantenendo file fisici e ACL separati; federazione multi-salto tra macchine.
* **Stato attuale nel codice:** tutte le operazioni locali di `arco-graphd` richiedono un singolo parametro `vault`. Solo `graph_federated_neighbors` attraversa due vault, ma è limitato a **1 solo salto uscente**, collegamenti statici dichiarati nel JSON con revisioni fissate e soli archi nativi. Mancano inoltre `F43` (prova su due host fisici Windows–Linux) e `F44` (catalogo versionato, multi-hop con budget/deduplica, proiezioni documentali).
* **Come recuperarla (`R10` + completamento `F43`/`F44`):**
  1. Completare `F43` (prova reale Windows–Linux su HTTPS diretto con misura latenza e fault injection) e `F44` (catalogo versionato, multi-hop e proiezioni documentali).
  2. Introdurre in `R10` una primitiva di lettura multi-vault locale in-process (`multi_vault_search`, `multi_vault_orthogonal_guard`, `multi_vault_traverse`) che accetti una lista di vault autorizzati dalla sessione, valuti ogni vault sul proprio `ReadContext` e restituisca risultati qualificati `(vault, branch, revision, uid)`.

### `P07` · Chiusura formale del Gate 0 e ponte esterno per Arcoken / AST (`S28`)

* **Previsto in preanalisi:** chiudere formalmente `G0` prima di promuovere le fasi successive; collegare `arco-graph` ad Arcoken tramite adattatore esterno (estrazione AST incrementale sul codice e consolidamento asincrono “hot/cold”).
* **Stato attuale:** `G0` resta in `review` in `docs/board-sviluppo.html`, bloccando formalmente tutte le storie di Fasi 1–3 (`F11`–`F34`) in stato `review`; il ponte Arcoken/AST non è ancora iniziato (e va tenuto fuori dal repo core per preservare l’agnosticismo).
* **Come recuperarla (`R01` → chiusura `G0`, `R10`):**
  1. Completare prima le verifiche sui punti peggiorati critici del motore (`R01`) e registrare la decisione formale su `G0`.
  2. Documentare il contratto di integrazione per adattatori esterni (estrazione AST incrementale basata su hash del file + batch idempotenti + pipeline asincrona hot/cold) in `R10`, mantenendo i connettori specifici fuori da `arco-core`.

---

## 4. Parti peggiorate e rischi introdotti: come verificarli e correggerli

Ogni voce descrive il peggioramento/rischio rispetto alla preanalisi, le evidenze nel codice e un **protocollo di verifica esplicito** da eseguire e registrare.

### `D01` · Violazione dell’agnosticismo di dominio in `arco-doc` e rischio overfitting

* **Cosa è peggiorato:** la Specifica v1.3 impone agnosticismo totale di dominio. Mentre `arco-core` rispetta l’invariante, `crates/arco-doc` contiene regole e stringhe cablate sui documenti del corpus OneDrive di prova:
  * `crates/arco-doc/src/extract.rs:99-100, 163-194, 220-239`: riferimenti diretti a `"ESP32 DevKit"`, `"SH1106"`, `"MFRC522"`, `"KY-012"`, `"Master Chip"` / `"ESP32"`.
  * `crates/arco-doc/src/document_rules.rs:15-17, 42-46`: rilevazione specifica `"cbi"` / `"riba"` (`ha_record_testata`, `ha_record_coda`).
  * `crates/arco-doc/src/prose.rs`: pattern sintattici calibrati sulla guida `.NET MAUI` (`"ViewModel"`, `"Behavior"`, `"Command"`).
  * Inoltre il 100% di precisione/recupero in `docs/risultati-estrazione-multi-ambito.md` riguarda 4 documenti riservati annotati dallo stesso operatore che ha scritto le regole.
* **Procedura di verifica (`R03`):**
  1. Raccogliere un **set di controllo cieco** di almeno 15–20 documenti di domini non visti prima (es. normativa aziendale, architettura software non-MAUI, manuali meccanici/elettrici non-ESP32, contratti o note personali), annotato prima di eseguire l’estrattore.
  2. Eseguire `arco-graphd` sul set cieco e misurare: relazioni estratte, falsi positivi, falsi negativi e copertura effettiva senza toccare il codice Rust.
  3. Verificare con `grep` su `crates/arco-core` e `crates/arco-doc` l’assenza di nomi di prodotti/hardware/standard cablati nel motore core.
* **Piano di rientro (`R03`):**
  * Mantenere nel core di `arco-doc` solo estrattori **strutturali universali** (tabelle esplicite `Subject | Predicate | Object`, `[[wikilink]]`, frontmatter YAML, segmentazione per riga/pagina/foglio).
  * Spostare le regole specifiche (elettronica/pinout, bancario RiBa/CBI, framework software) in **profili dichiarativi esterni** (file di regole caricati da configurazione) o estrattori esterni che scrivono via `corpus_import` / `graph_put_batch`.

### `D02` · Sdoppiamento tra grafo nativo (`ks_post_fwd`/`rev`) e grafo documentale (`ks_corpus`)

* **Cosa è peggiorato:** la preanalisi disegnava un unico grafo sulle Roaring Bitmap. Oggi lo stesso vault mantiene due grafi paralleli:
  * **Grafo nativo:** `ks_post_fwd`, `ks_post_rev`, `ks_edge_meta`, `ks_forward_read`, interrogato da `graph_traverse`, `graph_pattern_intersect`, `graph_federated_neighbors`.
  * **Grafo proiettato del corpus:** memorizzato per documento in `ks_corpus` (`crates/arco-core/src/corpus.rs`) e ricostruito **da zero in RAM** tramite `CorpusGraph::build(&view)` (`crates/arco-doc/src/relations.rs:32-79`) a ogni singola chiamata di `corpus_relations` o `corpus_traverse` (`crates/arco-graphd/src/service.rs:475-496`).
  * **Effetti collaterali:** la federazione non raggiunge le relazioni estratte dai documenti; `graph_pattern_intersect` non interroga le proiezioni documentali; `corpus_search` non cerca in `ks_norm_text` dei nodi nativi; il tempo di `corpus_traverse` cresce linearmente con il numero totale di documenti visibili, non con il sottoinsieme attraversato.
* **Procedura di verifica (`R04`):**
  1. Generare un vault sintetico con 100, 1.000 e 5.000 documenti in `ks_corpus` (con 5–10 claim ciascuno).
  2. Misurare latenza (`p50`, `p95`, `p99`) e allocazioni RAM di `corpus_relations` e `corpus_traverse` (1–4 hop) confrontandole con `graph_traverse` sullo stesso numero di archi.
  3. Verificare quali query restituiscono risultati divergenti fra i due grafi sullo stesso soggetto.
* **Piano di rientro (`R04`):**
  * Proiettare le relazioni documentali (con conteggio/riferimento delle fonti attive per arco e citazioni collegate) nelle **stesse posting list versionate** del motore nativo, oppure definire un indice persistente condiviso così che `graph_traverse`, `graph_pattern_intersect` e `graph_federated_neighbors` possano navigare sia archi nativi sia proiezioni documentali senza ricostruire il grafo a ogni query.
  * Unificare la ricerca testuale affinché possa opzionalmente includere anche `ks_norm_text` dei nodi nativi.

### `D03` · Complessità `O(N + E)` in `merge`, `delete_node_on` e `diff`, e picchi RSS del motore

* **Cosa è peggiorato:**
  * In `crates/arco-core/src/merge.rs`, `delete_node_on` (`merge.rs:48`), `merge` (`merge.rs:94-96`) e `diff` (`merge.rs:254`) chiamano `GraphState::read(...)`, che carica l’**intero grafo** (tutti i nodi e tutti gli archi del ramo) in `BTreeMap` in RAM — arrivando a **3 copie simultanee** (`base`, `parent`, `child`) durante un `merge`!
  * Questo spiega il `merge` seriale da **7,5–8,3 secondi** registrato in `docs/risultati-gate-0.md` e `docs/risultati-ottimizzazione-gate-0.md` (metrica poi non più riportata nella tabella di `docs/risultati-quattro-blocchi.md`).
  * Le ottimizzazioni introdotte per superare il Gate 0 (`ks_forward_read` e precaricamento fino a 48 MiB all’apertura) hanno portato la RSS a riposo da `17,9 MiB` a `76,8 MiB` e i picchi RSS nel carico misto fino a **`697–742 MiB`** (su soli 3 campioni per replica in `docs/risultati-quattro-blocchi.md`).
* **Procedura di verifica (`R01`):**
  1. Estendere `arco-bench` per includere e stampare sempre nello stesso report a scala piena (1M nodi / 5M archi, seed `0xa4c00001`):
     * `merge` di un ramo con 100 e 10.000 modifiche (latenza + picco RSS);
     * `delete_node_on` di un nodo con grado basso (5) e alto (1.000);
     * `diff` tra due revisioni vicine sullo stesso ramo e tra padre e figlio;
     * campionamento continuo della RSS (almeno ogni 10 ms o `getrusage` `ru_maxrss`) su tutta la finestra, incluso il `merge`.
  2. Verificare inoltre la sensibilità delle latenze al numero di campioni (oggi 8 intersezioni e 16 batch fanno coincidere `p95` con il massimo; alzare a ≥ 64 osservazioni per ottenere `p95`/`p99` statisticamente distinti).
* **Piano di rientro (`R01`):**
  * Riscrivere `merge`, `delete_node_on` e `diff` in modalità **delta-only**, leggendo esclusivamente gli UID e gli archi toccati nell’intervallo `(fork_rev .. head_rev]` (per `merge`/`diff`) e le sole posting list forward/reverse del singolo nodo (per `delete_node_on`), portando il costo da `O(N + E)` a `O(|Δ_B| + |Δ_P|)` e azzerando l’allocazione di 3 copie del grafo.
  * Rendere configurabile il budget della `ForwardCache` (48 MiB oggi fisso) e verificare che il picco RSS nel carico misto resti contenuto e documentato prima della chiusura formale di `G0`.

### `D04` · Scalabilità della ricerca full-text persistente al riavvio

* **Cosa è peggiorato:** l’indice persistente (`F34`) ha migliorato la prima query `ESP32` da 576 ms a 63,88 ms p95, ma in `crates/arco-core/src/search.rs:155-182` `SearchIndex::load(view)` carica e deserializza in memoria **tutti i `DocumentIndex` visibili** alla prima richiesta (con cache LRU di 8 contesti in `Mounted`). Già con 56 documenti, il whitepaper registra **207 ms p95** su una query comune (`servizio`), quindi il modello non scala a migliaia di documenti o molti contesti ACL distinti.
* **Procedura di verifica (`R02`):**
  1. Creare un benchmark riproducibile con **500, 2.000 e 10.000 documenti** sintetici (mix 2 KiB – 120 KiB) e almeno 4 profili ACL.
  2. Misurare a freddo (primo accesso dopo riavvio) e a caldo: latenza `p50/p95/p99` su query rare, query comuni (es. termine presente nel 25% dei documenti) e `corpus_similar`, più RSS prima e dopo la ricerca con 8 contesti ACL diversi.
* **Piano di rientro (`R02`):**
  * Passare da un indice per-documento caricato interamente in RAM a un **indice invertito per trigramma versionato su Fjall** (chiave `(branch, trigram, doc_uid, rev)` o posting list compressa intersecata con i documenti visibili allo snapshot), così che la prima query legga solo i trigrammi richiesti e non l’intero corpus.
  * Sostituire o limitare in byte (non solo per conteggio `len == 8`) la cache `search` di `Mounted` in `crates/arco-graphd/src/service.rs:106`.

### `D05` · Dipendenza runtime esterna `pdftotext` (Poppler) e disallineamento architetturale dei crate

* **Cosa è peggiorato:**
  * In `crates/arco-doc/src/extract.rs:201-204, 249-277`, quando `pdf-extract` fallisce o va in panic, il processo lancia il binario esterno `pdftotext` (Poppler). La compilazione resta 100% Pure Rust, ma la portabilità operativa su Windows (senza Poppler installato) e la stabilità a runtime dipendono da un eseguibile esterno e da `catch_unwind`.
  * La specifica v1.3 descrive un crate `arco-index` per ricerca, sync e `.arcopack`, mentre il workspace contiene `arco-doc` (estrazione + sync + `.arcopack`) e `arco-core/src/search.rs` (ricerca), creando discrepanza tra specifica e codice.
* **Procedura di verifica (`R02`, `R03`):**
  1. Eseguire una suite di test di estrazione PDF con `PATH=""` (senza `pdftotext`) su macOS, Linux e Windows, classificando i PDF supportati nativamente rispetto a quelli che richiedono un convertitore esterno.
  2. Verificare che l’assenza di `pdftotext` produca un errore diagnostico pulito e che il fallback esterno sia **opt-in configurabile** (non implicito) con timeout e limite di memoria/output.
  3. Allineare `docs/specifica_tecnica_arco_graph.md` (o un addendum v1.4) ai nomi reali dei crate (`arco-doc`, 14 keyspace invece di 12 per `ks_forward_read` e `ks_corpus`).

---

## 5. Piano di riallineamento nella board (Fase 5)

Le azioni di verifica e recupero sono tracciate nella fase **`5 · Riallineamento`** di [`docs/board-sviluppo.html`](board-sviluppo.html), ordinate per priorità e dipendenze:

| ID Board | Copre | Categoria | Dipendenze | Priorità | Obiettivo sintetico |
|---|---|---|---|---|---|
| **`R01`** | `D03`, `P07` | Verifica + fix peggioramento | `B05` | **Immediata (pre-chiusura G0)** | Misurare `merge`/`delete_node_on`/`diff`/picco RSS su 1M/5M, riscriverli *delta-only* e allegare le evidenze alla decisione `G0` |
| **`R03`** | `D01`, `D05` | Verifica + fix peggioramento | `C03` | **Immediata** | Audit su corpus cieco e spostamento delle regole di dominio fuori da `arco-doc`; allineare specifica ai crate reali |
| **`R02`** | `D04`, `D05` | Verifica + fix peggioramento | `F34` | **Alta** | Benchmark scalabilità ricerca (500–10.000 doc), indice trigrammi su disco e verifica cross-OS del fallback `pdftotext` |
| **`R04`** | `D02` | Fix architetturale | `G0`, `R03` | **Alta** | Unificare grafo nativo e proiezioni documentali (`ks_corpus` ↔ posting list) eliminando `CorpusGraph::build` per query |
| **`R05`** | `P01`, `P02` | Recupero parte persa | `F22` | **Alta** | Esporre `EpistemicStatus`, `horizon`, `weight_cost`, `confidence`, `anchor_uid` su `fork` e `graph_index_motif` su `arco-graphd` |
| **`R06`** | `P03` | Recupero parte persa | `G0` | **Media** | Attivare `GlobalNodeId` in `ks_dict_g2u` e la fusione conservativa $\max(\text{ring})$ tra vault |
| **`R07`** | `P03` | Recupero parte persa | `F33`, `R05`, `R06` | **Media** | Evolvere `.arcopack` (tutti i metadati cognitivi, selettore di sottografo, rami/storico e firma) |
| **`R08`** | `P04` | Recupero parte persa | `R02` | **Futura** | Introdurre embedding semantici locali quantizzati + HNSW sotto `VisibleMask` con verifica di non-interferenza |
| **`R09`** | `P05` | Recupero parte persa | `F32`, `R03` | **Futura** | Estendere sync Markdown a cartelle/LLMwiki con estrazione generica di `[[wikilink]]` e frontmatter YAML |
| **`R10`** | `P06`, `P07` | Recupero parte persa | `F22`, `R04`, `R05` | **Futura** | Query trasversali multi-vault locali in-process e specifica del ponte esterno AST/Arcoken (hot/cold path) |

### Ordine operativo consigliato

1. **Subito (storie già in stato `Pronto`):** eseguire **`R01`** (per non chiudere `G0` lasciando un `merge` `O(N+E)` da 8 secondi e picchi RSS non spiegati) e **`R03`** (per fermare l’accumulo di regole hardcoded in `arco-doc` e validare la generalità dell’estrattore su un corpus cieco).
2. **Chiusura `G0`:** con le evidenze di `R01` registrate, chiudere formalmente `G0` e sbloccare le verifiche già pronte di Fasi 1–3 (`F11`–`F34`).
3. **Consolidamento prodotto:** eseguire **`R05`** (che riaccende immediatamente il lato cognitivo/Second Brain via MCP con minimo sforzo), **`R02`** e **`R04`** (scalabilità della ricerca e unificazione del grafo).
4. **Evoluzione ecosistema:** completare **`R06`–`R10`** insieme a **`F43`–`F44`** (identità globale, `.arcopack` completo, semantica multilingue, sync cartelle Markdown, multi-vault locale e federazione multi-salto).

[Specifica v1.3](specifica_tecnica_arco_graph.md) · [Whitepaper](whitepaper.md) · [Piano federazione](piano-federazione.md) · [Board di sviluppo](board-sviluppo.html)
