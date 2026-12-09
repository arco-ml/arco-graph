# Arco Graph v0.8.0 · nota di rilascio

9 dicembre 2026, per decisione del titolare. Questo rilascio contiene il terzo e ultimo pezzo di P01: **campi, indice per valore, `corpus_select` e `corpus_field_values`**. Un documento dice quale entità descrive e le dà dei campi (per esempio lo stato di un task), e una sola chiamata risponde a «i task aperti di Etzel nel progetto arco-ken». Per chi usa le chiamate della v0.7.0 non cambia nulla. Se si torna alla v0.7.0 ci sono quattro differenze da conoscere ([più sotto](#quattro-differenze-con-la-v070)).

- Uso: [Campi, indice per valore e `corpus_select`](uso-arco-graphd.md#campi-indice-per-valore-e-corpus_select-dalla-v080)
- Proposta completa, differenze dalla proposta e misure: [progetto-indici-e-transazioni.md](progetto-indici-e-transazioni.md#7-prestazioni-che-cosa-si-misura-prima-di-dire-fatto)
- Guida per Ken: [Usarlo come memoria](memoria-per-consumatori.md) · Contratto: [Contratto per i consumatori](contratto-consumatori.md) · Limiti: [limiti.md](limiti.md)
- Programma: `arco-graphd.exe` per Windows x64 allegato alla release `v0.8.0` su GitHub, con `arco-graphd.exe.sha256`. Dichiara `0.8.0` in `serverInfo`. Non è firmato.

Tutto è stato provato su Windows 11 (Rust 1.90.0, MSVC). macOS e Linux non sono stati provati in questo rilascio.

## Che cosa c'è di nuovo

| Novità | Che cosa fa | Provato |
|---|---|---|
| `subject` e `fields` nel documento | In `corpus_import` e nelle operazioni di `corpus_transaction` il documento può dire quale entità descrive (`subject`) e darle dei campi: testo, intero, booleano o `null`. I campi appartengono alla versione del documento: storia, rami, merge e `corpus_purge` li seguono. `corpus_document` li restituisce. In un documento numerato un campo `"{n}"` diventa il numero. | Prove del nucleo (`crates/arco-core/tests/fields.rs`) e dalla CLI e da MCP (`crates/arco-graphd/tests/transports/fields.rs`). |
| `field_indexes` nella voce del vault | Dichiara i campi da indicizzare. Al montaggio l'indice dei campi appena dichiarati si costruisce leggendo i documenti già scritti; poi si aggiorna a ogni scrittura. | Costruzione su 100.000 task; riavvio. |
| `corpus_select` | Le entità di un tipo (`kind`, obbligatorio) che soddisfano una condizione: `all`, `any`, `not`, `field`+`equals`, `related`+`to`/`from`. In ordine di UID, a pagine con `after` e `next_after`, con i campi chiesti e i documenti che li danno. Un campo non indicizzato si filtra lo stesso, leggendo i documenti del tipo, e la risposta lo dice in `unindexed`. | Risposte confrontate con quelle attese su 10.000 e 100.000 task; permessi; revisioni vecchie. |
| `corpus_field_values` | I valori di un campo con il numero di entità che hanno ciascuno. | Conteggi confrontati con quelli attesi. |
| Campi in export e restore | Il pacchetto porta soggetto e campi di ogni documento (campo `fields`); il restore li ricrea. | Export, restore e merge, anche in un vault Operational come quello di Ken. |

## Differenze dalla proposta

La proposta ([sezione 4](progetto-indici-e-transazioni.md#4-che-cosa-aggiunge-la-proposta)) è fatta tutta. Il titolare ha dato il via a queste differenze col rilascio:
- **L'indice non è una bitmap salvata per revisione.** Ogni versione di documento ha una riga per campo e valore, come le relazioni dei documenti. Al momento della domanda le righe diventano bitmap e si incrociano.
- **`kind` è obbligatorio** in `corpus_select`.
- **Un'entità descritta da più documenti** ha un valore se almeno uno di loro lo dà.
- **Due controlli aggiunti:** una condizione si annida al massimo per 32 livelli; un nome di campo ha da 1 a 256 byte.
- **In più rispetto alla proposta:** i campi viaggiano in export e restore; senza `fields` `corpus_select` restituisce tutti i campi; un campo `"{n}"` diventa il numero.

## Misure

Programma release, MCP stdio e HTTP locale, Windows 11. Tutte le risposte confrontate con quelle attese, e tutte giuste. Dettagli, script e che cosa non è misurato: [sezione 7 della proposta](progetto-indici-e-transazioni.md#7-prestazioni-che-cosa-si-misura-prima-di-dire-fatto).

| Misura | Esito |
|---|---|
| Transazione di 3 documenti | p50 0,33 ms in `Buffer`, 3,15 ms in `SyncData` |
| Task aperti di Etzel, 10.000 task | prima pagina 8 ms, tutti 27 ms. Con le chiamate della v0.7.0: 2.490 chiamate, 180 ms |
| Task aperti di Etzel, 100.000 task | prima pagina 87 ms, pagina 100 71 ms, tutti i 10.035 in 1,4 s |
| 10.000 import con 0, 1 o 3 campi indicizzati | 0,20 ms per import in tutti e tre i casi |
| Due indici nuovi su 100.000 task già scritti | 4,1 s al montaggio, una volta sola; i montaggi successivi 0,8 s |
| Due client HTTP sullo stesso task, stessa versione attesa | in tutti i 50 giri uno vince e l'altro riceve il conflitto |
| Vault come quello di Ken, senza `field_indexes` | stesse risposte e stessi tempi della v0.7.0 |

Le misure sono state fatte col programma del ramo prima di due ritocchi: il numero di versione e la correzione del restore descritta qui sotto. Nessuno dei due tocca le letture o le scritture misurate.

**Correzione nata dalla prova di compatibilità.** Il restore di un pacchetto con campi falliva (`unknown branch`) quando i documenti erano Operational, come quelli di Ken, perché rileggeva il soggetto con l'anello Public. Ora il soggetto arriva dalla scrittura stessa. C'è una prova nuova con documenti Operational (`restore_keeps_fields_of_operational_documents`).

## Per Ken: che cosa cambia

**Nulla di ciò che usa già.** Provato col programma della release v0.7.0 (sha256 `b697aca0…4be3`) e il programma di questo rilascio, su due vault come quelli di Ken: `memoria` (note con relazioni, `main_branch_ring` Operational, compressione) e `compiti` (task con relazioni e righe numerate, `SyncData`), scritti dalla v0.7.0. Script `prova_compat.py` nella cartella di log `graph-rilascio-v080-20261209-014925/compat`.

- **Stesse chiamate.** Nessuna sparita; due nuove (`corpus_select`, `corpus_field_values`). Gli schemi delle chiamate che c'erano sono identici: nel catalogo il documento è un oggetto generico, quindi `subject` e `fields` non vi compaiono, e si passano dentro `document`.
- **Stesse risposte.** Sui due vault scritti dalla v0.7.0, la ricerca (anche con `node_uids` e tetto), le relazioni, le relazioni di un'entità, i percorsi, la similarità, `corpus_document` e `corpus_sequence` rispondono esattamente come con la v0.7.0. Un reimport identico risponde `written: false` come prima.
- **I campi dichiarati dopo, su `compiti`.** Le 12 versioni nuove dei task con `subject` e `fields` sono state scritte tutte. «Aperti di Etzel nel progetto arco-ken» dà i due task attesi, dall'indice. I valori di `stato` hanno i conteggi giusti, le pagine danno `next_after`, e un campo non dichiarato risponde con `unindexed`. Un task chiuso insieme alla sua riga di registro (numero 13) esce dalla risposta, anche dopo il riavvio.
- **Si torna indietro.** Con la configurazione senza `field_indexes`, la v0.7.0 riapre i due vault. Risponde come la v0.8.0 e legge i task, senza campi. `verify` è sano sui tre vault.
- **Le quattro differenze, provate.** Con `field_indexes` la v0.7.0 non parte. Un task cambiato dalla v0.7.0 perde i campi; uno reimportato identico li tiene. Il restore della v0.7.0 rifiuta il pacchetto con campi (`unknown field fields`, uscita 1). Quello della v0.8.0 lo ripristina, e dopo il merge la copia risponde con gli stessi task aperti.

### Dichiarare i campi in un vault creato prima

I vault di Ken esistono già: non serve crearne uno nuovo né migrare niente.

1. **Sostituire `arco-graphd.exe`** a processo spento.
2. **Aggiungere `field_indexes`** alla voce del vault in cui si vuole filtrare per campo, per esempio `"compiti": {…, "field_indexes": ["stato", "priorita"]}`. Gli altri vault (per esempio `memoria`) restano come sono.
3. **Riavviare arco-graphd.** Al montaggio costruisce l'indice dai documenti già scritti. I documenti scritti prima non hanno campi, quindi all'inizio l'indice è vuoto.
4. **Scrivere una versione nuova di ogni documento** che deve avere campi: stessa chiave, con `subject` e `fields`, con `corpus_import` o in una `corpus_transaction` (anche con `expected`). La versione nuova entra nell'indice; quella vecchia resta nella storia. Da lì in poi ogni cambio di stato è una versione nuova.

Finché un documento non ha `subject`, la sua entità non compare in `corpus_select`: il tipo si riconosce dal soggetto dichiarato, non dalle relazioni. Si può dichiarare un campo in `field_indexes` più tardi: la costruzione si rifà da sola al montaggio successivo. Su 100.000 documenti ci vogliono circa 4 s, una volta sola. Un campo non dichiarato si può filtrare lo stesso, più lentamente, e la risposta lo dice in `unindexed`.

Per passare alla v0.8.0 basta sostituire `arco-graphd.exe` a processo spento. Per tornare alla v0.7.0 si toglie prima `field_indexes` dalla configurazione.

## Quattro differenze con la v0.7.0

Il vault non cambia formato: la v0.7.0 lo riapre e legge tutti i documenti, ma senza campi. Quattro cose però la v0.7.0 non le sa fare:

1. **Rifiuta una configurazione con `field_indexes`** (`unknown field field_indexes`) e non parte. Per tornare alla v0.7.0 si toglie il campo dalla configurazione.
2. **Un documento cambiato con la v0.7.0 perde i campi.** La versione nuova non li ha e il documento esce da `corpus_select`. Un reimport identico invece non scrive niente, e i campi restano.
3. **Un `corpus_purge` fatto con la v0.7.0 lascia sul disco soggetto e campi del documento.** Nessuna chiamata li restituisce, perché il documento non c'è più. Si tolgono con export e restore in un vault nuovo.
4. **Un pacchetto con campi non si ripristina con la v0.7.0.** Il suo restore lo rifiuta intero (`unknown field fields`) e non scrive niente. Un pacchetto senza campi si ripristina come prima.

## Prove del workspace

`cargo test --workspace --locked`: 168 superati su Windows 11; clippy (`-D warnings`) e rustfmt puliti. Log nella cartella `graph-rilascio-v080-20261209-014925`.

## Limiti noti

Restano quelli della [v0.3.0](rilascio-v0.3.0.md#limiti-noti), della [v0.4.0](rilascio-v0.4.0.md#limiti-noti), della [v0.5.0](rilascio-v0.5.0.md#limiti-noti), della [v0.6.0](rilascio-v0.6.0.md#limiti-noti) e della [v0.7.0](rilascio-v0.7.0.md#limiti-noti). Non vale più quello su campi e `corpus_select`, che ora ci sono; sono misurate anche le prestazioni di transazioni e sequenze. In più:

| Limite | Ripiego |
|---|---|
| Ogni pagina di `corpus_select` rifà l'incrocio intero: leggere 10.035 risultati a pagine da 1.000 costa 11 incroci (1,4 s su 100.000 task). | Pagine più grandi (fino a `limits.relations`), o una condizione più stretta. |
| Le righe delle versioni vecchie si saltano a ogni domanda, quindi il costo cresce con la storia dei documenti. | Nessuno per ora; da rimisurare su vault con molta storia. |
| Solo uguaglianza: niente intervalli, ordinamento per campo, testo parziale. | Un campo per ogni valore che serve filtrare; ordinare nel consumatore. |
| Non misurati: più rami, campi con molti valori diversi, letture e scritture insieme. | Da misurare quando servono. |

## Modifiche al contratto rispetto alla v0.7.0

- Campi facoltativi `subject` e `fields` nel documento di `corpus_import` e delle operazioni di `corpus_transaction`; `corpus_document` li restituisce quando ci sono.
- Campo facoltativo `field_indexes` nella voce del vault.
- Chiamate nuove `corpus_select` e `corpus_field_values`, con `limit` fino a `limits.relations`.
- Pacchetto di export: campo `fields` nei documenti, presente solo per i documenti che ne hanno.
- Nessuna chiamata tolta; formato del vault invariato (righe nuove con tag che la v0.7.0 ignora).
