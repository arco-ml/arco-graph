# Proposta: arco-graph come archivio di arco-plan

Stato: **proposta condivisa, nessun codice scritto**. Scheda P01-INDICI. Per il titolare, per Ken (arco-ken) e per chi adatta l'archivio di arco-plan (`ISessione`). Ogni cosa è segnata come **c'è (versione)** o **proposta**. Le proposte si fanno solo dopo il via del titolare e non hanno ancora una versione.

Scelta del titolare (8 dicembre): **la soluzione più veloce**.

**Avanzamento.** Il titolare ha dato il via al codice nell'ordine proposto, prima del codificatore E5. **Pezzo 1 rilasciato nella v0.6.0** ([nota](rilascio-v0.6.0.md)): `corpus_transaction` con `expected`, `corpus_document` ed `expected` in `corpus_import`. Uso: [uso-arco-graphd.md](uso-arco-graphd.md#più-documenti-insieme-e-versione-attesa-dalla-v060). **Pezzo 2 rilasciato nella v0.7.0** ([nota](rilascio-v0.7.0.md)): la sequenza (`"sequence"` nelle operazioni, `corpus_sequence`, export e restore con le sequenze, solo su `main`). Prossimo pezzo: campi, indice per valore e `corpus_select`.

## 1. In breve

- Graph non conosce arco-plan. I nomi di tipi, relazioni e campi li sceglie il consumatore; graph li tratta tutti allo stesso modo.
- **Relazioni** per i legami fra cose che hanno un'identità: chi ha in carico il task, a quale progetto appartiene, chi è il padre, da chi dipende. Ci sono già.
- **Campi indicizzati** per i valori che descrivono la cosa: stato, priorità, tipo. Sono una proposta.
- Una domanda come «task aperti affidati a Etzel» diventa l'**incrocio di due bitmap**: chi punta a Etzel con `affidato_a`, e chi ha `stato = aperto`. Si legge a pagine con un cursore e senza tetto. È una proposta.
- Più scritture in **una sola chiamata**, tutte o nessuna, con il controllo «solo se questo documento non è cambiato». È una proposta: il controllo per un documento solo esiste già nel nucleo, ma non è offerto da fuori.
- Vale anche per Ken: niente di quello che usa oggi cambia.

## 2. Come modellare: relazione o campo

| Usa una **relazione** quando… | Usa un **campo** quando… |
|---|---|
| dall'altra parte c'è una cosa con identità propria: persona, progetto, task padre, dipendenza | è un valore dell'elemento: stato, priorità, tipo, scadenza |
| serve percorrerla, anche al contrario: «su cosa lavora Etzel», «cosa blocca questo task» | serve filtrare o ordinare, non c'è niente da visitare |
| ha una storia o una fonte sua: chi l'ha decisa, quando | ha pochi valori, o valori che hanno un ordine |

**Due errori da evitare:**
- **Lo stato come relazione verso un nodo «aperto».** Quel nodo finirebbe collegato a tutti i task aperti, e ogni cambio di stato riscriverebbe la sua lista.
- **Chi lo ha in carico solo come campo.** Così non si potrebbe più chiedere «su cosa lavora Etzel, in tutti i progetti, con le dipendenze».

**Esempio di arco-plan:**

| Cosa | Come |
|---|---|
| progetto `arco-ken` | entità `progetto` |
| task `E-042` | documento con chiave `plan/arco-ken/task/E-042`, che descrive l'entità `task E-042` |
| `E-042` appartiene ad `arco-ken` | relazione `appartiene_a` |
| `E-042` è figlio di `E-001` | relazione `figlio_di` |
| `E-042` dipende da `E-040` | relazione `dipende_da` |
| `E-042` affidato a Etzel | relazione `affidato_a` → entità `persona Etzel` |
| stato, priorità, scadenza | campi `stato`, `priorita`, `scadenza` |
| riga di registro | vedi la sezione 6 |

## 3. Come si usa già oggi (v0.5.0, c'è)

**Scrivere un task con le sue relazioni.** Una chiamata `corpus_import`: la chiave è stabile, e reimportarla crea una versione nuova.

