# Arco Graph · Contratto per i consumatori

Questa nota indica a un prodotto che usa arco-graph, come arco-ken, su quali parti può contare. Il riferimento è il ramo `main` oppure un tag `vX.Y.Z`. Il ramo `dev` cambia di continuo e serve solo allo sviluppo. [Usarlo come memoria](memoria-per-consumatori.md) · [Uso di arco-graphd](uso-arco-graphd.md) · [Specifica tecnica](specifica_tecnica_arco_graph.md)

## Versioni

Ogni tag corrisponde a un commit di `main` con i test del workspace superati. La prima versione di riferimento è `v0.1.0`. La versione corrente è `v0.2.1`. Fino alla 1.0 un cambiamento incompatibile del contratto stabile incrementa la versione minore, per esempio da 0.1 a 0.2. Le correzioni compatibili incrementano la patch. Ogni nuovo tag riporta nel messaggio le modifiche al contratto. Dalla `v0.2.1` la versione dei crate e quella dichiarata da `arco-graphd` in `serverInfo` coincidono con il tag. Il consumatore decide quando aggiornare il proprio adattatore.

## Stabile

Sulle chiamate seguenti il consumatore può costruire il proprio adattatore. Sono disponibili con gli stessi nomi e parametri dalla CLI (`arco-graphd cli … call`), da MCP su stdio e da JSON-RPC su HTTP locale.

| Area | Chiamate |
|---|---|
| Vault | `vault_mount`, `vault_status`, `vault_unmount`, `scope_register` |
| Grafo | `graph_put_batch`, `graph_get_node`, `graph_get_edge`, `graph_update_node`, `graph_traverse`, `graph_pattern_intersect`, `graph_index_motif`, `graph_orthogonal_guard` |
| Originali | `get_raw_blob` |
| Rami | `branch_control` con `list`, `fork`, `merge`, `discard`, `pin`, `diff`; `prune` richiede il permesso di gestione e una finestra esplicita |
| Documenti | `corpus_import`, `corpus_search`, `corpus_traverse`, `corpus_relations` |
| Comandi locali | `import`, `derive`, `sync`, `export`, `restore`, `reindex-search`, `hash-token` |

Sono stabili anche il formato della configurazione, i permessi delle sessioni (`write`, `manage`, anelli e scope), le citazioni alle fonti e il formato del pacchetto snapshot v2.

## Novità della v0.2.0 · stabili

