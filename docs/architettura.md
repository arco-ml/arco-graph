# Architettura del programma

Stato: **approvata dal titolare il 9 dicembre 2026** (domande 1, 2 e 3 della sezione 6: sì, compreso il rilascio v0.9.1 di sola struttura alla fine). Ramo `claude/architettura`, scheda ARCH-01. **Eseguita** il 9 dicembre 2026: com'è andata, con le differenze dalla proposta, è nella sezione 7.

Il titolare vuole un programma solido e ben strutturato, non cresciuto «a caso». Questo documento fa tre cose:
- descrive com'è fatto oggi il programma, con i numeri;
- propone la struttura a cui arrivare;
- indica i passi per arrivarci senza cambiare il comportamento.

## 1. Regole

Valgono per il programma, cioè per ciò che si rilascia: `arco-graphd`, il nucleo e i plugin. Gli strumenti di prova e di misura sono fuori da queste regole.

1. **Solo Rust.** Gli altri linguaggi passano dal [connettore](connettore.md).
2. **Un modulo, un compito.** Ogni modulo comincia con un commento che dice cosa fa e cosa non fa.
3. **Una sola fonte per ogni cosa.** Ogni nome, permesso o schema di una chiamata si scrive in un solo posto. Un elenco duplicato prima o poi diverge.
4. **I trasporti non hanno logica.** CLI, stdio, HTTP e HTTPS leggono la richiesta, chiamano il servizio e scrivono la risposta.
5. **I permessi si dichiarano, non si ricordano.** Ogni chiamata dichiara se legge, scrive o gestisce, e il controllo avviene in un punto solo, prima del codice della chiamata.
6. **File di dimensione leggibile.** L'obiettivo è stare sotto le 600 righe, prove escluse. Non è un tetto rigido: un file più lungo va spiegato.
7. **Disegno approvato prima del codice** e prove dall'ingresso vero, come finora.

## 2. Com'è oggi

Sei crate in un workspace, più il plugin `arco-e5` a parte.

| Crate | Righe (senza prove esterne) | Compito | Dipende da |
|---|---|---|---|
| `arco-proto` | 353 | Tipi comuni: UID, rami, anelli, batch | — |
| `arco-core` | 12.905 in 33 file | Il nucleo: vault Fjall, grafo, storia e rami, corpus, campi, ricerca, cache dei vettori | proto |
| `arco-doc` | 1.535 | Documenti: estrazione, pacchetti `.arcopack`, sincronizzazione | core, proto, extract-profiles |
| `arco-extract-profiles` | 800 | Regole di estrazione | core, proto |
| `arco-graphd` | 4.708 | Il servizio: configurazione, permessi, 33 chiamate, MCP, HTTP, HTTPS, CLI, federazione, connettore | core, proto, doc |
| `arco-bench` | 2.067 | Banco di misura (non si rilascia) | core, proto |

Le dipendenze vanno in un verso solo, dal servizio verso il nucleo, e non ci sono cicli. Questa parte è sana. I problemi sono dentro due file.

### 2.1 `arco-graphd/src/service.rs`: 1.575 righe che fanno tutto

Nello stesso file stanno:
- la configurazione e la sua validazione;
- il montaggio dei vault;
- l'autenticazione;
- le 33 chiamate, in un unico `match` sul nome dentro `execute`, da riga 476 a riga 1030;
- i 30 tipi dei parametri;
- funzioni di aiuto per pagine, rami e contesto.

Conseguenze concrete:
- **I permessi sono sparsi.** Ogni ramo del `match` chiama da sé `must_write` o `must_manage`: sono 17 chiamate in punti diversi. Una chiamata nuova che se ne dimentica legge o scrive senza il permesso giusto, e nessuna prova lo nota finché qualcuno non la scrive apposta.
- **Doppia fonte per il catalogo MCP.** Nomi, descrizioni e parametri delle chiamate stanno in `transport.rs` (`TOOLS`), mentre i tipi che leggono davvero i parametri stanno in `service.rs`. Se un campo viene aggiunto in un posto e non nell'altro, il catalogo mente.
- **Doppia lista delle chiamate senza contesto per chiamata:** `NO_CALL_CONTEXT` in `transport.rs` e un `matches!` con gli stessi sei nomi in `service.rs`.
- **Per capire una chiamata bisogna leggere tre punti del file:** il ramo del `match`, il tipo dei parametri e le funzioni di aiuto.

