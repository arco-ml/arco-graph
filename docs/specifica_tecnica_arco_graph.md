# Specifica Tecnica e Piano di Sviluppo: `arco-graph`

**Revisione R03.** Le sezioni 2 e 3 descrivono il workspace e lo storage implementati. Le sezioni 1 e 4–7 conservano gli obiettivi, il contratto e il piano originari della v1.3. Per la decisione sul Gate 0 si veda il [collaudo R01](risultati-revisioni-r01.md).

**Linguaggio e toolchain.** Rust Edition 2024, MSRV dichiarata 1.90, toolchain selezionata 1.90.0.

**Target OS previsti dal piano.** Windows (`x86_64-pc-windows-msvc`), Linux (`x86_64-unknown-linux-gnu`), macOS (`aarch64-apple-darwin`, `x86_64-apple-darwin`)

**Natura del progetto:** Motore di grafo cognitivo, temporale e multi-vault autonomo (*Second Brain* universale), integrabile come modulo/plugin esterno in orchestratori multi-agente senza dipendenze incrociate.

## Changelog storico v1.3

1. **Coordinatore Unico di Scrittura per Vault (`VaultWriteCoordinator`):** ripristinata ed esplicitata la serializzazione completa delle mutazioni per singolo Vault. Il coordinatore serializza l'intero ciclo critico — lettura dello stato base, validazione ACL/merge, allocazione monotona di `RevSeq`/`Uid`/`PredId`/`ScopeId` e commit atomico cross-keyspace di dati, contatori persistenti e indici — mentre i lettori operano in parallelo *lock-free* su `fjall::Snapshot`. Estesa la prova `0A` con scritture concorrenti sulle medesime Posting List.

2. **Parità ACL nel Merge e Prova di Merge Riuscito:** il merge applica allo stato risultante sul ramo padre le stesse identiche regole ACL/Scope di `graph_put_batch`, anche quando il padre non è avanzato o ha modificato solo dati estranei (es. figlio in `[1, 2]` che introduce un nodo in `Scope 2` verso padre ristretto a `[1]` genera conflitto). Aggiunta in `0A` la prova di merge riuscito con trasferimento atomico di nodo nuovo, arco e indici secondari.

3. **Originali Lossless e Vista Normalizzata Separata.** `ks_blobs` conserva i byte esatti dell'originale e calcola `BLAKE3` prima della compressione. La Fase 0B misura il guadagno del LZ4 nativo di Fjall anche sui file già compressi, indipendentemente dall'estensione. La vista normalizzata per la ricerca resta separata dall'originale.

4. **Rafforzamento Gate 0A/0B e Perimetro `FullHistory`:** aggiunta in `0A` la verifica di recupero *byte-for-byte* dopo riapertura del Vault su file comprimibili e già compressi; aggiunte in `0B` le metriche di spazio effettivo su disco e latenze di scrittura/recupero su documenti rappresentativi. Fissata `RetentionPolicy::FullHistory` per l'intera Fase 0; `RetentionPolicy::Windowed` resta in Fase 1 con obbligo di preservare checkpoint e delta necessari a ricostruire tutte le revisioni interrogabili, inclusi i pin sotto `min_queryable_rev`.

---

## 1. Visione e vincoli del progetto v1.3

`arco-graph` è un database a grafi *local-first*, *schema-less* e orientato alla storia del ragionamento. Modella:

1. **Conoscenza consolidata e documenti originali:** concetti, simboli di codice, decisioni, relazioni e artefatti originali conservati senza perdita (*lossless*).

2. **Genealogia del pensiero (Merkle-DAG episodico):** bivi decisionali, ipotesi parallele esplorate con premesse ortogonali, costi sostenuti, rollback e vicoli ciechi (*dead ends*) persistenti attraverso riavvii e crash.

