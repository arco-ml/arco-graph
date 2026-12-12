# Cancellare davvero un documento: `corpus_purge`

Stato: **rilasciata nella v0.4.0** ([nota di rilascio](rilascio-v0.4.0.md)); la v0.3.0 non la contiene. Scheda C01-PURGE della board.

## A che cosa serve

In v0.3.0 una nota scritta non si può togliere: la versione sbagliata resta leggibile per UID, nella ricerca `include_native`, nella storia e nell'export (nota di rilascio, conferma 3). `corpus_purge` toglie una chiave di documento dal vault come se non fosse mai stata importata.

```json
{"vault": "m", "key": "nota"}
```

Serve il permesso di **gestione** (`manage`); la sola scrittura non basta. La chiamata non accetta un contesto per chiamata, perché agisce su tutto il vault, qualunque cosa la sessione veda.

## Che cosa toglie

Per la chiave data, in **tutti i rami** (anche chiusi o scartati) e in **tutte le revisioni**:

- ogni versione del documento (un import, e ogni fusione che lo ha copiato nel ramo padre), il suo indice di ricerca e il puntatore al documento attivo;
- il nodo del documento di ogni versione, con il suo originale e il suo testo normalizzato. Un originale o un testo condiviso con un altro nodo identico resta, perché serve a quell'altro nodo;
- le relazioni (`corpus_relations`, `corpus_entity_relations`) che citavano il documento, i suoi link e i suoi alias;
- le **entità nominate solo da questo documento** (per esempio una persona citata solo lì), con il loro nome. Le entità nominate anche da altri documenti restano (`kept_entities`);
- i vettori dei suoi passaggi nella cache semantica, se c'è;
- nelle serie di visibilità e nel giornale delle modifiche, gli identificativi dei nodi tolti: così nessuna lettura storica incontra un nodo che non esiste più.

Dopo la scrittura i keyspace toccati vengono riscritti (compattazione), così i valori tolti escono dalle tabelle e non solo dall'indice.

La risposta dice che cosa ha tolto:

```json
{"key":"nota","documents":2,"versions":2,"entities":1,"kept_entities":1,
 "originals":2,"texts":3,"vectors":0,"rows":31,"millis":40}
```

## Quando rifiuta

- `unknown document key`: la chiave non c'è, oppure è già stata tolta.
- `a native edge touches or cites this document: remove it before the purge`: un arco nativo (scritto con `graph_put_batch` o con una scrittura con fonte) parte dal documento, arriva al documento o lo cita. Togliere il documento lascerebbe quell'arco senza un capo; l'arco va tolto prima. Le note di Ken passano da `corpus_import` e non hanno archi nativi.

## Che cosa resta sul disco, e come toglierlo

Dopo `corpus_purge` nessuna chiamata, nessuna revisione e nessun export restituisce il contenuto. I byte però possono restare in due posti che la compattazione non raggiunge:

1. **il giornale di Fjall** (`*.jnl`). Fjall lo sostituisce solo dopo circa 64 MB di nuove scritture, e non offre un comando per farlo prima. Nemmeno chiudere e riaprire il vault basta (provato);
2. **un file blob degli originali compressi** (`keyspaces/<n>/blobs/`), per un originale più grande di 1 KiB già compresso. Fjall riscrive quel file solo quando almeno un terzo del suo contenuto è stato tolto.

Per non lasciare **nessun byte**, si ricostruisce il vault con `cli rebuild` (G13, dopo la v0.10.0). Il comando copia solo le voci vive in un vault nuovo, con le stesse chiavi, gli stessi UID e la stessa storia, poi lo confronta voce per voce con il vecchio e lo verifica ([uso](uso-arco-graphd.md#ricostruire-un-vault-cli-rebuild-g13)):

```text
arco-graphd cli config.json ken rebuild m ./m-nuovo
```

Il servizio resta fermo dal rebuild allo scambio (in Ken, `service stop --maintenance`): si mette `m-nuovo` al posto di `m` e si cancella la cartella vecchia. È provato in `purge::a_purged_note_leaves_every_read_and_a_rebuild_leaves_no_byte`: il vault vecchio ha ancora il segreto nel giornale, quello ricostruito non lo ha in nessun file.

Con una versione che non ha `rebuild` si passa dall'export, che dopo la cancellazione non contiene più la nota:

```text
arco-graphd cli config.json ken export m 0 ./m.arcopack ken
arco-graphd cli config.json ken restore nuovo 0 ./m.arcopack ./mappa.json
```

`mappa.json` è `{"scopes":{}}` se il vault non usa scope con nome. Poi si cancella la cartella del vault vecchio. Il restore mette i dati in un ramo nuovo del vault nuovo (risposta `branch`).

Il vault nuovo **non è uguale** al vecchio:
- ogni chiave prende davanti `blake3(namespace)/`, con il namespace dato all'export;
- UID, numeri di documento e revisioni sono nuovi;
- passa solo la testa, non la storia.

Chi legge per chiave deve usare le chiavi nuove ([G12](prova-carico-g6.md#g12-ricostruire-un-vault-vecchio-con-export-e-restore)).

## Come è provata

- Prova interna `purge::tests::a_purged_document_is_gone_from_every_revision_branch_and_file` (arco-core). Una nota con un segreto riconoscibile viene importata, riscritta in un ramo, fusa in main e compressa. Dopo la cancellazione, nella revisione vecchia, nella testa di main e nel ramo:
  - non c'è più il documento, il nodo, l'originale, la ricerca nativa, la ricerca nel corpus o la relazione;
  - le interrogazioni per stato non trovano nodi mancanti;
  - `verify` dice ok e la chiave si può importare di nuovo da zero.

  Sul disco il segreto resta solo nel giornale e nel file blob (sopra).
- Prova dall'ingresso vero `purge::a_purged_note_leaves_every_read_and_a_rebuild_leaves_no_byte` (CLI del programma compilato):
  - la sola scrittura è rifiutata, e anche un contesto per chiamata;
  - la seconda cancellazione dice `unknown document key`;
  - `corpus_search` con `include_native` e `corpus_relations`, sulla testa e sulla revisione vecchia, non contengono il segreto;
  - `get_raw_blob` restituisce `null`;
  - `verify` esce con 0;
  - l'export non contiene il segreto e il vault ricostruito non ha il segreto in **nessun file**.

## Il controllo `verify`

```text
arco-graphd cli config.json ken verify m
```

Legge ogni voce di ogni keyspace da un'unica istantanea e ricontrolla ogni originale con il suo BLAKE3. Si può lanciare accanto a lettori e scrittori e richiede il permesso di gestione. Esce con 1 se trova voci danneggiate e dice in quale keyspace, dopo quale chiave. Sul vault della posta con gli allegati (83.950 originali, 2,19 GB compressi): 0 errori in 16 s.
