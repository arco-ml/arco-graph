# I limiti di arco-graph

Stato: **dalla v0.5.0** ([nota di rilascio](rilascio-v0.5.0.md)), scheda L01-LIMITI; un limite in più dalla v0.6.0 ([nota](rilascio-v0.6.0.md)); dalla v0.7.0 `limits.relations` vale anche per le pagine di `corpus_sequence` ([nota](rilascio-v0.7.0.md)), dalla v0.8.0 per `corpus_select` e `corpus_field_values` ([nota](rilascio-v0.8.0.md)). Nella v0.4.0 erano fissi tutti, tranne quelli nella prima tabella.

Ogni limite operativo si imposta dalla configurazione. Il predefinito è il valore fisso della v0.4.0, quindi una configurazione senza i campi nuovi risponde come prima. Un valore fuori intervallo, o un nome sconosciuto, ferma il servizio all'avvio con un errore che nomina il campo, per esempio `Error: limits.search_hits must be between 1 and 100000`.

## Impostabili già nella v0.4.0

| Campo | Dove | Predefinito | Intervallo |
|---|---|---|---|
| `max_request_bytes` | radice | 2 MiB | 1 KiB – 1 GiB |
| `forward_cache_bytes` | vault | 64 MiB | da 0 (spenta) in su |
| `native_text_max_bytes` | vault | nessuna soglia | — |
| `originals_compression.codec`, `.level` | vault | nessuna compressione | brotli 0–11, xz 0–9 |
| `durability` | vault | obbligatorio | `buffer`, `sync_data`, `sync_all` |
| `main_branch_ring` | vault | spento | un anello |
| `semantic.persistent_cache` | vault | `true` | `true`, `false` |

## Nuovi nella v0.5.0

| Campo | Dove | Che cosa limita | Predefinito | Intervallo |
|---|---|---|---|---|
| `limits.search_hits` | radice | pagina di `corpus_search` (passaggi e `node_uids`) e di `corpus_similar` | 200 | 1 – 100.000 |
| `limits.relations` | radice | pagina di `corpus_relations`, `corpus_entity_relations`, `corpus_document_links` | 1.000 | 1 – 1.000.000 |
| `limits.paths` | radice | pagina di `corpus_paths` e di ogni lista di `corpus_topic_context` | 100 | 1 – 100.000 |
| `limits.path_edge_budget` | radice | relazioni visitate da una ricerca di percorsi | 4.096 | 1 – 10.000.000 |
| `limits.knowledge_hits` | radice | `limit` di `corpus_knowledge_path` | 20 | 1 – 1.000 |
| `limits.knowledge_paths_per_hit` | radice | percorsi per risultato di `corpus_knowledge_path` | 16 | 1 – 1.000 |
| `limits.traverse_hops` | radice | `hops` di `graph_traverse` e `corpus_traverse` | 32 | 1 – 1.024 |
| `limits.search_indexes` | radice | indici di ricerca tenuti per vault (uno per ramo, revisione e contesto) | 8 | 1 – 1.024 |
| `originals_compression.threads` | vault | thread che comprimono gli originali | 1 | 1 – 64 |
| `semantic.timeout_secs` | vault | tempo di una chiamata semantica, codifica compresa | 120 s | 1 – 86.400 s |
| `https.io_timeout_ms` | `https` | handshake, intestazioni e corpo di una richiesta | 4.000 ms | 100 – 600.000 |
| `https.connection_timeout_ms` | `https` | durata di una connessione | 12.000 ms | 100 – 3.600.000 |
| `https.max_connections` | `https` | connessioni servite insieme | 32 | 1 – 10.000 |
| `federation.limits.links_per_lookup` | `federation` | collegamenti con la stessa origine e lo stesso predicato | 8 | 1 – 1.000 |
| `federation.limits.neighbors` | `federation` | pagina di `graph_federated_neighbors` | 100 | 1 – 100.000 |
| `federation.limits.peer_response_bytes` | `federation` | risposta letta da un peer | 8.192 | 1 KiB – 64 MiB |
| `federation.limits.peer_timeout_ms` | `federation` | tempo di una chiamata a un peer | 750 ms | 50 – 600.000 |

## Nuovo nella v0.6.0

| Campo | Dove | Che cosa limita | Predefinito | Intervallo |
|---|---|---|---|---|
| `limits.transaction_operations` | radice | documenti più guardie in una `corpus_transaction` | 100 | 1 – 10.000 |