```json
{"vault": "plan", "document": {
  "key": "plan/arco-ken/task/E-042", "title": "E-042 · Adattatore memoria",
  "original_base64": "…testo del task…", "ring": "Public", "scope": 0,
  "segments": [{"text": "E-042 · Adattatore memoria …", "location": {"Lines": {"first": 1, "last": 3}}}],
  "claims": [
    {"subject": {"kind": "task", "name": "E-042"}, "predicate": "appartiene_a", "object": {"kind": "progetto", "name": "arco-ken"}, "segment": 0},
    {"subject": {"kind": "task", "name": "E-042"}, "predicate": "affidato_a",   "object": {"kind": "persona",  "name": "Etzel"},    "segment": 0},
    {"subject": {"kind": "task", "name": "E-042"}, "predicate": "ha_stato",     "object": {"kind": "stato",    "name": "aperto"},   "segment": 0}]}}
```

**Leggere i task di Etzel, a pagine.** Si chiedono le relazioni che arrivano a Etzel:

```json
{"vault": "plan", "entity": {"kind": "persona", "name": "Etzel"},
 "predicate": "affidato_a", "direction": "Reverse", "limit": 1000, "offset": 0}
```

Finché nella risposta c'è `next_offset`, si ripassa come `offset`, con la stessa `revision`.

**Che cosa manca oggi:**
- **Il filtro sullo stato va fatto dal consumatore.** Per ogni task bisogna leggere `ha_stato`, quindi una chiamata in più per ognuno. Oggi lo stato si può tenere solo come relazione, cioè proprio l'errore della sezione 2: va bene solo per poche centinaia di task.
- **Le scritture insieme non sono atomiche.** Un task, un passo e una riga di registro sono tre import: se il secondo fallisce, il primo resta scritto.
- **Il controllo «solo se non è cambiato» non è offerto da fuori.** Nel nucleo esiste per un documento alla volta (`import_document_if`).

## 4. Che cosa aggiunge la proposta

### 4.1 Campi del documento (proposta)

Il documento dichiara l'entità che descrive (`subject`) e i suoi campi:

```json
"subject": {"kind": "task", "name": "E-042"},
"fields": {"stato": "aperto", "priorita": 2, "scadenza": "2026-12-19"}
```

- **Valori:** testo, intero, booleano, `null`.
- **Storia:** i campi fanno parte della versione. Cambiare lo stato vuol dire reimportare con `"stato": "fatto"`; la versione vecchia resta leggibile con `revision`.
- **Entità:** i campi stanno sull'entità `subject`, la stessa che fa da capo alle relazioni. Così relazioni e campi si possono incrociare.
- **Compatibilità:** un documento senza `subject` e `fields` funziona come oggi.

### 4.2 Indice per valore (proposta)

Nella configurazione del vault si dichiara quali campi indicizzare:

```json
"field_indexes": ["stato", "priorita", "tipo"]
```

- **Com'è fatto:** per ogni coppia campo-valore graph tiene una **bitmap** delle entità, per esempio `stato = aperto`. È lo stesso tipo di struttura che usa già per le relazioni, dove per ogni nodo e predicato c'è la bitmap di chi punta a quel nodo.
- **Storia:** le bitmap si salvano per revisione con lo stesso meccanismo delle relazioni (differenze e checkpoint). Quindi si può chiedere anche com'era lo stato alla revisione N.
- **Elenco dei valori:** le chiavi dell'indice sono già l'elenco dei valori distinti di un campo, con i conteggi. È l'equivalente della Distinct Value Cache di InfluxDB.
- **Campi non dichiarati:** si salvano e si leggono, ma non si filtrano in fretta.

### 4.3 Domanda per incrocio (proposta: `corpus_select`)

«Task aperti affidati a Etzel nel progetto arco-ken»:

```json
{"vault": "plan", "kind": "task",
 "where": {"all": [
   {"field": "stato", "equals": "aperto"},
   {"related": "affidato_a",   "to": {"kind": "persona",  "name": "Etzel"}},
   {"related": "appartiene_a", "to": {"kind": "progetto", "name": "arco-ken"}}]},
 "fields": ["stato", "priorita"], "limit": 200, "after": null}
```

