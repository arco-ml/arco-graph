# Indici sui campi e transazioni a una chiamata

Stato: **proposta da approvare**, scheda P01-INDICI della board. Nessun codice scritto. Serve all'archivio di arco-plan (progetti, elementi ad albero, dipendenze, affidamenti), ma non conosce arco-plan: nomi di campi, tipi e predicati li sceglie il consumatore.

Scelta del titolare (8 dicembre): **la soluzione più veloce**. Per questo: transazione in una sola chiamata, indici letti per intervallo di chiavi, pagine con cursore invece che con offset.

## 1. Che cosa c'è già (fatti del codice di oggi)

| Pezzo | Dove | Che cosa fa |
|---|---|---|
| Scrittore unico per vault | `crates/arco-core/src/writer.rs` | turni in ordine di arrivo; ogni scrittura legge, controlla e scrive dentro il proprio turno |
| Batch atomico | `fjall` `OwnedWriteBatch` | dati, contatori e indici di una scrittura vanno su disco insieme o per niente |
| Durabilità | `PersistMode` (`durability` in config) | `Buffer` (memoria e giornale, poi disco in modo asincrono), `SyncData`, `SyncAll` |
| Documento con chiave | `corpus_import` | reimportare la chiave crea una versione nuova; la vista corrente mostra solo l'ultima |
| Scrittura condizionata per documento | `Vault::import_document_if` (`corpus.rs`) | riscrive solo se la versione attiva è ancora quella attesa, altrimenti conflitto. La usa arco-doc; **arco-graphd non la espone** |
| Cancellazione per chiave | `corpus_purge` (v0.4.0) | toglie un documento da ogni ramo, revisione ed export |
| Ricostruzione di un indice | `backfill_search_index` | esempio di indice derivato ricostruito dai documenti |
| Rami | `branch_control` | fork, merge atomico a tre vie, discard |

Mancano: un modo per dare a un documento **campi** cercabili, un **indice** su quei campi, e una scrittura di **più documenti** in un solo turno.

## 2. Il documento con campi

Un elemento di arco-plan è un documento come i ricordi di Ken, con in più `fields`: coppie nome → valore semplice.

```json
{"key": "plan/arco-ken/elementi/E-042", "title": "Adattatore memoria",
 "original_base64": "…", "ring": "Public", "scope": 0, "segments": [ … ], "claims": [ … ],
 "fields": {"tipo": "elemento", "progetto": "arco-ken", "affidato_a": "plan-01",
            "stato": "in_corso", "priorita": 2, "padre": "plan/arco-ken/elementi/E-001"}}
```

- Valori ammessi: testo, intero, booleano, `null`. Niente oggetti annidati (prima versione).
- I campi fanno parte della versione: reimportare con un campo diverso crea una versione nuova, come il testo. La storia resta leggibile con `revision`.
- Alberi e dipendenze: sia come campo (`padre`) per filtrare, sia come asserzioni (`figlio_di`, `dipende_da`) per attraversare con `corpus_traverse` e `corpus_paths`. Il consumatore sceglie.
- Un documento senza `fields` si comporta esattamente come oggi.

## 3. Indici dichiarati

Si dichiarano nella configurazione del vault, come in MongoDB `createIndex`:

```json
"indexes": [
  {"name": "per_affidamento", "keys": "plan/", "fields": ["progetto", "affidato_a", "stato"]},
  {"name": "per_padre",       "keys": "plan/", "fields": ["padre"]}
]
```

- `keys`: prefisso delle chiavi dei documenti indicizzati.
- `fields`: campi in ordine. Come in MongoDB, l'indice serve ogni domanda che fissa un **inizio** dell'elenco: `progetto`, oppure `progetto` e `affidato_a`, oppure tutti e tre.
- Graph non sa che cosa vogliano dire i campi: tratta ogni nome allo stesso modo.

**Come è fatto.** Un keyspace nuovo, chiavi ordinate:

```text
[indice][ramo][valore 1][valore 2][valore 3][chiave del documento] → (uid della versione, anello, scope)
```

I valori sono codificati in modo che l'ordine dei byte sia l'ordine dei valori. Una domanda diventa una lettura di un intervallo di chiavi in Fjall: legge solo quello che restituisce.

**La domanda.**

```json
{"vault": "plan", "index": "per_affidamento",
 "equals": {"progetto": "arco-ken", "affidato_a": "plan-01", "stato": "in_corso"},
 "limit": 200, "after": null}
```

