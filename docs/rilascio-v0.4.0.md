# Arco Graph v0.4.0 · nota di rilascio

8 dicembre 2026. Il rilascio che rende possibile togliere davvero una nota, per decisione del titolare. Per Ken non cambia nulla di ciò che usa già: passa al programma nuovo quando vuole.

- Cancellazione: [cancellazione.md](cancellazione.md)
- Guida per Ken: [Usarlo come memoria](memoria-per-consumatori.md)
- Contratto: [Contratto per i consumatori](contratto-consumatori.md)
- Programma: `arco-graphd.exe` per Windows x64 allegato alla release `v0.4.0` su GitHub, con `arco-graphd.exe.sha256`. Dichiara `0.4.0` in `serverInfo` e nei messaggi di vault occupato. Non è firmato.

Tutto è stato provato su Windows 11 (Rust 1.90.0, MSVC). macOS e Linux non sono stati provati in questo rilascio.

## Che cosa c'è di nuovo

| Novità | Che cosa fa | Dove |
|---|---|---|
| `corpus_purge` | `{"vault","key"}`, solo con permesso di gestione e senza contesto per chiamata. Toglie una chiave di documento da ogni ramo, revisione ed export, con il suo originale, il testo, le relazioni e le entità nominate solo da lei. Risponde con il conto di ciò che ha tolto. | [cancellazione.md](cancellazione.md) |
| `verify` | `arco-graphd cli CONFIG SESSIONE verify VAULT` legge ogni voce di ogni keyspace e ricontrolla ogni originale con il suo BLAKE3. Esce con 1 se trova voci danneggiate. | [cancellazione.md](cancellazione.md#il-controllo-verify) |
| Federazione HTTPS (E18) | Una richiesta rifiutata (403, 404, 401) riceve sempre il suo codice. Prima, a volte, il client vedeva una connessione interrotta. Il server ora legge il corpo della richiesta, al massimo 64 KiB e 4 s, prima di rispondere. | `crates/arco-graphd/src/https.rs` |

## Per Ken: che cosa cambia

**Nulla di ciò che usa già.** Provato con i due programmi delle release, con lo script `prova_compat.py`; il log è `prova_compat.log`, nella cartella di log `graph-rilascio-v040-20261208-161338/compat`.

- **Stesse chiamate.** Il programma v0.3.0 della release (sha256 `4241af32…d4d2`) ha scritto un vault come nella guida: `main_branch_ring`, scope di un agente, compressione brotli. Il v0.4.0 lo apre con la stessa configurazione.
  - Nessuna chiamata della v0.3.0 è sparita o ha cambiato lo schema in `tools/list`. L'unica chiamata nuova è `corpus_purge`.
- **Stesse risposte.** `corpus_search` (anche con `context`), `corpus_entity_relations` e `vault_status` rispondono come con la v0.3.0.
  - In uno dei primi due giri le letture sono risultate diverse, ma lo script non diceva ancora quale campo.
  - Nei 4 giri successivi lo script stampa il campo, e non c'è stata nessuna differenza.
  - Il campo che cambia anche fra due aperture del solo v0.3.0 è `vault_status.originals`, che segue la compressione in background. Probabilmente è lo stesso, ma non è dimostrato.
- **Sullo stesso vault, dal v0.4.0:**
  - una scrittura nuova funziona;
  - `corpus_purge` toglie la nota dell'agente;
  - `verify` esce con 0.
- **Si torna indietro.** Lo stesso vault si riapre con il v0.3.0 e la nota scritta dal v0.4.0 si ritrova.
  - Il formato su disco non è cambiato.

Per passare alla v0.4.0 basta sostituire `arco-graphd.exe` a processo spento.

## Prove del workspace

`cargo test --workspace --locked`: 141 superati su Windows 11; clippy (`-D warnings`) e rustfmt puliti.

Per E18:
- la prova di federazione HTTPS è passata 30 volte su 30 di fila;
- le prove dei trasporti intere 10 volte su 10.

Il log è nella cartella `graph-e18-20261208-150625`.

## Limiti noti

Restano quelli della [v0.3.0](rilascio-v0.3.0.md#limiti-noti), tranne «una nota scritta non si può togliere». In più:

| Limite | Ripiego |
|---|---|
| Dopo `corpus_purge` i byte possono restare nel giornale di Fjall (fino a circa 64 MB di scritture nuove) e nei file blob degli originali compressi grandi. Nessuna chiamata li restituisce. | Per non lasciare nessun byte: export e restore in un vault nuovo, poi cancellare la cartella del vecchio ([cancellazione.md](cancellazione.md#che-cosa-resta-sul-disco-e-come-toglierlo)). |
| `corpus_purge` rifiuta un documento collegato da un arco nativo (scritto con `graph_put_batch` o con una scrittura con fonte). | Togliere prima l'arco. Le note scritte con `corpus_import` non hanno archi nativi. |
| E14, un errore di checksum visto una volta durante la compressione di 83.950 originali, non si è riprodotto. Il giro successivo della compressione ha riprovato da solo. | Se ricompare, lanciare subito `verify` (registro errori, voce E14). |

## Modifiche al contratto rispetto alla v0.3.0

- Nuova chiamata stabile `corpus_purge` (area Documenti).
- Nuovo comando locale stabile `verify`.
- Nessuna chiamata tolta o cambiata.
- Formato della configurazione, del vault e del pacchetto snapshot invariati.