3. **Scoperta senza schema:** ricerca di corrispondenze logiche, strutturali e testuali senza conoscere in anticipo lo schema completo *(l'utilità pratica delle analogie cross-dominio tramite `MotifHash` è trattata come ipotesi sperimentale da validare empiricamente in Fase 1)*.

4. **Isolamento multi-vault e non-interferenza bidimensionale (Anelli + Compartimenti):** montaggio simultaneo di più Vault con filtraggio bitwise privo di fughe informative dirette o derivate, sia verticali (`AccessRing`) sia orizzontali (`ScopeId`).

### Invarianti architetturali

* **Agnosticismo totale di dominio:** è vietato inserire nel codice sorgente di `arco-graph` concetti o nomenclature legati a prodotti esterni.

* **100% Pure Rust, Zero C/C++:** nessuna dipendenza deve richiedere `cmake`, `clang`, `vcpkg` o wrapper C/C++ complessi. Compilazione identica su Windows, Linux e macOS con **Rust 1.90+**.

* **Sicurezza della memoria:** `#![forbid(unsafe_code)]` obbligatorio su tutti i crate del workspace.

* **Serializzazione Scritture per Singolo Vault (`VaultWriteCoordinator`) e Letture Lock-Free:** ogni Vault possiede un unico coordinatore di scrittura (attore dedicato o `Mutex<VaultWriter>`) che serializza rigorosamente l'intera mutazione: lettura dello stato corrente, validazione dei vincoli ACL/merge, calcolo dei delta sulle Posting List, allocazione di `RevSeq` e `Uid`, e commit in **un unico write-batch atomico cross-keyspace `fjall`** comprendente dati primari, contatori in `ks_meta` e indici in `ks_acl_motifs`. Ciò elimina per costruzione qualsiasi *lost update* sui cicli Read-Modify-Write. I lettori concorrenti non acquisiscono mai il lock del coordinatore: ottengono un singolo `fjall::Snapshot` istantaneo osservando dati e indici alla medesima revisione.

* **Conservazione Lossless degli Originali:** se un nodo allega un contenuto originale, `ks_blobs` memorizza sempre i suoi byte esatti pre-normalizzazione; l'identità del blob (`RawBlobId`) è calcolata sui byte grezzi prima di qualsiasi compressione.

* **Non-Interferenza Stretta Bidimensionale:** per qualsiasi `ReadContext` $C = (\text{max\_ring}, \text{allowed\_scopes})$, l'output di qualunque query alla revisione $r$ deve coincidere bit per bit con quello ottenibile da un Vault in cui nessun nodo, arco, blob o ramo fuori da $C$ sia mai esistito fino a $r$.

---

## 2. Workspace e dipendenze in R03

Il workspace contiene sei crate Rust, tutti con Edition 2024 e `rust-version = "1.90"`. Il repository seleziona Rust 1.90.0. [Manifest del workspace](../Cargo.toml) · [Toolchain](../rust-toolchain.toml)

| Crate | Responsabilità implementata |
|---|---|
| `arco-proto` | Tipi del grafo e delle mutazioni, record archiviabili, contesti ACL ed eventi del parser usati dalle regole di estrazione. |
| `arco-core` | Vault embedded Fjall, coordinamento delle scritture, snapshot, revisioni, rami, merge, ritenzione, ACL, ricerca e proiezioni del corpus con citazioni. |
| `arco-doc` | Parsing di Markdown, testo UTF-8, PDF e fogli di calcolo. Segmentazione, relazioni esplicite, sincronizzazione Markdown e trasferimento tramite `.arcopack`. |
| `arco-extract-profiles` | Regole opzionali di compatibilità con il corpus pilota. Consumano gli eventi di un documento ed emettono relazioni con l'indice del segmento. |
| `arco-graphd` | CLI, gestione di vault e sessioni, MCP su stdio, JSON-RPC su HTTP, listener HTTPS e interrogazione federata dei vicini. |
| `arco-bench` | Prove di recupero e benchmark del grafo, della compressione e dei casi di studio. |

Il profilo `structural` in `arco-doc` segmenta i documenti e legge le relazioni dichiarate nelle tabelle. La feature Cargo `compatibility-profile` collega le regole del pilota ed è abilitata per default nei manifest di `arco-doc` e `arco-graphd`. Una build del servizio senza feature predefinite usa il profilo strutturale e rifiuta la selezione del profilo di compatibilità. La valutazione su prosa di altri domini è documentata nel [collaudo R03](risultati-estrazione-r03.md). [Selezione dei profili](../crates/arco-doc/src/extract.rs) · [Manifest del servizio](../crates/arco-graphd/Cargo.toml)

### Stack in uso

| Componente | Implementazione |
|---|---|
| Persistenza | Fjall 3.1.13 con feature `lz4`, snapshot coerenti e batch atomici cross-keyspace. Il coordinatore interno `writer::Writer` assegna turni FIFO con mutex e condvar. I lettori usano snapshot indipendenti dal turno di scrittura. |
| Record e indici | `rkyv` 0.8.18 con `bytecheck` per i record archiviati, `RoaringTreemap` di `roaring` 0.11.5 per gli insiemi di UID. I valori includono anche contatori, UTF-8 e pagine binarie. Le chiavi intere ordinate usano `to_be_bytes` e `from_be_bytes` della libreria standard. |
| Identità e testo | BLAKE3 1.8.7 per i digest, `unicode-normalization` per NFC, Serde e `serde_json` per i DTO e i messaggi JSON. |
| Ingestione | `calamine` per i fogli di calcolo e `pdf-extract` per le pagine PDF. Se il parser PDF fallisce, il servizio prova l'eseguibile esterno Poppler `pdftotext`. |
| Trasporti | `tiny_http` per HTTP locale, Hyper HTTP/1 su Tokio e `tokio-rustls` per HTTPS, `rustls-pure` come provider TLS e `ureq` per il client remoto. La CLI interpreta gli argomenti con la libreria standard. |

Il lint `unsafe_code = "forbid"` riguarda i crate del workspace. La portabilità su ogni sistema operativo e il comportamento delle dipendenze transitive richiedono verifiche di build sui rispettivi target. I dettagli riproducibili dello stack sono nel [lockfile](../Cargo.lock), nel [manifest documentale](../crates/arco-doc/Cargo.toml), nel [manifest del servizio](../crates/arco-graphd/Cargo.toml) e nel [coordinatore di scrittura](../crates/arco-core/src/writer.rs).

## 3. Modello dati e layout fisico in R03

Ogni vault apre un database Fjall nella propria directory. Il layout dichiara **14 keyspace** e configura la compressione dei blocchi dati al momento della creazione. [Layout e codifica delle chiavi](../crates/arco-core/src/storage.rs)

### 3.1 Originale, vista testuale e identità del nodo

- Il digest BLAKE3 dei byte originali è la chiave di `ks_blobs`. Il record registra il digest, la lunghezza, `media_hint` e i byte esatti. Il normale inserimento imposta `media_hint` a stringa vuota e deduplica i blob per digest.
- Per originali UTF-8, la vista rimuove l'eventuale BOM, converte i fine riga in LF, compatta gli spazi all'interno di ogni riga e normalizza il testo in NFC. Il suo ID è il digest di `kind`, titolo canonico e corpo normalizzato, ciascuno preceduto dalla lunghezza in byte. Il costruttore attuale lascia vuoto il titolo canonico. La vista è opzionale per i dati binari.
- Il vault assegna un `Uid` locale al nodo. Il suo `NodeEnvelope` conserva il riferimento al blob, l'eventuale vista, il tipo, lo stato epistemico, l'orizzonte, i permessi e lo stato di cancellazione. Il frontend documentale conserva il titolo del documento e le citazioni in `ks_corpus`. [Inserimento dei nodi](../crates/arco-core/src/lib.rs) · [Normalizzazione](../crates/arco-core/src/text.rs) · [Record documentali](../crates/arco-core/src/corpus.rs)

### 3.2 Schema dei 14 keyspace Fjall

Nella tabella `B` è il BranchId, `U` un Uid e `R` una RevSeq, tutti da 8 byte. `P` è il PredId da 4 byte. Il segno `+` indica concatenazione di byte. Gli interi nelle chiavi composte sono big-endian. Le diciture LZ4 e «nessuna» indicano la policy dei blocchi dati, indipendentemente dal contenuto dei valori.

| Keyspace | Chiave fisica | Valore e funzione | Blocchi dati |
|---|---|---|---|
| `ks_meta` | Nome ASCII oppure prefisso di famiglia e campi binari | Contatori (es. `head_rev`, `next_uid`, `next_pred`, `next_branch`, `next_scope`), revisioni di allineamento degli indici, pin, limiti di ritenzione e tempi, journal delle modifiche, manifest di lettura e metadati dei fan-out compatti. Formato del valore specifico della famiglia. | Nessuna |
| `ks_blobs` | Digest BLAKE3 dei byte originali [32] | `RawBlobRecord` archiviato, condiviso dai nodi con lo stesso originale. | LZ4 per default, disattivabile alla creazione |
| `ks_norm_text` | Digest della vista normalizzata [32] | `NormTextRecord` archiviato per i nodi con originale decodificabile in UTF-8. | LZ4 |
| `ks_dict_g2u` | Riservata | Il layout apre il keyspace. La versione corrente non definisce un formato di chiave/valore né un percorso di lettura o scrittura per la mappa `GlobalNodeId ↔ Uid` prevista in origine. | Nessuna |
| `ks_pred` | `0x00 + nome UTF-8` oppure `0x01 + P` | Dizionario dei predicati. La prima chiave restituisce un ID di 4 byte, la seconda il nome. | Nessuna |
| `ks_scopes` | `0x00 + nome UTF-8` oppure `0x01 + ScopeId[4]` | Dizionario bidirezionale dei compartimenti. Lo scope `global` con ID 0 è implicito. | Nessuna |
| `ks_nodes` | `B + U + R` | Versione di `NodeEnvelope`, compresa la tombstone. | LZ4 |
| `ks_post_fwd` | `B + P + U_sorgente + R` | `PostingPatch` delle destinazioni aggiunte o rimosse e checkpoint locali al ramo. | LZ4 |
| `ks_forward_read` | `B + P + epoca[8] + pagina[8]` | Pagine derivate per leggere le adiacenze dirette. Ogni pagina copre 64 slot di UID. Il numero di pagina `u64::MAX` identifica il riepilogo. Il manifest pubblicato in `ks_meta` seleziona l'epoca completa. | LZ4 |
| `ks_post_rev` | `B + P + U_destinazione + R` | `PostingPatch` delle sorgenti aggiunte o rimosse e checkpoint locali al ramo. | LZ4 |
| `ks_edge_meta` | `B + P + U_sorgente + U_destinazione + R` | Versione di `EdgeMeta` con stato, costo, confidenza, attributi, tempo e tombstone dell'arco nativo. | LZ4 |
| `ks_branches` | `B` | `BranchRecord` del ramo con padre, fork, head, stato, anello e scope richiesti, eventuale nodo di ancoraggio, premessa ed esito. | Nessuna |
| `ks_acl_motifs` | Tag + campi della serie + `R` | Tag `0x01 + B + dimensione[1] + valore[4]` per ring/scope, `0x02 + B + MotifHash[16] + hash_testimone[32]` per i testimoni, `0x03 + B + P` per le sorgenti con archi uscenti e `0x04 + B + P` per le sorgenti aggiornate. Le serie contengono patch bitmap o un testimone archiviato. | LZ4 |
| `ks_corpus` | Tag di 1 byte e campi descritti sotto | Documenti, entità, indici di ricerca, selezione della versione attiva e proiezioni dirette/inverse/per predicato con citazioni. | LZ4 |

In `ks_corpus` i tag `0x01`–`0x04` precedono `B + digest[32] + R`. Il tag `0x01` conserva il documento con segmenti e claim risolti, `0x02` associa l'identità di un'entità al suo UID, `0x03` conserva l'indice di ricerca della versione e `0x04` il suo UID attivo. I documenti usano il digest della chiave logica. L'identità delle entità incorpora ring, scope, tipo e nome normalizzati. [Chiavi e import del corpus](../crates/arco-core/src/corpus.rs)

Gli altri tre tag indicizzano i claim per versione documentale. Dopo `0x05` seguono UID sorgente, digest del predicato e UID destinazione. Dopo `0x06` l'ordine è destinazione, digest, sorgente. Dopo `0x07` l'ordine è digest, sorgente, destinazione. Tutte e tre le chiavi terminano con il digest della chiave logica del documento e l'UID della versione documentale. La prima conserva la relazione con le citazioni. Le altre due puntano alla chiave diretta. Questo indice permette di individuare i documenti che sostengono una stessa relazione. [Proiezione e provenienza](../crates/arco-core/src/projection.rs)

Le pagine in `ks_forward_read` si usano per le epoche materializzate. Le posting list versionate e la genealogia del ramo permettono di ricostruire gli altri tagli storici. Le serie bitmap di `ks_acl_motifs` generano un checkpoint locale al primo aggiornamento in una nuova finestra di 32 revisioni, secondo la storia disponibile. [Pagine di lettura](../crates/arco-core/src/forward_read.rs) · [Checkpoint](../crates/arco-core/src/history.rs) · [Indici delle sorgenti](../crates/arco-core/src/predicate_index.rs) · [Chiavi dei motivi](../crates/arco-core/src/motif.rs)

### 3.3 Record condivisi (`arco-proto`)

I record seguenti sono persistiti da `arco-core`. Definizioni complete e derive sono in [arco-proto](../crates/arco-proto/src/lib.rs).

```rust
use rkyv::{Archive, Deserialize, Serialize};

pub type Uid = u64;
pub type PredId = u32;
pub type BranchId = u64; // 0 = Ramo radice ("main")
pub type ScopeId = u32;  // 0 = Scope globale ("global")
pub type RevSeq = u64;   // Contatore monotono persistente assegnato dal VaultWriteCoordinator

#[derive(Archive, Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum EpistemicStatus {
    Extracted  = 0,
    Inferred   = 1,
    Approved   = 2,
    DeadEnd    = 3,
    RolledBack = 4,
}

#[derive(Archive, Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum AccessRing {
    Public       = 0,
    Operational  = 1,
    Coordination = 2,
    Secret       = 3,
}

#[derive(Archive, Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum BranchState {
    Active    = 0,
    Merged    = 1,
    Discarded = 2,
}

#[derive(Archive, Serialize, Deserialize, Debug)]
pub struct RawBlobRecord {
    pub raw_blake3: [u8; 32],   // Calcolato SEMPRE sui byte grezzi prima della compressione
    pub original_len: u64,
    pub media_hint: String,     // Informativo (es. "text/markdown", "application/json", "binary"), non guida la perdita di byte
    pub raw_bytes: Vec<u8>,     // Byte originali esatti (compressi su disco dal keyspace LZ4 di Fjall)
}

#[derive(Archive, Serialize, Deserialize, Debug)]
pub struct NormTextRecord {
    pub kind: String,
    pub canonical_title: String,
    pub normalized_body: String, // Vista separata (LF, no-BOM, NFC) usata solo per ricerca/matching
}

#[derive(Archive, Serialize, Deserialize, Debug)]
pub struct NodeEnvelope {
    pub raw_blob_id: [u8; 32],
    pub norm_text_id: Option<[u8; 32]>,
    pub kind: String,
    pub horizon: u8,
    pub status: EpistemicStatus,
    pub access_ring: AccessRing,
    pub scope_id: ScopeId,
    pub updated_at_ms: i64,
    pub is_deleted: bool,
}

/// Patch incrementale o Checkpoint cumulativo SEMPRE relativo alla base del ramo corrente:
/// - Su `main` (BranchId = 0), il checkpoint contiene gli archi attivi in `added_bytes` e lascia `removed_bytes` vuoto.
/// - Su un ramo figlio `B` (BranchId > 0): `is_branch_checkpoint = true` contiene il delta netto cumulativo
///   (`cum_added_on_B`, `cum_removed_on_B`) rispetto a `(B.parent_branch, B.fork_rev)`,
///   preservando integralmente le rimozioni di archi ereditati dagli antenati.
#[derive(Archive, Serialize, Deserialize, Debug)]
pub struct PostingPatch {
    pub is_branch_checkpoint: bool,
    pub added_bytes: Vec<u8>,   // RoaringTreemap serializzata
    pub removed_bytes: Vec<u8>, // RoaringTreemap serializzata
}

#[derive(Archive, Serialize, Deserialize, Debug)]
pub struct EdgeMeta {
    pub status: EpistemicStatus,
    pub weight_cost: f32,
    pub confidence: u8,
    pub attrs_json: Vec<u8>,
    pub updated_at_ms: i64,
    pub is_deleted: bool,
}

#[derive(Archive, Serialize, Deserialize, Debug)]
pub struct BranchRecord {
    pub branch_id: BranchId,
    pub parent_branch: BranchId,
    pub fork_rev: RevSeq,
    pub head_rev: RevSeq,
    pub min_queryable_rev: RevSeq,
    pub merged_into_rev: Option<RevSeq>,
    pub name: String,
    pub premise: String,
    pub anchor_uid: Option<Uid>,
    pub outcome_note: String,
    pub state: BranchState,
    pub branch_ring: AccessRing,
    pub required_scopes: Vec<ScopeId>, // Ordinati e unici (escluso 0 che è sempre implicito)
}
```

---

## 4. Contratto formale v1.3 di concorrenza, storico, merge e non-interferenza

### 4.1 Pipeline del `VaultWriteCoordinator`

Per impedire qualsiasi anomalia concorrente sulle Posting List o sui contatori, ogni mutazione (`graph_put_batch`, `branch_control`) su un Vault attraversa in modo strettamente sequenziale il `VaultWriteCoordinator`:

1. **Acquisizione turno esclusivo di scrittura** per quel Vault (i lettori su `fjall::Snapshot` non vengono mai bloccati).
2. **Lettura stato corrente e validazione formale:** verifica esistenza ramo attivo, regole `(branch_ring, required_scopes)` su nodi ed estremi degli archi, o regole di conflitto in caso di `merge`. Se la validazione fallisce, rilascia il lock senza allocare `RevSeq` né toccare il disco.
3. **Assegnazione deterministica ID:** incrementa in memoria i contatori di `next_uid`, `next_pred`, `next_scope` (se necessari) e assegna il nuovo `RevSeq = head_rev + 1`.
4. **Costruzione Write-Batch Atomico Cross-Keyspace:** inserisce nello stesso batch `fjall` i blob grezzi (`ks_blobs`), la vista normalizzata (`ks_norm_text`), gli involucri (`ks_nodes`), le patch/checkpoint dirette e inverse (`ks_post_fwd`, `ks_post_rev`), i metadati arco (`ks_edge_meta`), l'aggiornamento del ramo (`ks_branches`), gli indici ACL/`MotifHash` (`ks_acl_motifs`) e il nuovo `head_rev` in `ks_meta`.
5. **Commit e Persistenza:** esegue il commit atomico secondo il `PersistMode` configurato (`Buffer`, `SyncData`, `SyncAll`) e solo dopo conferma rilascia il coordinatore rendendo visibile il nuovo snapshot.

### 4.2 Checkpointing Non Distruttivo e `RetentionPolicy` (`FullHistory` in Fase 0)

1. **Separazione tra Checkpoint e Pruning:**
   * Ogni $K$ patch per `(BranchId, PredId, Uid)`, il commit scrive alla revisione $r_{cp}$ un `PostingPatch` cumulativo con `is_branch_checkpoint = true`. Il checkpoint include il delta di quel commit e preserva tutte le patch precedenti.
   * Su un ramo figlio $B$, il checkpoint memorizza sempre il delta cumulativo locale rispetto a `(B.parent_branch, B.fork_rev)`, mantenendo intatte tutte le cancellazioni di archi ereditati dal padre.
   * Per interrogare una revisione $r$, il motore cerca con una scansione inversa l'ultimo checkpoint $\le r$ sul ramo e applica in avanti i delta incrementali in $(r_{cp} .. r]$. Se manca un checkpoint $\le r$, parte da un delta locale vuoto e applica tutte le patch fino a $r$.

2. **Perimetro delle Politiche di Ritenzione:**
   * **Fase 0 (`RetentionPolicy::FullHistory` obbligatoria):** nessun dato storico o delta viene mai rimosso; ogni revisione $r \in [0 .. \text{head\_rev}]$ resta interrogabile al 100%.
   * **Fase 1 (`RetentionPolicy::Windowed { keep_last_revs, keep_duration_ms }`).** Il pruning preserva i checkpoint e tutti i delta necessari a ricostruire le revisioni ancora interrogabili, comprese le dipendenze dagli antenati. `PinnedSet` protegge tutti i `fork_rev` e gli `head_rev` dei rami, inclusi i rami chiusi, oltre ai tag e ai pin espliciti.
   * Il pruning pubblica atomicamente il nuovo `min_queryable_rev` insieme alle modifiche ai dati conservati. Una revisione sotto tale limite resta interrogabile se protetta da `PinnedSet`. Per ogni altra revisione sotto il limite la query restituisce `Err(RevisionCompacted { requested: r, min_available })`.

### 4.3 Regola Formale del Merge e Parità ACL con `graph_put_batch`

Quando si fonde un ramo figlio $B$ nel ramo padre $P$ partendo dalla base comune $S_0 = (P, B.\text{fork\_rev})$ — **sia quando $P$ è avanzato ($P.\text{head\_rev} > B.\text{fork\_rev}$), sia quando $P$ è rimasto fermo a `fork_rev` o ha modificato solo dati estranei** — il coordinatore calcola il delta netto di $B$ rispetto a $S_0$ ($\Delta_B = (\text{AddV}_B, \text{ModV}_B, \text{DelV}_B, \text{AddE}_B, \text{ModE}_B, \text{DelE}_B)$) e l'eventuale delta di $P$ nell'intervallo $(B.\text{fork\_rev} .. P.\text{head\_rev}]$ ($\Delta_P$).

Il merge fallisce atomicamente restituendo `Err(MergeConflict)` — lasciando $P$ invariato al 100% — se si verifica **almeno una** delle seguenti condizioni:

1. **Parità Rigorosa ACL e Scope sullo Stato Risultante (identica a `graph_put_batch`):**
   * Ogni nodo introdotto o modificato da $\Delta_B$ e ogni estremo (`SrcUid`, `ObjUid`) di qualsiasi arco introdotto o modificato da $\Delta_B$, valutato nel suo `NodeEnvelope` risultante su $P$, deve rispettare il perimetro autorizzativo del ramo padre $P$:
     $$\text{access\_ring} \le P.\text{branch\_ring} \quad \land \quad (\text{scope\_id} = 0 \lor \text{scope\_id} \in P.\text{required\_scopes})$$
   * *Caso discriminante obbligatorio:* se il figlio $B$ è autorizzato agli scope `[1, 2]` e introduce un nodo (o un arco verso un nodo) nello `Scope 2`, il merge verso un padre $P$ che ammette solo `[1]` viene **rifiutato con `Err(MergeConflict::AclBranchViolation)` anche se $P$ non è avanzato affatto o ha modificato soltanto dati estranei**, a meno che la richiesta di merge non includa l'autorizzazione esplicita a promuovere `(P.branch_ring, P.required_scopes)`.

2. **Conflitto Referenziale Nodo-Arco:**
   * Esiste un arco $e = (u, p, v) \in (\text{AddE}_B \cup \text{ModE}_B)$ tale che $u \in \text{DelV}_P \lor v \in \text{DelV}_P$, oppure simmetricamente esiste $e = (u, p, v) \in (\text{AddE}_P \cup \text{ModE}_P)$ tale che $u \in \text{DelV}_B \lor v \in \text{DelV}_B$.

3. **Conflitto Nodo-Nodo (`Delete-Modify`, `Modify-Modify`, `Add-Add` divergente):**
   * $(\text{DelV}_B \cap \text{ModV}_P) \neq \emptyset \lor (\text{DelV}_P \cap \text{ModV}_B) \neq \emptyset$, oppure collisione su $(\text{ModV}_B \cap \text{ModV}_P) \cup (\text{AddV}_B \cap \text{AddV}_P)$ con `NodeEnvelope` differente.

4. **Conflitto Arco-Arco (`Delete-Modify`, `Modify-Modify`, `Add-Add` divergente):**
   * $(\text{DelE}_B \cap \text{ModE}_P) \neq \emptyset \lor (\text{DelE}_P \cap \text{ModE}_B) \neq \emptyset$, oppure collisione su $(\text{ModE}_B \cap \text{ModE}_P) \cup (\text{AddE}_B \cap \text{AddE}_P)$ con `EdgeMeta` differente.

Se tutti i controlli superano la validazione, il `VaultWriteCoordinator` emette su $P$ una nuova `RevSeq` trasferendo atomicamente nello stesso batch tutti i nuovi nodi, gli archi diretti e inversi, i metadati e i relativi indici secondari (`ks_acl_motifs`), marcando `B.state = Merged`.

### 4.4 Non-Interferenza Bidimensionale (`AccessRing` + `ScopeId`), `MotifHash` e `.arcopack`

Dato un `ReadContext` $C = (\text{max\_ring}, \text{allowed\_scopes})$ interrogato su $(B, r)$:

1. **Visibilità del ramo e della Guardia.** Un ramo $B'$, inclusi `name`, `premise` e `outcome_note`, è visibile a $C$ se e solo se $B'.\text{branch\_ring} \le C.\text{max\_ring}$ e $\forall s \in B'.\text{required\_scopes},\ s \in (C.\text{allowed\_scopes} \cup \{0\})$. In `graph_put_batch`, qualsiasi scrittura o riferimento a nodi fuori da `(B.branch_ring, B.required_scopes)` fallisce con `Err(AclBranchViolation)`, salvo promozione esplicita e autorizzata nella stessa mutazione. La promozione può alzare l'anello e aggiungere scope richiesti.
2. **Maschera dei Nodi (`VisibleMask`):** un nodo $u$ appartiene a $\text{VisibleMask}(C, B, r)$ se e solo se alla revisione $r$ su $B$ ha `is_deleted == false`, `access_ring <= C.max_ring` e `scope_id` $\in (C.\text{allowed\_scopes} \cup \{0\})$. Il recupero di un originale da `ks_blobs` è consentito solo attraverso un `Uid` appartenente a `VisibleMask(C, B, r)`.
3. **Validazione di nodi e archi per `MotifHash` alla revisione $r$.**
   * `MotifHash` usa i primi 128 bit di BLAKE3 sulla tupla ordinata di `kind` canonici dei nodi, nomi UTF-8 canonici dei predicati e stati epistemici previsti dal motivo. Ogni occorrenza conserva il cammino testimone ordinato $(W_V, W_E)$.
   * Sullo stesso `fjall::Snapshot`, ogni vertice in $W_V$ deve appartenere a $\text{VisibleMask}(C, B, r)$ e avere il `kind` e l'`EpistemicStatus` previsti alla revisione $r$. Ogni arco in $W_E$ deve essere attivo in $\text{Adj}(B, r)$ e avere lo stato epistemico previsto alla stessa revisione.
4. **Mapping esplicito degli scope in `.arcopack` (Fase 3).**
   * L'esportazione identifica i compartimenti con il nome UTF-8 canonico di `ks_scopes`. L'importazione applica `ScopeMappingPolicy`. In assenza di mapping esplicito assegna un compartimento dedicato `quarantine:<vault>:<scope>`. Quel compartimento resta escluso dai contesti esistenti fino all'autorizzazione del titolare.
   * Se due vault contengono lo stesso `GlobalNodeId`, sul ramo di importazione si applica l'anello più restrittivo, $\max(\text{ring}_A, \text{ring}_B)$. Se gli scope risultanti dal mapping differiscono, gli involucri restano isolati nei rispettivi compartimenti e rami. La fusione sul ramo condiviso richiede l'autorizzazione esplicita del titolare del vault ricevente.

---

## 5. Le sei primitive del contratto v1.3

Il servizio attuale espone anche operazioni per corpus, metadati, scope e federazione. Per le chiamate disponibili si vedano la [guida operativa](uso-arco-graphd.md) e il [dispatcher del servizio](../crates/arco-graphd/src/service.rs).

1. **`vault_mount` / `vault_status`:** monta, crea o smonta Vault configurando `PersistMode` (`SyncAll`, `SyncData`, `Buffer`), `RetentionPolicy` (`FullHistory` in Fase 0) e permessi di default, restituendo anche metriche fisiche di occupazione disco.
2. **`graph_put_batch`:** commit atomico serializzato dal `VaultWriteCoordinator` di nodi (con blob originale lossless + vista normalizzata separata), archi e indici alla nuova `RevSeq`.
3. **`branch_control`.** `fork` registra `fork_rev`, `premise`, `branch_ring` e `required_scopes`. `merge` applica la parità ACL rispetto a `graph_put_batch` e i controlli di conflitto a tre vie. `discard` conserva `outcome_note`. `pin_rev` protegge la revisione dal pruning. Espone anche `list` e `diff`.
4. **`graph_traverse` con `get_raw_blob`.** Navigazione multi-hop su un singolo `fjall::Snapshot` alla revisione corrente o a una revisione storica ammessa dalla politica di ritenzione. Applica `VisibleMask(C, B, r)` a ogni passo e consente il recupero *byte-for-byte* degli originali autorizzati.
5. **`graph_pattern_intersect`.** Interrogazione booleana su predicati, stati epistemici, orizzonti, vista testuale normalizzata e `MotifHash` sotto `VisibleMask(C, B, r)`. L'indice per predicato contiene le sorgenti con almeno un arco in uscita. Applica i delta di ogni ramo alla revisione della sua base e li pubblica insieme alle posting list. Quando tutti i nodi risultano visibili e `predicate_index_v1_head` è allineato a `head_rev`, la query usa le bitmap dell'indice. Con visibilità parziale o indice assente o disallineato, verifica la visibilità delle destinazioni sulle posting list. I vault preesistenti senza indice restano interrogabili tramite questo percorso.
6. **`graph_orthogonal_guard`:** restituisce i tentativi precedenti correlati e interamente autorizzati per `branch_ring` e `required_scopes`.

---

## 6. Roadmap e criteri di verifica del piano v1.3

### Fase 0 — Prove Bloccanti di Correttezza (0A) + Benchmark Riproducibile (0B)

La Fase 0 opera esclusivamente con **`RetentionPolicy::FullHistory`**. Entrambi gli stadi vivono in `arco-bench` sopra il medesimo nucleo `arco-core`. **Lo Stadio 0B può essere avviato solo dopo il superamento integrale di tutte e 5 le prove dello Stadio 0A sullo stesso identico motore.**

#### Stadio 0A — Le 5 Prove Bloccanti di Correttezza

1. **`proof_01_fork_history_compaction_and_merge`:**
   * **Isolamento post-riavvio:** fork di $B$ da `main @ fork_rev`, avanzamento di entrambi, riapertura da disco $\rightarrow$ $B$ vede solo `main @ fork_rev` + $\Delta_B$.
   * **Sopravvivenza storico ai checkpoint e rimozioni ereditate:** aggiunta archi a `r10`, rimozione (inclusi archi ereditati dal padre) a `r20`, checkpoint a `r25`, riapertura $\rightarrow$ query a `r15` restituisce lo stato esatto di `r15` e a `r25` le rimozioni ereditate restano soppresse.
   * **Merge riuscito atomico:** un ramo figlio compatibile introduce un nodo nuovo, un arco incidente e un pattern `MotifHash`, quindi esegue `merge` su `main` $\rightarrow$ verifica trasferimento atomico di nodo, arco diretto/inverso, maschera ACL e indice `MotifHash` su `main`.
   * **Conflitto strutturale Nodo-Arco:** $B$ elimina il nodo $u$ mentre `main` aggiunge un arco incidente $(v, p, u)$ $\rightarrow$ `Err(MergeConflict)` e `main` intatto.
   * **Conflitto ACL/Scope nel Merge:** un figlio autorizzato a `[1, 2]` introduce un nodo nello `Scope 2`, mentre il padre ammette solo `[1]` e ha modificato soltanto dati estranei (o non è avanzato) $\rightarrow$ `merge` fallisce con `Err(MergeConflict::AclBranchViolation)` lasciando il padre intatto.

2. **`proof_02_acl_and_scope_strict_non_interference`:**
   * Verifica l'identità *byte-for-byte* delle risposte di `traverse`, `pattern_intersect` (`MotifHash`) e `orthogonal_guard` per un lettore `C = (Operational, [1])` prima e dopo l'inserimento di dati/rami `Ring > 1` o `Scope 2` attaccati a radici visibili, inclusa la verifica degli archi testimoni attivi alla revisione $r$ e il rifiuto `Err(AclBranchViolation)` su riferimenti cross-scope non dichiarati.
   * Includi un ramo scartato con un esito `DeadEnd` che richiede `[1, 2]` e verifica che la Guardia lo escluda per il lettore autorizzato al solo scope 1.
   * In un caso distinto, verifica che il lettore autorizzato trovi il motivo alla revisione iniziale e che il motivo scompaia alla revisione successiva dopo la rimozione di un arco testimone o la modifica del `kind` o dello stato epistemico di un nodo testimone.

3. **`proof_03_concurrent_writers_hot_posting_and_snapshot_consistency`:**
   * Lancia **8 task scrittori concorrenti che insistono ripetutamente sulle medesime Posting List** `(BranchId, PredId, SrcUid)` attraverso il `VaultWriteCoordinator`, insieme a **16 task lettori continui**.
   * Verifica che **tutti gli aggiornamenti confermati siano presenti e visibili al 100%** (zero *lost update*), che `ks_post_fwd` e `ks_post_rev` siano perfettamente simmetrici, e che nessun lettore osservi mai disallineamenti di revisione tra dati primari e indici `ks_acl_motifs`.

4. **`proof_04_unclean_crash_durability`:**
   * Esegue separatamente la prova con `PersistMode::SyncAll` e `PersistMode::SyncData`. Dopo i commit confermati fino a $R_{\text{ack}}$, termina il processo figlio con `SIGKILL` o `TerminateProcess` mentre è in corso una scrittura non confermata. Il padre riapre il vault e verifica l'integrità delle revisioni confermate, la coerenza di head, contatori, nodi, originali e indici e la simmetria delle posting list dirette e inverse.

5. **`proof_05_lossless_originals_and_lz4_compression`:**
   * Inserisce un set misto di originali: documenti altamente comprimibili (JSON indentati, Markdown con UTF-8 BOM + fine riga misti `CRLF`/`LF` + spaziature intenzionali, CSV, TXT) e payload già compressi o ad alta entropia (archivi ZIP/PNG/buffer pseudo-casuali).
   * Verifica che `RawBlobId` coincida con `BLAKE3(raw_bytes)` pre-compressione e che la vista normalizzata in `ks_norm_text` permetta la ricerca canonica senza toccare l'originale.
   * Dopo aver scritto su disco i blocchi di `ks_blobs` con la policy LZ4 configurata, chiude il vault, lo riapre e verifica il **recupero esatto byte per byte** di ogni documento in entrambi i gruppi.

#### Stadio 0B — Protocollo di Benchmark sul Motore Verificato

Avviato **esclusivamente dopo il superamento delle 5 prove 0A** sullo stesso identico codice (`FullHistory` attiva):

* **Dataset sintetico e documenti rappresentativi.** Usa $10^6$ nodi e $5 \cdot 10^6$ archi power-law ($\alpha \approx 2.1$), hub fino a $10^4$ archi, 20 rami fino a 3 livelli di fork, checkpoint attivi, 4 anelli ACL e 10 compartimenti. In `ks_blobs` includi JSON, Markdown, TXT, CSV e binari già compressi di varie taglie da $1\text{ KB}$ a $256\text{ KB}$.
* **Condizioni e Misure Obbligatorie nel Report:**
  * Riporta hardware (CPU, RAM, OS, modello NVMe), versioni esatte di `rustc` e `fjall` e risultati per `Buffer`, `SyncData` e `SyncAll` con 8 lettori e 2 scrittori. Misura il primo accesso dopo la riapertura del vault e l'accesso dopo il riscaldamento della cache. Dichiara lo stato della cache del sistema operativo.
  * **Occupazione e costo della compressione.** Confronta due vault di benchmark con lo stesso dataset e la stessa configurazione, variando solo la policy dei blocchi dati di `ks_blobs` tra LZ4 e compressione disabilitata. A parità di flush e compattazione, riporta byte logici originali, spazio fisico effettivo del vault e latenze di scrittura e lettura. Esegui e riporta il confronto separatamente per documenti comprimibili e file già compressi o ad alta entropia, così da quantificare anche eventuali aumenti di ingombro.
  * Verifica la compilazione con `cargo clippy --all-targets -- -D warnings` e il rispetto di `#![forbid(unsafe_code)]`. I target prestazionali si riferiscono al profilo con cache calda, `PersistMode::Buffer` e 8 lettori più 2 scrittori.
  * **Latenze (`p50`, `p95`, `p99`):**
    1. Scrittura batch di nodi + documenti rappresentativi e **recupero byte per byte degli originali** da `ks_blobs` (*Cold* e *Warm Cache*).
    2. Batch commit da $10.000$ archi (target di riferimento Warm/`Buffer`: `p95` $< 25\text{ ms}$; riportare anche `SyncData` e `SyncAll`).
    3. Attraversamento a 4 salti su ramo derivato sotto `VisibleMask` (target di riferimento Warm: `p95` $< 2\text{ ms}$; riportare anche *Cold*).
    4. `fork`, `merge` e `discard` persistenti (target `fork`/`discard`: `p95` $< 1\text{ ms}$).
    5. Intersezione booleana di 3 predicati + `VisibleMask` su $10^6$ nodi (target: `p95` $< 1.5\text{ ms}$).
    6. RAM residente (`RSS`) a riposo a Vault aperto (target: $< 150\text{ MB}$).

### Fasi Successive (Sbloccate solo dopo Gate 0)

* **Fase 1 (`arco-core` + `arco-proto`).** Implementa `RetentionPolicy::Windowed` secondo la sezione 4.2, verifica sequenze di fork, checkpoint, merge e modifiche ACL con `proptest` e misura il rapporto segnale/rumore di `MotifHash` su tre casi studio multi-dominio.
* **Fase 2 (`arco-graphd`):** Multi-Vault Manager, Server MCP (`stdio` + HTTP JSON-RPC) autenticato su `ReadContext` e CLI operativa.
* **Fase 3 (`arco-index`):** Full-Text e vettori quantizzati sotto `VisibleMask`, watcher Markdown bidirezionale lossless e bundle `.arcopack` con `ScopeMappingPolicy`.

---

## 7. Mandato iniziale archiviato (v1.3)

Il mandato seguente documenta la baseline storica di Fase 0. Per il numero di crate, i keyspace e le dipendenze in R03 valgono le sezioni 2 e 3.

> Leggi integralmente `docs/specifica_tecnica_arco_graph.md` (v1.3). Stiamo costruendo `arco-graph` rispettando tutte le invarianti della Sezione 1 (100% Pure Rust, MSRV 1.90+, zero C/C++, `#![forbid(unsafe_code)]`, agnosticismo totale di dominio, `VaultWriteCoordinator` unico per Vault con commit atomico cross-keyspace e letture su `fjall::Snapshot`, conservazione lossless degli originali con LZ4 e non-interferenza bidimensionale su `AccessRing` e `ScopeId`).
>
> Esegui esclusivamente la **Fase 0** (con `RetentionPolicy::FullHistory`) nell'ordine bloccante **Stadio 0A** $\rightarrow$ **Stadio 0B**:
>
> 1. Inizializza il Cargo Workspace (`rust-version = "1.90"`) con `arco-proto`, `arco-core` e `arco-bench` usando `fjall` ($\ge 3.1$ con compressione nativa LZ4), `roaring`, `rkyv`, `blake3` e `byteorder`.
>
> 2. Implementa i 12 keyspace, il `VaultWriteCoordinator` che serializza validazione + allocazione `RevSeq`/`Uid` + write-batch atomico, la separazione tra originali lossless in `ks_blobs` (hash `BLAKE3` pre-compressione) e vista normalizzata in `ks_norm_text`, i checkpoint cumulativi non distruttivi e il merge con parità ACL rispetto a `graph_put_batch`.
>
> 3. Implementa ed esegui tutte e **5 le Prove Bloccanti dello Stadio 0A** (`proof_01` incluso merge riuscito + conflitto Nodo-Arco + conflitto ACL di merge, `proof_02` non-interferenza, `proof_03` scrittori concorrenti sulle stesse Posting List + coerenza snapshot, `proof_04` crash durability `SIGKILL`/`TerminateProcess`, `proof_05` recupero byte per byte dopo riapertura su file comprimibili e già compressi). Fermati e correggi finché tutte e 5 non sono verdi al 100%.
>
> 4. Solo dopo il superamento integrale di `0A`, esegui sullo stesso motore il benchmark dello **Stadio 0B** come descritto nella sezione 6. Includi il confronto a parità di dati tra LZ4 e compressione disabilitata per `ks_blobs`, con spazio fisico e latenze distinti per documenti comprimibili e file già compressi. Riporta anche l'esito di `cargo test --release` e `cargo clippy --all-targets -- -D warnings`. Fermati al termine della Fase 0 per la revisione.
