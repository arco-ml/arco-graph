# Arco Graph · Log in righe JSON (ISS-028 · L4)

Dal ramo `claude/log-json`, non ancora rilasciato. Segue il micro-piano `_docs/micropiano_log-applicazioni.md` di arco-ken.

## Quando scrive

- `arco-graphd` scrive il log solo se trova la variabile `ARCOML_LOG_DIR`. Senza la variabile non scrive nessun file e si comporta come prima.
- Il file è `<ARCOML_LOG_DIR>/arco-graph/arco-graph-AAAAMMGG.jsonl`, con la data UTC. Ogni giorno UTC ha un file nuovo, e più processi possono scrivere nello stesso file.
- stderr non cambia: chi lo legge oggi trova gli stessi testi.
- Se la cartella non si apre, il servizio continua, scrive un avviso su stderr e non tiene il log.
- La pulizia e la conservazione dei file le fa Ken (`log.mb`, `log.giorni`), non arco-graphd.

## Le variabili

| Variabile | Che cosa fa |
|---|---|
| `ARCOML_LOG_DIR` | La radice dei log, cioè `paths.log-root` di Ken. |
| `ARCOML_LOG_LEVEL` | Il livello: `errore`, `avviso`, `evento` (il predefinito), `dettaglio`, `traccia`. Con un valore che non conosce usa `evento` e lo scrive su stderr. Vale dall'avvio del processo. |
| `ARCOML_AVVIO` | L'id dell'avvio. Quando c'è, va nel campo `avvio` di ogni riga. |

`ARCOKEN_START` non si legge e non si scrive mai, perché è una chiave di avvio segreta.

## Una riga

```json
{"ts":"2026-12-11T07:06:30.513Z","livello":"avviso","prodotto":"arco-graph","versione":"0.9.1",
 "componente":"transport","messaggio":"vault not authorized","codice":"graph.rifiuto",
 "avvio":"prova-vera-1","pid":4242,
 "dati":{"metodo":"tools/call","strumento":"vault_status","richiesta":"2","codice_rpc":"","durata_ms":0}}
```

- Campi comuni: `ts` (UTC, millisecondi), `livello`, `prodotto`, `versione`, `componente`, `messaggio`, `codice`, `avvio` (se c'è), `pid`.
- Gli errori hanno anche `eccezione`, con `tipo`, `messaggio` e `stack`:
  - per un errore Rust, `stack` è la catena delle cause e la prima riga è il messaggio;
  - per un panico, `stack` contiene il punto del codice e il backtrace.
- I campi propri di un evento stanno in `dati`.
- Non si scrivono mai i parametri delle richieste, i token né il contenuto dei documenti.

## Gli eventi

| `codice` | Livello | Quando |
|---|---|---|
| `graph.avvio`, `graph.arresto` | evento | Inizio e fine di un comando (`stdio`, `http`, `https`, `cli`, `hash-token`), con `dati.comando`. |
| `graph.ascolto` | evento | Il trasporto HTTP o HTTPS è in ascolto, con `dati.indirizzo`. |
| `graph.connettore-pronto` | evento | Lo strumento esterno del connettore ha risposto al saluto. |
| `graph.rifiuto` | avviso | Una richiesta JSON-RPC o MCP ha avuto un errore, oppure uno strumento ha risposto con `isError`. Porta `metodo`, `strumento`, `richiesta` (l'id), `codice_rpc` e `durata_ms`. |
| `graph.http-rifiuto` | avviso | HTTP o HTTPS ha risposto 4xx o 5xx, con `dati.stato`. |
| `graph.vettori-non-salvati` | avviso | L'archivio dei vettori semantici non è disponibile e la richiesta usa la memoria. |
| `graph.errore` | errore | Il comando si ferma con un errore (uscita 1). |
| `graph.panico` | errore | Il processo si ferma per un errore interno. |
| `graph.connettore-avvio`, `graph.connettore-ordine` | errore | Il connettore del codificatore semantico non parte, oppure non ordina i passaggi. |
| `graph.richiesta` | dettaglio | Ogni richiesta servita, notifiche comprese, con `metodo`, `richiesta` e `durata_ms`. |
