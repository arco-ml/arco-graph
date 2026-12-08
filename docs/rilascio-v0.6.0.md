# Arco Graph v0.6.0 · nota di rilascio

8 dicembre 2026, per decisione del titolare. Questo rilascio contiene il primo pezzo di P01: più documenti si scrivono **tutti o nessuno**, ogni scrittura può chiedere che il documento non sia cambiato nel frattempo, e un documento si legge per chiave con il suo UID. Così Ken e plan-01 possono iniziare a usare arco-graph come archivio di arco-plan, senza aspettare la sequenza. Per chi usa le chiamate di prima non cambia nulla.

- Uso: [Più documenti insieme e versione attesa](uso-arco-graphd.md#più-documenti-insieme-e-versione-attesa-dalla-v060)
- Proposta completa e prossimi pezzi: [progetto-indici-e-transazioni.md](progetto-indici-e-transazioni.md)
- Guida per Ken: [Usarlo come memoria](memoria-per-consumatori.md) · Contratto: [Contratto per i consumatori](contratto-consumatori.md) · Limiti: [limiti.md](limiti.md)
- Programma: `arco-graphd.exe` per Windows x64 allegato alla release `v0.6.0` su GitHub, con `arco-graphd.exe.sha256`. Dichiara `0.6.0` in `serverInfo`. Non è firmato.

Tutto è stato provato su Windows 11 (Rust 1.90.0, MSVC). macOS e Linux non sono stati provati in questo rilascio.

## Che cosa c'è di nuovo

| Novità | Che cosa fa | Provato |
|---|---|---|
| `corpus_transaction` | Più documenti in un turno dello scrittore, un batch su disco e una revisione: tutti o nessuno. Ogni operazione ha i campi di `corpus_import`. Le entità nuove nominate da più operazioni diventano un solo nodo. Un documento identico alla versione attiva non viene riscritto; se nessuno cambia, non nasce una revisione. | Prove del nucleo (`crates/arco-core/tests/transaction.rs`) e dalla CLI e da MCP (`crates/arco-graphd/tests/transports/transaction.rs`). |
| `expected` | In `corpus_import` e in ogni operazione di `corpus_transaction`: l'UID della versione attiva, oppure `"absent"`. Se non corrisponde, niente è scritto e l'errore dice quale chiave e che cosa c'è: `document plan/task/E-1 changed: active version is 7`. | Due thread con la stessa versione attesa: uno vince, l'altro riceve il conflitto con l'UID del vincitore. |
| `corpus_document` | La versione attiva di una chiave: UID (`document`), titolo, `version_revision`, `revision`, anello, scope, numero di asserzioni. Con `revision` legge la versione di allora. Una chiave assente e una che la sessione non vede rispondono uguale: `"document": null`. | Anche con un contesto per chiamata più stretto. |
| `limits.transaction_operations` | Operazioni in una transazione: 100, da 1 a 10.000. Il catalogo MCP lo mostra come `maxItems`. | Fuori intervallo il servizio non parte; oltre il tetto la chiamata è rifiutata. |

### La prova di plan-01, rifatta col programma release

plan-01 aveva trovato due problemi con la v0.5.0: uno spostamento che fallisce a metà resta a metà, e una scrittura senza controllo passa sopra una più nuova. Rifatta dall'ingresso vero (CLI e MCP) su un vault scritto dalla v0.5.0. Script e log: `graph-p01-20261208-213654/prova-ingresso`.

| Passo | Esito |
|---|---|
| Spostamento di un task con la sua riga di registro, la riga con una versione vecchia | rifiutato: `document plan/registro/1 changed: active version is 6`; né il task né la riga cambiano |
| Lo stesso spostamento con le versioni giuste | task e riga nella stessa revisione |
| Un secondo scrittore con la versione letta prima dello spostamento | rifiutato con l'UID attuale |
| Una scrittura senza `expected` | passa, come nella v0.5.0 |
| La v0.5.0 riapre il vault | legge anche i documenti scritti in transazione |

## Per Ken: che cosa cambia

**Nulla di ciò che usa già.** Provato con il programma della release v0.5.0 (sha256 `73429e83…c387`) e il programma di questo rilascio, sullo stesso vault, con la configurazione della guida (`main_branch_ring`, scope di un agente, compressione). Script `prova_compat.py` nella cartella di log `graph-rilascio-v060-20261208-215634/compat`.
- **Stesse chiamate.** Nessuna sparita; due nuove (`corpus_document`, `corpus_transaction`); nello schema di `corpus_import` solo il campo facoltativo `expected` in più, campi obbligatori uguali.
- **Stesse risposte.** Ricerca (anche con `node_uids` e tetto), relazioni, relazioni di un'entità, percorsi e similarità rispondono esattamente come con la v0.5.0. Un reimport identico senza `expected` risponde `written: false` come prima.
- **Si torna indietro.** Dopo la v0.6.0, con documenti scritti in transazione, la v0.5.0 riapre lo stesso vault, risponde come la v0.6.0 e trova anche il documento nuovo. `verify` sano.

Per passare alla v0.6.0 basta sostituire `arco-graphd.exe` a processo spento.

## Prove del workspace

`cargo test --workspace --locked`: 154 superati su Windows 11; clippy (`-D warnings`) e rustfmt puliti.

## Limiti noti

Restano quelli della [v0.3.0](rilascio-v0.3.0.md#limiti-noti), della [v0.4.0](rilascio-v0.4.0.md#limiti-noti) e della [v0.5.0](rilascio-v0.5.0.md#limiti-noti). In più:

| Limite | Ripiego |
|---|---|
| La sequenza per i numeri di registro non c'è ancora (2 metodi su 51 della prova di plan-01). | È il prossimo pezzo di P01. |
| Campi, indice per valore e `corpus_select` non ci sono ancora. | Filtrare per stato con le relazioni a pagine, come nella prova di plan-01. |
| `corpus_purge` non entra in una transazione. | Chiamata a parte, con il permesso di gestione. |
| Due client che scrivono davvero insieme sono stati provati nel nucleo (due thread) e su MCP in sequenza, non con due client HTTP. | — |
| Le prestazioni di una transazione non sono ancora misurate. | Misure a fine P01 (sezione 7 della proposta). |

## Modifiche al contratto rispetto alla v0.5.0

- Chiamate nuove `corpus_transaction` e `corpus_document`; campo facoltativo `expected` in `corpus_import`.
- Configurazione: `limits.transaction_operations`, facoltativo.
- Nel nucleo, il controllo di un documento verifica prima che anello e scope coincidano con la versione esistente, poi la versione attesa: un conflitto non rivela l'UID di un documento con un'altra classificazione. Per le chiamate di arco-graphd non cambia nulla, perché prima della v0.6.0 non avevano la versione attesa.
- Nessuna chiamata tolta; formato del vault e del pacchetto snapshot invariati.
