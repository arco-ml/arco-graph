# Arco Graph v0.14.0 · nota di rilascio

22 dicembre 2026. Sopra la v0.13.1. ([English below](#english))

Backup di un vault mentre serve, ripristino, e una copia prima di ogni importazione della conoscenza.

- Come si usa e limiti: [backup.md](backup.md) · Contratto: [contratto-consumatori.md](contratto-consumatori.md)
- Allegati: `arco-graphd.exe` (Windows x64) e `arco-graphd` (Linux x64) con il loro `.sha256`. Non sono firmati. `arco-e5.exe` non cambia dalla v0.9.0.

## Che cosa cambia

- `vault_backup` (permesso di gestione) e `restore-backup` in una cartella nuova, con controllo dei BLAKE3.
- Si tengono l'ultima copia di 7 giorni e di 4 settimane; le copie fatte prima di un import non si rimuovono mai.
- `import-conoscenza` si rifiuta su un vault non vuoto senza fare copie.

## Limiti

Le copie pre-import si accumulano e si tolgono a mano; con `--operativo` un sync rifiutato fa comunque la copia. Il backup sta sullo stesso disco del vault. Non provati: macOS; guasti fisici di I/O; i vault di lavoro veri.

## English

Release note, 22 December 2026, on top of v0.13.1. Attached: `arco-graphd.exe` (Windows x64) and `arco-graphd` (Linux x64) with their `.sha256`, unsigned.

**Changes.** `vault_backup` (management) and `restore-backup` into a new folder, with BLAKE3 checks. The newest copy of 7 days and 4 weeks is kept; copies taken before an import are never removed. `import-conoscenza` is refused on a non-empty vault without copying.

**Limits.** Pre-import copies accumulate and are removed by hand; with `--operativo` a refused sync still copies. The backup is on the vault's disk. Not tested: macOS; physical I/O faults; real working vaults.
