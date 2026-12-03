# Specifica Integrativa e Analisi Comparata: `arco-semantic` — Parte 2

**Versione:** 1.0 — Consolidamento dei Meccanismi Avanzati, Deduplicazione Idempotente degli Eventi, Estrazione Algoritmica dai Concorrenti e Protocollo di Validazione Empirica

**Documento Padre:** Estensione diretta di `ARCO-SEMANTIC-ARCHITECTURE.md` (v1.0) e allineata alle invarianti di `SPEC.md` (v1.3)

**Scopo del Documento:** Cristallizzare senza alcuna perdita di dettaglio tutte le logiche architetturali, matematiche e operative emerse nella seconda fase di analisi, fornendo un contratto completo e verificabile prima dello sviluppo nel motore Rust.

---

## 1. Principio Metodologico: Confine tra Modello Formale e Validazione Empirica

Tutte le soglie parametriche introdotte nell'architettura semantica — come la soglia di creazione arco ($\tau_{\text{edge}} \approx 0.86\text{--}0.88$), il margine relativo dei nodi ponte ($\epsilon_{\text{bridge}} \approx 0.05$), la soglia di collasso dei cloni ($\tau_{\text{clone}} \approx 0.97$), il fattore di potatura ($\alpha$) e le euristiche su negazioni e versioni — devono essere trattate come **ipotesi di lavoro da tarare empiricamente**, mai come costanti cablate alla cieca nel codice Rust.

Per evitare di irrigidire il motore su assunzioni teoriche non verificate sui dati reali aziendali, lo sviluppo segue una sequenza bloccante a due tempi:

1. **Banco di Prova Isolato (*Dirty Corpus Testbench*):** validazione fuori dal motore su un campione reale e non ripulito (vedi Sezione 6) per misurare la qualità effettiva dei cluster, dei ponti e dei filtri.
2. **Innestamento in `arco-index` / `arco-semantic`:** codifica definitiva in Rust solo dei meccanismi e dei range parametrici promossi dal banco di prova.

---

## 2. Gestione Completa della Crescita su Scala ($2 \cdot 10^6$ Mail): Mitosi, Collasso Cloni e Filtro Idempotente alla Porta

Raffinando il **Punto Critico 4** del documento precedente, l'esplosione numerica di un sotto-gruppo (`SubCentroid`) su grandi volumi non ha una sola natura ma **due cause opposte**, che richiedono trattamenti radicalmente diversi, preceduti da uno sbarramento pre-ingestione.

### 2.1 Caso A — Esplosione ad Alta Varianza (Sottotemi Eterogenei $\rightarrow$ Split Locale Statistico)

Quando un `SubCentroid` supera la capienza target $M_{\max}$ (es. $1.500\text{--}4.096$ nodi attivi) e i vettori al suo interno presentano dispersione reale (alta varianza, perché il gruppo abbraccia sottotemi distinti cresciuti nel tempo):

* **Nessun ricalcolo globale:** interviene un job asincrono del *Cold Path* confinato **ai soli membri di quel `SubCentroid`**.
* **Scelta adattiva del numero di figli tramite GMM + BIC (derivato da RAPTOR):** invece di dividere rigidamente sempre in $2$ parti, il worker esegue un clustering locale basato su *Gaussian Mixture Models* (GMM) valutando il **Bayesian Information Criterion (BIC)** per $k \in \{2, \dots, K_{\max}\}$ (con $K_{\max} = 6$):
  $$\text{BIC}(k) = k \ln(n) - 2 \ln(\hat{L}_k)$$
  scegliendo il numero ottimo $k^*$ che minimizza $\text{BIC}(k)$ in base alla reale geometria dei dati, **senza generare riassunti testuali tramite LLM** (ogni nuovo sotto-gruppo è rappresentato dal proprio vettore centroide più il puntatore al nodo reale più vicino, o *Medoide*).
* **Conservazione del padre come "Cartello Stradale":** il vecchio `SubCentroid` non viene eliminato né ricalcolato globalmente; resta fermo come nodo intermedio di instradamento verso i $k^*$ nuovi figli. In lettura ciò comporta soltanto un salto aggiuntivo su `RoaringTreemap` (pochi microsecondi).

### 2.2 Caso B — Esplosione a Varianza Zero (Messaggi Fotocopia $\rightarrow$ Collasso su Nodo Canonico)