Gli import Markdown da file indicizzano i rinvii. Il predicato `references_document` collega le versioni autorizzate dei documenti nella revisione richiesta. In `corpus_import` il campo facoltativo `document_format` abilita la stessa estrazione con il valore `markdown`. Il contenuto deve essere UTF-8. Il servizio verifica che anello e scope del documento rientrino nel contesto di scrittura. Il conteggio `claims` nella ricevuta continua a riguardare le asserzioni del documento. I rinvii risolti si interrogano nella vista del lettore. [Guida ai rinvii](uso-arco-graphd.md#collegamenti-fra-documenti-markdown)

`graph_put_batch` può approvare una tripla già citata conservandone la fonte. Sullo stesso arco approvato, una scrittura ordinaria con proprietà predefinite preserva la decisione. Una richiesta che prova a sostituirla con proprietà incompatibili fallisce per conflitto e il batch resta atomico. Il comportamento riguarda il replay delle scritture. Il ritiro esplicito conserva la propria semantica.

`export` continua a produrre snapshot v2 per grafi con proprietà degli archi predefinite. Se occorrono proprietà estese, produce `arco.snapshot.v3`. `restore` su questa revisione accetta entrambi i formati. Per trasferire un arco approvato occorre un lettore v3 sul destinatario. [Guida a export e restore](uso-arco-graphd.md#sincronizzazione-e-portabilità) · [Collaudo](risultati-approvazioni-r08.md)

## Sperimentale

Queste parti esistono ma possono cambiare senza preavviso di versione. Un consumatore che le usa le tiene dietro un’opzione disattivabile.

| Parte | Motivo |
|---|---|
| `corpus_document_links`, `document-links` e profilo `tldr` (dalla v0.2.0) | Consultazione per chiave con citazioni di riga. Gli snapshot portabili v2/v3 conservano gli originali, ma il trasferimento degli indici dei rinvii e dei selettori pendenti è ancora aperto. |
| `corpus_paths` e `corpus_topic_context` (dalla v0.2.0) | Percorsi con fonti nella vista autorizzata. La prima chiamata segue una sequenza di predicati, la seconda usa il vocabolario italiano documentato per attività, documenti e soluzioni. [Parametri ed esempi](uso-arco-graphd.md#dallargomento-ai-documenti-e-alle-soluzioni) |
| `corpus_knowledge_path` (dalla v0.2.0) | Recupero C1 locale opzionale per vault, con riuso dei vettori anche dopo riapertura. La configurazione facoltativa `semantic.persistent_cache` permette di scegliere il solo riuso in RAM. La risposta include i percorsi con fonte, ramo e revisione della vista autorizzata. [Guida e configurazione](uso-arco-graphd.md#dalla-domanda-alla-fonte-di-una-decisione) |
| `corpus_similar` | La similarità lessicale con hashing sarà sostituita o affiancata dal recupero semantico in misura in R08. |
| Relazioni estratte dalla prosa (profilo `compatibility`) | La qualità dell’estrazione è ancora in misura (R08-REL-01). Le relazioni dichiarate in tabella con il profilo `structural` sono stabili. |
| Federazione: `graph_federated_neighbors`, `graph_federation_probe`, comando `https` | Il protocollo tra autorità è alla prima versione. |
| Originali compressi e richieste grandi (su `dev`): `originals_compression`, `native_text_max_bytes`, `max_request_bytes`, `original_base64`, `vault_pack_originals`, `vault_status.originals` | Prima versione, misurata sulla casella del titolare. Il formato dei valori compressi può cambiare prima della stabilizzazione. [Guida](uso-arco-graphd.md#originali-grandi-e-compressi) |

## Limiti noti

Misurati il 7 dicembre 2026 su una casella di posta reale importata con `corpus_import`: 19.157 mail e 25.109 documenti. Un consumatore che usa arco-graph come memoria ne tiene conto. [Adattatore e banco](../crates/arco-bench/scripts/mail_archive.py)

| Limite | Effetto osservato | Ripiego per il consumatore |
|---|---|---|
| `corpus_search` e `corpus_similar` restituiscono al massimo 200 passaggi, anche con `limit` maggiore, e la risposta non segnala il troncamento. | «fattura» ha restituito 200 passaggi di 63 mail, su 4.695 mail che contengono la parola. | Non usare la ricerca per elenchi completi. Per un elenco esaustivo, scrivere all’import una relazione di classificazione e seguirla con `corpus_paths`. |
| La ricerca lessicale richiede le parole nello stesso passaggio e non conosce sinonimi o lingue. | «preventivo computer» non ha restituito alcuna mail; «fattura» non raggiunge le 423 mail che dicono solo «invoice». | Riformulare con le parole del testo, oppure usare `corpus_knowledge_path` con E5 multilingue (sperimentale, non misurato su questa casella). |
| Un messaggio stdio o HTTP oltre 2 MiB fa terminare il processo stdio invece di restituire un errore. `original` viaggia come lista JSON di byte, quindi circa 400 KB di testo bastano a superare il limite. | 6 mail su 19.157 superavano il limite prima della divisione. | Dividere i documenti lunghi, per esempio un allegato per documento, e restare sotto 1,5 MiB per richiesta. |
| La prima ricerca lessicale dopo l’avvio carica l’indice in memoria. | 2,5 s alla prima chiamata, poi 2–5 ms; circa 1,26 GB di memoria per 390.091 segmenti. | Tenere vivo un processo MCP o HTTP invece di usare la CLI per ogni domanda. |

## Indisponibilità

arco-graph può essere spento o non montato. Il consumatore deve gestire l’errore di connessione o di montaggio e continuare a funzionare con un proprio ripiego, come fa arco-ken con SQLite.
