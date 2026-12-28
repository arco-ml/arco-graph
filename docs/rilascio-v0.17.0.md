# arco-graph v0.17.0

Sopra la v0.16.3.

**Ricerca.** `corpus_search` trova le parole in qualsiasi ordine, senza badare a maiuscole, accenti, punteggiatura e apostrofi; prima i passi con la richiesta intera, poi quelli dei documenti con più parole. Chi aggiunge `distinct_documents: true` ha una riga per documento, ordinata anche sui pezzi di parola, con `score`, `matched`, `superseded` (con `superseded_by`), `subject`, `fields`, `words` e `weak`; senza, la risposta ha la forma di sempre. Dettagli in [ricerca.md](ricerca.md).

**Strati: proporre e approvare.** `layer-propose`, `layer-allow`, `layer-review`, `layer-status`: chi non pubblica propone note, chi pubblica le decide una per una e l'esito torna a chi ha proposto. Le scoperte (`finding/…`) hanno una forma controllata quando si scrivono, e `approval` lo scrive solo il programma.

**Strati: regole e disdetta.** `layer-rules` cambia le condizioni di uno strato pubblicato, con conferma. `layer-unsubscribe` mostra prima che cosa toglie; poi toglie la copia e nient'altro.

**Segno delle purge.** `corpus_document`, `corpus_documents` e `vault_status` danno `purges`: chi tiene in memoria delle letture sa quando una purge ha tolto qualcosa.

**Percorsi e segreti.** Ciò che si condivide, compresi i testi di `--by` e `--reason`, rifiuta anche le cartelle di sistema di Linux e macOS (`/var`, `/etc`, `/tmp`, …). Passano rotte di API, indirizzi web, `/dev/null`, le righe `#!`, gli alias come `@/lib`, i modelli `**/bin` e `$(pwd)/tmp`.

L'indice di ricerca salvato nel vault non cambia. La 0.16.3 apre un vault che ha il segno delle purge e non lo aggiorna.

**Limiti.**
- Il controllo dei percorsi segue un elenco di cartelle di sistema: `/data`, `/scratch` o `/home2` passano. È una scelta: pochi rifiuti sbagliati contano di più.
- Una rotta che comincia come una cartella di sistema (`POST /run/status`, `GET /media/upload`) è rifiutata. Subito dopo `@`, `*` o `)` il percorso non è letto come assoluto (salvo in grassetto o corsivo): per questo passano anche `curl -d @/etc/passwd`, `**/var/log/**` e `)/var/log`. Da stringere nella 0.18.
- Un modello seguito da testo in grassetto sulla stessa riga può essere rifiutato per errore.
- La ricerca è a parole: una domanda con parole del tutto diverse da quelle del testo può non trovare.
- Il miglioramento e `score`/`superseded` ci sono solo con `distinct_documents`. L'ordine non è per rarità delle parole: conta quante parole e quanti pezzi di parola ci sono.
- `weak` non è affidabile: nel banco non ha quasi mai riconosciuto le domande senza risposta. La sua assenza non vuol dire che la risposta c'è.
- Con `distinct_documents` possono uscire documenti che hanno solo pezzi di parola; un documento superato va in fondo e con molti risultati finisce nella pagina dopo.

## English

On top of v0.16.3.

**Search.** `corpus_search` finds words in any order, regardless of case, accents, punctuation and apostrophes; first the passages with the whole query, then those of documents with more of the words. With `distinct_documents: true` there is one row for each document, ordered also by parts of words, with `score`, `matched`, `superseded` (with `superseded_by`), `subject`, `fields`, `words` and `weak`; without it the answer keeps its usual shape. See [ricerca.md](ricerca.md).

**Layers: propose and approve.** `layer-propose`, `layer-allow`, `layer-review`, `layer-status`: a computer that does not publish proposes notes, the publisher decides them one by one and the outcome goes back to the proposer. The form of a finding (`finding/…`) is checked when it is written, and only the program writes `approval`.

**Layers: rules and unsubscribing.** `layer-rules` changes the conditions of a published layer, with a confirmation. `layer-unsubscribe` first shows what it removes; then it removes the copy and nothing else.

**Purges mark.** `corpus_document`, `corpus_documents` and `vault_status` give `purges`, so whoever keeps what it read knows when a purge removed something.

**Paths and secrets.** What is shared, including the texts of `--by` and `--reason`, now also refuses Linux and macOS system folders (`/var`, `/etc`, `/tmp`, …). API routes, web addresses, `/dev/null`, `#!` lines, aliases such as `@/lib`, patterns such as `**/bin` and `$(pwd)/tmp` pass.

The search index saved in the vault does not change. 0.16.3 opens a vault that has the purges mark and does not update it.

**Limits.**
- The path check follows a list of system folders: `/data`, `/scratch` or `/home2` pass. This is a choice: few wrong refusals matter more.
- A route that starts like a system folder (`POST /run/status`, `GET /media/upload`) is refused. Right after `@`, `*` or `)` a path is not read as absolute (except in bold or italics): so `curl -d @/etc/passwd`, `**/var/log/**` and `)/var/log` pass too. To be tightened in 0.18.
- A pattern followed by bold text on the same line may be refused by mistake.
- Search is by words: a question worded entirely unlike the text may not find it.
- The improvement and `score`/`superseded` come only with `distinct_documents`. The order is not by rarity of words: it counts how many words and parts of words are there.
- `weak` cannot be relied on: on the test bench it almost never flagged questions with no answer. Its absence does not mean the answer is there.
- With `distinct_documents` documents holding only parts of words may come out; a superseded document goes last and with many results falls on the next page.