Vale anche `max_request_bytes`: una transazione è una sola richiesta.

## Nuovo nella v0.9.1

Nessun limite nuovo o cambiato.

## Nuovo nella v0.9.0

Nessun limite configurabile nuovo. Il codificatore è lo strumento esterno `arco-e5`, collegato col [connettore](connettore.md). `semantic.timeout_secs` (1–86.400, predefinito 120) vale per tutta la chiamata: arco-graphd manda i testi allo strumento a blocchi di 64 (fisso) e controlla il tempo a ogni blocco; allo scadere chiude lo strumento, e i vettori dei blocchi finiti restano nella cache. Fissi anche: 64 KiB per la risposta di apertura di uno strumento, dimensione dei vettori da 1 a 4.096. `arco-e5` usa tutti i core della macchina; non c'è un campo per limitarli.

## Nuovo nella v0.8.0

Nessun limite nuovo. `corpus_select` e `corpus_field_values` usano `limits.relations` come tetto di `limit`. Una condizione di `corpus_select` si annida al massimo per 32 livelli (fisso, contro le richieste che farebbero esaurire lo stack). Il numero di campi di un documento è limitato solo da `max_request_bytes`; un nome di campo ha da 1 a 256 byte.

Esempio:

```json
{
  "limits": {"search_hits": 500, "relations": 5000},
  "vaults": {"ken": {"path": "vault-ken", "durability": "buffer",
                     "originals_compression": {"codec": "brotli", "level": 11, "threads": 4}}},
  "sessions": {}
}
```

Il catalogo MCP (`tools/list`) mostra i massimi impostati: per esempio `limit.maximum` di `corpus_entity_relations` è il valore di `limits.relations`.

## Nuovo dopo la v0.10.0 (G10, sul ramo `claude/plan-in-graph`)

| Campo | Dove | Che cosa limita | Predefinito | Intervallo |
|---|---|---|---|---|
| `cache_mb` | vault | MiB della cache dei blocchi di fjall per quel vault: è un tetto, si occupa solo con i blocchi letti | 64 | 1 – 65.536 |

