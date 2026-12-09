# Architettura del programma · proposta da approvare

Stato: **approvata dal titolare il 9 dicembre 2026** (domande 1, 2 e 3 della sezione 6: sì, compreso il rilascio v0.9.1 di sola struttura alla fine). Ramo `claude/architettura`, scheda ARCH-01.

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
    vault.rs         vault_mount, vault_unmount, vault_status, vault_pack_originals, corpus_purge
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