Se $40.000$ mail contengono lo stesso errore automatico o la medesima richiesta standard (*"Non riesco a resettare la password"*), dividere il `SubCentroid` fallirebbe perché tutti i vettori cadono nello stesso identico punto dello spazio (varianza $\approx 0$).

* **Regola di Collasso Semantico ($\tau_{\text{clone}} \ge 0.97$):** quando un blocco valido entra in un `SubCentroid` e presenta una similarità $\ge \tau_{\text{clone}}$ (e polarità/versione concordi) con un nodo concetto canonico $C$ già presente:
  * **non** viene inserito come nuovo nodo semantico nel grafo di prossimità del cluster (evitando di saturare $M_{\max}$ e il grado massimo $R$ degli archi);
  * viene registrato unicamente come occorrenza dell'archetipo esistente (`INSTANCE_OF` $\rightarrow C$).

### 2.3 Filtro Pre-Ingestione "Alla Porta" per Eventi Ripetitivi / Insignificanti

Per il rumore ripetitivo riconoscibile già a monte — notifiche automatiche di sistema, log di cron, ricevute di ritorno, risposte automatiche *"Fuori ufficio"*, o template identici ripetuti migliaia di volte — **il documento non deve nemmeno entrare in `ks_blobs` né in `ks_nodes`, e non deve attivare il motore di embedding**.

Il filtro alla porta applica tre regole rigorose per non perdere mai valore informativo né gonfiare i dati durante le risincronizzazioni:

#### 1. Impronta Univoca dell'Evento (`EventUid`) e Idempotenza alle Risincronizzazioni

Se la casella di posta viene riscaricata via IMAP o un archivio storico viene re-importato più volte, un semplice contatore incrementale (`count += 1`) produrrebbe falsi positivi catastrofici.