Con N vault grandi la memoria può arrivare a N × `cache_mb`: si abbassa nella voce del vault ([uso](uso-arco-graphd.md#configurazione)). Un vault grande creato prima di G10 ha ancora i blocchi grandi: lo si ricostruisce con `cli rebuild`, che tiene chiavi, UID e storia ([G13](prova-carico-g6.md#g13-cli-rebuild-la-ricostruzione-voce-per-voce)), oppure gli si danno 1024 MiB ([misure](prova-carico-g6.md#g10-la-cache-dei-blocchi-e-i-blocchi-piccoli)). Export e restore invece cambiano chiavi, UID e storia ([G12](prova-carico-g6.md#g12-ricostruire-un-vault-vecchio-con-export-e-restore)).

## Le pagine successive

Un tetto ora limita **la pagina**, non quello che si può leggere. Le chiamate `corpus_search`, `corpus_similar`, `corpus_relations`, `corpus_entity_relations`, `corpus_document_links` e `corpus_paths` accettano `offset` (predefinito 0). Quando ci sono altri risultati, rispondono con `next_offset`.
- Per leggere tutto si passa `next_offset` come `offset` e la stessa `revision` della prima risposta, finché `next_offset` non c'è più.
- In `corpus_search` con `include_native`, i `node_uids` hanno la loro pagina: `node_uids_next_offset`.
- `corpus_paths` risponde `budget_exhausted: true` quando ha finito il budget di relazioni visitate (`limits.path_edge_budget`). In quel caso non dà `next_offset`, perché ogni pagina si fermerebbe nello stesso punto: si alza il budget o si restringe la domanda.
- **Costo:** ogni pagina rilegge i risultati dall'inizio fino a `offset`. Sulla casella di posta (390.091 passaggi) leggere tutti i 15.954 passaggi con «fattura», in 80 pagine da 200, richiede 4,3 s in tutto.
- **Una differenza rispetto alla v0.4.0:** `corpus_entity_relations` con `direction: "Both"` conta una relazione di un'entità con sé stessa una volta sola. Prima la contava due volte nel `limit`, poi ne toglieva il doppione.

## Restano fissi, e perché

| Limite | Valore | Perché resta fisso |
|---|---|---|
| Lunghezza di un token di sessione | 32–1.024 byte | Sicurezza: un token più corto si indovina. |
| Passi di `corpus_paths` | 1–4 predicati | Forma della domanda, non quantità; il costo si regola con `limits.path_edge_budget`. |
| Corpo letto prima di rifiutare una richiesta HTTPS | 64 KiB | Difesa: chi non è autorizzato non deve far leggere di più al server (E18). |
| Gruppo della compressione in background | 64 originali per thread, 64 MiB per scrittura, pausa 5 s quando ha finito, 30 s dopo un errore | Tengono brevi le attese di chi scrive e dello smontaggio. Si possono rendere impostabili se serve. |
| Vettori semantici per scrittura | 256 passaggi, 4.096 componenti ciascuno | Formato della cache dei vettori nel vault. |
| Strutture interne del motore | pagine dell'indice in avanti, checkpoint della storia, 8 viste di visibilità in memoria, pezzi del giornale delle modifiche | Fanno parte del formato su disco o sono messe a punto con le misure. Cambiarle non cambia che cosa si può leggere, solo la velocità. |
| Giornale di Fjall | circa 64 MiB per vault aperto | Viene dalla libreria di archiviazione (vedi [cancellazione.md](cancellazione.md)). |

## Non sono limiti di quantità

- **Una chiave di nodo rivela di esistere** (dopo la v0.10.0, sul ramo `claude/conoscenza-condivisa`). Le chiavi stabili dei nodi sono uniche in tutto il ramo, anche fra anelli e scope diversi. Per questo `node key already used` dice a una sessione che una chiave esiste anche quando il nodo che la tiene le resta nascosto. È voluto: [uso-arco-graphd.md](uso-arco-graphd.md), «Chiave stabile di un nodo».

- **Un vault ha un solo processo proprietario.** È il modo in cui il motore protegge i dati: un secondo processo riceve l'errore di vault occupato, con chi lo tiene.
- **Un vault o una sessione che non sono nella configurazione richiedono il riavvio**: la configurazione si legge all'avvio. Il ripiego è dichiarare in anticipo i vault con `"create": true` e usare una sessione con `all_scopes`.

## Sync Markdown e un secondo scrittore (R-015, dopo la v0.11.0)

Quando esporta, `sync` sposta da parte il file locale con un rename atomico (`<file>.arco-sync-<pid>-<n>`), ne controlla l'hash e scrive il nuovo contenuto con una scrittura che non sovrascrive. Un salvataggio di un altro fra il controllo e la scrittura dà `conflict` e resta sul disco; prima si perdeva. Limiti:

- Su Linux uno scrittore che tiene il file già aperto e scrive dopo lo spostamento scrive nella copia spostata, che poi si cancella se il suo hash era ancora quello atteso. Un editor che salva con «temporaneo e rename» è coperto.
- Su Windows un file tenuto aperto da un altro senza condivisione non si sposta: l'esito è `conflict` invece di un errore.
- Se un altro ricrea il file mentre il nostro è spostato da parte con un contenuto diverso da quello atteso, quel contenuto resta accanto con il nome `.arco-sync-…`; la risposta dice solo `conflict`.

## Percorsi dei vault uguali a meno di maiuscole o forma Unicode (R-015, dopo la v0.11.0)

Due vault della configurazione il cui percorso, sotto la stessa cartella canonica, ha lo stesso nome a meno di maiuscole o di forma Unicode (NFC/NFD) sono rifiutati all'avvio con «configuration names the same vault twice, up to case or Unicode form: a (Dati), b (dati)». Vale su ogni sistema, anche dove il volume li distingue (ext4), così una configurazione si comporta uguale su Windows, Mac e Linux. Prima su NTFS e APFS passava al primo avvio e cadeva a quello dopo. Le minuscole sono quelle di Unicode (`to_lowercase`), non la tabella di APFS: un caso raro di lettere che le due trattano diverse non è coperto. Se un vault risulta occupato da questo stesso processo, il messaggio è «vault is already open in this process under another name».

## Nomi di sequenza al ripristino (R-015, dopo la v0.11.0)

Un nome che sotto lo spazio dei nomi del pacchetto passerebbe i 256 byte si ripristina come `<spazio>/h/<blake3 del nome>`. Se il pacchetto ha anche una sequenza che si chiama proprio `h/<quel blake3>`, le due finirebbero sullo stesso nome: il ripristino si rifiuta prima di creare il ramo, con i due nomi (E70, trovato da revisore-01).
