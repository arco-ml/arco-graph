# Arco Graph v0.9.2 · nota di rilascio

11 dicembre 2026, giro 2 di pubblicazione dell'ecosistema, con il via del titolare portato da Ken. Porta il log in righe JSON della regola comune (ISS-028 · L4) e il nome nuovo nei messaggi della ricerca semantica.

Restano uguali le chiamate, le risposte riuscite, il formato del vault e la configurazione. Si può sostituire la v0.9.1 o la v0.8.0 senza toccare nulla.

- Contratto: [contratto-consumatori.md](contratto-consumatori.md) · Log: [log.md](log.md)
- Il programma per Windows x64 `arco-graphd.exe` è allegato alla release `v0.9.2` su GitHub, con il suo `.sha256`. Non è firmato e dichiara `0.9.2` in `serverInfo`.
- `arco-e5.exe` non cambia dalla v0.9.0 (plugin 0.1.0, protocollo 1): si usa quello della release v0.9.0 o v0.9.1.

## Che cosa cambia

- **Log in righe JSON.**
  - Con `ARCOML_LOG_DIR`, arco-graphd scrive in `<ARCOML_LOG_DIR>/arco-graph/arco-graph-AAAAMMGG.jsonl`. Senza la variabile non scrive nessun file.
  - Ogni riga ha i campi comuni: `ts`, `livello`, `prodotto`, `versione`, `componente`, `messaggio`, `codice`, `avvio`, `pid`. Gli errori hanno anche `eccezione`.
  - Livelli: `errore`, `avviso`, `info` (il predefinito), `dettaglio`, `traccia`. Si sceglie con `ARCOML_LOG_LEVEL`.
  - L'id dell'avvio viene da `ARCOML_AVVIO` o, se manca, da `ARCOKEN_START`.
  - stderr resta uguale.
  - Il log non contiene mai i parametri delle richieste né i token. Nei rifiuti il messaggio è un testo fisso: se i parametri non si leggono vale «parametri non validi». Un metodo o uno strumento sconosciuto vale `sconosciuto`. È la correzione chiesta dalla verifica di Ken.
  - Dettagli in [log.md](log.md).
- **Ricerca semantica.**
  - Quattro messaggi d'errore e la descrizione di `corpus_knowledge_path` non dicono più «local C1»: il prima e dopo è nel [contratto](contratto-consumatori.md#novità-della-v092--stabili).
  - Chi riconosce gli errori dal testo deve aggiornare le stringhe.
- **Una dipendenza nuova:** `tracing` 0.1, prevista nel micro-piano dei log.

## Prove

Log in `C:/_dev/_log/arco-ken/graph-log-json-20261211-080306` (sottocartelle `giro2/` e `giro2-correzione/`).

| Prova | Risultato |
|---|---|
| Workspace `--locked` | 180/180, con 7 prove nuove del log; clippy `-D warnings` e rustfmt puliti. Plugin `arco-e5` 5/5. |
| Nessun dato del chiamante nel log (programma release, `giro2-correzione/prova_marcatore.py`) | Il marcatore `ECHOSEGRETO42` è stato mandato su stdio MCP e HTTP in sette modi: come valore di tipo sbagliato, campo sconosciuto, strumento sconosciuto, metodo sconosciuto e id lungo. Il chiamante lo riceve indietro nelle risposte, ma il log non lo contiene mai. |
| Log dall'ingresso vero, programma release | Su MCP stdio un avvio, un rifiuto e un arresto. Su HTTP un 401 con il token sbagliato e un 200 con quello giusto. Ogni riga ha i campi comuni e il token non compare nel file. |
| Compatibilità col programma della release v0.8.0, quello che usano Ken e arco-plan (`prova_compat.py`) | Vault scritto dalla v0.8.0: stesso catalogo MCP (nomi e schemi) e stesse risposte. Ricerca semantica col plugin, cache riletta. Dopo una scrittura della v0.9.2, la v0.8.0 legge le stesse risposte e `verify` è sano con le due versioni. La configurazione `semantic.python` resta rifiutata. |

Non sono provati dall'ingresso vero: il rifiuto HTTPS nel log, il panico e gli errori del connettore. Il codice c'è, ma nessuna prova li provoca.
