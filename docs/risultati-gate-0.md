# Arco Graph — Risultati Gate 0

Il [confronto prima/dopo dell'intersezione di tre predicati](risultati-pattern-intersect.md) riporta le misure successive all'ottimizzazione. Il [riesame prestazionale del Gate 0](risultati-ottimizzazione-gate-0.md) confronta la revisione successiva per batch, attraversamento, intersezione e memoria in Buffer.

La [prova RFID con citazioni](risultati-prova-rfid.md) verifica il flusso di estrazione e interrogazione su un documento del corpus locale.

Il [rapporto sui quattro blocchi](risultati-quattro-blocchi.md) raccoglie la nuova replica a scala piena e le prove di servizio e manutenzione.

## Correttezza 0A

Verifica su macOS 26.3, Apple M2 Pro, 16 GiB di RAM e SSD locale Apple Fabric. Rust 1.90.0, Fjall 3.1.13, lsm-tree 3.1.10, rkyv 0.8.18 e Roaring 0.11.5 da lockfile.

| Prova | Evidenza |
|---|---|
| 01 · Storico e merge | Il figlio mantiene la propria base dopo la riapertura. Il checkpoint conserva le rimozioni ereditate. Il merge promuove dati e indici oppure lascia il padre invariato in caso di conflitto nodo–arco o ACL. |
| 02 · Permessi | Traverse, MotifHash e Guardia mantengono lo stesso risultato per il lettore ristretto. L’arco testimone rimosso invalida il motivo dalla nuova revisione e il blob riservato resta inaccessibile. |
| 03 · Concorrenza | 8 scrittori e 16 lettori sulle stesse posting list. Gli snapshot vedono indici simmetrici, maschera coerente e motivi riferiti a nodi presenti. |
| 04 · Recupero | Il figlio è terminato forzatamente durante una sequenza di scritture non confermate. In SyncAll e SyncData il vault riaperto contiene gli aggiornamenti confermati e gli eventuali batch successivi completi. |
| 05 · Originali | Hash distinti per originali con byte diversi e vista testuale deduplicata. Round-trip identico per tutti i file dopo flush LZ4 e riapertura. |

`cargo test --locked --workspace --release` e `cargo clippy --locked --workspace --all-targets -- -D warnings` superati su macOS ARM64. `cargo check --locked --workspace --target` superato anche per macOS x86_64, Linux GNU x86_64 e Windows MSVC x86_64.

## Originali e spazio

Confronto in vault temporanei isolati con 60 file sintetici per gruppo, da 1 a 256 KiB, sotto SyncAll. Per ciascun gruppo era identico il corpus e cambiava solo la compressione dei blocchi dati di `ks_blobs`. L’ingombro conta i blocchi allocati da tutti i file del vault dopo flush equivalente e chiusura.

| Corpus | Byte originali | Vault LZ4 | Vault senza LZ4 | Variazione | Scrittura p95 LZ4 / senza | Lettura p95 LZ4 / senza |
|---|---:|---:|---:|---:|---:|---:|
| Testi ripetitivi | 4,190,208 | 417,792 | 4,595,712 | -90.91% | 11.070 / 10.760 ms | 0.486 / 0.383 ms |
| Dati ad alta entropia | 4,190,208 | 8,720,384 | 8,704,000 | +0.19% | 6.337 / 7.975 ms | 0.522 / 0.503 ms |

Il guadagno sui testi riguarda questo corpus sintetico. I blocchi incomprimibili possono aumentare di dimensione.

## Benchmark del grafo 0B

Il Gate 0 resta in verifica. Il profilo a scala piena supera alcune delle soglie prestazionali della specifica.

Dataset sintetico con 1.000.000 di nodi, 5.000.000 di archi, 20 rami, 4 anelli e 10 scope. Caricamento e flush in 88.1 s, grado massimo generato 10000, seed `0xa4c00001`. La distribuzione di grado è sintetica e limitata a 10.000. I test di attraversamento campionano 96 nodi con grado condiviso iniziale tra 6 e 80.

I target sotto usano il profilo Buffer con 8 lettori e 2 scrittori. La latenza delle mutazioni comprende l’attesa del coordinatore. Il primo accesso dopo riapertura usa una nuova istanza Fjall con cache del sistema operativo non svuotata. Il profilo usa un contesto autorizzato a tutti gli scope del ramo campionato.

| Operazione | Misura rilevata | Riferimento | Esito |
|---|---:|---:|---|
| Batch da 10.000 archi | 3099.540 ms | < 25 ms | Oltre soglia |
| Attraversamento a quattro salti | 33.825 ms | < 2 ms | Oltre soglia |
| Intersezione di tre predicati | 3377.048 ms | < 1.5 ms | Oltre soglia |
| Fork | 0.029 ms | < 1 ms | Entro soglia |
| Discard | 0.016 ms | < 1 ms | Entro soglia |
| RSS a riposo in processo appena avviato | 17.5 MiB | < 150 MB | Entro soglia |

La ritenzione Windowed con pin appartiene alla Fase 1. La Fase 0 usa FullHistory. Il merge è stato misurato una volta per modalità, separatamente dal carico misto. Percentili con un unico campione descrivono una sola osservazione.

### Misure complete

| Durabilità | Condizione | Operazione | Campioni | p50 ms | p95 ms | p99 ms |
|---|---|---|---:|---:|---:|---:|
| buffer | first-after-reopen | traverse4 | 1 | 17.100 | 17.100 | 17.100 |
| buffer | warm-8r-2w | traverse4 | 96 | 6.424 | 33.825 | 77.217 |
| buffer | warm-8r-2w | intersection3 | 8 | 3310.637 | 3377.048 | 3377.048 |
| buffer | warm-8r-2w | read-original | 96 | 0.645 | 1.625 | 2.828 |
| buffer | warm-8r-2w | batch10000 | 16 | 178.109 | 3099.540 | 3099.540 |
| buffer | warm-8r-2w | write-original | 16 | 0.065 | 1.024 | 1.024 |
| buffer | warm-8r-2w | fork | 16 | 0.011 | 0.029 | 0.029 |
| buffer | warm-8r-2w | discard | 16 | 0.007 | 0.016 | 0.016 |
| buffer | warm-serial | merge | 1 | 7891.096 | 7891.096 | 7891.096 |
| sync-data | first-after-reopen | traverse4 | 1 | 22.598 | 22.598 | 22.598 |
| sync-data | warm-8r-2w | traverse4 | 96 | 7.435 | 29.399 | 81.371 |
| sync-data | warm-8r-2w | intersection3 | 8 | 2862.702 | 2944.374 | 2944.374 |
| sync-data | warm-8r-2w | read-original | 96 | 0.908 | 2.364 | 3.061 |
| sync-data | warm-8r-2w | batch10000 | 16 | 162.838 | 3221.730 | 3221.730 |
| sync-data | warm-8r-2w | write-original | 16 | 4.646 | 6.428 | 6.428 |
| sync-data | warm-8r-2w | fork | 16 | 4.188 | 8.552 | 8.552 |
| sync-data | warm-8r-2w | discard | 16 | 4.128 | 7.953 | 7.953 |
| sync-data | warm-serial | merge | 1 | 8050.547 | 8050.547 | 8050.547 |
| sync-all | first-after-reopen | traverse4 | 1 | 13.324 | 13.324 | 13.324 |
| sync-all | warm-8r-2w | traverse4 | 96 | 5.211 | 23.783 | 140.654 |
| sync-all | warm-8r-2w | intersection3 | 8 | 2725.970 | 2780.581 | 2780.581 |
| sync-all | warm-8r-2w | read-original | 96 | 0.726 | 2.058 | 7.562 |
| sync-all | warm-8r-2w | batch10000 | 16 | 299.226 | 2840.945 | 2840.945 |
| sync-all | warm-8r-2w | write-original | 16 | 4.810 | 114.338 | 114.338 |
| sync-all | warm-8r-2w | fork | 16 | 4.877 | 6.774 | 6.774 |
| sync-all | warm-8r-2w | discard | 16 | 4.860 | 8.918 | 8.918 |
| sync-all | warm-serial | merge | 1 | 8358.474 | 8358.474 | 8358.474 |

## Riproduzione

```sh
cargo test --locked --workspace --release
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo run --locked --release -p arco-bench
cargo run --locked --release -p arco-bench -- --compression 60
cargo run --locked --release -p arco-bench -- --graph 1000000 5000000
```
