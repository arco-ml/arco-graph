# Arco Graph v0.5.0 · nota di rilascio

8 dicembre 2026, per decisione del titolare. In questo rilascio i limiti operativi si impostano dalla configurazione, ogni risposta con un tetto ha le pagine successive, la compressione degli originali usa più thread e gli errori della CLI si leggono. Per Ken non cambia nulla di ciò che usa già: passa al programma nuovo quando vuole.

- Tutti i limiti, impostabili e fissi: [limiti.md](limiti.md)
- Guida per Ken: [Usarlo come memoria](memoria-per-consumatori.md)
- Contratto: [Contratto per i consumatori](contratto-consumatori.md)
- Programma: `arco-graphd.exe` per Windows x64 allegato alla release `v0.5.0` su GitHub, con `arco-graphd.exe.sha256`. Dichiara `0.5.0` in `serverInfo`. Non è firmato.

Tutto è stato provato su Windows 11 (Rust 1.90.0, MSVC). macOS e Linux non sono stati provati in questo rilascio.

## Che cosa c'è di nuovo

| Novità | Che cosa fa | Provato |
|---|---|---|
| Pagine successive | `offset` e `next_offset` in `corpus_search` (anche `node_uids_next_offset`), `corpus_similar`, `corpus_relations`, `corpus_entity_relations`, `corpus_document_links` e `corpus_paths`. `corpus_paths` dice `budget_exhausted` quando finisce il budget dei percorsi. | Con tetti piccoli, le pagine messe insieme danno esattamente la risposta intera dei tetti predefiniti, per tutte e sei le chiamate (`crates/arco-graphd/tests/transports/limits.rs`). Sulla casella di posta: vedi sotto. |
| Limiti impostabili | Blocco `limits` (pagine, budget dei percorsi, percorso di conoscenza, passi di attraversamento, indici di ricerca), `originals_compression.threads`, `semantic.timeout_secs`, campi di `https` e `federation.limits`. Il catalogo MCP mostra i massimi impostati. | Predefiniti uguali alla v0.4.0; un valore fuori intervallo o un nome sconosciuto ferma il servizio con un errore che nomina il campo. |
| Compressione su più thread | `originals_compression.threads` da 1 a 64. Stessi byte e stessi giri di un thread solo. | Prova interna con 1, 4 e 64 thread. Sulla posta, brotli 11, 20.000 originali: 37,5 s con 1 thread, 6,8 s con 6; i due vault hanno le stesse voci e gli stessi byte, `verify` sano. |
| Errori della CLI leggibili | Il messaggio dell'errore, lo stesso che riceve un chiamante MCP: `Error: vault not authorized` invece di `Error: "vault not authorized"`, `Error: graph mutation exceeds the branch access policy` invece di `Error: AclBranchViolation`. Uscita sempre 1. | Prove dalla CLI. |
| E1 | `eurlex_search.py` legge e scrive in UTF-8. | Con la codifica di Windows dà gli stessi ranghi pubblicati per tutte le 24 domande. |

### La ricerca completa sulla casella di posta (E4)

Prima `corpus_search` si fermava a 200 passaggi: per «fattura» 63 mail. Ora, seguendo `next_offset` con pagine da 200 dal programma release via MCP, si legge tutto. Il conteggio di riferimento sono le mail il cui testo estratto contiene la parola:

| Parola | Pagine | Passaggi | Mail trovate | Mail nel testo estratto | Tempo totale |
|---|---|---|---|---|---|
| «fattura» | 80 | 15.954 | 3.759 | 3.759 | 4,3 s |
| «fattur» | 106 | 21.045 | 5.040 | 5.040 | 1,7 s |
| «invoice» | 22 | 4.324 | 977 | 977 | 0,2 s |

Nessuna mail in più e nessuna mancante. Lo script è `ricerca_esaustiva.py`, nella cartella di log `graph-limiti-20261208-172714/e4`; il log contiene solo numeri.

## Per Ken: che cosa cambia

**Nulla di ciò che usa già.** Provato con il programma della release v0.4.0 (sha256 `8a740f9b…35b1`) e il programma di questo rilascio, sullo stesso vault. La configurazione è come nella guida: `main_branch_ring`, scope di un agente, compressione. Lo script è `prova_compat.py` nella cartella di log `graph-limiti-20261208-172714/compat`.
- **Stesse chiamate.** Nessuna sparita; negli schemi di sei chiamate c'è solo il campo facoltativo `offset` in più, e i campi obbligatori sono uguali.
- **Stesse risposte.** Ricerca, ricerca con `node_uids`, relazioni, relazioni di un'entità, percorsi e similarità rispondono come con la v0.4.0. Quando una risposta è tagliata c'è in più `next_offset`, e `node_uids_next_offset` nella ricerca con `include_native`.
- **Si torna indietro.** Dopo il programma nuovo, la v0.4.0 riapre lo stesso vault e risponde uguale. Il formato su disco non è cambiato.
- **Errori della CLI.** Se Ken legge l'errore della CLI cercando il testo, lo trova ancora: cambiano solo le virgolette e i nomi interni. Da MCP e JSON-RPC gli errori erano già in questa forma.

Per passare alla v0.5.0 basta sostituire `arco-graphd.exe` a processo spento.

## Prove del workspace

`cargo test --workspace --locked`: 146 superati su Windows 11; clippy (`-D warnings`) e rustfmt puliti.

## Limiti noti

Restano quelli della [v0.3.0](rilascio-v0.3.0.md#limiti-noti) e della [v0.4.0](rilascio-v0.4.0.md#limiti-noti), tranne i tetti senza pagine successive. In più:

| Limite | Ripiego |
|---|---|
| Ogni pagina rilegge i risultati dall'inizio fino a `offset`. | Pagine grandi quando si legge tutto; sulla posta 80 pagine richiedono 4,3 s in tutto. |
| `corpus_entity_relations` con `direction: "Both"` conta una relazione di un'entità con sé stessa una volta sola; prima la contava due volte nel `limit`. | — |
| La ricerca semantica E5 sull'intera casella (E5, «fattura» contro «invoice») non è stata misurata: il worker semantico richiede il pacchetto Python `sentence_transformers`, che su questo PC non c'è. | La ricerca lessicale con le pagine trova tutte le mail con la parola cercata; per «invoice» si cerca anche quella parola. |

## Modifiche al contratto rispetto alla v0.4.0

- Campo facoltativo `offset` e campi di risposta `next_offset`, `node_uids_next_offset`, `budget_exhausted` (solo quando vero).
- Configurazione: blocco `limits`, `originals_compression.threads`, `semantic.timeout_secs`, `https.io_timeout_ms`, `https.connection_timeout_ms`, `https.max_connections`, `federation.limits`. Tutti facoltativi.
- Errori della CLI: il messaggio senza la forma interna di Rust.
- Nessuna chiamata tolta; formato del vault e del pacchetto snapshot invariati.
