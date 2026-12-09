# Connettore per strumenti esterni (protocollo 1)

graph è solo Rust. Ogni altro strumento, in qualsiasi linguaggio, si collega attraverso questo connettore: un programma che arco-graphd avvia e con cui parla su stdin e stdout. Il primo strumento è il plugin [`arco-e5`](../plugins/arco-e5/README.md). Il disegno approvato è in [progetto-connettore.md](progetto-connettore.md). Dalla v0.9.0 ([nota di rilascio](rilascio-v0.9.0.md)).

## Configurazione

```json
{"connectors": {"e5": {"command": "plugins/arco-e5.exe", "args": ["--model", "models/multilingual-e5-small"]}}}
```

- `connectors` sta alla radice della configurazione; ogni voce ha un nome, il programma (`command`) e i suoi argomenti (`args`, facoltativi). Un percorso relativo si risolve rispetto al file di configurazione.
- Chi usa lo strumento lo nomina: oggi solo `semantic.connector` di un vault, per la capacità `encode`. Un nome che non esiste ferma il caricamento della configurazione.
- Lo strumento parte solo quando serve e si chiude dopo un errore o un timeout; la chiamata successiva lo riavvia.

## Protocollo

Una richiesta JSON per riga su stdin, una risposta JSON per riga su stdout, una alla volta. Lo strumento non scrive altro su stdout; stderr non è letto.

**Apertura.** arco-graphd manda `{"hello":{"protocol":1}}`. Lo strumento risponde:

```json
{"protocol":1,"tool":"arco-e5","version":"0.1.0","capabilities":["encode"],
 "encode":{"dimension":384,"namespace":"<64 cifre esadecimali>"}}
```

- `protocol` deve essere 1; altrimenti lo strumento non si usa.
- `capabilities` elenca ciò che sa fare. Per ogni capacità c'è la sua descrizione.
- La risposta all'apertura è al massimo di 64 KiB.

**`encode`: testi → vettori.**

```json
{"encode":{"kind":"passage","texts":["…","…"]}}
{"vectors":["<base64 di dimension float32 little-endian>","…"]}
```

- `kind` è `query` (una domanda) o `passage` (un passaggio): i modelli come E5 li codificano in modo diverso.
- Un vettore per testo, nello stesso ordine. arco-graphd manda al massimo 64 testi per richiesta.
- `namespace` identifica tutto ciò che determina i vettori (modello, tokenizer, prefissi, versioni…). arco-graphd lo usa come spazio dei nomi della cache: vettori con un'impronta diversa non si mescolano mai.
- `dimension` è tra 1 e 4.096.

**Errori.** Lo strumento risponde `{"error":"…"}`. Le sue parole vanno solo nel log di arco-graphd: ai client arriva una frase fissa, perché potrebbero citare i testi.

## Cosa resta a graph

Lo strumento fa solo il suo lavoro (per `encode`: testi → vettori). Tutto il resto è di arco-graphd, una volta per tutti gli strumenti:

- quali testi lo strumento vede: solo i passaggi visibili alla sessione che chiede;
- la cache dei vettori nel vault e il riuso dei testi identici;
- il controllo di ogni risposta: numero di vettori, base64, dimensione, valori finiti, norma 1;
- il coseno, la classifica e i suoi pareggi;
- il timeout di tutta la chiamata, controllato a ogni richiesta; un'attesa oltre il tempo chiude lo strumento;
- un tetto ai byte di ogni risposta, calcolato dalla dimensione dichiarata.

## Codice

- `crates/arco-graphd/src/connector.rs`: avvio del programma, apertura, una richiesta per volta con scadenza, chiusura. Non sa cosa significano le richieste.
- `crates/arco-graphd/src/semantic_encoder/remote.rs`: la capacità `encode` di uno strumento collegato.
- `crates/arco-graphd/src/semantic_encoder/view.rs`: vista, cache, controlli e classifica, uguali per qualsiasi strumento.
- `crates/arco-graphd/tests/support/fake_tool.rs`: uno strumento finto per le prove (risposte giuste, errori, risposte rotte, lentezza). Non si rilascia.
