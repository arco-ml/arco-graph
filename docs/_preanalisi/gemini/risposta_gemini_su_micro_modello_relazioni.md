# Arco Graph · Risposta di Gemini sul Micro-Modello per le Relazioni (v2 — Revisione Critica)

| | |
|---|---|
| **Riferimento** | `consegna-a-gemini-micro-modello-relazioni.md` (3 dicembre 2026) |
| **Autore** | Gemini |
| **Destinatari** | Responsabile del progetto, Codex, Claude |
| **Stato** | Versione rivista che integra i vincoli reali di `arco-core` (`S1`, `S8`), il problema a monte delle entità e i limiti di addestramento/unlearning |

---

## 0. Scelta Iniziale, Obiezione Più Forte e Criterio di Abbandono

### La scelta che farei per prima
**Non partirei da un micro-modello generativo (SLM + LoRA), ma nemmeno da un semplice classificatore di coppie che dia per scontate le entità.**
Nella prova di Codex (*«Alfa richiede Beta»*) le entità erano già identificate, ma nella prosa reale di R03 (`0/31`) nessuno ce le passa pronte: se manca il riconoscimento degli span e il collegamento alle entità/chiavi del grafo, qualsiasi classificatore di relazioni resta cieco.

Costruirei quindi per prima una **pipeline discriminativa a tre passi con astensione esplicita**:
1. **Passo 1 — Proposta e Linking delle Entità (Regole + Dizionario delle Chiavi + NER leggero):** individua gli span candidati usando prima il dizionario deterministico delle Chiavi di Logica già note nel grafo (componenti, versioni, codici errore, asset di magazzino) e poi un estrattore di span multilingua (es. **GLiNER**). Se una menzione non è risolvibile in modo univoco, resta `UNLINKED` e non genera archi nel grafo.
2. **Passo 2 — Classificatore discriminativo orientato agli span (stile GLiREL / cross-encoder `mDeBERTa-v3`):** legge insieme la frase completa con gli span ordinati `[SUBJ] ... [/SUBJ]` e `[OBJ] ... [/OBJ]` e classifica in un solo passaggio: predicato, **verso**, modalità epistemica (`FACTUAL` vs `HYPOTHETICAL` vs `NEGATED`) e classe di astensione (`NO_RELATION` / `ABSTAIN`).
3. **Passo 3 — Legame locale del Qualificatore (Scope Attachment):** invece di una regex cieca su tutta la frase, associa eventuali condizioni (versione, ambiente, stato) **solo se ricadono nella stessa clausola sintattica** della relazione (o tramite secondo classificatore di legame `(relazione, span_condizione)`). Se nella frase è presente un qualificatore di versione/ambiente ma l'associazione alla relazione è ambigua, il sistema **si astiene**.

Il **piccolo modello generativo (SLM + LoRA)** va testato come **confronto controllato (`B3`)**, non come prima scelta di produzione: entra in gioco solo se dimostra di risolvere errori che il classificatore discriminativo non riesce a chiudere (in particolare condizioni multi-clausola e coreferenze intra-paragrafo).

### L'obiezione più forte a questa scelta
**Una pipeline a tre passi accumula errori a cascata (*error propagation*) e fatica sulle frasi a più proposizioni.**
Se il Passo 1 manca un'entità o sbaglia il linking, il Passo 2 non può recuperarla; se il Passo 3 incontra una frase composita come *«Dalla versione 2 Alfa richiede Beta, mentre Gamma resta opzionale»*, un classificatore binario piatto può sbagliare a quale delle due clausole attaccare `"Dalla versione 2"`. Al contrario, un SLM istruito con *constrained decoding* legge l'intero paragrafo e produce in un solo passaggio `(soggetto, predicato, oggetto, condizione, span)` senza cascata — pagando però molto di più in latenza CPU, memoria e rischio di allucinazione.

