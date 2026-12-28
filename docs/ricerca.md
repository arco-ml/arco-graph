# La ricerca nei documenti (`corpus_search`)

[English below](#english)

Dalla 0.17.

- Con più parole escono i passi che ne contengono **almeno una**. Prima quelli che contengono la richiesta intera, poi quelli dei documenti con più parole, poi i passi con più parole; a parità, in ordine di chiave. La risposta è quella di sempre: `revision`, `hits`, `truncated`.
- Con `distinct_documents: true` esce **una riga per documento**, ordinata mettendo insieme due classifiche: le parole trovate (come sopra) e i pezzi di quattro lettere in comune, che trovano «compilata» da «compilazione». `score` è il valore di quest'ordine: serve a confrontare le righe della stessa risposta, non di risposte diverse.
- Con lo stesso parametro la risposta dice anche quali sono le parole importanti della domanda (`words`, tutte tranne quelle comuni, scritte senza accenti; solo quando ci sono righe), ogni riga quali ha trovato (`matched`, vuoto se è uscita solo per i pezzi), e `weak: true` quando nessun documento copre almeno un quarto del peso delle parole: le righe restano, ma probabilmente non rispondono.
- Ancora con il parametro, ogni riga porta `subject` e `fields` del documento, se li ha, e `superseded`. Un documento con il campo `supersedes` (la chiave di un altro) segna l'altro come superato: `superseded_by` dice da chi, e la riga va in fondo, non sparisce.
- Maiuscole e accenti non contano: «parita» trova «parità». Si tolgono solo gli accenti di latino, greco e cirillico.
- La punteggiatura attorno alle parole non conta (`` `router` ``, `**router**`, «router/parità», «parità,router»); la virgola fra due cifre sì. L'apostrofo tipografico vale quello semplice e di «l'errore» si cerca «errore». Un composto come `qsa-selector-v4` si cerca intero e anche per parti.
- Si cercano al massimo 32 parole (le parti dei composti per ultime): le altre si ignorano.
- Fra virgolette (`"..."` o `«...»`) la frase deve esserci così com'è.
- Le parole di una o due lettere contano solo come parola intera; le più lunghe anche dentro un'altra («samp» trova «sampling»).
- Zero risultati solo se nessuna parola c'è; con `distinct_documents` possono uscire documenti che hanno solo pezzi di parola, mai per una frase fra virgolette.

L'indice salvato nel vault non cambia: gli accenti si tolgono in memoria quando si carica, e la 0.16.3 riapre lo stesso vault. `corpus_similar` e la ricerca nei nodi nativi (`include_native`) non cambiano.

## English

Searching documents (`corpus_search`), since 0.17.

- With several words, passages holding **at least one** are returned: first those holding the whole query, then those of documents with more of the words, then passages with more of them; ties keep key order. The answer is the usual one: `revision`, `hits`, `truncated`.
- With `distinct_documents: true` there is **one row for each document**, ordered by putting two rankings together: the words found (as above) and the pieces of four letters in common, which find "compilata" from "compilazione". `score` is the value of this order: it compares rows of one answer, not of different ones.
- With the same parameter the answer also says which are the important words of the question (`words`, all but the common ones, without accents; only when there are rows), each row which of them it found (`matched`, empty when it came out by pieces only), and `weak: true` when no document covers a quarter of their weight: the rows stay, but probably do not answer.
- Still with the parameter, each row carries the document's `subject` and `fields`, when it has them, and `superseded`. A document with a `supersedes` field (the key of another) marks that one as superseded: `superseded_by` says by which, and the row goes last, it is not hidden.
- Case and accents do not count: "parita" finds "parità". Only Latin, Greek and Cyrillic diacritics are dropped.
- Punctuation around words does not count (`` `router` ``, `**router**`, "router/parity"); a comma between two digits does. The typographic apostrophe equals the plain one, and of "l'errore" the word looked for is "errore". A compound such as `qsa-selector-v4` is looked for whole and by its parts.
- At most 32 words are looked for (parts of compounds last): the rest are ignored.
- Between quotes (`"..."` or `«...»`) the phrase must be there as it is.
- Words of one or two letters count only as whole words; longer ones also inside another ("samp" finds "sampling").
- No results only when none of the words is there; with `distinct_documents` documents holding only pieces of words may come out, never for a quoted phrase.

The index saved in the vault does not change: accents are dropped in memory when it is loaded, and 0.16.3 reopens the same vault. `corpus_similar` and native node search (`include_native`) do not change.
