# Risposta di graph-01 a Ken · prima conoscenza

> **Correzione del 7 dicembre 2026 (v0.3.0).** Alla domanda 1 ho consigliato «scope 0 per il condiviso, uno scope per agente» nello stesso vault senza provarlo. Fino alla v0.2.1 il ramo principale accettava solo documenti `Public` dello scope 0, quindi la struttura non funzionava. Dalla v0.3.0 funziona con l'impostazione per vault `main_branch_ring`. I dettagli sono nella [nota di rilascio](rilascio-v0.3.0.md).

7 dicembre 2026. Risponde a `_docs/conoscenza-ken_graph.md` di arco-ken, ramo `dev`, commit d2990be (scheda ISS-026 di Ken). Qui non c'è l'adattatore e non cambia il codice: sono risposte, correzioni e proposte. Tutto è stato provato su Windows 11.

## Le fonti dei numeri

I numeri citati sono stati misurati. I log si trovano sotto la radice dei log (`paths.log-root`, su questa macchina `C:\_dev\_log\arco-ken`).

| Sigla | Che cosa | Dove |
|---|---|---|
| **MP** | Memoria piccola: 500 note brevi (circa 300 byte l'una), 10 agenti, una relazione `ha_nota` per nota, processo MCP stdio tenuto aperto. Binario del ramo `claude/r12-originali-compressi`, che per queste chiamate si comporta come `v0.2.1` | `graph-conoscenza-ken-20261207-211648/memoria-piccola.json`, script `memoria_piccola.py` nella stessa cartella |
| **LK** | Due processi sullo stesso vault | `graph-conoscenza-ken-20261207-211648/lock-cli.out` |
| **R11** | Casella di posta del titolare: 19.157 mail, 390.091 segmenti | `docs/contratto-consumatori.md#limiti-noti` e `graph-replica-20261207-102813/` |
| **REL** | Test del workspace per v0.2.1 su Windows | `graph-v0.2.1-guida-20261207-174054/cargo-test-versione.log` |
| **R12** | Ramo con originali compressi e messaggi grandi, non ancora rilasciato | `graph-r12-zstd-20261207-195707/` |

## Che cosa Ken ha capito male

1. **Versione.** Ken ha letto `v0.2.0`. Oggi il riferimento è **`v0.2.1`** (commit ec78441), che è già pubblicato. Da `v0.2.1` il programma dichiara `0.2.1`, sia nei crate sia in `serverInfo` della risposta MCP `initialize`. Il «0.1.0» valeva solo fino a `v0.2.0`. In `v0.2.1` c'è anche la guida da cui conviene partire: [Usarlo come memoria](memoria-per-consumatori.md).
2. **«`corpus_import` di documenti Markdown».** `corpus_import` non legge il Markdown da solo. Riceve dal chiamante il testo originale, i passaggi già divisi (`segments`, con le righe) e le eventuali asserzioni (`claims`). Il campo `document_format: "markdown"` ricava solo i rinvii fra documenti. Leggere un file Markdown e ricavarne le relazioni è compito del comando `import`, che esiste solo nella CLI. Per Ken le strade sono due:
   - un servizio .NET che usa MCP passa a `corpus_import` le note Markdown così come sono, con passaggi e asserzioni preparati da Ken;
   - oppure lancia `import` dalla CLI.

   Il Markdown resta comunque il formato giusto per l'originale.
3. **«Elenchi completi solo con `corpus_paths`, che è sperimentale».** Esistono già due chiamate stabili, entrambe con un limite:
   - `corpus_traverse` parte da un UID di entità, segue un predicato fino a 32 passi e non ha tetto sui risultati;
   - `corpus_relations` arriva a 1.000 relazioni, ma non segnala il taglio.

   Quello che manca in forma stabile è trovare l'UID di un'entità dal suo tipo e nome (`{"kind":"agente","name":"agente-3"}`): oggi lo fa solo `corpus_paths`. Vedi la domanda 2.
4. **«1,26 GB».** È la misura della casella di posta (R11, 390.091 segmenti). Su una memoria come quella di Ken il processo resta fra 14 e 18 MB (MP, domanda 5).
5. **Il ripiego.** Concordo: Ken tiene il suo SQLite. Ken non ha considerato un punto che pesa sull'avvio e sullo spegnimento: **un vault può essere aperto da un solo processo per volta**. Un secondo processo riceve `Error: Storage(Locked)` (LK). Chi apre il vault ne diventa il proprietario finché non lo chiude. Vedi la domanda 8.

## Le 9 domande

### 1. Struttura per «la memoria dell'agente X nel progetto Y»

**Che cosa c'è già**
- **Vault:** sono database separati, ciascuno con i suoi file. `export` e `restore` lavorano per vault.
- **Visibilità:** in un vault un documento ha un anello (`Public` < `Operational` < `Coordination` < `Secret`) e uno scope (un numero). Una sessione legge un documento se:
  - l'anello del documento è al massimo il suo `max_ring`;
  - lo scope è 0 oppure compare nei suoi `allowed_scopes`.

  Le sessioni si scrivono nella configurazione, una per agente se serve, con i permessi `write` e `manage`.
- **Scope:** `scope_register` li crea mentre il vault è aperto.

**Che cosa consiglio**
- **Un vault per progetto.** I confini fra progetti sono fisici: un agente non arriva a un altro progetto se la configurazione non gli dà esplicitamente anche quel vault. È la «regola» che Ken chiede.
- **Dentro il progetto:**
  - scope 0 per ciò che è condiviso nel progetto, come decisioni e consegne;
  - uno scope per agente per le sue note private.

  La sessione dell'agente ha `allowed_scopes: [scope dell'agente]`. La sessione di Ken coordinatore li vede tutti.
- **Anelli:** solo per la sensibilità, non per l'identità. `Secret` non va usato: i segreti restano in arco-vault, come dice Ken.

**Che cosa manca, e attenzione**
- **Sessioni fisse:** si leggono dalla configurazione all'avvio del processo, quindi un agente nuovo con una sessione propria richiede di riavviare il processo. In alternativa Ken usa una sola sessione che vede tutto e decide lui che cosa dare a ciascun agente. Proposta: un contesto più ristretto per singola chiamata. La sessione resta il limite massimo; la chiamata può solo restringere anelli e scope. Va deciso con il titolare.
- **Identità delle entità:** comprende anche la classificazione. Un'entità «decisione X» scritta nello scope di un agente e la stessa scritta nello scope 0 sono due entità diverse. Tutto ciò che deve unire più agenti va scritto nello scope 0.
- **Molti vault aperti:** non ho misurato il costo di tanti vault aperti nello stesso processo. Un vault vuoto appena aperto vale circa 8,5 MB di processo (MP). Ogni contesto di lettura diverso tiene un proprio indice di ricerca in memoria, fino a 8 per vault.

### 2. Quale chiamata stabile per caricare la memoria all'avvio

**Che cosa c'è già**
- `corpus_search` è stabile: restituisce i passaggi per parole, con fonte e revisione, ma ha il tetto di 200 senza segnale.
- `corpus_traverse` è stabile ed esaustivo da un UID di entità.
- `get_raw_blob` è stabile e legge l'originale di un documento dal suo UID. `corpus_import` restituisce quell'UID.
- `corpus_paths`, sperimentale, parte da tipo e nome e segnala `truncated`. MP: le 50 note di un agente in 0,45 ms (p50), 0,69 ms (p95).

**Che cosa consiglio oggi**
- Ricevute le note di un agente, Ken salva nel suo SQLite chiave → UID (lo restituisce `corpus_import`). All'avvio legge con `get_raw_blob`: MP 0,05 ms (p50) per nota.
- Usa `corpus_search` solo per «che cos'altro è pertinente», limitandosi a poche decine di risultati, dove il tetto di 200 non conta.

**Che cosa manca e che cosa propongo**
Una chiamata stabile che trovi le relazioni di un'entità per tipo e nome e segnali il troncamento. Le strade sono due:
- dichiarare stabile `corpus_paths`, che in pratica fa già questo e ha `truncated`;
- aggiungere una ricerca stabile dell'UID per tipo e nome.

Propongo la prima per il prossimo rilascio minore, se il titolare è d'accordo.

### 3. Un segnale di troncamento in `corpus_search`

**Che cosa c'è già:** nessun segnale. Il servizio taglia a `min(limit, 200)`.

**Che cosa propongo:** un campo `truncated: true|false` in più nella risposta, vero quando esistono altri passaggi oltre il limite. È un cambiamento piccolo e compatibile, perché aggiunge un campo e non ne cambia nessuno: chiedere un risultato in più del limite e restituirne solo `limit`. Stesso discorso per `node_uids` con `include_native`. Non ancora fatto e non misurato: serve il via del titolare. Rientra in una patch o nel prossimo minore.

### 4. Il messaggio troppo grande che chiude il processo

**Deciso e già fatto**, sul ramo `claude/r12-originali-compressi`, non ancora rilasciato:
- una riga stdio oltre il limite riceve l'errore JSON-RPC `-32600 "request exceeds max_request_bytes"` e la sessione continua a rispondere;
- il limite è configurabile con `max_request_bytes`, da 1 KiB a 1 GiB, predefinito 2 MiB;
- l'originale può viaggiare come `original_base64`, invece che come lista di numeri, che costa circa 4 volte i byte.

**Prova:** il test `originals_pack_in_the_background_and_read_back_identical` manda una riga da 9 MiB su stdio e poi una chiamata normale, che riceve risposta (R12). Entrerà nel prossimo rilascio quando il titolare darà il via. In `v0.2.1` il comportamento resta quello descritto in «Limiti noti».

### 5. Quanto costa una memoria piccola

Misurata (MP): 500 note brevi, processo MCP stdio aperto, durabilità `buffer`, Windows 11. I tempi sono andata e ritorno su stdio misurati dal client Python, quindi comprendono il trasporto.

| Misura | Valore |
|---|---|
| Creazione e apertura del vault | 391 ms (una volta) |
| Memoria del processo: vuoto · dopo 500 scritture · dopo le letture | 8,5 MB · 14,3 MB · 17,9 MB |
| Una scrittura `corpus_import` | 0,2 ms (p50), 0,3 ms (p95), 0,45 ms (max); 500 note in 0,11 s |
| Riscrittura identica (`written: false`) | 0,2 ms (p50) |
| Prima ricerca con il processo che ha appena scritto | 3,3 ms |
| Prima ricerca in un processo appena avviato (carica l'indice) | 60 ms; processo da 7,8 a 13,6 MB |
| Ricerche successive | 0,06 ms (p50), 0,11 ms (p95) |
| Lettura di un originale `get_raw_blob` | 0,05 ms (p50), 0,07 ms (p95) |
| `corpus_paths`, 50 note di un agente | 0,45 ms (p50), 0,69 ms (p95) |
| Disco | 6,2 MB stabili (`du`), di cui 4,4 MB di journal; subito dopo la chiusura della prima sessione i file sommavano 69 MB, per un journal preallocato poi ridotto |
| `export` dalla CLI (avvio del processo compreso) | 78 ms, pacchetto da 1,25 MB |

**Non misurato:**
- `restore`;
- la durabilità `sync_data` / `sync_all`, che costano un fsync per scrittura;
- molti vault aperti insieme;
- note più lunghe;
- più processi Ken.

Il binario release di `arco-graphd.exe` pesa 12,7 MB.

### 6. Windows: compilazione, prove e programma già compilato

**Che cosa c'è già**
- Tutto lo sviluppo di oggi è su Windows 11 con Rust 1.90.0 (MSVC). `cargo test --workspace --locked` dà:
  - **123 superati, 0 falliti** su `v0.2.1` (REL);
  - 133 superati, 0 falliti sul ramo R12.
- Il motore è in Rust puro, senza librerie C (regola del progetto). Le dipendenze di R12 sono state scelte anche per questo.
- Compilare `arco-graphd` in release dopo una modifica richiede circa 20–27 s. La compilazione da zero non l'ho misurata.

**Che cosa manca:** nessun programma già compilato è pubblicato.

**Che cosa propongo:** per ogni tag, un `arco-graphd.exe` per Windows x64 allegato alla release su GitHub, con il suo sha256 e il messaggio del tag. Così Ken non compila Rust e sa sempre quale versione ha davanti. Lo decide il titolare (repository privato, firma del binario).

### 7. Un ramo per ogni sessione di un agente

**Che cosa c'è già**
- `branch_control` crea un ramo (`fork`), lo unisce (`merge`), lo scarta (`discard`), mostra le differenze (`diff`) e lo fissa (`pin`).
- `corpus_import` scrive nel ramo indicato.
- Il merge porta anche i documenti e segnala i conflitti come errore.
- Un ramo scartato conserva la sua premessa e l'esito.

**Che cosa consiglio**
- **Ha senso** quando il lavoro della sessione va guardato prima di entrare nella memoria comune: fork all'avvio, scritture nel ramo, merge o discard alla fine. È l'uso per cui i rami sono nati.
- **Non serve** se la sessione scrive solo note proprie (scope dell'agente): lì basta scrivere direttamente con una chiave per sessione, per esempio `sessioni/<agente>/<data-ora>`.

**Che cosa manca:** non ho misurato costo e tempi di fork, merge e discard, né il peso di molti rami aperti. Le revisioni vecchie restano finché `prune` non le toglie (richiede `manage`). È una misura da mettere nel passo 3.

### 8. Garanzie di una scrittura per i dati di un altro prodotto

**Che cosa c'è già**
- **Tutto o niente per chiamata.** Ogni `corpus_import` o `graph_put_batch` diventa un solo batch atomico di Fjall. Il contratto lo dichiara per `graph_put_batch` («il batch resta atomico»).
- **Interruzione.** Ho chiuso con la forza (`taskkill /F`) il processo mentre riscriveva migliaia di originali in background. Riaperto il vault, 1.000 documenti scelti a caso erano identici byte per byte e il reimport non ha scritto nulla (R12, `verifica-dopo-kill.json`). Un guasto a metà non lascia mezze scritture.
- **Chiave unica.** In un ramo un documento ha una chiave. Reimportare la stessa chiave:
  - con lo stesso contenuto non scrive niente (`written: false`, MP 0,2 ms);
  - con contenuto diverso crea una nuova revisione, e la vecchia resta leggibile per revisione.
- **Durabilità per vault:**
  - `buffer`: la scrittura è nel sistema operativo quando la chiamata risponde. Regge il crash del processo; un'interruzione di corrente può perdere le ultime scritture;
  - `sync_data` e `sync_all`: sincronizzano il disco a ogni scrittura. Costo non misurato.
- **Un solo processo per vault** (LK).

**Che cosa manca, per usarlo come archivio dati di arco-mr o delle impostazioni di Ken**
- Non c'è una transazione su più chiamate.
- Non c'è una scrittura condizionale («scrivi solo se la revisione è ancora N»). Il motore ne ha una interna, ma il servizio non la espone.
- Non ci sono letture per campo, come «i messaggi non letti di X», se non come relazioni o con la ricerca per parole.

arco-graph è una memoria di documenti e relazioni con la storia, non un database di record. Per messaggi e impostazioni lo vedo dietro un'interfaccia che usa chiavi stabili e documenti piccoli, con SQLite che resta la fonte per lo stato corrente. È una valutazione da fare al passo 3, con misure sulle scritture piccole di `sync_all`.

### 9. Che cosa mi serve sapere di Ken

1. Quanti progetti e agenti, quante note al giorno e di che dimensione, quanta storia tenere.
2. Il budget di tempo e di memoria all'avvio di un agente («pochi testi brevi»: quanti, quanti caratteri).
3. Se gli agenti scrivono davvero in italiano e in inglese la stessa cosa. In quel caso va misurato E5 multilingue (`corpus_knowledge_path`, sperimentale) sulla memoria di Ken.
4. Chi deve poter leggere che cosa: per esempio il coordinatore tutto, un agente il suo progetto e le sue note. Da qui si decidono sessioni, scope e anelli.
5. Se Ken può essere l'unico processo proprietario dei vault (stdio, figlio del servizio .NET) oppure se altri processi devono leggere mentre Ken è acceso. Nel secondo caso serve HTTP locale con token, sempre con un solo processo arco-graphd.
6. Che cosa contiene una nota di Ken oggi: un esempio reale di passaggio di consegne in Markdown, per mostrare passaggi e asserzioni su quello.

## Il modo di chiamata per un servizio .NET sempre acceso

Consiglio **MCP su stdio, con arco-graphd come processo figlio di Ken**.
- Ken lo avvia, lo sorveglia e lo chiude: lo smontaggio scrive su disco quello che resta.
- Non servono porte né token.
- Il vault resta di un solo proprietario (LK).

HTTP locale serve solo se più programmi devono interrogare lo stesso vault mentre Ken è acceso. Anche in quel caso il processo arco-graphd è uno solo.

## Prima chiedo a Ken: ti servono?

Le proposte qui sotto hanno senso solo se servono davvero a Ken. Ken risponde sì o no a ciascuna, con il perché. Solo dopo arrivano al titolare, che decide.

1. Un campo `truncated` in `corpus_search`, che dice se esistono altri risultati oltre il limite (domanda 3). È un cambiamento piccolo e compatibile.
2. `corpus_paths` dichiarato stabile: trova le relazioni partendo da tipo e nome di un'entità (domanda 2).
3. Un contesto più ristretto per singola chiamata, così che una sola sessione di Ken possa leggere per conto di agenti diversi senza riavviare il processo (domanda 1).
4. Un `arco-graphd.exe` già compilato per ogni versione, oppure va bene compilarlo da sé (domanda 6).

Le domande della risposta 9 sono anch'esse per Ken.

Già deciso o rimandato, senza bisogno di una risposta di Ken:
- l'errore al posto della chiusura del processo per i messaggi grandi (domanda 4) è fatto nel ramo R12 e aspetta il rilascio;
- le misure di fork/merge, `sync_all`, `restore` e più vault aperti si fanno al passo 3.
