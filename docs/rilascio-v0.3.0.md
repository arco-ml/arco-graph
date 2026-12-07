# Arco Graph v0.3.0 · nota di rilascio

7 dicembre 2026. Il rilascio con ciò che serve a Ken adesso, su richiesta di Ken (arco-ken, ramo `dev`, `_docs/richiesta-ken_rilascio-graph.md`) e per decisione del titolare. Dopo questo rilascio Ken lavora da solo e ne trova i limiti: questa nota è il punto di partenza.

- Guida per Ken: [Usarlo come memoria](memoria-per-consumatori.md)
- Contratto: [Contratto per i consumatori](contratto-consumatori.md)
- Programma: `arco-graphd.exe` per Windows x64 allegato alla release `v0.3.0` su GitHub, con `arco-graphd.exe.sha256`. Dichiara `0.3.0` in `serverInfo` e nei messaggi di vault occupato.

Tutto è stato provato su Windows 11 (Rust 1.90.0, MSVC). macOS e Linux non sono stati provati in questo rilascio.

## Le 7 voci della richiesta

| N. | Voce | Esito | Dove |
|---|---|---|---|
| 1 | Contesto ristretto per singola chiamata | **Fatto.** Campo `context` (`max_ring`, `allowed_scopes`) su ogni chiamata, tranne quelle sul vault intero. Restringe, non allarga mai; vale per letture e scritture. In più, `all_scopes` sulla sessione per vedere gli scope registrati a processo acceso, e `main_branch_ring` sul vault (vedi sotto). | [Contratto](contratto-consumatori.md#novità-della-v030--stabili) |
| 2 | `truncated` in `corpus_search` e `corpus_relations` | **Fatto.** Con `include_native` c'è anche `node_uids_truncated`. | idem |
| 3 | Entità da tipo e nome, stabile, con troncamento | **Fatto.** Nuova chiamata stabile `corpus_entity_relations`: `entity`, `predicate`, `direction`, `limit` fino a 1.000, risposta con `entities`, `relations` con fonti e `truncated`. | idem |
| 4 | Messaggio troppo grande come errore; `original_base64` | **Fatto.** Errore `-32600 "request exceeds max_request_bytes"` e la sessione continua; limite configurabile da 1 KiB a 1 GiB (predefinito 2 MiB). | idem |
| 5 | Originali compressi | **Fatto.** `originals_compression` con brotli 0–11 o xz 0–9 in Rust puro, in background; numeri qui sotto. | [Guida](uso-arco-graphd.md#originali-grandi-e-compressi) |
| 6 | `arco-graphd.exe` con sha256; versione dichiarata | **Fatto.** Allegato alla release; `serverInfo.version` = `0.3.0`. Il programma non è firmato. | release su GitHub |
| 7 | Errore chiaro per il vault occupato | **Fatto.** `vault is in use by another process: arco-graphd 0.3.0 pid N (service) since <ora UTC>`. | idem |

**Una differenza rispetto alla mia risposta precedente a Ken.** Avevo consigliato «un vault per progetto, scope 0 per il condiviso, uno scope per agente» senza provarlo. Nelle versioni precedenti il ramo principale accetta solo documenti `Public` dello scope 0, quindi quella struttura non funzionava. Il titolare ha scelto un'impostazione per vault, spenta di base:
- con `"main_branch_ring": "Operational"` il ramo principale accetta note di ogni scope fino a quell'anello;
- chi legge vede solo il proprio contesto.

L'ho provato su `corpus_search` (anche `include_native`), `corpus_relations`, `corpus_entity_relations` nelle due direzioni, `graph_get_node`, `get_raw_blob`, `branch_control diff` ed `export`: nessuno mostra le note dello scope di un altro agente. L'ho provato anche sul merge di un ramo di sessione con politica sullo scope dell'agente. Il test è `crates/arco-graphd/tests/transports/ken_release.rs`.

## Le tre conferme

Provate dal programma della release con MCP stdio e CLI. Lo script è `misure_v030.py`, nella cartella di log `graph-rilascio-ken-20261207-230034`; le risposte sono in `misure-v030.json`.

### Conferma 1 · progetti e agenti nuovi a processo acceso

- **Agente nuovo:** sì, senza riavvio. `scope_register` a processo acceso; con `all_scopes` la sessione di Ken lo vede subito. Una nota scritta in quello scope si ritrova con `context: {"allowed_scopes":[scope]}`, nello stesso processo.
- **Progetto nuovo:** solo se il vault è già nella configurazione. Un vault dichiarato con `"create": true` si crea con `vault_mount` a processo acceso. Un vault che non c'è nella configurazione risponde `vault not authorized`: bisogna aggiungerlo e riavviare il processo. **È un limite.** Ken può dichiarare in anticipo i vault dei progetti.

### Conferma 2 · quanti vault in un processo

Ordine di grandezza: **decine senza problemi, 100 provati**. Misura su un processo stdio con N vault aperti, 20 note ciascuno:

| Vault aperti | Memoria del processo | Thread | Handle |
|---|---|---|---|
| 0 | 4,8 MB | — | — |
| 1 | 8,0 MB | 8 | 62 |
| 10 | 14,1 MB | 44 | 116 |
| 50 | 40,1 MB | 204 | 356 |
| 100 | 72,0 MB | 401 | 656 |

Con 100 vault aperti una ricerca risponde in 0,07 ms (p50). Il costo che cresce è il numero di thread: circa 4 per vault, perché il motore di archiviazione ne usa per scritture e compattazioni. Oltre 100 vault non è misurato.

### Conferma 3 · togliere una nota sbagliata

**Oggi non si può togliere, in nessun modo previsto dal programma.** Ho provato con una nota con un finto segreto:

| Passo | Risultato |
|---|---|
| Reimportare la stessa chiave con il testo corretto | La vista corrente non trova più il segreto nei passaggi. |
| Leggere la revisione precedente (`get_raw_blob` o `corpus_search` con `revision`) | Il segreto si legge ancora: è la storia. |
| Il vecchio documento alla revisione corrente | Resta un nodo: si legge con `get_raw_blob` e il suo UID, e la ricerca `include_native` lo trova. |
| `branch_control prune` con `keep_last_revs: 1` | Non toglie nulla (`removed_versions: 0`): le revisioni dei documenti sono protette. |
| `export` della revisione corrente e `restore` in un vault nuovo | Il pacchetto porta anche il vecchio nodo: nel vault nuovo il segreto si ritrova con `get_raw_blob` e `include_native`. |
| Byte sul disco | Il segreto resta nel journal e nelle tabelle del vault. |

L'unica via oggi è **ricreare il vault reimportando le fonti senza quella nota**, e poi cancellare la cartella del vault vecchio. Ken ha le fonti nei suoi file e nel suo SQLite. La regola resta quella di Ken: niente segreti in memoria, i segreti vanno in arco-vault. Una cancellazione vera (togliere un documento, la sua storia e i suoi byte) è una funzione da progettare, non c'è in questo rilascio.

## Misure

### 500 note brevi, rifatte su questo rilascio

Un vault, 10 agenti con il proprio scope (registrati a processo acceso), 500 note di circa 300 byte in quegli scope, una relazione `agente → ha_nota → nota` per nota, brotli 11. Processo MCP stdio tenuto aperto, durabilità `buffer`. I tempi sono andata e ritorno su stdio, misurati dal client Python.

| Misura | v0.3.0 | v0.2.1 (stessa prova, senza scope e senza compressione) |
|---|---|---|
| Creazione e apertura del vault | 411 ms | 391 ms |
| Memoria del processo: vuoto · dopo 500 scritture · dopo letture e compressione | 6,8 · 13,4 · 17,9 MB | 8,5 · 14,3 · 17,9 MB |
| Una scrittura `corpus_import` | 0,20 ms (p50), 0,31 (p95), 0,68 (max); 500 in 0,11 s | 0,2 · 0,3 · 0,45 ms |
| Ricerca, processo caldo | prima 3,0 ms; poi 0,06 (p50), 0,08 (p95) | 3,3 ms; 0,06 · 0,11 |
| Ricerca con il contesto di un agente, 10 agenti a turno | 1,19 ms (p50), 1,41 (p95) | — |
| `corpus_entity_relations`, 50 note di un agente | 0,47 ms (p50), 0,78 (p95) | — |
| Lettura di un originale `get_raw_blob` | 0,05 ms (p50), 0,08 (p95) | 0,05 · 0,07 |
| Processo appena avviato: memoria · prima ricerca · memoria dopo | 4,7 MB · 58 ms · 11,6 MB | 7,8 MB · 60 ms · 13,6 MB |
| Compressione in background | 1.010 originali (500 note e 510 entità), 173 KB → 100 KB, 510 lasciati non compressi perché non si riducevano, 0,5 s, una compattazione | — |
| Disco: dati (`keyspaces`) | 1,68 MB con brotli 11; 1,65 MB con solo LZ4 | — |
| Disco: journal | da 3,9 MB a 64 MiB (preallocato mentre il vault è aperto) | 4,4 MB |
| `export` dalla CLI | 90 ms, pacchetto da 1,1 MB | 78 ms, 1,25 MB |

**Con note brevi la compressione non riduce lo spazio.** Gli originali piccoli non si comprimono e i dati restano intorno a 1,7 MB. A dominare è il journal, che il motore prealloca fino a 64 MiB per vault aperto. La compressione serve per originali grandi, come qui sotto.

La ricerca con il contesto di un agente costa circa 1,2 ms perché ogni contesto diverso ha un proprio indice in memoria, e il processo ne tiene 8 per vault. Con 10 agenti a turno l'indice si ricostruisce. Su 500 note costa poco; su un vault grande il costo cresce (vedi i limiti).

### Originali grandi: la casella di posta del titolare

19.157 mail, ogni allegato come documento proprio con il file decodificato come originale: 28.467 documenti, 2,73 GB di originali.

| Misura | Valore |
|---|---|
| Import | 97 s |
| Compressione in background (brotli 11) | 1.840 s; 83.950 originali compressi, 33.475 lasciati così (immagini e PDF già compressi) |
| Vault finale | 3,41 GB, contro 6,31 GB dell'archivio `.eml` |
| Verifica | 9.306 allegati su 9.306 identici byte per byte (sha256), letti dal vault |
| Reimport | 0 scritture |

Fonte: `graph-r12-zstd-20261207-195707/prova-allegati-import-3.log`.

### Prove del workspace

`cargo test --workspace --locked` su Windows 11: **138 superati, 0 falliti**. `cargo clippy --workspace --all-targets -- -D warnings` e `cargo fmt --check` sono puliti. Log in `cargo-test.log` e `clippy.log`, nella cartella di log del rilascio.

## Limiti noti

Ken parte da qui.

| Limite | Effetto | Ripiego |
|---|---|---|
| Una nota scritta non si può togliere (conferma 3). | La versione sbagliata resta leggibile per UID, con `include_native`, nella storia e nell'export. | Niente segreti in memoria. Se succede, ricreare il vault reimportando le fonti. |
| Un vault ha un solo processo proprietario. | Un secondo processo riceve l'errore di vault occupato, con chi lo tiene. | Un solo arco-graphd, per esempio figlio di Ken; gli altri programmi passano da lui (stdio o HTTP locale). |
| Un vault che non è nella configurazione richiede il riavvio. | `vault not authorized`. | Dichiarare in anticipo i vault con `"create": true`. |
| Le sessioni si leggono all'avvio. | Una sessione nuova, per esempio per un agente, richiede il riavvio. | Una sola sessione di Ken con `all_scopes` e `context` per chiamata. |
| Tetti senza pagine successive: `corpus_search` 200 passaggi, `corpus_entity_relations` 1.000 relazioni, `corpus_paths` 100 percorsi (sperimentale). | Oltre il tetto arriva `truncated: true`, ma non c'è un modo per chiedere «i successivi». | Restringere la domanda con predicato, direzione e contesto. |
| Con `limit` più piccolo del totale, `corpus_entity_relations` restituisce le prime relazioni nell'ordine interno, non in ordine alfabetico. | Con `"limit":2` sulla scheda ISS-025 sono arrivate `ha_fatto` e `prossimo_passo`. | Filtrare per `predicate` quando serve un tipo preciso. |
| La ricerca è lessicale. | Parole nello stesso passaggio, senza sinonimi né lingue. | Riformulare, oppure `corpus_knowledge_path` (sperimentale, non misurato sulla memoria di Ken). |
| Ogni contesto di lettura diverso ha un proprio indice di ricerca, 8 per vault. | Con più di 8 agenti a turno l'indice si ricostruisce: 1,2 ms su 500 note, circa 2,5 s su 390.091 segmenti. | Raggruppare le letture per agente, oppure leggere con il contesto pieno e filtrare in Ken. |
| `export` richiede una sessione che vede tutti i documenti del ramo. | Altrimenti: `export needs a session that sees every document of the branch`, e nessun file. | Esportare con la sessione di Ken (`all_scopes`). |
| Circa 4 thread per vault aperto. | 100 vault: 401 thread, 72 MB. | Smontare i vault dei progetti fermi (`vault_unmount`). |
| Il journal è preallocato fino a 64 MiB per vault aperto. | Lo spazio sul disco di un vault piccolo è dominato dal journal. | Nessuno in questo rilascio. |
| Una volta, durante la compressione in background della casella di posta, il motore ha segnalato un `ChecksumMismatch` (E14). | Il giro successivo è riuscito e tutti gli allegati sono risultati identici. Non si è ripetuto nella prova successiva; la causa non è nota. | `vault_status.originals.progress.error` lo mostra. |
| L'identità di un'entità comprende la sua classificazione. | La stessa «decisione X» nello scope 0 e nello scope di un agente sono due entità. | Ciò che deve unire più agenti va nello scope 0. |
| Alcuni errori della CLI escono nella forma interna di Rust. | Per esempio `Error: AclBranchViolation` per una nota fuori dalla politica del ramo. | Il significato è nel contratto. |
| Il programma non è firmato; provato solo su Windows. | — | Verificare lo sha256 allegato. |

## Che cosa non c'è, come concordato

Transazioni su più chiamate, scrittura condizionale, letture per campo, ricerca per significato (E5), federazione per Ken, cancellazione di un documento. I dati di Ken e di arco-mr restano su SQLite; se ne riparla con le misure del passo 3.

## Modifiche al contratto rispetto alla v0.2.1

Le modifiche sono compatibili: chiamate e campi in più. Un adattatore scritto per la v0.2.1 continua a funzionare.

**Nuovi:**
- `corpus_entity_relations`;
- campo `context` per chiamata;
- `all_scopes` sul permesso;
- `main_branch_ring` sul vault;
- `truncated` in `corpus_search` e `corpus_relations`, e `node_uids_truncated`;
- l'errore di vault occupato con il nome di chi lo tiene;
- il file `arco-graphd-owner.json` nella cartella del vault.

**Da sperimentali a stabili:** `max_request_bytes`, errore `-32600`, `original_base64`, `originals_compression`, `native_text_max_bytes`, `vault_pack_originals`, `vault_status.originals`.

**Cambiato:** il messaggio di `export` per una sessione che non vede tutto il ramo (prima: `missing native original`).
