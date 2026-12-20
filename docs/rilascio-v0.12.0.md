# Arco Graph v0.12.0 · nota di rilascio

20 dicembre 2026, con il via del titolare portato dal coordinatore. Sopra la v0.11.0.

Porta la prima parte della conoscenza condivisa tra macchine (K1–K5), le correzioni R-015 e F06 e `arco-graphd --version`.

- Contratto: [contratto-consumatori.md](contratto-consumatori.md) · Uso: [uso-arco-graphd.md](uso-arco-graphd.md) · Limiti: [limiti.md](limiti.md)
- Il programma per Windows x64 `arco-graphd.exe` è allegato a questa release, con il suo `.sha256`. Non è firmato e dichiara `0.12.0` in `serverInfo` e con `--version`.
- `arco-e5.exe` non cambia dalla v0.9.0.

## Incompatibilità

- **Chiavi riservate `arco-graph/`.** Le chiavi di documento che cominciano con `arco-graph/` sono del vault: una scrittura di un consumatore lì (`corpus_import`, `corpus_transaction`, sync) è rifiutata senza scrivere niente.
- **Percorsi dei vault.** Due vault configurati con percorsi uguali a meno di maiuscole o forma Unicode sono rifiutati all'avvio.

## Che cosa cambia

- `arco-graphd --version` risponde `arco-graphd 0.12.0` ed esce, senza configurazione.
- **Chiave stabile dei nodi** (K1): `key` in `graph_put_batch`, lettura per chiave in `graph_get_node`.
- **Zona condivisa** (K2): `"shared_zone": true` accetta solo Public e Operational (errore `-32011`).
- **Project del vault ed export** (K3, K4): `vault_set_project`, `cli export-conoscenza`, in JSON canonico (E1) o Markdown reimportabile (E2, `--formato testo`, [guida](conoscenza-e2.md)).
- **Import** (K3, K5): `cli import-conoscenza` su un vault vuoto, oppure con confronto e applicazione selettiva su un vault popolato (`--operativo`, `--prova`, `--umano`, [guida](conoscenza-applicazione.md)); i riferimenti esterni non risolti restano nel vault operativo e le citazioni sono legate alla versione citata.
- **Correzioni R-015:** ripristino interrotto riconoscibile e non fondibile; `sync` non perde il salvataggio di un altro scrittore; alias e collegamenti delle pagine numerate calcolati sulla chiave definitiva; nomi di sequenza lunghi al ripristino (`sequence_names`); metadati delle sequenze non visibili fuori dalla vista.
- **Correzione F06:** le maschere di scope valgono anche sui rami aperti da main.

## Cosa manca

- **L'export della conoscenza non cerca segreti né percorsi assoluti.** Rifiuta un vault con dati sopra Operational, ma il contenuto va controllato prima di metterlo in un repository. I divieti (K6) non sono in questa versione.
- I rami di conflitto e i ritiri (K7) e i blocchi successivi non sono in questa versione.

## Prove

- Sul commit di rilascio, Windows x64: `cargo fmt --check`, `clippy -D warnings`, `cargo test --workspace --locked` (312 superati, 0 falliti) e build di release `--locked`.
- Prima di pubblicare, da una copia fresca del commit pubblico: build di release, `--version` e un Ken di prova che passa dalla v0.11.0 alla v0.12.0 e ritorno, su radice e porta di prova.

Non provati: Linux e macOS; guasti fisici di I/O.
