# Arco Graph · Contratto per i consumatori

Questa nota indica a un prodotto che usa arco-graph, come arco-ken, su quali parti può contare. Il riferimento è il ramo `main` oppure un tag `vX.Y.Z`. Il ramo `dev` cambia di continuo e serve solo allo sviluppo.

Usarlo come memoria (documento interno) · [Nota di rilascio v0.8.0](rilascio-v0.8.0.md) · [Limiti](limiti.md) · [Cancellazione](cancellazione.md) · [Uso di arco-graphd](uso-arco-graphd.md) · [Log in righe JSON](log.md) · [Specifica tecnica](specifica_tecnica_arco_graph.md)

## Versioni

Ogni tag corrisponde a un commit di `main` con i test del workspace superati.
- La prima versione di riferimento è `v0.1.0`. La versione corrente è **`v0.15.1`**.
- Fino alla 1.0, un cambiamento incompatibile del contratto stabile, o un gruppo di chiamate nuove, incrementa la versione minore (per esempio da 0.2 a 0.3). Le correzioni compatibili incrementano la patch.
- Ogni nuovo tag riporta nel messaggio le modifiche al contratto.
- Dalla `v0.2.1` la versione dei crate e quella dichiarata da `arco-graphd` in `serverInfo` coincidono con il tag.
- Dalla `v0.3.0` la release su GitHub allega `arco-graphd.exe` per Windows x64 con il suo sha256.
- Il consumatore decide quando aggiornare il proprio adattatore.

## Sul ramo, non ancora rilasciato

**Strati, copia in sola lettura.** In un vault iscritto a uno strato che questo computer non pubblica, le chiamate che cambiano il contenuto (scritture, `corpus_purge`, `corpus_sequence_restore`, `branch_control` non di lettura) rispondono con l'errore `layer_read_only`, che nomina il quaderno in cui scrivere. Letture invariate. Nessun cambiamento per i vault senza iscrizione.

## On the branch, not released yet

**Layers, read-only copy.** In a vault subscribed to a layer that this computer does not publish, the calls that change content (writes, `corpus_purge`, `corpus_sequence_restore`, non-read `branch_control`) answer with the `layer_read_only` error, which names the notebook to write in. Reads are unchanged. Vaults without a subscription are not affected.

## Stabile

Sulle chiamate seguenti il consumatore può costruire il proprio adattatore. Sono disponibili con gli stessi nomi e parametri dalla CLI (`arco-graphd cli … call`), da MCP su stdio e da JSON-RPC su HTTP locale.

| Area | Chiamate |
|---|---|
| Vault | `vault_mount`, `vault_status`, `vault_unmount`, `scope_register`, `vault_pack_originals` |
| Grafo | `graph_put_batch`, `graph_get_node`, `graph_get_edge`, `graph_update_node`, `graph_traverse`, `graph_pattern_intersect`, `graph_index_motif`, `graph_orthogonal_guard` |
| Originali | `get_raw_blob` |
| Rami | `branch_control` con `list`, `fork`, `merge`, `discard`, `pin`, `diff`; `prune` richiede il permesso di gestione e una finestra esplicita |
| Documenti | `corpus_import` (con `expected` dalla v0.6.0), `corpus_transaction` e `corpus_document` (dalla v0.6.0), `corpus_sequence` e `"sequence"` nelle operazioni (dalla v0.7.0), `corpus_search`, `corpus_traverse`, `corpus_relations`, `corpus_entity_relations`, `corpus_purge` (dalla v0.4.0, permesso di gestione) |
| Comandi locali | `import`, `derive`, `sync`, `export`, `restore`, `reindex-search`, `hash-token`, `verify` (dalla v0.4.0), `rebuild` (G13, dopo la v0.10.0) |

Sono stabili anche:
- il formato della configurazione;
- i permessi delle sessioni: `write`, `manage`, anelli e scope, `all_scopes`;
- il campo `context` di ogni chiamata;
- le citazioni alle fonti;
- il formato del pacchetto snapshot v2.

## Dopo la v0.15.1 · ritiro dei documenti / document retirement

Non rilasciato. / Not released.

- `retire-knowledge` e `restore-retired` valgono anche per i documenti: la chiave è quella del vault (`scoperta/x`) o quella della cartella (`<project>:documento/scoperta/x`). Un documento ritirato esce da lettura, ricerca, selezione per campi e relazioni; il ritiro e il ripristino viaggiano con lo scambio come quelli delle note. Scrivere di nuovo la stessa chiave nello stesso vault crea un documento nuovo. La 0.15.x legge la cartella ma **ignora** il ritiro di un documento: per farlo arrivare serve questa versione sulle due copie.
- `retire-knowledge` and `restore-retired` also take documents, by the vault key (`scoperta/x`) or the folder key (`<project>:documento/scoperta/x`). A retired document leaves reads, search, field selection and relations; retirement and restore travel with the exchange like those of notes. Writing the same key again in the same vault makes a new document. 0.15.x reads the folder but **ignores** a document retirement: both copies need this version.