risponde con i documenti e `next_after`, un **cursore** (l'ultima chiave letta). Si ripassa come `after`. A differenza di `offset`, ogni pagina costa solo la pagina: la pagina 1.000 costa come la prima. Si può aggiungere un intervallo sull'ultimo campo (`stato` da … a …) e l'ordine inverso.

**Permessi.** Ogni voce porta anello e scope; la lettura salta le voci che la sessione non vede e continua fino a riempire la pagina. Una sessione non scopre mai che esiste un documento che non può leggere, nemmeno dal conteggio.

**Scrittura.** Nello stesso batch del documento: si toglie la voce della versione vecchia e si mette quella nuova. Costo: una cancellazione e un inserimento per indice toccato.

**Cancellazione, export, restore.** `corpus_purge` toglie anche le voci. Gli indici non entrano nell'export: sono derivati dai documenti e il restore li ricostruisce. Un indice dichiarato su un vault che ha già documenti si costruisce al montaggio, come `backfill_search_index`. `verify` controlla che ogni voce corrisponda alla versione attiva.

**Limiti della prima versione** (proposti, da confermare):
- l'indice risponde sulla **testa** dei rami; una domanda con `revision` vecchia è rifiutata con un errore chiaro (ricostruire la storia di un indice costa molto e arco-plan non ne ha bisogno);
- i rami: ogni ramo attivo ha le proprie voci; un fork copia le voci del padre solo per i prefissi indicizzati (da misurare), altrimenti indici solo su `main`;
- numero di indici per vault e campi per indice limitati nel blocco `limits`, come gli altri limiti.

## 4. Transazione a una chiamata

```json
{"vault": "plan", "branch": 0, "operations": [
  {"import": { … elemento E-042 con stato "fatto" … }, "expected": "uid:917"},
  {"import": { … passo P-118 … },                       "expected": "absent"},
  {"import": { … riga di registro R-5531 … },           "expected": "absent"}]}
```

- Tutte le operazioni in **un turno** dello scrittore, **un batch**, **una revisione**: o entrano tutte o nessuna.
- `expected` per documento, come `_rev` di CouchDB: `uid:N` (la versione attiva deve essere ancora quella), `absent` (la chiave non deve esistere), oppure omesso (nessun controllo). È `import_document_if` esteso a più documenti. Se un controllo fallisce, la risposta dice quale chiave e quale versione c'è adesso; non si scrive niente.
- Il controllo è per documento, non per revisione del vault: due agenti che toccano elementi diversi non entrano mai in conflitto.
- Nessuna transazione resta aperta: niente lucchetti tenuti, niente scadenze, niente transazioni orfane se un client muore.
- Le operazioni della prima versione: `import` (con campi, asserzioni e link). `corpus_purge` resta fuori: richiede `manage` e una compattazione, non è un'operazione da transazione.
- Tetti nel blocco `limits`: operazioni per transazione e byte totali.

## 5. Prestazioni: che cosa misurare prima di dire "fatto"

Nessuna cifra qui è promessa. La prova dall'ingresso vero (programma release, MCP e CLI) misura:

1. transazione di 3 documenti (elemento, passo, registro) con `Buffer` e con `SyncData`: p50 e p95;
2. domanda «progetto, affidato_a, stato» su 10.000 e 100.000 elementi, prima pagina e pagina 100, contro la stessa domanda composta oggi con `corpus_entity_relations` a pagine;
3. costo aggiunto da 1, 2 e 4 indici su 10.000 import;
4. costruzione di un indice su un vault con 100.000 documenti;
5. due client che scrivono lo stesso elemento: esattamente uno vince, l'altro riceve il conflitto.

L'import massivo (la posta) non passa da qui e non deve rallentare: un vault senza `indexes` non scrive nessuna voce.

## 6. Compatibilità

Tutto è aggiuntivo: campi facoltativi, indici facoltativi, chiamate nuove (`corpus_transaction`, `corpus_index_query`). Le chiamate di Ken e i vault esistenti restano come sono. `corpus_import` accetta in più `fields` ed `expected`.

## 7. Fuori da questa proposta

- Due processi sullo stesso vault: resta un solo proprietario; Ken e arco-plan si collegano allo stesso arco-graphd come servizio (HTTP o HTTPS).
- Transazioni aperte su più chiamate: scartate per scelta del titolare (più lente e con stato da tenere).
- Vincoli come «valore unico»: proponibili, non inclusi.

## 8. Domande aperte per il titolare

1. Indici solo sulla testa dei rami (proposto) o anche nella storia?
2. Rami: indici anche nei rami o solo su `main` nella prima versione?
3. I campi bastano piatti (testo, intero, booleano) o servono liste (per esempio più persone affidate)?
4. Ordine di lavoro rispetto al codificatore in Rust (v0.6.0): prima questo, prima quello, o insieme.