### 2.2 `arco-core/src/lib.rs`: 1.304 righe

Contiene:
- l'elenco dei moduli (questo è il suo compito);
- il tipo `Error`;
- `Vault` con apertura, rami e circa 500 righe del percorso di scrittura del grafo (`apply_graph`, `apply_edges`, i predicati);
- `GraphSnapshot` con le letture di base.

Il resto del nucleo è già diviso per argomento (`corpus.rs`, `history.rs`, `fields.rs`…). `corpus.rs` (1.158 righe) è il secondo file più grande ed è da guardare, ma ha un argomento solo.

### 2.3 `arco-graphd/src/main.rs`: comandi della CLI con logica dentro

`import`, `derive`, `pack`, `restore` e `sync` hanno la loro logica in `main.rs`, che dovrebbe solo leggere gli argomenti e scegliere il comando.

## 3. Struttura proposta

### 3.1 Il servizio (`arco-graphd`)

```
src/
  main.rs            argomenti della riga di comando → comando; niente altro
  config.rs          configurazione: lettura, validazione, percorsi relativi
  service.rs         Service: vault montati, sessioni, execute() che usa il registro
  methods.rs         il registro delle chiamate (sotto)
  methods/
    vault.rs         vault_mount, vault_unmount, vault_status, vault_pack_originals, corpus_purge, vault_backup
    graph.rs         graph_put_batch, graph_get_node, graph_get_edge, graph_traverse, …
    corpus_write.rs  corpus_import, corpus_transaction, corpus_sequence
    corpus_read.rs   corpus_document, corpus_select, corpus_field_values, corpus_relations, …
    search.rs        corpus_search, corpus_similar, corpus_knowledge_path
    branch.rs        branch_control, scope_register
    federation.rs    graph_federated_neighbors, graph_federation_probe
  transport/
    mcp.rs           JSON-RPC: initialize, tools/list (dal registro), tools/call
    stdio.rs, http.rs, https.rs
  cli/               import, derive, pack, restore, sync: un file per comando
  connector.rs, semantic_encoder/   come nella v0.9.0
  federation.rs, packer.rs, limits.rs, owner.rs
```

**Il registro delle chiamate.** Ogni chiamata si dichiara una volta sola, accanto al suo codice:

```rust
pub(crate) struct Method {
    name: &'static str,
    description: &'static str,
    access: Access,          // Read, Write o Manage: il controllo lo fa execute(), prima della chiamata
    call_context: bool,      // se accetta il contesto per chiamata
    schema: fn(&Limits) -> Value,   // dallo stesso tipo che legge i parametri
    run: fn(&Call, Value) -> Result<Value>,
}
```

Da questo registro vengono:
- lo smistamento di `execute`;
- il catalogo `tools/list`;
- la lista delle chiamate senza contesto;
- il controllo dei permessi.

Così sparisce la doppia fonte. Lo schema di ogni parametro si scrive accanto al tipo che lo legge, nello stesso file. Si scrive a mano: non serve una dipendenza nuova come `schemars`.

### 3.2 Il nucleo (`arco-core`)

- `lib.rs` contiene solo i moduli, le esportazioni e il tipo `Vault` con i suoi campi.
- `error.rs` contiene `Error` e `Result`.
- `vault.rs` contiene apertura, opzioni e rami di `Vault`.
- `graph_write.rs` contiene il percorso di scrittura del grafo (`apply_graph`, `apply_edges`, predicati).
- `snapshot.rs` contiene `GraphSnapshot` e le letture di base.

L'interfaccia pubblica di `arco-core` non cambia: cambia solo dove sta il codice.

### 3.3 Cosa non cambia

- Le chiamate, i parametri, le risposte e i messaggi d'errore.
- Il formato del vault e il catalogo MCP. Quest'ultimo deve restare identico byte per byte: si prova (sotto).
- La configurazione.
- Le dipendenze: nessuna nuova.

