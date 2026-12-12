# Micro-piano G11 · guardia di `corpus_transaction` su una `corpus_select`

| | |
|---|---|
| Compito | E-60c143a4f7e1, storia E-a3b542c4ed5c (arco-plan) |
| Approvazione | coord-01, messaggio 26d849e9 |
| Chi lo chiede | plan-01: messaggi 31bc2f0f, ba623ee0, dc76cc51 |
| Ramo | `claude/plan-in-graph` |

## Il bisogno

La chiusura di un padre legge le figlie con una `corpus_select` e poi scrive. Se fra la lettura e la scrittura nasce una figlia nuova, oggi nessuna guardia per chiave se ne accorge: è il «fantasma». Fino ad ora lo copriva il documento `plan/figlie`, che però ogni figlia riscrive, ed è la causa delle cadute nel caso 5 di G6.

A plan-01 basta sapere che **l'insieme è cambiato**. Lo stato delle figlie che c'erano già lo protegge una guardia per chiave sui loro documenti.

## La forma

```json
"guards": [
  {"key": "plan/storia/P", "expected": 4},
  {"select": {"kind": "elemento",
              "where": {"all": [{"field": "progetto", "equals": "PRG-1"},
                                {"field": "padre", "equals": "E-7"}]}},
   "revision": 41}
]
```

- **Che cosa entra nella guardia.**
  - `select.kind` e `select.where` sono gli stessi di `corpus_select`: campi, `related`, `all`, `any`, `not`.
  - `limit`, `after` e `fields` non ci sono, perché la guardia confronta l'insieme intero.
  - `revision` è la `revision` che `corpus_select` ha dato alla prima pagina.
- **Che cosa controlla.** Nel turno dello scrittore, prima delle scritture, si calcola l'insieme degli UID delle entità che rispondono:
  - alla revisione `revision` del ramo della transazione;
  - alla testa del ramo, cioè quello che lo scrittore vede adesso.

  Le due viste usano il contesto di chi scrive, quindi gli stessi anelli e scope della sua lettura. Se gli insiemi sono diversi, la transazione non scrive niente e risponde con un conflitto.
- **Le regole.**
  - Una guardia ha `key` ed `expected`, oppure `select` e `revision`, non tutti e due. Un insieme diverso è rifiutato come oggi.
  - Le guardie su ricerca contano nello stesso massimo di `guards`.
  - Una `revision` fuori da quelle leggibili del ramo è un errore di parametri, non un conflitto: oltre la testa, o già potata.

## Il conflitto

- **Codice.** Lo stesso `-32010` (`DOCUMENT_CHANGED`) delle guardie per chiave, così `ConflittoGrafo.Leggi` lo riconosce già dal codice.
- **Testo.** La chiave è finta, `select:<kind>`, nel testo di sempre: `document select:elemento changed: active version is absent`. È quello che plan-01 ha già nel suo grafo finto.
- **Dati.** `data` resta quello di oggi, `{"conflict":"document_changed","key":"select:elemento","active":null}`, più `"guard":"select"`, `"revision"` e i numeri `"entered"` e `"left"`, cioè quante entità sono entrate nella ricerca e quante ne sono uscite. Non c'è nessun UID né nome: una figlia di un anello che chi scrive non vede non entra nel suo insieme, quindi il conflitto non può parlarne.

## Un graphd senza G11

- **v0.10.0** (e questo ramo prima di G11) rifiuta la guardia, perché `guards` ha `deny_unknown_fields` e `key` è obbligatorio. Provato: risponde `-32000` con `unknown field `revision`, expected `key` or `expected``. Nessuna transazione passa senza la guardia.
- **v0.9.2** ignora `guards` del tutto. Per questo plan accende l'interruttore solo se `tools/list` dichiara `inputSchema.properties.guards.items` con la proprietà `select`, come già per `guards` nella v0.10.0.

## Costo

- Due valutazioni della ricerca dentro il turno dello scrittore, senza pagine né righe da restituire: solo gli insiemi di UID.
- Per le figlie di un padre sono poche righe, quindi qualche ms su un vault nuovo (G10). Una ricerca larga, per esempio tutto un tipo, costa come una `corpus_select` intera e tiene il turno dello scrittore per quel tempo: va detto nella documentazione.
- Nessun tetto nuovo: non è chiesto. Se serve, lo propongo.

## Che cosa faccio e come lo provo

1. **arco-core.**
   - `SelectGuard { kind, condition, revision }`, in una lista accanto alle guardie per chiave, in `transact_guarded_for`.
   - Una funzione interna per l'insieme delle entità di una ricerca, che riusa `Reader::eval` e il filtro delle fonti di `corpus_select`.
   - Test unitari:
     - una figlia nata dopo R → conflitto;
     - una tolta → conflitto;
     - una che cambia solo un campo che non è nella ricerca → nessun conflitto;
     - una che esce dalla ricerca perché cambia `padre` → conflitto;
     - un anello non visto → nessun conflitto;
     - R oltre la testa → errore.
2. **arco-graphd.**
   - In `guards`, una guardia per chiave oppure una su ricerca; lo schema in `tools/list` dichiara le due forme.
   - Il conflitto con `-32010`, il testo e `data` come sopra.
   - Test di trasporto: CLI e MCP, schema, rifiuti.
3. **Dall'ingresso vero.**
   - Due client HTTP su arco-graphd: il primo legge le figlie, il secondo crea una figlia, il primo chiude il padre con la guardia → conflitto. Rifatto senza la figlia nuova → passa.
   - Mutazione: guardia ignorata → la prova va in rosso.
4. **Documentazione** in uso, contratto e limiti, con il costo. Poi suite intera una volta, clippy e fmt; commit, push ed eseguito con il tempo.

Dentro G11 c'è anche il seguito di G10, già fatto in 6e8109e: `cache_mb` con predefinito 64 MiB, e `cache_bytes` in `vault_status` con il suo test.

**Stima**: 4–6 ore.