- **Condizioni:** `all`, `any`, `not`. `related` con `to` segue la relazione in avanti, con `from` all'indietro.
- **Calcolo:** ogni condizione è una bitmap, e graph le incrocia. È ciò che `graph_pattern_intersect` fa già con i suoi filtri, più due filtri nuovi: «relazione verso X» e «campo uguale a».
- **Risposta:** entità, campi richiesti e fonte (chiave, documento, revisione). C'è `next_after` finché ci sono altre pagine. Il cursore è l'ultimo UID letto, quindi ogni pagina costa solo la pagina e le pagine non cambiano a parità di `revision`.
- **Permessi:** l'incrocio parte già dalle sole entità che la sessione può vedere. Nessun conteggio rivela quelle nascoste.
- **Ordinare per un campo o cercare per intervallo** («scadenza fra lunedì e venerdì, in ordine») non si fa con le bitmap. Sarebbe un secondo passo: un indice ordinato, solo per i campi che lo chiedono.

### 4.4 Transazione in una chiamata (`corpus_transaction`: fatta nel pezzo 1, campi esclusi)

Chiudere un task scrivendo anche il passo e la riga di registro:

```json
{"vault": "plan", "operations": [
  {"document": { "key": "plan/arco-ken/task/E-042", "fields": {"stato": "fatto"}, … }, "expected": 917},
  {"document": { "key": "plan/arco-ken/passi/P-118", … },                                 "expected": "absent"}]}
```

- **Tutto o niente:** tutte le operazioni avvengono in un solo turno dello scrittore, un solo batch su disco e una sola revisione.
- **`expected` per ogni documento**, come `_rev` in CouchDB:
  - un numero N: la versione attiva deve essere ancora l'UID N;
  - `absent`: la chiave non deve esistere;
  - omesso: nessun controllo.

  L'UID di versione arriva nella risposta di ogni import e di ogni lettura.
- **Conflitto:** la risposta dice quale chiave è cambiata e la sua versione attuale, e non si scrive niente. Il consumatore rilegge e riprova.
- **Nessuna transazione resta aperta:** niente lucchetti e niente scadenze. Due agenti che toccano documenti diversi non entrano mai in conflitto.
- **Limiti:** il numero di operazioni e il totale dei byte sono limitati in `limits`, come gli altri tetti. `corpus_purge` resta una chiamata a parte, perché richiede `manage`.
- **Durabilità:** per i dati di plan si consiglia `durability: SyncData`, perché ogni commit aspetta il disco.

### 4.5 Richieste della prova di plan-01 (8 dicembre)

La prova di plan-01 sulla v0.5.0 (arco-plan, ramo `lavoro/plan-01-prova-grafo` 844abef, `doc/prova_arco-graph-archivio.md`) ha dato tre risultati:
- 46 metodi su 51 si fanno già;
- uno spostamento che fallisce a metà resta a metà;
- una scrittura senza controllo passa sopra una più nuova.

Ken l'ha rifatta, con 14 controlli su 14. Ordine di lavoro confermato da Ken e plan-01: **prima `corpus_transaction` con `expected`**. Ne nascono quattro proposte e un punto non previsto.

| Richiesta | Esito | Proposta |
|---|---|---|
| Documento corrente per chiave, con il suo uid | proposta | `corpus_document` con `key`: dà uid della versione attiva, titolo, campi e revisione. È la lettura che `import_document_if` fa già nel nucleo, e serve a `expected` |
| `get_raw_blob` come testo o base64 | proposta | campo facoltativo `encoding` (`base64`, `utf8`); senza il campo, la risposta resta l'elenco di numeri di oggi |
| Ordine di `corpus_entity_relations` all'indietro | ordine di inserimento: non previsto | Oggi, con un predicato dato, l'ordine segue l'UID dell'entità soggetto, che nasce la prima volta che l'entità viene nominata. Le pagine sono stabili alla stessa revisione. Proposta: scrivere questo ordine nel contratto. Per un ordine nel tempo si usano un campo o una sequenza |
| Giornale preallocato di 64 MiB impostabile | non previsto | costante fissa di Fjall 3.1.13 (`PRE_ALLOCATED_BYTES`); da riconsiderare quando Fjall la renderà impostabile |
| Contatore o sequenza dentro `corpus_transaction` | proposta | operazione `sequence` con un nome: dà il numero successivo nella stessa transazione, da usare nella chiave o in un campo. Il contatore sta nello stesso batch, quindi non ci sono buchi. «Dopo il numero N» si legge con un cursore |

Esempio di sequenza:

```json
{"vault": "plan", "operations": [
  {"sequence": "registro/arco-ken", "as": "n"},
  {"document": {"key": "plan/arco-ken/registro/{n}", "fields": {"numero": "{n}"}, … }, "expected": "absent"}]}
```

### 4.6 Il valore corrente (c'è)

La vista corrente è già la testa del ramo: senza `revision`, ogni lettura dà l'ultimo valore. Una cache in memoria come la Last Value Cache di InfluxDB si aggiunge solo se le misure della sezione 7 la chiedono.

## 5. Esempi d'uso completi (con la proposta)

| Che cosa vuole arco-plan | Come |
|---|---|
| creare progetto e primo task | `corpus_transaction` con due import, `expected: "absent"` |
| cambiare lo stato | `corpus_transaction` (o `corpus_import`) con `fields.stato` e `expected: N` |
| task aperti di Etzel | `corpus_select` con `stato = aperto` e `affidato_a → Etzel` |
| tutti i valori di stato, con i conteggi | lettura dell'indice di `stato` (proposta) |
| che cosa blocca E-042 | `corpus_entity_relations` su `task E-042`, `dipende_da`, oppure `corpus_traverse` per più salti (c'è) |
| sottoalbero di E-001 | `corpus_traverse` su `figlio_di` al contrario (c'è) |
| com'era il progetto venerdì | ogni chiamata con `revision` (c'è; per `corpus_select` è una proposta) |
| togliere un task | `corpus_purge` con la chiave (c'è dalla v0.4.0, richiede `manage`) |

## 6. Le righe di registro (da decidere)

Le righe di registro si aggiungono e non si modificano: sono una serie nel tempo, come quelle per cui è fatto InfluxDB. Ci sono due possibilità:
- **A. Documenti come gli altri.** Funziona subito, ma ogni riga è un'entità del grafo, e per «le righe di ieri» serve un campo data.
- **B. Keyspace temporale (proposta).** Chiave ordinata (serie, tempo), lettura per intervallo di date, nessuna relazione. Le stesse idee di InfluxDB (buffer in memoria, scrittura in ordine di tempo) in Fjall, senza un altro server. Sarebbe una scheda a parte, se serve.

## 7. Prestazioni: che cosa si misura prima di dire «fatto»

Nessuna cifra è promessa. Le misure si fanno sul programma release, via MCP e via CLI:

1. Transazione di 3 documenti, con `Buffer` e con `SyncData`: p50 e p95.
2. «Task aperti di Etzel» su 10.000 e su 100.000 task: prima pagina e pagina 100. Confronto con la composizione di oggi (sezione 3).
3. Costo aggiunto da 1 e da 3 campi indicizzati su 10.000 import.
4. Costruzione degli indici su un vault che ha già 100.000 documenti.
5. Due client che scrivono lo stesso task: uno solo vince, l'altro riceve il conflitto.
6. Un vault senza `field_indexes` (per esempio la posta, o Ken) non rallenta.

## 8. Compatibilità e vincoli

- Tutto è aggiuntivo: campi facoltativi, indici facoltativi, chiamate nuove. Le chiamate di Ken e i vault esistenti restano come sono.
- **Un vault ha un solo processo proprietario** (c'è). Perché Ken e arco-plan usino lo stesso vault, arco-graphd deve girare come servizio e i due si collegano via HTTP locale o HTTPS, ciascuno con la propria sessione e i propri scope. In alternativa si usano due vault separati.
- Le relazioni scritte da un documento si tolgono reimportandolo senza quelle relazioni (c'è). Gli archi nativi (`graph_put_batch`) non si tolgono, quindi per arco-plan si usano i documenti.

## 9. Domande aperte

1. Servono campi con liste, per esempio più persone affidate? Proposta: no, perché più persone si esprimono con più relazioni `affidato_a`.
2. Righe di registro: A o B della sezione 6?
3. Ordine di lavoro rispetto al codificatore E5 in Rust (v0.6.0)? Lato arco-plan l'ordine è già chiaro: prima `corpus_transaction` con `expected` e `corpus_document`, poi la sequenza, poi campi e `corpus_select`.
4. Lato Ken e arco-plan: chi scrive l'adattatore di `ISessione` verso graph, e serve prima una prova su un progetto finto, con le chiamate di oggi (sezione 3)?
