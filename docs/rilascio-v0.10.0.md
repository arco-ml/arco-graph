# Arco Graph v0.10.0 · nota di rilascio (proposta, senza tag)

12 dicembre 2026. È la proposta di graph-01, preparata su `claude/plan-in-graph` per il via del titolare che chiede coord-01. Tag, main e release aspettano quel via.

Porta i compiti della storia E-a3b542c4ed5c (il piano dentro il grafo). G1, G2, G4 e G2b sono verificati da mr-01 e accettati da coord-01 il 12 dicembre. G3 e G5 sono verificati da mr-01; G3 è accettato da coord-01, G5 aspetta l'accettazione.

- Contratto: [contratto-consumatori.md](contratto-consumatori.md#novità-della-v0100--stabili) · Uso: [uso-arco-graphd.md](uso-arco-graphd.md)
- Al rilascio, il programma per Windows x64 `arco-graphd.exe` sarà allegato alla release `v0.10.0` su GitHub, con il suo `.sha256`. Dichiara `0.10.0` in `serverInfo`.
- `arco-e5.exe` non cambia dalla v0.9.0 (plugin 0.1.0, protocollo 1).

## Perché 0.10.0 e non 0.9.3

Il contratto dice che un cambiamento incompatibile, prima della 1.0, incrementa la versione minore. Qui ce ne sono tre:
- un campo sconosciuto in una scrittura dei documenti ora è rifiutato, mentre prima era ignorato;
- il conflitto risponde con il codice `-32010`, prima era `-32000`;
- `corpus_traverse` ha un ordine nuovo e un tetto di righe.
Un adattatore che manda solo campi noti, legge il conflitto dal testo e da `corpus_traverse` non si aspetta né l'ordine di prima né tutte le righe senza tetto non vede differenze. Prima ho letto i clienti che conosco: arco-plan (`DocumentoGrafo.cs`, `UnitaDiLavoro.cs`) e Ken (`AgentMemory.cs`) mandano solo campi noti, e Ken e arco-ma non chiamano `corpus_transaction`.

## Che cosa cambia

- **Guardie di lettura** (G1, G2). `corpus_transaction` accetta `guards: [{key, expected}]`: i documenti che la transazione ha letto e su cui decide, senza scriverli.
  - Lo scrittore li controlla nello stesso turno delle scritture. Se uno è cambiato non si scrive niente, e l'errore è quello di `expected`: `document <chiave> changed: active version is <uid>`.
  - Un documento che la sessione non vede vale come assente.
  - Operazioni più guardie stanno in `limits.transaction_operations` (100): `guards` ne ammette al più 99. Una chiave guardata due volte viene rifiutata, mentre una chiave guardata e scritta nella stessa transazione è ammessa.
  - Così si chiude il «write skew»: due clienti che leggono lo stesso stato e scrivono documenti diversi. Per esempio, prima un figlio poteva entrare in un compito appena chiuso.
- **Campi sconosciuti rifiutati** (G2b, incompatibile).
  - `corpus_transaction` rifiuta un campo di primo livello che non conosce: `corpus_transaction does not take the field <nome> (…)`.
  - Il `document` di `corpus_import` e di ogni operazione rifiuta i campi che non conosce: `unknown field …`. Un `subject` scritto male non passa più come documento senza soggetto.
  - Una v0.9.2 ignora `guards` senza dirlo: chi usa le guardie controlla in `tools/list` che `corpus_transaction` le dichiari.
- **`keep_history`** per vault (G4), con valore predefinito `false`.
  - Con `true`, `corpus_purge` e `branch_control` `prune` sono rifiutati anche alla gestione, con l'errore `<chiamata> is refused: vault <nome> keeps its history ("keep_history": true)`.
  - Protegge da purge e prune, non da `discard` di un ramo secondario, che resta ammesso. Non rende il vault immutabile.
  - Serve ai vault con audit, come quello del piano. Una v0.9.2 rifiuta una configurazione che contiene `keep_history`.
- **Conflitto strutturato** (G3).
  - Un documento cambiato, per `expected` o per una guardia, risponde con il codice JSON-RPC `-32010` e con `data: {"conflict":"document_changed","key":…,"active":…}`. In MCP gli stessi dati stanno in `structuredContent`.
  - Il messaggio non cambia, quindi chi legge il testo, come `ConflittoGrafo.Leggi` di plan, continua a funzionare.
  - Chi distingueva i rifiuti solo con il codice `-32000` vede il conflitto con un codice suo.
- **`corpus_traverse` con distanza, ordine e limite** (G5).
  - Ogni riga ha `distance`.
  - L'ordine è distanza, soggetto, predicato e oggetto, per tipo e nome, quindi non dipende dagli UID.
  - `limit` arriva al più a `limits.relations` e taglia in quell'ordine; `truncated` dice se ne restano.
  - Prima le righe erano tutte, in ordine di UID: chi contava su quell'ordine o su più di `limits.relations` righe deve adattarsi.
- **Catalogo MCP.** `corpus_transaction` dichiara `guards` (con `maxItems` 99) e ha una descrizione nuova. `corpus_traverse` dichiara `limit`, da 1 a `limits.relations`. Gli altri strumenti non cambiano. Il confronto è in `crates/arco-graphd/tests/fixtures/tools-list.json`.
- **Formato del vault invariato.** Le guardie si controllano e non si salvano.

## Prove

| Prova | Chi | Risultato |
|---|---|---|
| Workspace, clippy `-D warnings`, rustfmt | graph-01 su c5296b1 | 195/0, puliti. Log in `C:/_dev/_log/arco-ken/graph-g2b-campi-sconosciuti-20261212/` |
| Write skew da HTTP, due clienti | graph-01 | Prima la skew passa (guardie ignorate), dopo il figlio è rifiutato. Il «prima» era un clone a 69c7dbf, non l'asset del rilascio (E39). Log in `graph-g2-guardie-graphd-20261212/` |
| Verifica indipendente | mr-01, su ac405f4 e c5296b1 | Workspace 194/194, package graphd 53/53. Confronto HTTP fra l'asset ufficiale v0.9.2 (sha256 f9c0cfd1…) e il candidato: verde, con 24 controlli verdi. Catalogo MCP 2/2. Con le mutazioni, G1 dà 5 test rossi e G4 1. Prova CLI di `document` 10/10. Rapporto in `mr-01-verifica-graph-guardie-20261212/ESITO.md` |
| Verifica di G3 | mr-01, su c623a83 | Workspace 197/197. HTTP 11/11, MCP 10/10, CLI 5/5, con expected e guardia su un documento presente, assente e nascosto. Con un documento nascosto `active` è null, quindi non rivela l'UID. Con la mutazione «conflict sempre None» 2 test diventano rossi. Rapporto in `mr-01-verifica-graph-g3-20261212/ESITO.md` |
| Verifica di G5 | mr-01, su 23a4c53 | Workspace 199/199. HTTP 28/28 su due vault con gli stessi documenti importati in ordine inverso: gli UID sono diversi e l'ordine è lo stesso. Catalogo MCP 2/2. Con la mutazione «ordine per UID» 2 test diventano rossi. Rapporto in `mr-01-verifica-graph-g5-20261212/ESITO.md` |
| Ken vero, binario di release (radice e porta 18791 di prova) | graph-01, copia fresca a 23a4c53, sha256 40685c3f… | 8/8. Ken copiato dal programma in uso, memoria degli agenti su arco-graphd. Con l'asset v0.9.2 salva una nota; passato a v0.10.0 legge la nota vecchia, ne salva una nuova e dichiara 0.10.0; tornato a v0.9.2 legge tutte e due. Script e log: `C:/_dev/_log/arco-ken/graph-rilascio-v0100-20261212/prova-ken.ps1` e `prova-ken.log` |
| Prova dall'ingresso vero | plan-01, su ac405f4 | 18 controlli su 18. Log in `C:/_dev/_log/arco-ken/plan-verifica-g-graphd-20261212-145223.log` |

Non provati: Linux e macOS; arco-plan con il binario di release (plan-01 lo prova nel blocco 9 bis).
