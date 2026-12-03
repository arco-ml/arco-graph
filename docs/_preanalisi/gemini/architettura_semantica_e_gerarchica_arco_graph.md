# Architettura Semantica e Gerarchica: `arco-semantic` (Estensione `arco-graph`)

**Versione:** 1.0 — Specifica di Analisi e Progettazione per Indicizzazione Semantica a Scrittura, Centroidi Gerarchici e Doppio Emisfero  
**Allineamento:** Compatibile al 100% con le invarianti di `SPEC.md` v1.3 (`VaultWriteCoordinator`, `ks_blobs` lossless LZ4, `RoaringTreemap`, Branching Copy-on-Write e Non-Interferenza bidimensionale `AccessRing` + `ScopeId`)  
**Obiettivo prestazionale:** Costruzione pesante confinata nel *Cold Path* asincrono; interrogazione a runtime **$< 1\text{ ms}$** senza chiamate LLM né scansioni vettoriali globali.

---

## 1. Il Problema da Risolvere e il Cambio di Paradigma

Su volumi reali — come **2 milioni di email clienti**, **manuali tecnici di programmazione** (in inglese) e **analisi/dialoghi di decine di progetti** (in italiano) — i due approcci tradizionali falliscono:

1. **Fallimento degli archi solo Full-Text (`ks_norm_text`):** legano le parole esatte e non i concetti. Una mail cliente che parla di *"fattura scaduta bloccata"* non si collegherà mai a `OverdueInvoiceLockException` in un manuale .NET o a un'analisi scritta con sinonimi diversi.
2. **Fallimento dei grafi automatici ingenui (stile Graphify) e del RAG puro:** su grandi volumi generano una "palla di pelo" (*hairball*) dove tutto è collegato a tutto in modo piatto, esplodendo nei tempi di attraversamento, oppure costringono a fare costose ricerche vettoriali + sintesi LLM a ogni domanda.

### Il Paradigma di `arco-graph`: Materializzazione a Scrittura ("RAG Invertito")
In `arco-graph` gli embedding e i modelli neurali leggeri **non vengono usati a runtime per cercare i contenuti**, ma lavorano silenziosamente in background (*Cold Path*) come **costruttori di archi fisici pesati e gerarchici**:
* In **scrittura/indicizzazione** si paga il costo matematico per posizionare il frammento nel suo recinto concettuale e creare archi fisici solo verso concetti realmente affini.
* In **lettura** il motore spegne la matematica vettoriale e usa unicamente le `RoaringTreemap` e i pesi già salvati in `EdgeMeta`, rispondendo in microsecondi o frazioni di millisecondo.

---

## 2. Cosa Prendiamo dai 5 Progetti e Paper Stato dell'Arte

Dall'analisi comparata delle architetture più avanzate (2024–2026), estraiamo **5 meccanismi chirurgici** scartando tutta la parte lenta basata su pipeline Python e chiamate LLM a runtime:

