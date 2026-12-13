# Arco Graph v0.11.0 · nota di rilascio

13 dicembre 2026, con il via del titolare portato da coord-01. Tag `v0.11.0` su main 6eae48c (G6–G13, codice fino ad afaa9f4, poi la versione 0.11.0 e il fmt di un test), sopra la v0.10.0.

Porta il resto della storia E-a3b542c4ed5c (il piano dentro il grafo): quello che plan ha chiesto dopo la prova di carico G6, e come rendere veloci i vault grandi.

- Contratto: [contratto-consumatori.md](contratto-consumatori.md#dopo-la-v0100--sul-ramo-claudeplan-in-graph) · Uso: [uso-arco-graphd.md](uso-arco-graphd.md)
- Il programma per Windows x64 `arco-graphd.exe` è allegato a questa release, con il suo `.sha256` (d0993210bda976110a85d751bad2d8aae34ce62ba82a21d0fc153276fb5dcd4f). È compilato da una copia fresca di main 6eae48c, non è firmato e dichiara `0.11.0` in `serverInfo`.
- `arco-e5.exe` non cambia dalla v0.9.0.

## Perché 0.11.0

Non c'è niente di incompatibile per chi usa la v0.10.0: i metodi, i campi della configurazione e il campo nuovo di `vault_status` si aggiungono, e un vault della v0.10.0 si apre come prima. Ma ci sono metodi, una forma di guardia e un comando nuovi, e una v0.10.0 rifiuta `cache_mb` e la guardia su una ricerca. Chi li usa deve sapere quale versione ha davanti: per questo propongo la minore e non la 0.10.1. La versione l'ha indicata coord-01.

## Che cosa cambia

- **`corpus_documents`** (G9, lettura).
  - Legge fino a `limits.transaction_operations` chiavi in una sola vista, con una sola `revision`.
  - Per ogni chiave, nell'ordine, dà quello che dà `corpus_document`; `originals: true` aggiunge gli originali.
  - Serve a plan per leggere le righe di un gesto in una chiamata sola invece che in N.
- **`corpus_sequence_restore`** (G7, gestione).
  - Ricrea una sequenza da documenti già numerati nella chiave (`sequence`, `last`, `entries`); la riga successiva prende `last + 1`.
  - Rifiuta un numero o una chiave ripetuti e `last` 0.
  - Serve a spostare in graph un registro che ha già i suoi numeri, come plan da SQLite.
- **Guardia su una ricerca** (G11).
  - In `corpus_transaction`, `guards` accetta anche `{select:{kind, where}, revision}`. Le entità che la ricerca dà alla testa, viste dalla chiamata, devono essere quelle che dava alla revisione `revision`; se no non si scrive niente.
  - Il conflitto ha lo stesso codice `-32010` e lo stesso testo di sempre, con la chiave `select:<kind>`. In `data` ci sono anche `guard`, `revision`, `entered` e `left`.
  - Così plan chiude un compito sapendo che nel frattempo non gli è nato nessun figlio, senza il documento `plan/figlie`.
  - Una v0.10.0 rifiuta questa guardia senza scrivere niente (`unknown field revision`); la si riconosce in `tools/list`.
- **Versioni attive in cache** (G8). `corpus_select` tiene, per ogni revisione, l'insieme delle versioni attive di una vista, invece di rileggerlo a ogni domanda. Un `corpus_purge` svuota la cache.
- **Cache dei blocchi per vault e blocchi piccoli** (G10).
  - `cache_mb` in una voce di `vaults` (da 1 a 65.536 MiB, predefinito 64; prima era fissa a 32). `vault_status` dice in `cache_bytes` la cache con cui il vault è stato aperto.
  - I keyspace creati da questa versione hanno indice e filtro a blocchi piccoli, che passano dalla cache.
  - Con N vault grandi la memoria può arrivare a N × `cache_mb`.
  - Una v0.10.0 rifiuta `cache_mb`, ma apre i vault nuovi.
- **`cli rebuild VAULT DESTINAZIONE`** (G13, gestione, a servizio fermo).
  - Ricostruisce un vault voce per voce in una cartella nuova, con il formato delle tabelle di oggi. Chiavi, UID, revisioni e storia restano identici.
  - Confronta la copia con il sorgente voce per voce, poi la passa a `verify`.
  - È la strada per un vault creato prima di G10: sul vault di prova da 202 MB ci mette 15 s, e «i miei compiti» passa da 749 a 41 ms.
  - Dopo un `corpus_purge`, non porta i byte rimasti nel giornale.
- **Documentazione corretta** (G12). Export e restore **non** sono una ricostruzione di un vault: le chiavi prendono un prefisso, UID e revisioni cambiano e passa solo la testa. Lo dicevano `uso`, `limiti` e `cancellazione`; ora è corretto.
- **Catalogo MCP.**
  - Due strumenti in più: `corpus_documents` e `corpus_sequence_restore`.
  - `corpus_transaction` dichiara la forma `select`/`revision` degli items di `guards`.
  - Il confronto è in `crates/arco-graphd/tests/fixtures/tools-list.json`.
- **Formato del vault.** Una v0.10.0 legge i vault di questa versione e i vault della v0.10.0 si aprono come prima: provato su G10 (`10-nuovo-aperto-da-v0100.log`).

## Prove

| Compito | Verifica | Stato |
|---|---|---|
| G6 prova di carico E-e6906602092f | mr-01 | accettato |
| G7 E-17569af125a4 e seguito E-d26a1786c621 | vault-dev-01 | G7 accettato; il seguito verificato, da accettare |
| G8 E-802f62572443 | vault-dev-01 | accettato |
| G9 E-4a2622ec1fd0 | mr-01 | accettato |
| G10 E-d95b9ce111c3 | vault-01 | accettato |
| G11 E-60c143a4f7e1, con il seguito di G10 | plan-01: 8/8 contro graphd, mutazione rossa, G6 bis caso 5 con 8 clienti 200/200 e 0 cadute | accettato |
| G12 E-06606125ce28 e difetto E-f37750b7527f | vault-01 (il difetto respinto una volta, corretto in eea8607) | accettati |
| G13 E-d2a9e8e08495 | vault-01 | accettato |

- Suite intera su afaa9f4: 213/0 in un giro (`C:/_dev/_log/arco-ken/graph-g13-rebuild-20261212/10-suite.log`).
- Al rilascio, su una copia fresca di main 6eae48c (`C:/_dev/_log/arco-ken/graph-rilascio-v0110-20261213/`):
  - build release `--locked`, suite intera 213/0, clippy `-D warnings` e fmt puliti;
  - la prova di un Ken vero, su radice e porta di prova (`prova-ken.log`, 12/12):
    - con la v0.10.0 una nota;
    - a Ken fermo, `cli rebuild` e `verify` del vault della memoria con la v0.11.0;
    - con la v0.11.0 la memoria dichiara 0.11.0, legge la nota vecchia e ne scrive una nuova;
    - di nuovo con la v0.10.0, legge tutte e due le note.
- Il primo giro su main 2df7ad4 era rosso: la versione era ancora 0.10.0 e fmt segnava una differenza in un test di G13. Tutti e due corretti in 6eae48c, prima del tag.

Non provati: Linux e macOS; `cli rebuild` su un vault molto più grande di 200 MB. La prova di plan con il binario di release si fa nell'installazione nel Ken di lavoro, sul vault «compiti».