## 4. Come ci si arriva

A piccoli passi, un commit per passo. Ogni passo:
- lascia tutte le prove verdi, compresi clippy e rustfmt;
- non cambia nessuna risposta;
- si può fermare in qualsiasi momento lasciando il programma funzionante.

| Passo | Cosa | Come si prova che nulla è cambiato |
|---|---|---|
| 0 | **Rete di sicurezza.** Una prova che salva il catalogo `tools/list` completo in un file del repository e lo confronta. Una prova che chiama ogni metodo con una sessione senza permessi e controlla il rifiuto giusto. | Le due prove passano sul codice di oggi. |
| 1 | `config.rs` esce da `service.rs`. | Prove invariate. |
| 2 | Registro delle chiamate con `access` e controllo dei permessi in `execute`, tolti i 17 controlli sparsi; le chiamate restano dove sono. | Prova del passo 0 sui permessi. |
| 3 | Le chiamate vanno nei file `methods/*`, una famiglia per commit (7 commit). | Catalogo identico; prove invariate. |
| 4 | `tools/list` dal registro; tolti `TOOLS` e `NO_CALL_CONTEXT` da `transport.rs`; trasporti divisi in `transport/`. | Catalogo identico byte per byte. |
| 5 | Comandi della CLI in `cli/`. | Prove della CLI invariate. |
| 6 | `arco-core`: `error.rs`, `vault.rs`, `graph_write.rs`, `snapshot.rs` fuori da `lib.rs`. | Prove del nucleo invariate. |
| 7 | Dall'ingresso vero con l'exe release: R08 col connettore, compatibilità col programma della v0.9.0 (stessi vault nei due sensi, stesso catalogo, stesse risposte). | Log come per i rilasci. |

Alla fine si può proporre un rilascio v0.9.1 di sola struttura, con gli stessi comportamenti.

Stima: i passi da 0 a 6 sono circa 15 commit. Il passo più delicato è il 2, perché cambia dove si controllano i permessi: per questo la prova del passo 0 viene prima di tutto.

## 5. Fuori da questa proposta

- **`corpus.rs` (1.158 righe), `history.rs`, `fields.rs`, `projection.rs`:** hanno un argomento solo ciascuno. Li guardo dopo, se servono altre divisioni.
- **Prestazioni e nuove funzioni:** questa proposta non ne aggiunge.
- **Le prove di `arco-graphd`** (`tests/transports.rs`, 4.053 righe in tutto) seguono la stessa divisione per famiglia solo dove capita di toccarle.

## 6. Domande per il titolare

1. Va bene la struttura della sezione 3, in particolare il registro delle chiamate con i permessi dichiarati e controllati in un punto solo?
2. Va bene l'ordine della sezione 4: rete di sicurezza, poi servizio, poi CLI, poi nucleo?
3. Alla fine vuoi un rilascio v0.9.1 di sola struttura, o si aspetta la prossima funzione?

## 7. Com'è andata (9 dicembre 2026)

Eseguita in 6 commit invece dei 15 stimati: alcuni passi della tabella sono stati fatti insieme.

| Commit | Passo della tabella |
|---|---|
| b676f66 | 0: catalogo congelato in `tests/fixtures/tools-list.json`; il permesso di ogni chiamata in `tests/transports/registry.rs` |
| 2499589 | 1: `config.rs` |
| a42e9e5 | 2, 3 e metà del 4: il registro, le chiamate in `methods/`, il catalogo dal registro, tolti `TOOLS`, `NO_CALL_CONTEXT` e i controlli sparsi |
| cad9ebd | resto del 4: trasporti in `transport/` |
| 2ec4190 | 5: CLI in `cli/` |
| 36ecb14 | 6: `arco-core` diviso |

Ogni commit ha lasciato verdi tutte le prove, clippy e rustfmt.

### 7.1 Differenze dalla proposta