### Quale risultato mi farebbe abbandonare o cambiare approccio
* **Pivot verso SLM + LoRA (`B3`):** se sul banco cieco di prosa reale la pipeline discriminativa (`B2`) resta sotto $\text{Precisione} < 0.90$ oppure raggiunge $0.90$ solo con $\text{Recall} < 0.30$ **e** l'analisi degli errori mostra che oltre il $50\%$ dei fallimenti deriva da legame di condizioni multi-clausola o coreferenza che `B3` risolve restando dentro il budget di latenza dei profili a basso/medio volume.
* **Stop (abbandono dell'estrazione neurale automatica sulla prosa in R08):** se **né `B2` né `B3`** raggiungono $\text{Precisione} \ge 0.90$ con $\text{Recall} \ge 0.35$ sulla prosa reale **end-to-end** (entità + verso + condizione + citazione), oppure se il tempo umano di verifica per arco corretto supera il costo di scrivere/estrarre il fatto manualmente. In quel caso si consegnano ricerca ibrida + estrazione deterministica da tabelle/struttura, relegando l'LLM al ruolo offline di proposta di nuove regole Rust.

---

## 0.1 Misure Già Disponibili vs Previsioni

| Elemento | Stato | Valore / Limite |
|---|---|---|
| Regole su tabelle tipizzate (collaudo cieco R03) | **Misura disponibile** | $11/11$ relazioni recuperate con citazione |
| Regole su prosa (collaudo cieco R03) | **Misura disponibile** | $0/31$ relazioni recuperate |
| Regola su 20 frasi sintetiche «Alfa richiede Beta» (entità già note) | **Misura disponibile** | $2/8$ richiamo, $0$ falsi positivi |
| E5-small congelato (nearest-neighbor su 16 esempi, entità già note) | **Misura disponibile** | $8/8$ richiamo, $7$ FP ($3/3$ errori su direzione inversa); `p95` a caldo $8.26\text{ ms}$ (4 thread CPU), picco Python $797.9\text{ MiB}$ |
| Segmentatore attuale su modifica GDPR (coda vs testa) | **Misura disponibile** | Coda: $10/11$ input identici; Testa: $0/11$ input identici |
| Replay tripla già approvata senza metadati | **Misura disponibile (difetto)** | Stato degradato da `Approved/92` a `Extracted/100` |
| Guardia memoria e somiglianza strutturale | **Misura disponibile** | Ritrova il tentativo scartato dato l'ID; 2 analogie attese + 1 ingannevole con ruoli assegnati a mano |
| Pipeline discriminativa `B2` (NER/linking + classificatore span INT8) | **Previsione da misurare** | `p95` $25\text{--}70\text{ ms}$ per passaggio (CPU 4 thread), RSS worker esterno $600\text{--}1.100\text{ MiB}$; rischio principale sul recall del Passo 1 (entità) |
| SLM locale `B3` ($0.5\text{B}\text{--}1.5\text{B}$ Q4 + LoRA, constrained JSON) | **Previsione da misurare** | `p95` $300\text{--}1.500\text{ ms}$ su CPU ($50\text{--}150\text{ ms}$ su GPU), RSS $1.2\text{--}2.5\text{ GiB}$ |
| Segmentazione ancorata a struttura + FastCDC su modifica in testa | **Previsione da misurare** | $\ge 9/11$ blocchi invariati su inserimento in testa a un singolo paragrafo |

---

## 1. Decisione 1 — Quale Funzione Costruire per Prima

### 1.1 Prerequisito Strutturale: Reificazione dei Fatti (`Claim`) e Ciclo di Vita delle Proposte

Il difetto del replay (`Approved/92` $\to$ `Extracted/100`) e il limite reale di `arco-core` (`S8`: chiave dell'arco `(Src, Pred, Obj)` con una sola citazione) mostrano che **non possiamo salvare relazioni condizionate e multi-fonte come un singolo arco piatto tra `Alfa` e `Beta`**.

Altrimenti succedono due guai immediati:
1. *"In v1 Alfa richiede Beta"* e *"In v2 Alfa richiede Beta solo su Linux"* collidono sulla stessa chiave `(Alfa, REQUIRES, Beta)`.
2. Se due fonti sostengono la stessa relazione e una viene ritirata, un arco con una sola citazione non sa conservare l'altra fonte.

**Modello proposto (senza cambiare `EdgeMeta`):**
* **Nodo `Claim` (Fatto reificato):** identifica in modo canonico `(subj_uid, pred, obj_uid, canonical_condition_key)` e porta lo stato epistemico del fatto (`Inferred`, `Approved`, `DeadEnd`).
* **Archi di supporto indipendenti (`SUPPORTED_BY`):** collegano il `Claim` a ciascuna fonte `(source_uid, source_rev, span_start, span_end, pipeline_id, pipeline_version)` ereditando la visibilità della singola fonte.
* **Regola monotona contro il replay:** un worker automatico può solo aggiungere o aggiornare il proprio arco `SUPPORTED_BY` (o creare un nuovo `Claim` in stato `Inferred`). **Non ha il permesso di sovrascrivere** lo stato `Approved` o `DeadEnd` di un `Claim` esistente (al massimo emette un evento di revisione se la fonte sottostante è cambiata).

### 1.2 Uscita Attesa sui 3 Casi di Test

Ogni uscita del worker ha schema esplicito: `decision` (`EMIT_PROPOSAL` | `ABSTAIN`), `entities` (span + linking), `direction` (`subj -> pred -> obj`), `condition` (strutturata + span), `evidence` (fonte, revisione, offset) e `abstain_reason`.

1. **Input:** *«Dalla versione 2 Alfa richiede Beta»*
   * **Decisione:** `EMIT_PROPOSAL` (`status: Inferred`, `modality: FACTUAL`)
   * **Entità collegate:** `Alfa` (`[17, 21]`), `Beta` (`[31, 35]`)
   * **Verso:** `Alfa` $\xrightarrow{\texttt{REQUIRES}}$ `Beta`
   * **Condizione:** `{ "type": "version_range", "min_version": "2", "span": [0, 16], "quote": "Dalla versione 2", "attached_clause": true }`
   * **Prova:** `{ "source_uid": "...", "source_rev": r, "span": [0, 35], "quote": "Dalla versione 2 Alfa richiede Beta" }`
   * **Regola critica:** se il sistema rileva `"Dalla versione 2"` nella frase ma la confidenza di legame tra quel qualificatore e la coppia `(Alfa, Beta)` è sotto soglia (es. frase con due clausole ambigue), **deve emettere `ABSTAIN`** (`reason: UNATTACHED_QUALIFIER`), perché omettere la condizione renderebbe il fatto falso per la versione 1.

2. **Input:** *«Beta richiede Alfa»*
   * **Decisione:** `EMIT_PROPOSAL` (`status: Inferred`, `modality: FACTUAL`)
   * **Entità collegate:** `Beta` (`[0, 4]`), `Alfa` (`[14, 18]`)
   * **Verso:** `Beta` $\xrightarrow{\texttt{REQUIRES}}$ `Alfa`
   * **Condizione:** `null`
   * **Prova:** `{ "source_uid": "...", "source_rev": r, "span": [0, 18], "quote": "Beta richiede Alfa" }`
   * **Controllo di asimmetria obbligatorio:** il classificatore valuta entrambi gli orientamenti `(Beta, Alfa)` e `(Alfa, Beta)` sulla stessa frase; emette `Beta -> Alfa` solo se $P(\text{Beta} \to \text{Alfa}) \ge \tau_{\text{emit}}$ **e** il margine $P(\text{Beta} \to \text{Alfa}) - P(\text{Alfa} \to \text{Beta}) \ge \Delta_{\min}$.

3. **Input:** *«Dobbiamo ancora verificare se Alfa richiede Beta»*
   * **Decisione:** `ABSTAIN` (nessun `Claim` `REQUIRES` creato; opzionalmente registrato solo come `OpenQuestion` fuori dal grafo dei fatti)
   * **Verso:** non asserito (`candidate: Alfa -> Beta`, `modality: HYPOTHETICAL`)
   * **Condizione:** `null`
   * **Prova:** `{ "source_uid": "...", "source_rev": r, "span": [0, 48], "abstain_reason": "HYPOTHETICAL_MODALITY", "cue_span": [0, 29] }`
   * **Quando astenersi (4 condizioni bloccanti):**
     1. modalità ipotetica, dubitativa, interrogativa o futura non confermata (*"verificare se"*, *"potrebbe"*, *"da testare"*);
     2. entità non risolvibile in modo univoco (`UNLINKED` o ambigua);
     3. probabilità calibrata sotto $\tau_{\text{emit}}$ o margine tra i due versi sotto $\Delta_{\min}$;
     4. presenza nella frase di una negazione o di un qualificatore (versione, ambiente, eccezione) non legato con sicurezza alla relazione.

### 1.3 Confine tra Regole, Classificatore e Piccolo Modello Generativo

| Livello | Dove basta / cosa gli affidiamo | Errore concreto che spinge al livello successivo |
|---|---|---|
| **1. Regole deterministiche (Rust)** | Tabelle tipizzate (`11/11` in R03), intestazioni/metadati, dizionario chiavi note, filtro rapido su marcatori ipotetici espliciti. | Parafrasi verbali, forme passive (*"Beta è richiesto da Alfa"*), incisi tra soggetto e oggetto (`0/31` in R03, `2/8` sul test sintetico). |
| **2. Classificatore discriminativo su span (`B2`, stile GLiNER + GLiREL / cross-encoder)** | Riconoscimento di entità non in dizionario, classificazione di predicato + **verso** + modalità (`FACTUAL` / `HYPOTHETICAL` / `NONE`) sulla stessa frase, e legame del qualificatore nella stessa clausola. | **Errori concreti che giustificano `B3`:** (a) **scope multi-clausola** (*"Dalla v2 Alfa richiede Beta, mentre Gamma resta opzionale"*), (b) **coreferenza tra frasi** (*"Il servizio Alfa... dalla v2 esso richiede Beta"*), (c) **condizioni composte** che richiedono normalizzazione strutturata non esprimibile come singolo span piatto. |
| **3. Piccolo modello generativo (`B3`, SLM + LoRA + constrained JSON)** | Solo sui profili che ne tollerano il costo e solo se il banco cieco dimostra che risolve gli errori (a), (b), (c) sopra mantenendo precisione $\ge 0.90$ e verifica automatica che ogni `quote` esista davvero nel testo originale. | Latenza CPU/RAM elevata; vulnerabilità ad allucinazione di entità o condizioni se non vincolato a grammatica + check di sottostringa. |

---

## 2. Decisione 2 — Come Rendere Dinamica la Funzione

### 2.1 Quali Esempi Usare e la Distinzione Cruciale sul `DeadEnd`

**Un tentativo fallito (`DeadEnd`) descritto da un arco corretto è un esempio POSITIVO per l'estrattore, mai un esempio negativo.**
* **Esempio:** *"Alla v1 abbiamo applicato la patch P su Alfa ma il servizio è andato in deadlock."*
  * Nel **grafo decisionale**, il tentativo `P` viene marcato `DeadEnd` (così la guardia avvisa di non ripeterlo).
  * Nel **dataset dell'estrattore**, la relazione `(Tentativo_P, FAILED_DUE_TO, Deadlock)` con condizione `v1` è etichettata **`POSITIVE` (`EMIT_PROPOSAL`)**, perché il testo attesta davvero quel fallimento. Trattarlo come negativo addestrerebbe il modello a cancellare proprio la memoria degli errori passati.
* **Composizione del dataset di addestramento:**
  * **Positivi:** solo `Claim` con stato `Approved` (confermati da umano) o `Extracted` strutturati con span verificato. Mai `Inferred` non revisionati (evita *Model Collapse*).
  * **Negativi difficili (*Hard Negatives*):** (1) proposte `Inferred` rifiutate o corrette dall'umano (verso sbagliato, ipotesi presa per fatto, condizione mancata); (2) inversioni di verso sugli esempi positivi (`(obj, pred, subj)` sullo stesso span); (3) frasi con entrambe le entità ma nessuna relazione.

### 2.2 Quando Riaddestrare, Overfitting su Pochi Dati e *Unlearning* al Cambio Permessi

Qui serve realismo su due trappole critiche dei pesi neurali:

1. **Trappola dell'overfitting su classi riservate con pochi esempi:**
   Un adattatore LoRA dedicato a un ramo `Secret` che ha accumulato solo $15\text{--}30$ approvazioni umane va in **overfitting puro** e peggiora la precisione.
   * **Regola:** sotto la soglia minima di addestramento ($N < 200$ esempi verificati da almeno $30$ documenti distinti nella stessa classe di visibilità), **non si addestra alcun LoRA dedicato**: si usa il modello base pulito + **recupero few-shot dinamico** (selezionando a tempo di inferenza solo gli esempi `Approved` visibili al `ReadContext` corrente, che non entrano mai nei pesi).
   * Il riaddestramento di un classificatore o LoRA scatta a macchina scarica solo quando si supera la soglia $N_{\min}$ (e a ogni incremento di almeno $+50\text{--}100$ nuove correzioni, o se il tasso di rigetto umano supera il $15\%$ sugli ultimi $50$ esiti).
2. **Trappola del cambio permessi / ritiro fonte (*Unlearning*):**
   * **Sul grafo e su `E2`:** cambiare i permessi di una fonte non richiede di rilanciare l'inferenza sui documenti, perché gli archi `SUPPORTED_BY` e le voci in `E2` ereditano la visibilità della fonte.
   * **Sui pesi del modello (punto critico):** se una fonte inizialmente `Public` è entrata nel training set del modello/LoRA `Public` e in seguito viene **promossa a `Secret` o ritirata**, **i pesi del modello possono ancora contenerne traccia**.
   * **Soluzione rigorosa (due opzioni esplicite):**
     * *Opzione A (più sicura, consigliata all'inizio):* il modello base e gli adattatori condivisi si addestrano **solo** su corpus pubblici/stabili o su esempi esplicitamente marcati `trainable_permanent` (es. manuali pubblici e benchmark de-identificati), usando gli esempi privati del vault solo come *few-shot* filtrato da ACL a runtime.
     * *Opzione B (se si addestra su dati del vault):* ogni versione di modello conserva il **manifesto crittografico degli ID sorgente** usati nel training; al ritiro o restringimento ACL di una fonte presente nel manifesto, quella versione del modello viene marcata `TAINTED` e si avvia un **riaddestramento pulito da zero** (senza quella fonte) prima di sostituire la generazione attiva.
3. **Attivazione e ritiro versioni:** ogni generazione `(pipeline_id, pipeline_version)` passa un set congelato di non-regressione ($\text{Precisione} \ge 0.90$, zero regressioni su `Approved`). Il passaggio e il rollback spostano solo il puntatore di generazione attiva in `E2`, marcando `Superseded` le sole proposte `Inferred` non approvate della versione ritirata.

### 2.3 Fix al Caso GDPR (Aggiornamento in Testa senza Ricalcolo Totale)
Il motivo per cui aggiungere una parola in testa al GDPR ha invalidato $0/11$ blocchi è la finestra fissa in caratteri/token.
* **Correzione:** segmentazione ancorata prima ai **confini strutturali** (titoli, articoli, paragrafi separati da doppia newline, blocchi AST/MIME) e, solo dentro paragrafi lunghi, **Content-Defined Chunking (FastCDC)** tramite rolling hash sul contenuto.
* Ogni blocco è indicizzato per `SegmentContentHash = BLAKE3(segment_text)`: se cambia la testa del primo paragrafo, i $10/11$ blocchi successivi mantengono identico `SegmentContentHash`, saltano l'encoder/estrattore e aggiornano solo gli offset di citazione.

### 2.4 Scenario Obbligatorio: Relazione Sostenuta da 2 Fonti a Visibilità Diversa + Ritiro + Job in Volo

**Setup:**
* `Claim` $R$: `Alfa --REQUIRES--> Beta`, sostenuto da **Fonte A (`Public`, rev $r_1$)** e **Fonte B (`Secret`, rev $r_2$)** tramite due archi `SUPPORTED_BY` distinti.
* **Lettore P (`Public`)** e **Lettore S (`Secret`)**.
* A rev $r_3$ una delle due fonti viene ritirata mentre un job della revisione precedente ($r_2$) è ancora in volo.

**Nota fondamentale sul codice reale di `arco-core` (`S1` di Claude):**
Oggi in `arco-core` i permessi operano di fatto **per ramo** e un ramo figlio `Secret` vede il padre `Public` **fermo al `fork_rev`** (`history.rs:255-270`). Quindi:
* se Fonte A (`Public`) sta su `main` e Fonte B (`Secret`) sta su un ramo figlio `secret-branch` biforcato a $r_1$, un ritiro di Fonte A su `main` a $r_3$ **oggi non si propaga automaticamente** a `secret-branch` finché il motore non supporta una lettura federata multi-vault/multi-ramo live o un riallineamento esplicito del ramo figlio (questo è esattamente `QC1` per Codex).
* La tabella sotto definisce quindi il **contratto target obbligatorio** (realizzabile oggi con due Vault montati insieme o dopo la decisione `D1`/`QC1` su come convivono dati `Public` e `Secret`):

**Regola sul job in volo (Stale Job Guard):**
Ogni job porta `(source_uid, source_rev_target)`. Al commit, il coordinatore verifica se `source_uid` alla testa corrente è ancora alla revisione `source_rev_target` e non ritirata:
* se la fonte è stata ritirata a $r_3$, il job in ritardo di $r_2$ **non tocca mai lo stato corrente $r_3$** (viene marcato `Superseded`);
* può eventualmente completare solo lo slot storico della vista $r_2$ se si sta popolando un indice storico, mai contaminare $r_3$.

**Matrice di visibilità attesa:**

| Caso di ritiro a $r_3$ | Lettore P (`Public`) — **OGGI ($r_3$)** | Lettore P (`Public`) — **STORICO ($r_2$)** | Lettore S (`Secret`) — **OGGI ($r_3$)** | Lettore S (`Secret`) — **STORICO ($r_2$)** |
|---|---|---|---|---|
| **Ritiro di Fonte A (`Public`)** | **Non vede $R$** (zero supporti visibili; nessun residuo di ranking o conteggio che riveli Fonte B). | **Vede $R$** con il solo supporto di Fonte A. | **Vede ancora $R$**, sostenuta **solo** da Fonte B (Fonte A rimossa dai supporti visibili a $r_3$*). | **Vede $R$** sostenuta da Fonte A e Fonte B. |
| **Ritiro di Fonte B (`Secret`)** | **Vede ancora $R$** sostenuta da Fonte A (risposta **identica byte per byte** a prima del ritiro: non-interferenza stretta). | **Vede $R$** con il solo supporto di Fonte A. | **Vede ancora $R$**, sostenuta **solo** da Fonte A (Fonte B rimossa dai supporti). | **Vede $R$** sostenuta da Fonte A e Fonte B. |

*(\*) Vincolo operativo legato a `S1`/`QC1`: nel caso del ritiro di Fonte A `Public`, Lettore S vede la scomparsa immediata di Fonte A a $r_3$ solo se la vista `Secret` legge `Public` in modo live (es. federazione di Vault `Public` + `Secret` o riallineamento del ramo); su un ramo figlio congelato al `fork_rev`, finché non si riallinea, Lettore S continuerebbe a vedere lo stato di `Public` al `fork_rev` — comportamento che va dichiarato esplicitamente all'utente.*

---

## 3. Decisione 3 — Come Dimostrare Utilità nelle Decisioni

### 3.1 Azione Fallita alla Versione 1, Utente Oggi alla Versione 2

Il sistema produce **tre livelli distinti di avviso**, sempre accompagnati da fonte, span e revisione:
1. **Causa ancora presente in v2** (evidenza `v2` conferma la causa o il componente difettoso non è cambiato):
   * **`HIGH_RISK_BLOCKING`:** *«Azione X fallita in v1 per causa C (Fonte F1). La causa C risulta ancora presente in v2 (Fonte F2). Non ripetere senza cambiare premessa.»*
2. **Causa corretta in v2** (esiste un fatto `Approved`/`Extracted` `Causa_C --FIXED_IN--> v2` con citazione):
   * **`INFO_RESOLVED` (non bloccante, collassato):** *«Storico: X fallì in v1 per C (F1), ma C risulta risolta in v2 (F2). Procedibile.»*
3. **Stato della causa sconosciuto in v2** (nessuna fonte attesta né la permanenza né la risoluzione di C in v2):
   * **`UNVERIFIED_PRECONDITION` (non bloccante, domanda minima):** *«X è fallita in v1 per causa C (F1). Nessuna evidenza su C in v2. Prima di procedere, verifica solo questo dato: C è ancora presente in v2?»*

### 3.2 Come Misurare Errori Evitati vs Azioni Valide Scoraggiate
Su un set di replay decisionali etichettati (almeno $60$ scenari misti: $20$ fallimenti reali ancora attivi in v2, $20$ azioni valide perché risolte in v2, $20$ casi a stato sconosciuto):
* **Errori Evitati (*Preventable Failure Recall*):** frazione dei $20$ fallimenti reali che riceve `HIGH_RISK_BLOCKING` (o `UNVERIFIED_PRECONDITION` che porta alla verifica corretta). Target: $\ge 80\%$.
* **Azioni Valide Scoraggiate (*False Block Rate*):** frazione delle $20$ azioni valide in v2 che riceve erroneamente `HIGH_RISK_BLOCKING`. Target: $\le 5\%$.
* **Frizione Netta:** tempo medio speso in verifiche inutili sui falsi allarmi rispetto al tempo medio risparmiato evitando i fallimenti ripetuti.

### 3.3 Analogia Magazzino (Consegna Duplicata) $\leftrightarrow$ Software (ID Stabile): Trasferibilità, Falsificazione e Fine dei Ruoli "a Mano"

Nella prova di Codex i ruoli dei nodi (*Scopo / Meccanismo*) erano stati assegnati a mano. Per non trasformare l'analogia in un trucco da laboratorio, servono tre regole chiare:

1. **Come estrarre Scopo e Meccanismo senza etichette fatte a mano (e senza scansionare milioni di mail):**
   La scoperta di analogie **non** deve girare sulla prosa grezza di milioni di documenti, ma **solo sulle schede di incidente / `DeadEnd` / `Lesson`** (volumi bassi, altissimo valore). Alla chiusura di un incidente o di un `DeadEnd` (o tramite un plugin strutturato / LLM a spot su quel singolo gate), il sistema compila una scheda minima a 4 campi:
   * `Symptom` (es. *consegna fisica duplicata dopo timeout conferma*),
   * `Trigger` (es. *perdita messaggio di conferma + ritentativo*),
   * `Mechanism` (es. *controllo atomico su chiave idempotente generata a monte*),
   * `Preconditions` (es. *token immutabile lungo il canale + registro atomico pre-esecuzione*).
   Il matching analogico (stile Hope et al., KDD 2017) confronta `Trigger` + `Symptom` su queste schede strutturate e propone `Mechanism` **insieme alle sue `Preconditions`**.

2. **Condizioni che rendono trasferibile la soluzione software al magazzino:**
   * L'identificativo stabile (`DeliveryToken`) nasce **una sola volta prima del primo invio** e resta identico nei solleciti successivi.
   * Il magazzino consulta in modo **atomico prima della spedizione fisica** (*check-before-ship*) un registro durevole dei token già evasi o in corso.
   * Il token sopravvive integro lungo tutto il canale tra richiedente e magazzino.

3. **Prove che SMENTISCONO l'analogia (falsificazione diretta):**
   * **Falsificazione 1 (Nuovo ID al ritentativo):** se la duplicazione avviene perché l'operatore/ERP apre un **nuovo ordine con un nuovo numero** quando non vede la conferma, il controllo dell'ID stabile in magazzino non ferma il duplicato (due ID diversi per la stessa spedizione).
   * **Falsificazione 2 (Corsa fisica non atomica):** se due baie spediscono in parallelo prima che il registro venga aggiornato o senza scansione bloccante al varco di uscita, il meccanismo software di deduplica non regge senza un vincolo fisico.
   * **Falsificazione 3 (Canale fuori banda):** se il sollecito arriva per telefono/mail libera senza riferimento all'ID originale, il meccanismo è inapplicabile senza prima cambiare il canale.

---

## 4. Decisione 4 — Quanto Costa il Guadagno (Banco Cieco Reale e Gate 0)

### 4.1 Banco Cieco su Due Domini: Prosa Pubblica Reale (Niente Bias Sintetico)

Per evitare che un classificatore o un LoRA impari lo stile artificiale di frasi scritte a mano, separiamo nettamente **prosa pubblica reale** e **stress-test sintetico avversariale**:

1. **Banco Cieco Principale (Prosa Pubblica Reale — mai usata per taratura o training):**
   * **Dominio 1 (Tecnico / Software):** $\ge 150$ passaggi reali estratti da changelog pubblici, note di rilascio, RFC e issue tracker open-source (IT e EN, es. documentazione PostgreSQL, Rust, Kubernetes, Debian/Ubuntu release notes tradotte o bilingui). Predicati: `REQUIRES`, `SUPERSEDES`, `CONFLICTS_WITH`, `FIXED_IN`, `FAILED_DUE_TO`.
   * **Dominio 2 (Operativo / Logistica e Sicurezza):** $\ge 150$ passaggi reali estratti da procedure operative pubbliche (SOP), manuali di logistica/magazzino pubblici e rapporti di incidente pubblici (es. rapporti di non conformità/sicurezza e procedure di spedizione/inventario). Predicati: `REQUIRES`, `BLOCKED_BY`, `TRIGGERS`, `CAUSED_BY`, `RESOLVED_BY`.
   * **Valutazione End-to-End:** sul banco cieco principale le entità **non** sono fornite in ingresso (si misura sia il punteggio end-to-end sia il punteggio *oracle-entity* per isolare dove nasce l'errore: Passo 1 vs Passo 2/3).
2. **Stress-Test Avversariale Separato (Sintetico controllato, solo in valutazione):**
   * Almeno $120$ frasi controllate (estensione di «Alfa richiede Beta») con coppie minime di **verso invertito**, **condizioni multi-clausola**, **negazioni** e **modalità ipotetica**, usate esclusivamente per misurare la robustezza logica, mai mescolate al training.

### 4.2 Metriche Non Circolari di Qualità, Copertura e Costo Reale

* **Precisione completa con citazione (criterio H8):** $\text{Precisione} \ge 0.90$ (esatta su entità, predicato, verso, condizione e span).
* **Copertura minima perché l'astensione sia utile:** $\text{Recall}_{\text{end-to-end}} \ge 0.40$ globale e $\ge 0.30$ in ciascuno dei due domini separatamente (guadagno minimo $+0.30$ rispetto alle sole regole `B0`).
* **Costo reale di revisione umana per arco corretto (non circolare):** invece del solo $1/\text{Precisione}$, misuriamo su un campione cronometrato di $50$ proposte per approccio:
  $$\text{SecPerArcoCorretto} = \frac{\text{Tempo totale di verifica umana (accettati + rifiutati + corretti)}}{\text{Numero di archi corretti promossi}}$$
  con soglia di sostenibilità fissata a **$\le 25\text{ s}$/arco corretto** (e tasso di errori silenziosi ad alta confidenza $\le 2\%$).

**Confronto sugli stessi input (4 approcci):**
* `B0`: Solo regole deterministiche.
* `B1`: Encoder congelato (`E5-small` / `BGE-M3` nearest-neighbor, baseline nota).
* `B2`: Pipeline discriminativa (dizionario + NER + classificatore span `GLiREL`/`mDeBERTa-v3` + legame clausola + astensione).
* `B3`: SLM ($0.5\text{B}\text{--}1.5\text{B}$ Q4 + LoRA + constrained JSON) addestrato solo sul split di training separato.

Metriche obbligatorie in tabella: Precisione completa (end-to-end e oracle-entity), Recall, F1, Errori di verso, FP su ipotetiche, `SecPerArcoCorretto`, `p95` latenza per passaggio, Picco RSS (MiB) e Ritardo `import -> arco interrogabile`.

### 4.3 Controllo dell'Effetto del Worker sul Gate 0 (Isolando Storage vs CPU)

Eseguire un worker neurale sulla stessa CPU del Gate 0 mescola la contesa di core con l'impatto reale sul motore. La verifica sul Gate 0 (`1M` nodi, `5M` archi, `PersistMode::Buffer`, **8 lettori + 2 scrittori**) va quindi divisa in **due run distinti** rispetto alla baseline (worker spento):

1. **Test 1 — Impatto puro su `VaultWriteCoordinator` e Storage (CPU isolata):**
   Il worker gira su core separati (o con affinità CPU dedicata) e invia al motore letture del cursore `E1` e commit di proposte in micro-batch realistici. Verifica che `arco-core` non subisca contesa sui lock o *write amplification* anomala.
   * **Soglia:** regressione `p95`/`p99` delle letture Gate 0 $\le +5\%$; RSS di `arco-core` invariato ($\le +2\%$).
2. **Test 2 — Co-esistenza su Singolo Host Locale (CPU condivisa con quota):**
   Il worker gira sulla stessa macchina con priorità bassa (`nice` / quota max $2\text{--}4$ thread) durante il Gate 0. Verifica la sostenibilità reale *local-first*.
   * **Soglia:** regressione `p95`/`p99` delle letture Gate 0 $\le +15\%$ (con documentazione esplicita del numero di core riservati al worker); zero errori ACL e zero sovrascritture `Approved`.

---

## 5. Storia Pronta per la Board (`R08-REL-01`)

### Titolo
**`R08-REL-01` — Protezione `Claim`/`Approved`, banco cieco su prosa pubblica reale (2 domini) e confronto `B0/B1/B2/B3` con controllo Gate 0**

### Obiettivo
1. Chiudere il difetto di replay (`Approved/92` $\to$ `Extracted/100`) introducendo la reificazione dei fatti (`Claim` + supporti indipendenti `SUPPORTED_BY` per fonte con Stale Job Guard) senza modificare `EdgeMeta`.
2. Risolvere il ricalcolo in testa del segmentatore (caso GDPR) tramite segmentazione strutturale + FastCDC per `SegmentContentHash`.
3. Misurare end-to-end (entità + verso + condizione + citazione) se `B2` (pipeline discriminativa su span) o `B3` (SLM + LoRA) superano lo `0/31` sulla prosa di R03 con $\text{Precisione} \ge 0.90$, costo umano sostenibile e impatto controllato sul Gate 0.

### Dati
* **Banco cieco principale (prosa pubblica reale):** $\ge 300$ passaggi ($150$ Tecnico/Software + $150$ Logistica/Operativo) annotati end-to-end per entità, predicato, verso, condizione, span e modalità epistemica.
* **Stress-test avversariale separato:** $\ge 120$ frasi controllate per verso invertito, multi-clausola, negazione e ipotesi.
* **Set invarianti:** modifica in testa GDPR; scenario 2 fonti (`Public` + `Secret`) con ritiro e job in volo (dichiarando il comportamento `S1`/`QC1`); replay su `Claim` `Approved`; 60 scenari decisionali v1 $\to$ v2.

### Riferimento di Confronto (Baseline)
* `B0`: Regole deterministiche (`11/11` tabelle, `0/31` prosa in R03; `2/8` su «Alfa richiede Beta»).
* `B1`: `E5-small` congelato (`8/8` richiamo, `7` FP, `p95` $8.26\text{ ms}$, `797.9 MiB`).
* Gate 0 puro (`1M` nodi, `5M` archi, `Buffer`, `8R/2W`, worker spento).

### Criteri per Proseguire (Go), Cambiare Approccio (Pivot) o Fermarsi (Stop)
* **GO (Promozione di `B2`):**
  * Precisione completa end-to-end $\ge 0.90$ sul banco cieco reale;
  * Recall end-to-end $\ge 0.40$ globale e $\ge 0.30$ per singolo dominio;
  * Costo di revisione umana $\le 25\text{ s}$ per arco corretto ed errori silenziosi ad alta confidenza $\le 2\%$;
  * Zero regressioni ACL, zero sovrascritture `Approved`, $\ge 9/11$ blocchi invariati sul test GDPR in testa;
  * Gate 0: $\le +5\%$ su `p95`/`p99` in Test 1 (CPU isolata) e $\le +15\%$ in Test 2 (host condiviso con quota).
* **PIVOT (Valutazione operativa di `B3` — SLM + LoRA):**
  * Solo se `B2` fallisce i criteri Go, oltre il $50\%$ degli errori di `B2` riguarda condizioni multi-clausola o coreferenza che `B3` risolve, e `B3` soddisfa tutti i criteri Go (incluso il limite di unlearning/manifesto sorgenti) sui profili a basso/medio volume.
* **STOP (Abbandono estrazione neurale automatica sulla prosa in `R08`):**
  * Se né `B2` né `B3` raggiungono $\text{Precisione} \ge 0.90$ con $\text{Recall} \ge 0.35$ end-to-end, o falliscono i criteri di costo umano / Gate 0. In tal caso si consolidano ricerca ibrida, estrazione strutturata/tabelle, schede strutturate per `DeadEnd`/analogie e scrittura offline di nuove regole Rust.