Con tre o più copie una copia rimasta indietro può ancora riportare in vita ciò che era stato ritirato: lo chiude il contratto degli strati (generazione, un solo computer che pubblica). / With three or more copies a lagging one can still bring back what was retired; the layers contract (generation, a single publishing computer) closes this.

## v0.16.0 · strati e chiavi nelle zone condivise / layers and keys in shared zones

- Una chiave vietata già presente in un vault (scritta da una versione che la accettava) non viene ripetuta nell'errore di esportazione: è indicata con un codice `@` di 12 cifre, e `retire-knowledge VAULT @codice` la ritira, anche se il vault conserva la storia. Il ritiro di una chiave vietata, o diversa solo per maiuscole da una chiave viva, non viene scritto nella cartella: quella chiave non può esserne un file. La storia del vault conserva ciò che è ritirato: un segreto vero va cambiato, e `corpus_purge` lo toglie del tutto da un documento. Limiti: un valore dichiarato segreto dopo essere già uscito in una cartella non porta il ritiro alle altre copie; il nome di un'entità o di una sequenza non ha codice: si riscrive il documento che lo porta (per le sequenze non c'è un rimedio).
- A forbidden key already in a vault (written by a version that accepted it) is not repeated by the export error: it is named by a `@` code of 12 digits, and `retire-knowledge VAULT @code` retires it, also when the vault keeps its history. The retirement of a forbidden key, or of one that differs only by case from a live key, is not written to the folder: that key cannot be a file of it. The vault history keeps what is retired: a real secret must be changed, and `corpus_purge` removes a document for good. Limits: a value declared secret after it has left in a folder carries no retirement to the other copies; the name of an entity or of a sequence has no code: rewrite the document that carries it (there is no remedy for sequences).

## v0.15.2 · backup su stdio / backup over stdio

Cambio di comportamento. / Behaviour change.

- Su `stdio`, `vault_backup` non ferma più le altre richieste: la copia gira a parte (una alla volta) e **la sua risposta può arrivare dopo quelle di richieste mandate dopo**. Il consumatore abbina le risposte per `id` (JSON-RPC). Alla fine dell'ingresso il processo attende la copia. Una copia interrotta resta senza manifest e non si ripristina.
- Over `stdio`, `vault_backup` no longer holds back other requests: the copy runs aside (one at a time) and **its reply may arrive after those of later requests**. Consumers pair replies by `id` (JSON-RPC). At the end of the input the process waits for the copy. An interrupted copy has no manifest and cannot be restored.

## v0.15.1 · conflitto di solo arco / edge-only conflict

- Correzione: rispondere `theirs` (modo o `--take`), o unire il ramo `conflitto/<chiave>`, quando il nodo è cambiato solo nel vault e il conflitto è su un arco, aggiunge l'arco e non riscrive il nodo. La 0.15.0 perdeva la modifica del vault: non usarla.
- Fix: taking `theirs` (mode or `--take`), or merging the `conflitto/<key>` branch, when the node changed only in the vault and the conflict is on an edge, adds the edge and does not rewrite the node. 0.15.0 lost the vault change: do not use it.

## v0.15.0 · ritiri e modi di importazione / retirements and import modes

- Comandi `retire-knowledge` e `restore-retired` (gestione); l'esportazione della conoscenza può contenere voci `stato: ritirata`, che la 0.14.0 non legge: una cartella con ritiri o ripristini dichiara il formato `arco-conoscenza/2` (o `arco-conoscenza-testo/2`) e la 0.14.0 la rifiuta per intero.
- `retire-knowledge` and `restore-retired` commands (management); exported knowledge may hold `stato: ritirata` entries, which 0.14.0 cannot read: a folder with retirements or restores declares format `arco-conoscenza/2` (or `arco-conoscenza-testo/2`) and 0.14.0 refuses it as a whole.
- **Cambia il predefinito:** `import-conoscenza` senza `--mode` non scrive più, mostra solo il confronto (`preview`). Per scrivere serve `--mode ours|theirs|merge|branch`; `merge` è il comportamento di prima. Vedi [modi di importazione](importazione.md).
- **The default changes:** `import-conoscenza` without `--mode` no longer writes, it only compares (`preview`). Writing needs `--mode ours|theirs|merge|branch`; `merge` is the previous behaviour. See [import modes](importazione.md).

## v0.14.0 · backup e ripristino / backup and restore

- Chiamata nuova `vault_backup` (permesso di gestione, argomento facoltativo `keep`) e comando `restore-backup`; `import-conoscenza` fa prima il backup di ogni vault che scrive e lo riporta in `backup`. Vedi [backup](backup.md).
- New `vault_backup` call (management, optional `keep`) and `restore-backup` command; `import-conoscenza` first backs up every vault it writes and reports it in `backup`. See [backup](backup.md).

## v0.13.1 · nomi inglesi / English names

- Il comando `declare-secret` affianca `dichiara-segreto`; l'esito di `export-conoscenza` dà anche `relativized_paths` (`key`, `field`) oltre a `percorsi_resi_relativi`. I nomi vecchi restano almeno fino alla v0.15.0; la rimozione sarà dichiarata in una nota di rilascio.
- The `declare-secret` command sits next to `dichiara-segreto`; the `export-conoscenza` report also gives `relativized_paths` (`key`, `field`) besides `percorsi_resi_relativi`. The old names stay at least until v0.15.0; removal will be declared in a release note.

## v0.13.0 · divieti di esportazione / export prohibitions

- **Incompatibile.** `export-conoscenza` (E1 ed E2) non scrive nulla se trova un segreto o un percorso assoluto fuori dal repository; l'errore dà file, nodo, campo e tipo, mai il valore. I percorsi dentro il repository diventano relativi ed elencati in `percorsi_resi_relativi`. Regole in [uso di arco-graphd](uso-arco-graphd.md).
- **Breaking.** `export-conoscenza` (E1 and E2) writes nothing when it finds a secret or an absolute path outside the repository; the error gives file, node, field and kind, never the value. Paths inside the repository become relative and are listed in `percorsi_resi_relativi`.
- `arco-graphd --help`; un comando sconosciuto e una configurazione che non si apre sono nominati su stderr. / Unknown commands and unopenable configurations are named on stderr.

## v0.12.0 · conoscenza condivisa

- **Zona condivisa** (K2). `"shared_zone": true` in una voce di `vaults` limita il vault agli anelli Public e Operational: documenti, nodi, rami e restore. Una scrittura più alta è rifiutata senza scrivere niente. L'errore JSON-RPC è **`-32011`**, con il testo `shared zone: ring <anello> is refused, a shared zone accepts only Public and Operational` e `data: {"refused":"shared_zone","ring":<anello>}`; in MCP gli stessi dati sono in `structuredContent`. Il vault non si monta come zona condivisa se `main_branch_ring` o un suo ramo sono più alti di Operational, o se contiene già un documento o un nodo più alto, in qualunque ramo o revisione: `-32011` con `data: {"refused":"shared_zone","above":N,"first":[…]}` (i primi 20 nomi, solo a una sessione con `manage`; alle altre solo il numero). Senza l'impostazione, tutto è come prima ([uso](uso-arco-graphd.md#configurazione)).
- **Project del vault ed export E1** (K3a). `vault_set_project {vault, project, replace?}` (permesso `manage`) mette il project. `vault_status` lo dice in `project` mentre il vault è montato. `cli export-conoscenza VAULT REPO` scrive i nodi con chiave e i documenti del project (K3b: i documenti del piano sono di `arco-plan`, le entità vanno per chiave dentro i documenti) in `REPO/conoscenza/arco/`, in JSON canonico ([uso](uso-arco-graphd.md)). Rifiuta senza scrivere niente se nel vault c'è anche un solo documento o nodo sopra Operational. **Un'incompatibilità**: le chiavi di documento che cominciano con `arco-graph/` sono riservate al vault, e una scrittura lì è rifiutata. Nei rami remoti di arco-ken, arco-plan e arco-vault nessun codice le usa (ricerca del 12 dicembre 2026).
- **Import E1 su un vault vuoto** (K3c). `cli import-conoscenza VAULT REPO` (permesso `manage`) riscrive una cartella E1 in un vault vuoto: export → import → export dà gli stessi byte. Controlla tutto prima di scrivere e rifiuta senza scrivere niente. Gli archi verso altri project li elenca in `archi_esterni` e non li scrive ([uso](uso-arco-graphd.md)).
- **Chiave stabile dei nodi** (K1). `graph_put_batch` accetta `key` in ogni nodo. `graph_get_node` legge per `key` oppure per `uid`; per UID risponde come prima, più `key` quando il nodo ne ha una. I nodi con chiave viaggiano anche nell'export `.arcopack` e nel restore. Dettagli in [uso-arco-graphd.md](uso-arco-graphd.md).

## Dopo la v0.10.0 · sul ramo `claude/plan-in-graph`

Non rilasciato. Niente di incompatibile: si aggiungono solo due metodi, e il catalogo MCP ha due strumenti in più.
- **`cache_mb`** (G10, configurazione di un vault): MiB della cache dei blocchi, da 1 a 65.536, predefinito 64 (prima era fissa a 32). Con N vault grandi la memoria può arrivare a N × `cache_mb`. `vault_status` ha il campo nuovo `cache_bytes`: la cache del vault montato, `null` se non è montato. I vault nuovi hanno indice e filtro a blocchi piccoli; i dati e il formato dei documenti non cambiano, e un vault creato prima si apre come prima. Un arco-graphd v0.10.0 rifiuta il campo `cache_mb`, perché non lo conosce.
- **`cli rebuild VAULT DESTINAZIONE`** (G13, gestione, solo dalla riga di comando): ricostruisce un vault voce per voce in una cartella nuova, a servizio fermo. Chiavi, UID, revisioni e storia restano identici, quindi un consumatore non vede differenze, se non nella velocità. Il vecchio vault resta com'è ([uso](uso-arco-graphd.md#ricostruire-un-vault-cli-rebuild-g13)).
- **`corpus_documents`** (G9, lettura): `keys` (da 1 a `limits.transaction_operations`) e `originals` facoltativo. Per ogni chiave, nell'ordine, dà quello che dà `corpus_document`; tutte le chiavi si leggono nella stessa vista, con una `revision` sola. `original_base64` arriva solo con `originals: true`. Rifiuta i campi sconosciuti ([uso](uso-arco-graphd.md#più-documenti-insieme-e-versione-attesa-dalla-v060)).
- **`corpus_sequence_restore`** (G7, gestione): ricrea una sequenza da documenti già numerati nella chiave, con `sequence`, `last` ed `entries: [{number, key}]`, più `branch` facoltativo. La riga numerata successiva prende `last + 1`. I rifiuti sono quelli del ripristino da un pacchetto, più tre casi: un numero o una chiave che compaiono due volte in `entries`, e `last` 0 ([uso](uso-arco-graphd.md#ripristinare-una-sequenza-da-un-altro-archivio-dopo-la-v0100-g7)).

## Novità della v0.10.0 · stabili

Tre incompatibilità, segnate qui sotto:
- i campi che una chiamata di scrittura dei documenti non conosce ora sono rifiutati, mentre prima erano ignorati (G2b);
- un documento cambiato risponde con il codice `-32010`, prima era `-32000`; il messaggio non cambia (G3);
- `corpus_traverse` dà le righe in un ordine nuovo, dichiarato, con al più `limits.relations` righe e `truncated` (G5).

Un adattatore che manda solo campi noti, riconosce il conflitto dal testo e da `corpus_traverse` non si aspetta né l'ordine di prima né tutte le righe senza tetto riceve le stesse risposte di prima ([nota di rilascio](rilascio-v0.10.0.md)).

- **`guards`** in `corpus_transaction`: `[{key, expected}]`, i documenti letti e non scritti, controllati nello stesso turno delle scritture. Se uno non torna, l'errore è lo stesso di `expected`, con la chiave della guardia. Un documento fuori dalla sessione vale come assente. Le operazioni più le guardie stanno in `limits.transaction_operations`. Senza `guards`, tutto è come prima.
- **guardia su una ricerca** (G11, sul ramo `claude/plan-in-graph`): in `guards` anche `{select:{kind, where}, revision}`. Le entità della ricerca alla testa devono essere quelle alla revisione data, viste dalla chiamata. Se non lo sono, il conflitto ha lo stesso codice `-32010` e lo stesso testo, con la chiave `select:<kind>`; in `data` ci sono anche `guard`, `revision`, `entered` e `left`. Un arco-graphd v0.10.0 rifiuta questa guardia; la si riconosce in `tools/list` dalla proprietà `select` negli items di `guards`.
- **Campi sconosciuti rifiutati** (incompatibile):
  - `corpus_transaction` rifiuta un campo che non conosce prima di leggere o scrivere, con l'errore `corpus_transaction does not take the field <nome> (…)`;
  - il `document` di `corpus_import` e di ogni operazione rifiuta i campi che non conosce (`unknown field …`).
  - Fino alla v0.9.2 erano ignorati. Per esempio `guards` dato a una v0.9.2 passa senza effetto: chi usa le guardie controlla prima `tools/list`.
- **Conflitto strutturato** (G3): un documento cambiato sotto una scrittura, per `expected` o per una guardia, è l'errore JSON-RPC **`-32010`**, con `data: {"conflict":"document_changed","key":…,"active":<uid>|null}`. `active` è null quando il documento è assente o la sessione non lo vede. Il messaggio resta quello di prima (`document <chiave> changed: active version is <uid>`, o `is absent`). In MCP, `tools/call` porta gli stessi dati in `structuredContent`, insieme a `isError`. Ogni altro rifiuto resta `-32000`, senza `data`. La CLI scrive solo il testo, come prima.
- **`corpus_traverse` ordinato e limitato** (G5, incompatibile per l'ordine):
  - ogni riga ha `distance`: 1 per un arco del nodo di partenza, poi uno in più a ogni passo, contando il passo in cui la relazione è stata raggiunta la prima volta;
  - l'ordine è distanza, poi soggetto (tipo, nome), predicato, oggetto (tipo, nome), e non dipende dagli UID: due vault con lo stesso contenuto rispondono nello stesso ordine. Gli UID decidono solo fra due entità con lo stesso tipo e nome;
  - `limit`, da 1 a `limits.relations` (1000 se non lo imposti), taglia in quell'ordine, e `truncated` dice se c'erano altre righe. Senza `limit` valgono `limits.relations` righe;
  - fino alla v0.9.2 le righe erano tutte, in ordine di UID, senza `distance` né `truncated`.
- **`keep_history`** per vault: con `true`, `corpus_purge` e `branch_control` `prune` sono rifiutati anche alla gestione. `discard` di un ramo secondario resta ammesso: l'impostazione protegge da purge e prune, non rende il vault immutabile.

## Novità della v0.9.2 · stabili

Nessuna chiamata tolta o cambiata; formato del vault e configurazione invariati ([nota di rilascio](rilascio-v0.9.2.md)).

- **Log in righe JSON** (ISS-028 · L4): con `ARCOML_LOG_DIR` arco-graphd scrive i suoi eventi in `<ARCOML_LOG_DIR>/arco-graph/arco-graph-AAAAMMGG.jsonl`, secondo la regola comune dei log dei prodotti. Senza la variabile non cambia niente. Formato, variabili ed eventi: [log.md](log.md).
- **Messaggi della ricerca semantica.** Nella ricerca semantica cambia il testo di quattro messaggi d'errore: tolto «local C1», il nome di quando il codificatore era in Python. Le chiamate e le risposte riuscite non cambiano.

| Prima | Ora |
|---|---|
| `local C1 encoder timed out` | `semantic encoder timed out` |
| `local C1 inference failed` | `semantic encoder failed` |
| `local C1 encoder unavailable` | `semantic encoder unavailable` |
| `cannot start the local C1 connector; check its configuration` | `cannot start the semantic encoder connector; check its configuration` |

Cambia anche la descrizione di `corpus_knowledge_path` nel catalogo MCP: ora è «Rank visible passages by semantic similarity and follow documented relations to their sources». Chi riconosce gli errori dal testo deve aggiornare le stringhe.

## Novità della v0.9.1 · stabili

Solo struttura: stesse chiamate, stesse risposte, stesso catalogo MCP, stesso formato del vault e stessa configurazione (provati col programma della v0.9.0, [nota di rilascio](rilascio-v0.9.1.md)). Cambia l'ordine di due controlli, e quindi il messaggio, solo in due casi d'errore:

- `vault_mount`, `vault_unmount`, `vault_pack_originals` e `corpus_purge` senza permesso di gestione rispondono «management permission required» anche quando i parametri sono sbagliati.
- Un metodo inesistente chiamato con la CLI `call` risponde «unknown method» prima di ogni altro controllo.

## Novità della v0.9.0 · stabili

Nessuna chiamata tolta o cambiata; formato del vault invariato (provato con la v0.8.0, [nota di rilascio](rilascio-v0.9.0.md#compatibilità-con-la-v080)). Cambia solo la configurazione della ricerca semantica:

- **`connectors`** alla radice: gli strumenti esterni (programma e argomenti), collegati col [connettore](connettore.md), protocollo 1.
- **`semantic.connector`** nella voce del vault: lo strumento che codifica, per esempio il plugin `arco-e5`.
- **Tolti `semantic.python` e `semantic.model`:** una configurazione che li ha non si avvia. [Come si passa](rilascio-v0.9.0.md#passare-dalla-v080)

## Novità della v0.8.0 · stabili

Nessuna chiamata tolta o cambiata: un adattatore scritto per la v0.7.0 riceve le stesse risposte (provato, [nota di rilascio](rilascio-v0.8.0.md#per-ken-che-cosa-cambia)).

- **`subject` e `fields`** nel documento di `corpus_import` e delle operazioni di `corpus_transaction`: l'entità che il documento descrive e i suoi campi (testo, intero, booleano, `null`), legati alla versione. `corpus_document` li restituisce.
- **`field_indexes`** nella voce del vault: i campi indicizzati; l'indice si costruisce al montaggio anche sui documenti già scritti.
- **`corpus_select`**: le entità di un tipo (`kind`, obbligatorio) che soddisfano una condizione su campi e relazioni, a pagine con `after` e `next_after`. **`corpus_field_values`**: i valori di un campo con i conteggi.
- **Export e restore** portano i campi nel campo `fields` dei documenti del pacchetto.
- **Quattro differenze con la v0.7.0:** rifiuta `field_indexes` nella configurazione; un documento cambiato con lei perde i campi; un suo `corpus_purge` lascia sul disco soggetto e campi; non ripristina un pacchetto con campi.

Uso: [uso-arco-graphd.md](uso-arco-graphd.md#campi-indice-per-valore-e-corpus_select-dalla-v080).

## Novità della v0.7.0 · stabili

Nessuna chiamata tolta o cambiata: un adattatore scritto per la v0.6.0 riceve le stesse risposte (provato, [nota di rilascio](rilascio-v0.7.0.md#per-ken-che-cosa-cambia)).

- **Sequenza.** Un'operazione di `corpus_transaction` con `"sequence": "<nome>"` numera un documento nuovo con il numero successivo, senza buchi; `{n}` nella chiave e nel titolo diventa il numero. Solo sul ramo `main`.
- **`corpus_sequence`.** I documenti di una sequenza dopo il numero `after`, a pagine con `next_after`.
- **Export e restore** portano le sequenze nel campo `sequences` del pacchetto; la risposta di `restore` le elenca. Dopo la v0.11.0 la risposta ha anche `sequence_names`: per ogni sequenza, `{"origin": nome nel pacchetto, "restored": nome con cui continuarla}`. Un nome che sotto lo spazio dei nomi supererebbe 256 byte si ripristina come `<spazio>/h/<blake3 del nome>` (131 byte); `sequences` resta un elenco di stringhe. Un ripristino finito scrive sul suo ramo `arcopack` la nota `completo: D documenti, N nodi, A archi, S sequenze` (in `outcome_note`). Un ramo `arcopack` attivo senza nota è un ripristino interrotto (arresto, kill, corrente): `branch_control list` lo segna con `incomplete: true`, `vault_status` di un vault montato ne dà i numeri in `incomplete_restores`, il `restore` dopo li dice in `incomplete_restores` e con un avviso su stderr, e `branch_control merge` lo rifiuta. Si scarta con `branch_control discard` e si rifà il ripristino. Un ramo `arcopack` attivo fatto con la v0.11.0 o prima non ha la nota: anche quello conta come interrotto.
- **Due differenze con la v0.6.0:** un `corpus_purge` fatto con la v0.6.0 lascia nella sequenza la chiave del documento (non il contenuto); un pacchetto con sequenze non si ripristina con la v0.6.0.

Uso: [uso-arco-graphd.md](uso-arco-graphd.md#documenti-numerati-la-sequenza-dalla-v070).

## Novità della v0.6.0 · stabili

Nessuna chiamata tolta o cambiata: un adattatore scritto per la v0.5.0 riceve le stesse risposte (provato, [nota di rilascio](rilascio-v0.6.0.md#per-ken-che-cosa-cambia)).

- **`corpus_transaction`.** Più documenti in un turno, un batch e una revisione: tutti o nessuno. Ogni operazione ha i campi di `corpus_import`.
- **`expected`** in `corpus_import` e in ogni operazione di `corpus_transaction`: l'UID della versione attiva, oppure `"absent"`. Se non corrisponde non si scrive niente e l'errore è `document <chiave> changed: active version is <uid>` (o `is absent`).
- **`corpus_document`.** La versione attiva di una chiave, con il suo UID; `"document": null` se la chiave non c'è o la sessione non la vede.
- **`purges`** (dalla versione dopo la 0.16.3): `corpus_document`, `corpus_documents` e `vault_status` (di un vault montato) danno un intero, 0 se il vault non ha mai avuto purge né ripristini. Cambia e cresce a ogni `corpus_purge`, nella stessa transazione, senza una nuova `revision`; un ripristino da copia (`restore`) lo porta sopra ogni valore già dato, finché l'orologio della macchina non torna indietro. Non è un conteggio. **Chi tiene in memoria delle letture le tiene solo se `revision` e `purges` sono tutti e due uguali a quelli visti**, altrimenti le butta: vale anche se i file del vault sono stati rimessi a mano da una copia, dove il numero può tornare indietro. Le ricostruzioni e le copie di sicurezza lo conservano; la 0.16.3 apre un vault che lo ha e non lo aggiorna: una purge fatta con la 0.16.3 non lo cambia.
- **`limits.transaction_operations`** (100, da 1 a 10.000).

Uso: [uso-arco-graphd.md](uso-arco-graphd.md#più-documenti-insieme-e-versione-attesa-dalla-v060).

## Novità della v0.5.0 · stabili

Nessuna chiamata tolta; negli schemi c'è solo il campo facoltativo `offset` in più. Con la configurazione di prima un adattatore scritto per la v0.4.0 riceve le stesse risposte, più `next_offset` quando una risposta è tagliata (provato, [nota di rilascio](rilascio-v0.5.0.md#per-ken-che-cosa-cambia)).

- **Pagine successive.** `corpus_search`, `corpus_similar`, `corpus_relations`, `corpus_entity_relations`, `corpus_document_links` e `corpus_paths` accettano `offset` e rispondono con `next_offset` finché ci sono altri risultati; in `corpus_search` con `include_native` anche `node_uids_next_offset`. Per leggere tutto si ripassa `next_offset` con la stessa `revision`.
- **Limiti impostabili.** Blocco `limits` alla radice, `originals_compression.threads`, `semantic.timeout_secs`, campi di `https` e `federation.limits`, con i valori della v0.4.0 come predefiniti: [limiti.md](limiti.md).
- **Errori della CLI.** Il messaggio, senza la forma interna di Rust e senza virgolette: `Error: vault not authorized`.

## Novità della v0.4.0 · stabili

Nessuna chiamata tolta o cambiata: un adattatore scritto per la v0.3.0 funziona senza modifiche, e un vault scritto dalla v0.3.0 si apre con la v0.4.0 (provato, [nota di rilascio](rilascio-v0.4.0.md#per-ken-che-cosa-cambia)).

- **`corpus_purge`** (`{"vault","key"}`, permesso di gestione, senza `context`). Toglie una chiave di documento da ogni ramo, revisione ed export, con le entità nominate solo da lei. Che cosa resta sul disco e come non lasciare nessun byte: [cancellazione.md](cancellazione.md).
- **`verify`** (`arco-graphd cli CONFIG SESSIONE verify VAULT`, permesso di gestione). Legge ogni voce del vault e ricontrolla gli originali; esce con 1 se trova voci danneggiate.
- **Federazione HTTPS.** Una richiesta rifiutata riceve sempre il suo codice (403, 404, 401), anche su Windows.

## Novità della v0.3.0 · stabili

Ciò che serve a Ken per usare arco-graph come memoria. Dettagli, misure e limiti nella [nota di rilascio](rilascio-v0.3.0.md).

- **Contesto per chiamata.** Ogni chiamata, tranne `vault_mount`, `vault_unmount`, `vault_status`, `vault_pack_originals` e `graph_federation_probe`, accetta un campo `context` con `max_ring` e `allowed_scopes`.
  - Il campo restringe la sessione, non la allarga mai. Uno scope o un anello che la sessione non ha produce un errore.
  - Vale per le letture e per le scritture: un documento fuori dal contesto della chiamata viene rifiutato.
- **Scope registrati mentre il processo è acceso.** Con `"all_scopes": true` nel permesso, una sessione vede tutti gli scope del vault, anche quelli registrati con `scope_register` dopo l'avvio.
- **Ramo principale aperto agli scope.** Con `"main_branch_ring": "<anello>"` nella configurazione di un vault, il ramo principale accetta documenti di ogni scope fino a quell'anello.
  - Chi legge vede comunque solo gli scope e gli anelli del proprio contesto.
  - L'impostazione è spenta di base: senza di essa il ramo principale accetta solo documenti `Public` dello scope 0, come nelle versioni precedenti.
  - Rende possibile la struttura «un vault per progetto, scope 0 per il condiviso, uno scope per agente».
- **Segnale di troncamento.** `corpus_search` e `corpus_relations` rispondono con `truncated`: `true` quando esistono altri risultati oltre quelli restituiti. Con `include_native`, il segnale per `node_uids` è `node_uids_truncated`.
- **`corpus_entity_relations`.** Trova un'entità da tipo e nome (`entity: {kind, name}`) e restituisce le sue relazioni con le fonti, più `entities` (gli UID trovati) e `truncated`.
  - Filtri facoltativi: `predicate` e `direction` (`Forward`, predefinito; `Reverse`; `Both`).
  - `limit` va da 1 a 1.000, predefinito 100.
- **Vault occupato.** Quando un altro processo tiene il vault, l'errore dice chi è: `vault is in use by another process: arco-graphd 0.3.0 pid 1234 (service) since 2026-12-07T22:00:00Z`. Il nome viene dal file `arco-graphd-owner.json` nella cartella del vault. Senza quel file l'errore è `vault is in use by another process`.
- **Richieste grandi.**
  - Una riga stdio o una richiesta HTTP oltre `max_request_bytes` (da 1 KiB a 1 GiB, predefinito 2 MiB) riceve l'errore JSON-RPC `-32600 "request exceeds max_request_bytes"` e la sessione continua.
  - `corpus_import` accetta l'originale come `original_base64`, in alternativa a `original`.
- **Originali compressi.**
  - Impostazioni per vault: `originals_compression` (`brotli` 0–11 oppure `xz` 0–9, in Rust puro) e `native_text_max_bytes`.
  - I processi stdio e HTTP comprimono in background; `vault_pack_originals` comprime subito.
  - `vault_status.originals` riporta codec, livello e avanzamento.
  - Ogni lettura ricontrolla lunghezza e BLAKE3.
- **Export di una vista parziale.** Un `export` fatto da una sessione che non vede tutti i documenti del ramo si ferma con `export needs a session that sees every document of the branch`.

## Novità della v0.2.0 · stabili

**Rinvii fra documenti Markdown**
- Gli import Markdown da file indicizzano i rinvii.
- Il predicato `references_document` collega le versioni autorizzate dei documenti nella revisione richiesta.
- In `corpus_import` il campo facoltativo `document_format` abilita la stessa estrazione con il valore `markdown`. Il contenuto deve essere UTF-8.
- Il servizio verifica che anello e scope del documento rientrino nel contesto di scrittura.
- Il conteggio `claims` nella ricevuta continua a riguardare le asserzioni del documento.
- I rinvii risolti si interrogano nella vista del lettore. [Guida ai rinvii](uso-arco-graphd.md#collegamenti-fra-documenti-markdown)

**Archi approvati**
- `graph_put_batch` può approvare una tripla già citata conservandone la fonte.
- Sullo stesso arco approvato, una scrittura ordinaria con proprietà predefinite preserva la decisione.
- Una richiesta che prova a sostituirla con proprietà incompatibili fallisce per conflitto, e il batch resta atomico.
- Il comportamento riguarda il replay delle scritture. Il ritiro esplicito conserva la propria semantica.

**Export e restore**
- `export` continua a produrre snapshot v2 per grafi con proprietà degli archi predefinite. Se occorrono proprietà estese, produce `arco.snapshot.v3`.
- `restore` su questa revisione accetta entrambi i formati.
- Per trasferire un arco approvato occorre un lettore v3 sul destinatario.

[Guida a export e restore](uso-arco-graphd.md#sincronizzazione-e-portabilità) · [Collaudo](risultati-approvazioni-r08.md)

## Sperimentale

Queste parti esistono ma possono cambiare senza preavviso di versione. Un consumatore che le usa le tiene dietro un'opzione disattivabile.

| Parte | Motivo |
|---|---|
| `corpus_document_links`, `document-links` e profilo `tldr` (dalla v0.2.0) | Consultazione per chiave con citazioni di riga. Gli snapshot portabili v2/v3 conservano gli originali, ma il trasferimento degli indici dei rinvii e dei selettori pendenti è ancora aperto. |
| `corpus_paths` e `corpus_topic_context` (dalla v0.2.0) | Percorsi con fonti nella vista autorizzata. La prima chiamata segue una sequenza di predicati; la seconda usa il vocabolario italiano documentato per attività, documenti e soluzioni. Per trovare un'entità da tipo e nome, la chiamata stabile è `corpus_entity_relations`. [Parametri ed esempi](uso-arco-graphd.md#dallargomento-ai-documenti-e-alle-soluzioni) |
| `corpus_knowledge_path` (dalla v0.2.0) | Recupero C1 locale opzionale per vault, con riuso dei vettori anche dopo la riapertura. La configurazione facoltativa `semantic.persistent_cache` permette di scegliere il solo riuso in RAM. La risposta include i percorsi con fonte, ramo e revisione della vista autorizzata. [Guida e configurazione](uso-arco-graphd.md#dalla-domanda-alla-fonte-di-una-decisione) |
| `corpus_similar` | La similarità lessicale con hashing sarà sostituita o affiancata dal recupero semantico, in misura in R08. |
| Relazioni estratte dalla prosa (profilo `compatibility`) | La qualità dell'estrazione è ancora in misura (R08-REL-01). Le relazioni dichiarate in tabella con il profilo `structural` sono stabili. |
| Federazione: `graph_federated_neighbors`, `graph_federation_probe`, comando `https` | Il protocollo tra autorità è alla prima versione. |

## Limiti noti

L'elenco completo, con le misure e le prove, è nelle note di rilascio [v0.3.0](rilascio-v0.3.0.md#limiti-noti), [v0.4.0](rilascio-v0.4.0.md#limiti-noti), [v0.5.0](rilascio-v0.5.0.md#limiti-noti), [v0.6.0](rilascio-v0.6.0.md#limiti-noti) e [v0.7.0](rilascio-v0.7.0.md#limiti-noti), e in [limiti.md](limiti.md). I più importanti:

| Limite | Ripiego per il consumatore |
|---|---|
| Dopo `corpus_purge` nessuna chiamata restituisce la nota, ma i suoi byte possono restare per un po' nel giornale di Fjall e nei file blob degli originali compressi grandi. | Non scrivere mai segreti. Se succede, `corpus_purge`; per non lasciare nessun byte, a servizio fermo, `cli rebuild` in un vault nuovo (dopo la v0.10.0): chiavi, UID, revisioni e storia restano uguali. Export e restore in un vault nuovo sono il ripiego, e non sono uguali: le chiavi prendono un prefisso, gli UID sono nuovi, viaggia solo la testa e la storia si perde ([cancellazione.md](cancellazione.md#che-cosa-resta-sul-disco-e-come-toglierlo)). |
| Un vault può essere aperto da un solo processo. | Un solo processo arco-graphd proprietario, per esempio figlio di Ken; gli altri programmi passano da lui (stdio o HTTP locale). |
| Un vault che non è nella configurazione richiede di riavviare il processo. | Dichiarare in anticipo i vault dei progetti con `"create": true`: si creano con `vault_mount` a processo acceso. |
| Ogni pagina rilegge i risultati dall'inizio fino a `offset`. | Pagine grandi (fino a `limits.search_hits` e `limits.relations`) quando si legge tutto: sulla casella di posta 15.954 passaggi in 80 pagine richiedono 4,3 s. |
| La ricerca lessicale richiede le parole nello stesso passaggio e non conosce sinonimi o lingue. | Riformulare con le parole del testo, oppure usare `corpus_knowledge_path` con E5 multilingue (sperimentale, non misurato sulla memoria di Ken). |

## Indisponibilità

arco-graph può essere spento o non montato. Il consumatore deve gestire l'errore di connessione o di montaggio e continuare a funzionare con un proprio ripiego, come fa arco-ken con SQLite.
