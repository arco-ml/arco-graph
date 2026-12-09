# Arco Graph v0.9.1 · nota di rilascio

9 dicembre 2026. **Rilascio di sola struttura**, approvato dal titolare con la proposta [architettura.md](architettura.md). Il programma è stato riordinato: ogni modulo ha un compito, e le chiamate, i loro permessi e il catalogo MCP vengono da una fonte sola. Non cambiano le chiamate, le risposte, il catalogo, il formato del vault e la configurazione. Si può sostituire la v0.9.0 senza toccare nulla.

- Com'è fatta ora e com'è andata: [architettura.md](architettura.md), sezioni 3 e 7 · Contratto: [contratto-consumatori.md](contratto-consumatori.md) · Limiti: [limiti.md](limiti.md)
- Programmi per Windows x64 allegati alla release `v0.9.1` su GitHub, ciascuno con il suo `.sha256`. Non sono firmati.
  - `arco-graphd.exe`: dichiara `0.9.1` in `serverInfo`. sha256 `f8001d9422e505aacb558c4b7dea60c5613b841792be4497e8907a85c875de0a`.
  - `arco-e5.exe`: invariato dalla v0.9.0 (plugin 0.1.0, protocollo 1). sha256 `b2236c755b22f3b545485e3dd7ef4147a41bb745173c1ae5330686351817a65b`. Serve solo per la ricerca semantica.

Tutto è stato provato su Windows 11 (Rust 1.90.0, MSVC). macOS e Linux non sono stati provati in questo rilascio.

## Che cosa cambia dentro

| Prima | Ora |
|---|---|
| `service.rs`, 1.575 righe: configurazione, 33 chiamate in un solo `match`, 17 controlli dei permessi sparsi | `config.rs` per la configurazione; `service.rs` (370 righe) per i vault montati, le sessioni ed `execute`; il registro `methods.rs` con le chiamate in 7 file di `methods/` |
| Il catalogo MCP e la lista delle chiamate senza contesto scritti a parte in `transport.rs`, da tenere allineati a mano | Catalogo, smistamento, permessi, contesto e chiamate dei pari della federazione vengono dal registro |
| Trasporti in un file | JSON-RPC e MCP comuni in `transport.rs`; stdio, HTTP e HTTPS in `transport/` |
| `main.rs` con dentro i comandi della CLI | `main.rs` (76 righe) avvia solo; i comandi stanno in `cli/` |
| `arco-core/src/lib.rs`, 1.304 righe | `lib.rs` (221 righe) più `error.rs`, `vault.rs`, `graph_write.rs`, `snapshot.rs`; interfaccia pubblica invariata |

## Due differenze, solo nei casi d'errore

Le due differenze vengono dal controllo dei permessi, che ora si fa in un punto solo, prima della chiamata.
- **Chiamate di gestione sul vault intero.** `vault_mount`, `vault_unmount`, `vault_pack_originals` e `corpus_purge` controllano il permesso di gestione prima di leggere i parametri. Senza permesso e con parametri sbagliati, la risposta ora è «management permission required»; prima era l'errore sui parametri.
- **Metodo inesistente nella CLI `call`.** Risponde «unknown method» prima di montare il vault e di controllare il contesto. Prima poteva rispondere con un errore di contesto. MCP lo rifiutava già prima, come strumento sconosciuto, e non cambia.

## Prove

Dall'ingresso vero col programma release, su questo PC. Log `C:/_dev/_log/arco-ken/graph-architettura-20261209-181743`.

| Prova | Risultato |
|---|---|
| Compatibilità col programma della release v0.9.0 (sha256 `d785bbf2…`), via MCP stdio, sessioni staff, lettore (sola lettura) e ospite (solo Public) | La stessa sequenza di 76 chiamate copre le 33 chiamate e una inesistente, e ha 28 rifiuti attesi tra permessi, contesto, limiti e parametri. Le risposte sono identiche, 76 su 76. |
| Catalogo `tools/list` | Identico alla v0.9.0, anche con limiti diversi dai predefiniti. Nel workspace c'è una prova che lo confronta byte per byte con `crates/arco-graphd/tests/fixtures/tools-list.json`. |
| Vault | Un vault scritto dalla v0.9.0 dà le stesse risposte alla v0.9.1, e viceversa. |
| Le due differenze | Viste dalla CLI, con le due versioni, come descritte sopra. |
| R08 EUR-Lex col connettore e `arco-e5`, 689 passaggi, 32 domande | Prime 50 risposte identiche alle classifiche congelate in 32 domande su 32. Dopo il riavvio la cache dà le stesse classifiche. Domande a caldo: p50 36 ms, p95 41 ms. |
| Prima codifica dei 689 passaggi | 56 s, contro i 47–51 s della v0.9.0. La codifica la fa il plugin, che non è cambiato: è una variazione della macchina. |

- Workspace: 173 prove su 173 con `--locked`; clippy con `-D warnings` e rustfmt puliti. La prova del permesso di ogni chiamata (`tests/transports/registry.rs`) è nuova.
- **Non provato:** HTTPS fra due pari con certificati veri (solo le prove interne del workspace) e la casella di posta.