* **Calcolo di `EventUid: [u8; 16]` ($128\text{ bit}$):** per ogni messaggio in ingresso si calcola l'hash `BLAKE3` troncato a $16\text{ byte}$ su una chiave deterministica dell'evento:
  $$\text{EventUid} = \text{BLAKE3}_{128}(\text{NormalizedMessageId}) \quad \text{oppure} \quad \text{BLAKE3}_{128}(\text{Sender} \parallel \text{ExactTimestampMs} \parallel \text{Subject} \parallel \text{BodyHash})$$
  (usando la seconda formula solo quando l'header RFC `Message-ID` è assente o malformato).
* **Registro di Deduplicazione Rapida (`ks_seen_events`):**
  * **Chiave:** `EventUid [16B]`.
  * **Valore:** `SeenEventMeta` (`first_seen_rev: RevSeq`, `disposition: u8` = `Indexed | CollapsedSystem | CollapsedActor | IgnoredNoise`).
  * **Impatto fisico e prestazionale:** su $2 \cdot 10^6$ mail l'intero keyspace occupa $\approx 32\text{--}48\text{ MB}$ su disco; grazie ai **Bloom Filter in RAM di `fjall`**, verificare se una mail è già stata elaborata richiede **pochi nanosecondi** senza letture disco per i nuovi arrivi e blocca istantaneamente qualsiasi rilettura in caso di riscaricamento della posta.

#### 2. Distinzione tra Evento di Sistema ed Evento Cliente (`ActorId`)

Quando un messaggio intercettato dal filtro appartiene a una casistica ripetitiva nota (associata a un nodo canonico `CanonicalUid`), il sistema distingue l'origine:

* **Origine Macchina / Sistema** (es. alert cron, demoni di backup, auto-responder): il testo grezzo viene scartato; si registra solo l'occorrenza temporale sul nodo canonico (`ActorId = None`).
* **Origine Umana / Cliente** (es. cliente reale che invia una richiesta fotocopia a bassissimo contenuto informativo nuovo): il testo ripetitivo e il calcolo dell'embedding vengono risparmiati, ma all'occorrenza viene allegato l'**identificativo del mittente/cliente (`ActorId: Option<Uid>`)**. In questo modo il grafo resta leggerissimo, ma resta sempre possibile sapere *quali* clienti hanno riscontrato quel problema e *quante volte*.

#### 3. Registro Idempotente delle Occorrenze e Rilevamento Picchi Temporali (`ks_event_occurrences`)

Invece di sovrascrivere un intero soggetto a *lost update* o non idempotente, le occorrenze compatte vengono scritte con chiave composta naturalmente idempotente:

* **Chiave (`BE`):** `CanonicalUid [8B] + EventTimestampMs [8B] + EventUid [16B]` ($32\text{ byte}$ totali).
* **Valore:** `ActorId [8B]` (`0` se evento di sistema).

**Vantaggi diretti di questo layout:**
1. **Idempotenza matematica:** se la stessa mail viene riprocessata $1.000$ volte, la tupla `(CanonicalUid, EventTimestampMs, EventUid)` coincide al bit, sovrascrivendo se stessa senza mai alterare i conteggi.
2. **Rilevamento istantaneo dei picchi (*Spike Detection*):** poiché `EventTimestampMs` è in Big-Endian subito dopo `CanonicalUid`, un singolo *range scan* sequenziale in `fjall` su `(CanonicalUid, t_start .. t_end)` permette di distinguere in frazioni di millisecondo se $5.000$ errori identici si sono distribuiti in un anno oppure sono esplosi in $10\text{ minuti}$ subito dopo un rilascio software, mantenendo in `NodeEnvelope` / cache un istogramma aggregato per bucket orari/giornalieri.

---

## 3. Blindatura Unidirezionale dei Centroidi per Permessi e Compartimenti (Raffinamento Punto Critico 5)

Per garantire che la struttura geometrica dei centroidi rispetti al 100% l'invariante di **Non-Interferenza Stretta Bidimensionale** di `SPEC.md` (v1.3):

1. **Separazione fisica alla radice tra `Scope`:** l'emisfero tecnico (`Scope: Technical`) e quello emotivo/amministrativo (`Scope: Relational`), così come eventuali compartimenti progettuali isolati, possiedono **foreste di centroidi completamente disgiunte**. Nessun vettore di uno scope entra mai nel calcolo del punto medio di un altro scope.
2. **Calcolo Unidirezionale per Anello (`AccessRing`):**
   * Un centroide di livello `Operational` (`Ring 1`) aggiorna le proprie coordinate (e decide eventuali split GMM+BIC) considerando **esclusivamente** nodi con `access_ring <= Ring 1`.
   * Quando vengono inseriti documenti riservati (`Coordination = Ring 2` o `Secret = Ring 3`), essi possono **leggere** la posizione dei centroidi `Ring 1` per agganciarsi passivamente agli argomenti esistenti (`IN_CLUSTER`), ma il loro peso nel ricalcolo del baricentro `Ring 1` è forzato a **$0$**.
3. **Nascita di "Centroidi Ombra" Riservati (*Shadow Centroids*):**
   * Se un insieme di documenti `Secret` (`Ring 3`) non trova alcun centroide esistente entro la soglia di dominio $\tau_{\text{domain}}$ (perché tratta un tema totalmente inedito e segreto, es. un'acquisizione o un nuovo prodotto non annunciato), oppure accumula oltre $M_{\max}$ nodi `Secret` attorno a una nicchia specifica, il motore genera un **`SubCentroid` marcato `AccessRing::Secret`**.
   * Essendo soggetto a `VisibleMask`, tale centroide ombra è totalmente inesistente per qualsiasi query eseguita da contesti con `max_ring < Secret`.

---

## 4. Analisi Chirurgica dei 5 Concorrenti: Meccanismi Estratti e Adattamento ad `arco-graph`

Lo studio approfondito delle cinque architetture di riferimento (2024–2026) ha evidenziato sia perché nessuna di esse può essere adottata "così com'è" (uso di LLM nel loop di query, ricalcoli globali in Python, assenza di MVCC/ACL), sia **5 algoritmi specifici** che perfezionano `arco-semantic`.

### 4.1 Da `DAG-RAG` $\rightarrow$ Gerarchia a DAG Multi-Padre (Contro la Cecità al Primo Bivio)

* **Limite degli alberi puri:** in una gerarchia ad albero stretto (1 solo padre per nodo), se un sotto-gruppo interdisciplinare come *Fatturazione API* viene agganciato solo al macro-gruppo *Amministrazione*, una ricerca tecnica che parte dal macro-gruppo *Sviluppo Backend* sbaglia bivio al primo livello e perde l'intero ramo sottostante.
* **Meccanismo integrato in `arco-semantic`:** la gerarchia dei centroidi non è un albero ma un **DAG aciclico diretto**, dove ogni `SubCentroid` può avere da $1$ fino a $P_{\max} = 2$ padri `MacroCentroid` (quando lo scarto di distanza tra i due macro-domini è $\le \epsilon_{\text{dag}}$). Durante il routing *coarse-to-fine*, i punteggi dei percorsi convergenti sullo stesso `SubCentroid` vengono cumulati, azzerando i falsi negativi da classificazione rigida senza duplicare i nodi foglia.

### 4.2 Da `HippoRAG 2` $\rightarrow$ Penalità di Popolarità (*Inverse Hubness Weighting*) in Nanosecondi

* **Perché scartiamo il motore di HippoRAG 2:** invoca un LLM pesante in fase di lettura e calcola *Personalized PageRank* su matrici dense in Python (latenze nell'ordine dei secondi).
* **Il tesoro nascosto nel loro algoritmo:** senza normalizzazione sul grado del nodo, concetti onnipresenti in $2 \cdot 10^6$ mail (es. *"Cliente"*, *"Errore"*, *"Sistema"*, *"Fattura"*) diventano super-hub che assorbono quasi tutto il peso dell'attraversamento, nascondendo il nodo specifico del bug. HippoRAG 2 risolve questo difetto smorzando ogni nodo intermedio in proporzione inversa alla sua frequenza documentale.
* **Adattamento a costo zero in `arco-graph`:** in `arco-core`, la cardinalità degli archi entranti di qualunque nodo $v$ è già memorizzata nella `RoaringTreemap` di `ks_post_rev` ed è leggibile in **nanosecondi** tramite `bitmap.len()`. Durante il ranking dell'espansione semantica da $u$ a $v$, il peso effettivo dell'arco viene modulato con una penalità logaritmica di popolarità:
  $$W_{\text{eff}}(u \rightarrow v) = \frac{1 - d(u, v)}{1 + \beta \ln\bigl(1 + \deg_{\text{in}}(v)\bigr)}$$
  dove $d(u,v)$ è `EdgeMeta.weight_cost`, $\deg_{\text{in}}(v)$ è il grado entrante (visibile o locale al ramo) e $\beta > 0$ è il coefficiente di smorzamento (da tarare nel testbench, tipicamente $\beta \in [0.15, 0.35]$). I super-nodi generici perdono automaticamente dominanza a favore dei concetti chirurgici.

### 4.3 Da `RAPTOR` $\rightarrow$ Criterio Statistico BIC senza Riassunti LLM

* **Cosa scartiamo:** la riduzione dimensionale globale UMAP (che richiede di ricalcolare l'intero spazio a ogni aggiunta massiva) e la sintesi astrattiva tramite LLM ad ogni nodo interno (costosissima e prona ad allucinazioni).
* **Cosa adottiamo:** la selezione automatica della cardinalità di split $k^*$ mediante **GMM + BIC** confinata localmente al singolo `SubCentroid` saturo (formalizzata nella Sezione 2.1).

### 4.4 Da `HiRAG` $\rightarrow$ Strato Esplicito di Ponte (`SEMANTIC_BRIDGE`) a Zero Token

* **Perché scartiamo il motore di HiRAG:** i benchmark indipendenti mostrano costi di indicizzazione proibitivi (milioni di token LLM per estrarre comunità e ponti) e latenze medie di query intorno a $\sim 850\text{ ms}$.
* **Cosa conferma e rafforza per noi:** valida sperimentalmente che tra i cluster locali e i macro-temi esiste un "vuoto strutturale" colmabile solo tramite **collegamenti ponte espliciti**. La regola geometrica di `arco-semantic` ($\frac{d_i - d_1}{d_1} \le \epsilon_{\text{bridge}} \implies \text{arco } \texttt{SEMANTIC\_BRIDGE}$) cattura gli stessi ponti inter-progetto in millisecondi e a costo zero chiamate LLM.

### 4.5 Da `DiskANN / Vamana` e `FreshDiskANN` $\rightarrow$ Scorciatoie a Lungo Raggio ($< 3$ Salti) e Consolidamento Differito degli Archi Inversi

Dall'ingegneria di Microsoft Research per grafi su SSD estraiamo due meccanismi essenziali per non degradare le prestazioni di `fjall` sotto carico continuo:

#### 1. Potatura Moltiplicativa $\alpha$-RNG ($\alpha \ge 1.2$) per garantite $< 3$ Salti
Se ogni nodo conservasse solo i suoi $R$ vicini più prossimi in assoluto, si formerebbero catene locali densissime ma prive di "autostrade", richiedendo $8\text{--}12$ salti per attraversare un cluster. Applicando la condizione moltiplicativa di Vamana durante la selezione dei vicini candidati ordinati per distanza crescente:
$$\text{Scarta il candidato } w \text{ per il nodo } u \quad \text{se } \exists v \text{ già selezionato tale che } \quad \alpha \cdot d(v, w) \le d(u, w)$$
con $\alpha \in [1.2, 2.0]$ e grado massimo $R \le 24$, il grafo scarta i triangoli ridondanti e preserva automaticamente **archi scorciatoia a medio/lungo raggio**, abbattendo il cammino di ricerca interno al cluster a **$\le 3$ salti**.

#### 2. Buffer di Consolidamento degli Archi Semantici Inversi (*ispirato a FreshDiskANN*, reso sicuro per MVCC/Crash)
* **Il collo di bottiglia fisico su SSD:** quando un nuovo nodo semantico $u$ crea $16$ archi verso nodi esistenti $v_1, \dots, v_{16}$ sparsi nel cluster, scrivere immediatamente $16$ patch separate sulle Posting List di `v_1 .. v_16` ad ogni singola mail moltiplica la *write amplification* su LSM-tree.
* **Adattamento conforme alle invarianti di `SPEC.md` v1.3:**
  * Nel **Hot Path** transazionale (`graph_put_batch`), il documento originale e i metadati certi vengono committati subito in modo durevole dal `VaultWriteCoordinator`.
  * Nel **Cold Path** asincrono di indicizzazione semantica, il worker non committa gli archi `Inferred` uno per documento, ma accumula in un buffer di micro-batch in memoria (`SemanticStagingBuffer`, es. finestra di $100\text{--}500\text{ ms}$ o $256$ nuovi blocchi) tutti i nuovi archi diretti e inversi destinati agli stessi `SubCentroid` e agli stessi vicini $v_j$, fondendo in RAM le modifiche alle medesime `RoaringTreemap` e inviando al `VaultWriteCoordinator` **un unico `graph_put_batch` consolidato**.
  * **Garanzia di Coerenza e Crash-Safety:** poiché il `SemanticStagingBuffer` scarica attraverso il normale `VaultWriteCoordinator` in un unico batch atomico cross-keyspace (`ks_post_fwd` + `ks_post_rev` + `ks_acl_motifs`), i lettori su `fjall::Snapshot` vedono **sempre** archi diretti e inversi perfettamente simmetrici (nessuno stato incoerente in RAM esposto alle query) e in caso di crash improvviso (`SIGKILL`) il worker riprende semplicemente dall'ultimo `RevSeq` indicizzato senza perdere né corrompere nulla.

---

## 5. Impatto Complessivo sullo Schema Fisico (Fase 3 sopra `SPEC.md` v1.3)

Riepilogo completo di tutte le strutture aggiuntive richieste da Parte 1 + Parte 2 rispetto ai 12 keyspace base di `arco-core`:

| Componente | Tipo di Modifica | Dettaglio Tecnico | Fase Target |
| ----- | ----- | ----- | ----- |
| **`EdgeMeta`** | 2 campi scalari aggiuntivi ($+5\text{ B}$) | `pub model_id: u32` (`0` = deterministico, $>0$ = ID modello embedding) + `pub polarity: i8` (`+1` concorde, `-1` contraddittorio, `0` neutro/variante). | **Subito (in `arco-core`)** |
| **`ks_vectors`** | Keyspace opzionale #13 (LZ4/None) | `Uid [8B] + ModelId [4B]` $\rightarrow$ vettore quantizzato (`INT8` / `Binary`) per centroidi e nodi attivi. Letto **solo** dal *Cold Path* in scrittura/split/audit, mai nel *Hot Path* di query. | **Fase 3 (`arco-index`)** |
| **`ks_seen_events`** | Keyspace opzionale #14 (Bloom ON) | `EventUid [16B]` $\rightarrow$ `SeenEventMeta` per deduplicazione idempotente istantanea alla porta su re-import/IMAP sync. | **Fase 3 (`arco-index`)** |
| **`ks_event_occurrences`** | Keyspace opzionale #15 (LZ4) | `CanonicalUid [8B] + EventTimestampMs [8B] + EventUid [16B]` $\rightarrow$ `ActorId [8B]` per conteggio idempotente, tracciamento clienti su cloni e *spike detection* temporale. | **Fase 3 (`arco-index`)** |

*Nota architetturale fondamentale:* le Fasi 0, 1 e 2 di `SPEC.md` (v1.3) restano **invariate** (salvo la predisposizione raccomandata dei 5 byte in `EdgeMeta`), garantendo che la verifica del motore transazionale base proceda senza ritardi né complessità aggiuntiva.

---

## 6. Protocollo del Banco di Prova Pratico (*Pre-Implementation Dirty Testbench*)

Prima di scrivere il modulo `arco-semantic` in Rust, tutte le logiche delle Parti 1 e 2 verranno messe sotto stress su uno script di laboratorio isolato (che produce report ispezionabili in JSON/Markdown/CSV) alimentato da un **campione grezzo reale non ripulito**:

### 6.1 Composizione del Campione Reale da Raccogliere

1. **$200\text{--}500$ Email Reali Grezze** (qualsiasi formato: `.eml`, `.mbox`, `.json`, `.csv`), scelte senza pulizia manuale in modo da includere:
   * catene lunghe `Re:` / `Fwd:`, firme aziendali, disclaimer legali, refusi;
   * mail puramente amministrative o notifiche automatiche / messaggi fotocopia (per testare filtro alla porta, `EventUid` e collasso cloni);
   * almeno $4\text{--}5$ thread critici in cui un cliente esprime forte lamentela/rabbia e nel testo è annidato un bug tecnico reale (per testare la separazione tra `Scope: Technical` e `Scope: Relational` sul medesimo `Episode`).
2. **$2\text{--}3$ Documenti di Analisi Reali** (`.md` o `.txt`) appartenenti a progetti diversi ma con almeno un punto concettuale di contatto (es. permessi, fatturazione, code o sincronizzazione), incluse eventuali scelte divergenti nel tempo.
3. **$5\text{--}10$ Pagine / File di Manualistica Tecnica in Inglese** relativi alle tecnologie usate nei progetti, contenenti riferimenti espliciti a versioni o configurazioni specifiche.

### 6.2 Le 6 Verifiche Oggettive del Banco di Prova

1. **Precisione dello Splitter a 3 Fasce:** verificare a occhio che firme/saluti finiscano in `Noise`, lo sfogo emotivo in `Relational` e le 3 righe del bug in `Technical` senza annacquare il vettore tecnico.
2. **Efficacia del Filtro Idempotente e Collasso Cloni:** verificare che rilanciando due volte l'importazione delle stesse mail il conteggio resti identico al singolo evento (`EventUid`) e che le mail fotocopia collassino sul nodo canonico conservando `Timestamp` + `ActorId`.
3. **Qualità Cross-Lingua IT $\leftrightarrow$ EN e Assenza di Effetto "Hairball":** misurare quanti archi vengono creati per nodo con la potatura $\alpha$-RNG e verificare che i problemi descritti in italiano nelle mail/analisi si colleghino ai paragrafi pertinenti dei manuali inglesi scartando i temi estranei.
4. **Precisione dei Nodi Ponte (`SEMANTIC_BRIDGE`):** verificare che i punti di contatto reali tra i $2\text{--}3$ documenti di analisi emergano come ponti senza falsi collegamenti generalisti, grazie anche alla penalità di popolarità ($\beta$) di HippoRAG 2.
5. **Tenuta su Negazioni e Versioni:** inserire nel campione almeno 3 coppie di direttive opposte (*"abilitare X"* vs *"disabilitare X"*) e versioni diverse per misurare se il filtro polarità/ancore distingue correttamente `SYNONYM`, `VARIANT` e `CONTRADICTS`.
6. **Simulazione *Drift Audit* tra 2 Modelli di Embedding:** far girare lo stesso campione con due modelli locali diversi (es. un modello leggero veloce vs un modello multilingua più capiente) per misurare l'indice di Jaccard $J(S)$ sui sotto-gruppi e verificare dove scatta la rigenerazione selettiva.