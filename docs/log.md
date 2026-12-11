# Arco Graph · Log in righe JSON (ISS-028 · L4)

Dalla v0.9.2. Segue il micro-piano `_docs/micropiano_log-applicazioni.md` di arco-ken, con la regola comune dell'11/12: livelli `errore`, `avviso`, `info`, `dettaglio`, `traccia`; campi e valori in italiano fino alla migrazione LEG-007.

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
| `ARCOML_LOG_LEVEL` | Il livello: `errore`, `avviso`, `info` (il predefinito), `dettaglio`, `traccia`. Con un valore che non conosce usa `info` e lo scrive su stderr. Vale dall'avvio del processo. |
| `ARCOML_AVVIO` | L'id dell'avvio, che va nel campo `avvio` di ogni riga. |
| `ARCOKEN_START` | Si usa solo se `ARCOML_AVVIO` manca. È l'id dell'avvio scritto nella ricevuta di Ken e non è un segreto (regola comune dell'11/12). |

Quando non c'è nessuna delle due variabili, le righe non hanno il campo `avvio`.

## Una riga

```json
{"ts":"2026-12-11T07:06:30.513Z","livello":"avviso","prodotto":"arco-graph","versione":"0.9.2",
 "componente":"transport","messaggio":"vault not authorized","codice":"graph.rifiuto",
 "avvio":"prova-vera-1","pid":4242,
 "dati":{"metodo":"tools/call","strumento":"vault_status","richiesta":"2","codice_rpc":"","durata_ms":0}}
```

- Campi comuni: `ts` (UTC, millisecondi), `livello`, `prodotto`, `versione`, `componente`, `messaggio`, `codice`, `avvio` (se c'è), `pid`.
- Gli errori hanno anche `eccezione`, con `tipo`, `messaggio` e `stack`:
  - per un errore Rust, `stack` è la catena delle cause e la prima riga è il messaggio;
  - per un panico, `stack` contiene il punto del codice e il backtrace.
- I campi propri di un evento stanno in `dati`.
- Non si scrivono mai i parametri delle richieste, i token né il contenuto dei documenti. Nei rifiuti non entra niente di ciò che ha mandato il chiamante:
  - `messaggio` è un testo fisso. Se i parametri non si leggono, vale «parametri non validi», senza il testo di serde, che citerebbe il valore o il nome del campo. Un documento cambiato è nominato senza la sua chiave. Da ogni altro testo si toglie quello che sta fra virgolette o apici.
  - `metodo` e `strumento` si scrivono solo se sono nel registro o fra i metodi MCP; altrimenti valgono `sconosciuto`.
  - `richiesta` è l'id solo se è un numero o una stringa di al massimo 24 caratteri semplici; altrimenti vale `non-scritto`. Un token di sessione ha almeno 32 byte, quindi non ci sta.

## Gli eventi

| `codice` | Livello | Quando |
|---|---|---|
| `graph.avvio`, `graph.arresto` | info | Inizio e fine di un comando (`stdio`, `http`, `https`, `cli`, `hash-token`), con `dati.comando`. |
| `graph.ascolto` | info | Il trasporto HTTP o HTTPS è in ascolto, con `dati.indirizzo`. |
| `graph.connettore-pronto` | info | Lo strumento esterno del connettore ha risposto al saluto. |
| `graph.rifiuto` | avviso | Una richiesta JSON-RPC o MCP ha avuto un errore, oppure uno strumento ha risposto con `isError`, oppure una riga stdio supera `max_request_bytes`. Porta `metodo`, `strumento`, `richiesta` (l'id), `codice_rpc` e `durata_ms`. |
| `graph.http-rifiuto` | avviso | HTTP o HTTPS ha risposto 4xx o 5xx, con `dati.stato`. |
| `graph.vettori-non-salvati` | avviso | L'archivio dei vettori semantici non è disponibile e la richiesta usa la memoria. |
| `graph.errore` | errore | Il comando si ferma con un errore (uscita 1). |
| `graph.panico` | errore | Il processo si ferma per un errore interno. |
| `graph.connettore-avvio`, `graph.connettore-ordine` | errore | Il connettore del codificatore semantico non parte, oppure non ordina i passaggi. |
| `graph.richiesta` | dettaglio | Ogni richiesta servita, notifiche comprese, con `metodo`, `richiesta` e `durata_ms`. |

## Prove

Tutte partono dal programma (`crates/arco-graphd/tests/transports/log_file.rs`), con `ARCOML_LOG_DIR` in una cartella temporanea.

- **stdio MCP.** Le righe di avvio, rifiuto, richiesta e arresto, con i campi comuni.
- **cli che fallisce.** Livello predefinito, avvio letto da `ARCOKEN_START`, e la riga `graph.errore` con `eccezione`.
- **Senza variabile.** Non si scrive niente.
- **Marcatore.** Nessun dato del chiamante finisce nei rifiuti: valori, nomi di campo, strumento e metodo sconosciuti, id lunghi.
- **HTTPS.** Ogni rifiuto (401 senza token e con un token sbagliato, 403 con `Origin`, 404, 413) lascia una riga
  `graph.http-rifiuto` con lo stato. Nel log non ci sono né il token sbagliato né quello buono.
- **Panic.** Righe `graph.avvio` e `graph.panico`, con il messaggio e uno stack che parte dal punto del sorgente.
  Il processo esce con 101 e scrive in stderr il messaggio di sempre.
  Il panic si innesca col comando `arco-graphd prova-panico`, che esiste **solo nelle build di debug**.
  Il programma di release risponde `missing configuration path`.
- **Connettori, con lo strumento finto `arco-connector-fake`.**
  - Programma che manca e protocollo vecchio → `graph.connettore-avvio`.
  - Errore dello strumento e tempo scaduto → `graph.connettore-ordine`.
  - Strumento buono → `graph.connettore-pronto`.
  - Nel log non c'è la domanda (col marcatore) e non ci sono le parole d'errore dello strumento.

Non provati: `graph.vettori-non-salvati` (manca un modo pulito per far fallire l'archivio dei vettori) e `graph.arresto` di HTTP/HTTPS
su Windows (l'arresto è un kill). Una stretta di mano TLS fallita non lascia righe.