| Progetto / Paper | Cosa rubiamo per `arco-graph` | Cosa scartiamo (e perché) |
| :--- | :--- | :--- |
| **1. DAG-RAG** *(Multi-Granularity DAG)* | **Routing *Coarse-to-Fine* e Update Locale:** organizzazione a DAG gerarchico (Macro-Ambito $\rightarrow$ Sotto-Gruppo $\rightarrow$ Concetto $\rightarrow$ Blocco) dove l'aggiornamento ricalcola solo il sotto-gruppo impattato. | L'estrazione nodi tramite prompt LLM generativi su ogni singolo paragrafo (insostenibile su $2 \cdot 10^6$ mail). |
| **2. HippoRAG 2** *(Neurobiologically Inspired KG)* | **Archi di Sinonimia/Equivalenza Offline:** materializzazione preventiva di archi fisici tra frasi/concetti con distanza semantica minima (anche cross-lingua IT $\leftrightarrow$ EN) per navigarli via grafo a runtime. | Il calcolo di Personalized PageRank denso su matrici in Python (sostituito da espansione `RoaringTreemap` pesata in Rust). |
| **3. RAPTOR** *(Recursive Abstractive Clustering)* | **Albero di Centroidi Multi-Livello:** raggruppamento gerarchico ricorsivo dei vettori per avere il "punto medio" (*baricentro*) a più livelli di zoom. | I riassunti testuali generati via GPT a ogni nodo intermedio: a noi basta il **Vettore Centroide + Nodo Medoide** (l'esempio reale più rappresentativo del gruppo) a costo zero token. |
| **4. HiRAG** *(Hierarchical Knowledge + Bridges)* | **Nodi e Archi Ponte (`BRIDGE`):** identificazione esplicita dei concetti che mettono in comunicazione due cluster distinti per trovare punti di contatto tra progetti o domini diversi. | Il clustering globale ricalcolato da zero su tutto il grafo (incompatibile con aggiornamenti continui). |
| **5. DiskANN / Vamana** *(Microsoft Research)* | **Potatura $\alpha$-RNG e Greedy Routing su archi pesati:** regola geometrica che limita il numero massimo di archi per nodo (es. max $R = 24$) eliminando i triangoli ridondanti e permettendo inserimenti/cancellazioni incrementali su SSD (`FreshDiskANN`). | L'uso come semplice indice piatto K-NN privo di tipi di relazione, rami temporali e permessi ACL. |

---

## 3. Pipeline di Ingestione: "Una Radice, Due Emisferi, Due Velocità"

Questo meccanismo risolve alla radice il **Punto Critico 1 (Il "baricentro annacquato" nei testi misti)** senza perdere le sfumature utili all'azienda.

### 3.1 Conservazione e Segmentazione Rapida (Senza LLM Generativi)
Quando entra un documento (es. una mail cliente, un ticket, un manuale o un verbale di analisi):
1. **Originale intatto (`Hot Path`):** l'intero documento viene salvato una sola volta in `ks_blobs` (compresso LZ4, lossless) come nodo radice `Episode` / `Document`.
2. **Frazionamento e Filtro Intensità (`Cold Path` locale):** invece di usare lenti modelli generativi (decoder token-per-token), uno splitter strutturale + un encoder leggero locale (es. architettura *ModernBERT / ONNX INT8* in $1\text{--}3\text{ ms}$) divide il testo in blocchi omogenei e assegna ciascuno a una di **tre fasce**:
   * **Fascia 0 — Spazzatura / Rumore (`Noise`):** saluti, firme legali, disclaimer privacy, catene di quoting ridondanti. **Azione:** zero nodi estratti, zero vettori, zero archi. Il testo resta comunque recuperabile nell'originale in `ks_blobs`.
   * **Fascia 1 — Emisfero Razionale / Tecnico (`Scope: Technical`, Coda Alta Priorità):** stack trace, descrizioni di bug, requisiti funzionali, estratti di codice, regole architetturali. **Azione:** indicizzazione immediata verso i centroidi tecnici/progettuali.
   * **Fascia 2 — Emisfero Emotivo / Relazionale / Amministrativo (`Scope: Relational`, Coda Bassa Priorità):** lamentele, tono arrabbiato, minacce di disdetta, contestazioni sui tempi, elogi/soddisfazione. **Azione:** accodato in background a bassa priorità (quando la macchina è scarica) e indicizzato verso centroidi relazionali dedicati.

### 3.2 Come dialogano i due emisferi in $< 1\text{ ms}$
I blocchi tecnici e quelli emotivi **non mescolano mai i loro vettori** (evitando di annacquare il centroide tecnico e impedendo agli agenti sviluppatori, autorizzati al solo `Scope: Technical`, di vedere sfoghi o paranoie dei clienti). Tuttavia entrambi puntano tramite l'arco `PART_OF` **allo stesso nodo `Episode` padre**.

Questo abilita query aziendali istantanee tramite pura algebra di `RoaringTreemap`:
* *«Mostrami i clienti che si sono arrabbiati per un bug che non abbiamo mai risolto»:*
  $$\text{ Risultato } = (\text{Episodi}_{\text{Rabbia}} \cap \text{Episodi}_{\text{Bug}}) \setminus \text{Episodi}_{\text{Risolti}}$$
* *«Ricostruisci quando il cliente si era lamentato ma poi ha ottenuto un grande risultato»:*
  $$\text{ Risultato } = \text{Episodi}_{\text{Rabbia}} \cap \text{Episodi}_{\text{RilascioValidato}} \cap \text{Episodi}_{\text{Soddisfazione}}$$
Tempo di esecuzione su $2 \cdot 10^6$ mail: **pochi microsecondi**.

---

## 4. Topologia Gerarchica dei Centroidi e Costruzione degli Archi Pesati

Per evitare collegamenti casuali ("uova di gallina" collegate a manuali C#), lo spazio semantico è organizzato in una gerarchia a **3 livelli di recinti** dentro ciascuno `Scope`:

1. **Livello Macro-Dominio (`MacroCentroid`):** pochi grandi baricentri (es. *Sviluppo .NET*, *Frontend Angular*, *Infrastruttura DB*, *Contratti & Fatturazione*). Se un blocco ha similarità inferiore a una soglia minima $\tau_{\text{domain}}$ (es. $< 0.45$) con tutti i macro-domini attivi, viene parcheggiato come `Unclassified` senza generare archi spuri.
2. **Livello Sotto-Gruppo (`SubCentroid`):** baricentri specializzati figli del Macro-Dominio (es. *Autenticazione JWT*, *Migrazioni EF Core*, *Gestione Lock Concorrenti*).
3. **Livello Concetto / Blocco (`SemanticNode`):** i singoli blocchi estratti dai manuali, dalle analisi o dalle mail.

### Regola di Creazione dell'Arco e Ruolo del Peso (`EdgeMeta`)
Quando un nuovo blocco cade in un `SubCentroid`:
* **Nessun confronto globale:** il nuovo blocco viene confrontato **esclusivamente** con i membri di quel `SubCentroid` (tipicamente poche centinaia o migliaia di elementi, non milioni) sfruttando il **Greedy Routing** sugli archi già esistenti.
* **Soglia stretta e Potatura $\alpha$-RNG (da DiskANN):** si crea un arco semantico diretto solo se la similarità supera una soglia alta $\tau_{\text{edge}}$ (es. $\ge 0.86$) **e** il collegamento non è già coperto transitivamente da un vicino migliore (evitando cricche ridondanti e limitando il grado massimo a $R \le 24$ archi semantici per nodo).
* **Peso persistente nell'arco:** in `EdgeMeta` si salvano:
  * `weight_cost`: distanza metrica esatta $d = 1 - \text{sim}(u, v) \in [0, 1]$;
  * `model_id` (`u32`): identificativo della versione del modello di embedding che ha generato l'arco.
* **Aggiornamento rapido (Update/Delete):** grazie a `ks_post_fwd` e `ks_post_rev`, modificare o rimuovere un documento richiede solo di scollegare i suoi blocchi e ricalcolare localmente gli archi dei soli vicini diretti nel `SubCentroid`, in pochi millisecondi.

---

## 5. Soluzione Formale agli Altri 4 Punti Critici

### Punto Critico 2 — Blocchi "Ponte" tra Progetti e Ambiti (`BRIDGE`)
Un blocco di analisi che tocca sia *Fatturazione* sia *Code Messaggi* non va forzato in un solo recinto né collegato ovunque:
* Il router calcola la distanza dal miglior `SubCentroid` ($d_1$) e dai successivi ($d_2, d_3$).
* Il blocco viene agganciato a un secondo o terzo sotto-gruppo (massimo $k = 3$) **solo se** lo scarto relativo è minimo:
  $$\frac{d_i - d_1}{d_1} \le \epsilon_{\text{bridge}} \quad (\text{es. } \epsilon_{\text{bridge}} = 0.05)$$
* Quando ciò accade, `arco-graph` emette un arco esplicito con predicato **`SEMANTIC_BRIDGE`** tra il blocco e i due sotto-gruppi. Interrogare la bitmap di `SEMANTIC_BRIDGE` permette di scoprire istantaneamente tutti i punti di contatto architetturali tra analisi di progetti diversi.

### Punto Critico 3 — Negazioni, Contraddizioni e Numeri di Versione
Gli embedding puri danno similarità altissima ($> 0.92$) a coppie opposte come *"Usa sempre il lock globale"* vs *"Non usare mai il lock globale"*, oppure `TLS 1.1` vs `TLS 1.3`. Creare un arco di equivalenza cieco avvelenerebbe le decisioni degli agenti.
* **Filtro Polarità + Ancore Esatte:** prima di materializzare un arco sopra soglia ($\ge 0.86$), un controllo ultra-leggero (regole lessicali su negazioni/modali + estrazione regex di codici/versioni/identificatori tecnici, o micro cross-encoder locale sui casi dubbi) classifica la relazione in **tre predicati distinti** invece di uno solo:
  1. `SEMANTIC_SYNONYM` (stesso concetto, stessa direzione, stesse ancore di versione);
  2. `SEMANTIC_TENSION` / `CONTRADICTS` (stesso argomento ma polarità opposta: preziosissimo per accorgersi che due analisi di progetto dicono cose opposte sullo stesso modulo!);
  3. `SEMANTIC_VARIANT` (stesso concetto ma versione tecnologica diversa, es. `.NET 8` vs `.NET 10`).

### Punto Critico 4 — Esplosione di un Sotto-Gruppo (Mitosi Dinamica)
Se su $2 \cdot 10^6$ mail un `SubCentroid` accumula $300.000$ blocchi, l'inserimento rallenta e la granularità si perde.
* **Soglia di Split ($M_{\max}$):** ogni `SubCentroid` ha una capienza massima target (es. $M_{\max} = 4.096$ nodi attivi).
* **Bisezione locale in background:** appena un sotto-gruppo supera $M_{\max}$, un job del *Cold Path* esegue un rapido *Bisecting K-Means* ($k=2$) **solo sui vettori di quel recinto**, genera due `SubCentroid` figli più specifici, smista gli archi `IN_CLUSTER` in un singolo write-batch atomico e trasforma il vecchio `SubCentroid` in un nodo intermedio dell'albero. Nessun impatto sul resto del database, complessità sempre limitata a $O(\log N)$.

### Punto Critico 5 — Non-Interferenza ACL sui Centroidi (`AccessRing` + `ScopeId`)
Se un centroide visibile al livello `Operational` (`Ring 1`) venisse spostato matematicamente da appunti `Secret` (`Ring 3`, solo Titolare), violeremmo l'invariante di Non-Interferenza di `SPEC.md` v1.3.
* **Regola di Purezza del Centroide:** un centroide classificato `(Ring r, Scope s)` viene calcolato e aggiornato **esclusivamente** con vettori di nodi aventi `access_ring <= r` e `scope_id` $\in \{0, s\}$.
* **Aggancio Asimmetrico dei Nodi Riservati:** un nodo `Secret` (`Ring 3`) può *puntare* a un centroide `Operational` (`Ring 1`) per ereditarne la categorizzazione (grazie a `VisibleMask`, chi ha `Ring 1` non vedrà mai quel nodo nell'espansione inversa), ma **non modifica mai le coordinate del centroide `Ring 1`**. Se si accumulano molti nodi `Secret` su un tema nuovo (es. una futura acquisizione aziendale), essi formano un `SubCentroid` dedicato marcato `Ring 3`, totalmente invisibile ai livelli inferiori.

---

## 6. Cambio del Motore di Embedding: *Drift Audit* e *Shadow Branch*

Poiché nel tempo usciranno modelli di embedding migliori, `arco-semantic` tratta il motore vettoriale come un componente sostituibile senza perdere il lavoro fatto né rigenerare alla cieca milioni di nodi:

1. **Intoccabilità della Conoscenza Certa:** gli archi con `EpistemicStatus::Extracted` (da AST, codice, eventi strutturati) o `Approved` (confermati dal Titolare o da lezioni validate) non vengono **mai** toccati da una migrazione di embedding. Solo gli archi `Inferred` marcati con `model_id = old` sono candidati a revisione.
2. **Verifica Campionaria di Deriva (*Stratified Drift Audit*):** quando si introduce un nuovo modello $M_2$, il sistema estrae un campione stratificato per ogni `SubCentroid` (es. $2\%$ dei nodi + archi vicini alla soglia critica $\tau_{\text{edge}}$) e misura la sovrapposizione topologica di Jaccard tra gli archi scelti da $M_1$ e quelli scelti da $M_2$:
   $$J(S) = \frac{|E_{M_1}(S) \cap E_{M_2}(S)|}{|E_{M_1}(S) \cup E_{M_2}(S)|}$$
   * **Alta coerenza ($J(S) \ge 0.85$):** il nuovo modello non cambia significativamente quel recinto. Si mantiene la topologia esistente e si calcola una matrice di allineamento lineare (*Orthogonal Procrustes*) sui centroidi per inserire i nuovi documenti con $M_2$ senza ricalcolare lo storico.
   * **Forte miglioramento / Deriva ($J(S) < 0.85$):** il nuovo modello vede relazioni molto più fini in quel recinto (es. gergo cliente o cross-lingua). Si pianifica la rigenerazione **solo di quel `SubCentroid`** leggendo il testo originale da `ks_blobs`.
3. **Rigenerazione a Zero Downtime su *Shadow Branch*:** grazie al branching Copy-on-Write nativo di `arco-graph`, il worker rigenera gli archi con $M_2$ su un ramo figlio isolato (`branch: migration-m2`) mentre tutte le query di produzione continuano a rispondere in $< 1\text{ ms}$ sul ramo `main`. A fine ricalcolo si ispezionano le differenze con `branch_control(diff)` e si promuove con un `merge` atomico.

---

## 7. Impatto sul Motore `arco-graph` (Cosa serve aggiungere e quando)

La buona notizia è che **non va buttato né riscritto nulla** del nucleo `arco-core` (Fasi 0, 1 e 2 di `SPEC.md` v1.3). Tutta questa architettura si innesta in modo pulito nella **Fase 3 (`arco-index` / `arco-semantic`)** aggiungendo un solo keyspace opzionale e convenzioni standard sui tipi esistenti:

| Elemento | Dove vive in `arco-graph` | Impatto su Fase 0–2 |
| :--- | :--- | :--- |
| **Documenti originali (Mail, Manuali)** | `ks_blobs` (LZ4 lossless già previsto in v1.3) | **Zero modifiche** |
| **Separazione Tecnico vs Emotivo** | `ks_scopes` (`Scope: Technical`, `Scope: Relational`) + arco `PART_OF` | **Zero modifiche** |
| **Pesi distanza e `model_id` sugli archi** | `EdgeMeta.weight_cost` + `EdgeMeta.attrs_json` (o `u32` dedicato in `EdgeMeta`) | **Minimo** (aggiungere `model_id: u32` a `EdgeMeta` costa 4 byte e conviene metterlo già ora) |
| **Archi `SYNONYM`, `CONTRADICTS`, `BRIDGE`** | Nuove voci dinamiche nel dizionario `ks_pred` (*schema-less*) | **Zero modifiche** |
| **Vettori quantizzati dei Centroidi e Nodi** | **1 nuovo Keyspace in Fase 3 (`ks_vectors`)**: `Uid [8B] + ModelId [4B]` $\rightarrow$ vettore quantizzato `INT8` / `Binary` (usato solo dal *Cold Path* in scrittura, mai nel *Hot Path* di lettura) | **Isolato in Fase 3** |

### Raccomandazione operativa immediata per lo sviluppo in corso
Mentre state portando avanti il motore base per stare stabilmente sotto $1\text{ ms}$:
1. Aggiungete subito in `EdgeMeta` i due campi leggeri **`model_id: u32`** (`0` = deterministico/umano, $>0$ = versione embedding) e **`polarity: i8`** (`+1` concorde, `-1` contraddittorio, `0` neutro), così il formato disco di `arco-core` nasce già pronto.
2. Completate e blindate le prestazioni $< 1\text{ ms}$ del grafo puro; non appena il demone base è stabile, questo documento diventa la specifica esatta del worker asincrono **`arco-semantic`** da agganciare sopra lo stesso Vault.