- **Il tipo `Method`** è più preciso di quello della sezione 3.1:
  - i parametri obbligatori e facoltativi sono due elenchi (`required`, `optional`);
  - `schema` è un ritocco facoltativo per i limiti della configurazione (`fn(&mut Value, &Limits)`), invece di una funzione che costruisce tutto lo schema;
  - `run` è di due tipi. `Run::View` vale per le chiamate su una vista: ricevono il vault montato e il contesto della sessione ristretto da `context`. `Run::Vault` vale per le chiamate sul vault intero, che non accettano `context`: con questo la lista `NO_CALL_CONTEXT` diventa inutile;
  - un campo `federation` dice quali chiamate serve il canale HTTPS dei pari;
  - `Access` ha un quarto caso, `PerAction`, per `branch_control`. Il permesso lì dipende dall'azione: la tabella è in `BranchAction::access()` e si controlla subito dopo la lettura dei parametri.
- **Gli schemi dei parametri** stanno in una tabella sola con un nome, `field_schema` in `methods/catalog.rs`. La proposta li voleva accanto a ogni tipo. Molti campi però sono comuni a più chiamate (`branch`, `revision`, `limit`…); scritti accanto a ogni tipo, sarebbero stati ripetuti e avrebbero cambiato il catalogo.
- **`corpus_sequence`** sta in `corpus_read.rs`, non in `corpus_write.rs`: legge.
- **Trasporti:** il JSON-RPC e l'MCP comuni sono in `transport.rs`, e `transport/` contiene stdio, http e https. La proposta prevedeva un file in più, `transport/mcp.rs`.
- **`graph_write.rs`** ha 629 righe, perché `apply_graph` da sola ne ha circa 380. Dividerla significa cambiare codice, non spostarlo: resta per dopo (sezione 5).

### 7.2 Due differenze di comportamento, solo nei casi d'errore

Le due differenze vengono dal controllo dei permessi, che ora si fa in un punto solo.

- **Le quattro chiamate di gestione sul vault intero** (`vault_mount`, `vault_unmount`, `vault_pack_originals`, `corpus_purge`) controllano il permesso prima di leggere i parametri. Un utente senza permesso di gestione che manda parametri sbagliati riceve «management permission required» invece dell'errore sui parametri.
- **Un metodo inesistente** riceve «unknown method» prima di montare il vault e di controllare il contesto. Questo vale per la CLI `call`; MCP lo rifiutava già prima, come strumento sconosciuto.

Tutte e due sono provate dall'ingresso vero con l'exe della v0.9.0 e con quello nuovo (log sotto). Nessuna risposta riuscita è cambiata.

### 7.3 Prove dall'ingresso vero (passo 7)

Log in `_log/arco-ken/graph-architettura-20261209-181743`.

- **Compatibilità** (`compat/confronta.py`, via MCP stdio con tre sessioni: staff, lettore, ospite). La stessa sequenza di 76 chiamate copre le 33 chiamate più una inesistente; 28 di quelle 76 sono rifiuti attesi.
  - Il catalogo `tools/list` è identico, anche con limiti diversi dai predefiniti.
  - Le risposte sono identiche, 76 su 76, compresi gli errori.
  - Ogni vault scritto da un programma dà le stesse risposte quando lo legge l'altro, nei due sensi.
  - Le due differenze della 7.2 si vedono come previsto.
- **R08 col connettore** (`r08/`).
  - Le classifiche sono uguali a quelle congelate: primi 10 e primi 50 identici, 32 su 32.
  - Dopo il riavvio la cache dà le stesse classifiche.
  - Le domande successive richiedono 36 ms (p50) e 41 ms (p95).
  - La prima codifica di 689 passaggi richiede 56 s, contro i 47–51 s misurati per la v0.9.0. Quella parte gira tutta nel plugin `arco-e5`, che non è cambiato: è una variazione della macchina, non del programma.
- **Non provato:** HTTPS fra due pari con certificati veri (solo le prove interne del workspace) e la casella di posta (non toccata).

### 7.4 Numeri dopo

- `service.rs` passa da 1.575 righe (prima del passo 1) a 370, `main.rs` da 341 a 76 e `arco-core/src/lib.rs` da 1.304 a 221.
- Le 33 chiamate stanno in 7 file di `methods/`, il più lungo dei quali è `corpus_read.rs` con 466 righe.

