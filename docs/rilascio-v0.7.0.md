# Arco Graph v0.7.0 · nota di rilascio

8 dicembre 2026, per decisione del titolare. Questo rilascio contiene il secondo pezzo di P01: la **sequenza**, cioè documenti numerati senza buchi dentro `corpus_transaction` (per esempio le righe di registro di arco-plan). Per chi usa le chiamate della v0.6.0 non cambia nulla; ci sono due differenze da conoscere se si torna alla v0.6.0 ([più sotto](#due-differenze-con-la-v060)).

- Uso: [Documenti numerati: la sequenza](uso-arco-graphd.md#documenti-numerati-la-sequenza-dalla-v070)
- Proposta completa e prossimo pezzo (campi, indice per valore, `corpus_select`): [progetto-indici-e-transazioni.md](progetto-indici-e-transazioni.md)
- Guida per Ken: [Usarlo come memoria](memoria-per-consumatori.md) · Contratto: [Contratto per i consumatori](contratto-consumatori.md) · Limiti: [limiti.md](limiti.md)
- Programma: `arco-graphd.exe` per Windows x64 allegato alla release `v0.7.0` su GitHub, con `arco-graphd.exe.sha256`. Dichiara `0.7.0` in `serverInfo`. Non è firmato.

Tutto è stato provato su Windows 11 (Rust 1.90.0, MSVC). macOS e Linux non sono stati provati in questo rilascio.

## Che cosa c'è di nuovo

| Novità | Che cosa fa | Provato |
|---|---|---|
| `"sequence"` nelle operazioni di `corpus_transaction` | Numera un documento nuovo con il numero successivo della sequenza nominata. `{n}` nella chiave (obbligatorio) e nel titolo diventa il numero. I numeri partono da 1, seguono l'ordine delle operazioni e avanzano solo se la transazione entra: il contatore è nello stesso batch, quindi non restano buchi. Solo sul ramo `main`. | Prove del nucleo (`crates/arco-core/tests/transaction.rs`) e dalla CLI e da MCP (`crates/arco-graphd/tests/transports/transaction.rs`); dall'ingresso vero col programma release (log `graph-p01-sequenza-20261208-222830/prova-ingresso`). |
| `corpus_sequence` | I documenti di una sequenza con numero maggiore di `after`, in ordine di numero, a pagine (`limit` fino a `limits.relations`) con `next_after`. Accetta `revision` e `context` come le altre letture; un numero il cui documento la sessione non vede è saltato. | Pagine dopo N, lettura a una revisione vecchia. |
| Sequenze in export e restore | Il pacchetto porta l'ultimo numero e i numeri dei documenti esportati (campo `sequences`). Il restore le ricrea sotto lo spazio dei nomi delle chiavi; dopo il merge la numerazione riprende dall'ultimo numero. | Export → restore → merge riprende da 5. |
| `corpus_purge` | Toglie anche il numero del documento dalla sequenza. Il numero resta usato e non torna. | Prova interna e dalla CLI. |

## Due differenze con la v0.6.0

Il vault non cambia formato: la v0.6.0 lo riapre, legge i documenti numerati come gli altri, e il programma nuovo continua la numerazione dopo di lei. Due cose però la v0.6.0 non le sa fare:

1. **Un `corpus_purge` fatto con la v0.6.0 lascia il numero.** Il documento sparisce del tutto, ma nella sequenza resta la sua chiave (la chiave, non il contenuto). La v0.7.0 la salta in lettura, quindi `corpus_sequence` non la restituisce. Per togliere anche la chiave: rifare la cancellazione con la v0.7.0 non è possibile, perché il documento non c'è più; si toglie con export e restore in un vault nuovo.
2. **Un pacchetto con sequenze non si ripristina con la v0.6.0.** Il restore della v0.6.0 lo rifiuta intero (`unknown field sequences`) e non scrive niente. Un pacchetto senza sequenze si ripristina come prima.

## Per Ken: che cosa cambia

**Nulla di ciò che usa già.** Provato con il programma della release v0.6.0 (sha256 `fa7bfa44…8a10`) e il programma di questo rilascio, sullo stesso vault, con la configurazione della guida (`main_branch_ring`, scope di un agente, compressione). Script `prova_compat.py` nella cartella di log `graph-rilascio-v070-20261208-225607/compat`.

- **Stesse chiamate.** Nessuna sparita; una nuova (`corpus_sequence`); nello schema di `corpus_transaction` le operazioni hanno il campo facoltativo `sequence` in più, campi obbligatori uguali.
- **Stesse risposte.** Ricerca (anche con `node_uids` e tetto), relazioni, relazioni di un'entità, percorsi, similarità e `corpus_document` rispondono esattamente come con la v0.6.0. Un reimport identico senza `expected` risponde `written: false` come prima.
- **La sequenza sul vault di Ken.** Una transazione con due righe numerate e un documento dà `registro/1`, il documento e `registro/2`; una transazione rifiutata non consuma numeri; `corpus_sequence` a pagine da 1 dà `next_after`.
- **Si torna indietro.** Dopo la v0.7.0 la v0.6.0 riapre lo stesso vault, risponde come la v0.7.0 e legge le righe numerate. `verify` sano.
- **Le due differenze, provate.** Dopo un `corpus_purge` della riga 1 fatto con la v0.6.0, la v0.7.0 legge solo il numero 2 e continua con il 3. Il restore della v0.6.0 rifiuta il pacchetto con sequenze (`unknown field sequences`, uscita 1); quello della v0.7.0 lo ripristina con la sequenza.

Per passare alla v0.7.0 basta sostituire `arco-graphd.exe` a processo spento.

### Un solo arco-graphd con due vault (domanda di Ken)

**Sì.** Un processo arco-graphd serve tutti i vault elencati in `vaults`; ogni sessione dice quali vault vede e con quali permessi. Provato col programma di questo rilascio (script `prova_due_vault.py` nella cartella di log `graph-rilascio-v070-20261208-225607/due-vault`):
- un solo processo `http` con due vault, `memoria` (per Ken, `main_branch_ring` Operational) e `compiti` (per arco-plan, `durability` SyncData), e due sessioni con il proprio token: `ken` scrive in `memoria` e legge `compiti`, `plan` scrive solo in `compiti`;
- due client insieme: 200 import di Ken in `memoria` e 200 transazioni di plan in `compiti` (un task e una riga numerata ciascuna) in 0,4 s, nessun errore, il registro arriva a 200 senza buchi;
- i vault restano separati: la ricerca in `memoria` non trova i task; `ken` non scrive in `compiti` (`write permission required`); `plan` non vede `memoria` (`vault not authorized`);
- memoria del processo con i due vault montati: 22,3 MiB;
- lo stesso con un processo `stdio` e una sessione su entrambi i vault.

Da sapere:
- **Le richieste HTTP locali sono servite una alla volta.** I due client non si bloccano a vicenda per errore, ma una chiamata lunga in un vault (per esempio `vault_pack_originals` o la prima ricerca con E5) fa aspettare l'altro client. Non misurato con chiamate lunghe.
- Ogni vault occupa almeno 64 MiB su disco per il giornale di Fjall, anche vuoto.
- Il processo è uno solo: se si ferma, si fermano tutti e due i vault.

## Prove del workspace

`cargo test --workspace --locked`: 158 superati su Windows 11; clippy (`-D warnings`) e rustfmt puliti. Log nella cartella `graph-rilascio-v070-20261208-225607`.

## Limiti noti

Restano quelli della [v0.3.0](rilascio-v0.3.0.md#limiti-noti), della [v0.4.0](rilascio-v0.4.0.md#limiti-noti), della [v0.5.0](rilascio-v0.5.0.md#limiti-noti) e della [v0.6.0](rilascio-v0.6.0.md#limiti-noti), tranne la sequenza che ora c'è. In più:

| Limite | Ripiego |
|---|---|
| Le sequenze ci sono solo sul ramo `main`. | Numerare su `main`; nei rami di prova usare chiavi scelte dal consumatore. |
| Campi, indice per valore e `corpus_select` non ci sono ancora. | Prossimo pezzo di P01; nel frattempo filtrare con le relazioni a pagine. |
| Le prestazioni di transazioni e sequenze non sono ancora misurate. | Misure a fine P01 (sezione 7 della proposta). |

## Modifiche al contratto rispetto alla v0.6.0

- Campo facoltativo `sequence` nelle operazioni di `corpus_transaction`; chiamata nuova `corpus_sequence`.
- Pacchetto di export: campo `sequences`, presente solo se il ramo ha sequenze; la risposta di `restore` ha `sequences` quando ne ricrea.
- Nessuna chiamata tolta; formato del vault invariato.
