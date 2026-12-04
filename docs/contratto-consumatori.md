# Arco Graph · Contratto per i consumatori

Questa nota indica a un prodotto che usa arco-graph, come arco-ken, su quali parti può contare. Il riferimento è il ramo `main` oppure un tag `vX.Y.Z`. Il ramo `dev` cambia di continuo e serve solo allo sviluppo. [Uso di arco-graphd](uso-arco-graphd.md) · [Specifica tecnica](specifica_tecnica_arco_graph.md)

## Versioni

Ogni tag corrisponde a un commit di `main` con i test del workspace superati. La prima versione di riferimento è `v0.1.0`. Fino alla 1.0 un cambiamento incompatibile del contratto stabile incrementa la versione minore, per esempio da 0.1 a 0.2. Le correzioni compatibili incrementano la patch. Ogni nuovo tag riporta nel messaggio le modifiche al contratto. Il consumatore decide quando aggiornare il proprio adattatore.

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

## Sperimentale

Queste parti esistono ma possono cambiare senza preavviso di versione. Un consumatore che le usa le tiene dietro un’opzione disattivabile.

| Parte | Motivo |
|---|---|
| `corpus_similar` | La similarità lessicale con hashing sarà sostituita o affiancata dal recupero semantico in misura in R08. |
| Relazioni estratte dalla prosa (profilo `compatibility`) | La qualità dell’estrazione è ancora in misura (R08-REL-01). Le relazioni dichiarate in tabella con il profilo `structural` sono stabili. |
| Federazione: `graph_federated_neighbors`, `graph_federation_probe`, comando `https` | Il protocollo tra autorità è alla prima versione. |

## Indisponibilità

arco-graph può essere spento o non montato. Il consumatore deve gestire l’errore di connessione o di montaggio e continuare a funzionare con un proprio ripiego, come fa arco-ken con SQLite.
