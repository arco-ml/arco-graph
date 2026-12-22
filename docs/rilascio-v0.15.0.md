# Arco Graph v0.15.0 · nota di rilascio

22 dicembre 2026. Sopra la v0.14.0. ([English below](#english))

Ritiro di un nodo di conoscenza con ripristino, e modi di importazione come in git.

- Modi e limiti: [importazione.md](importazione.md) · Contratto: [contratto-consumatori.md](contratto-consumatori.md)
- Allegati: `arco-graphd.exe` (Windows x64) e `arco-graphd` (Linux x64) con il loro `.sha256`. Non sono firmati. `arco-e5.exe` non cambia dalla v0.9.0.

## Che cosa cambia

- **Cambia il predefinito:** `import-conoscenza` senza `--mode` non scrive più, confronta soltanto. `--mode merge` è il comportamento di prima.
- Modi `preview`, `ours`, `theirs`, `merge` con `--take`, `branch`; ricevuta di ogni scrittura.
- Comandi `retire-knowledge` e `restore-retired` (gestione). Il ritiro passa all'altra macchina; un conflitto apre un ramo; un arco verso un nodo ripristinato non si perde in silenzio.
- Una cartella con ritiri o ripristini ha il formato `/2`, che la 0.14.0 rifiuta per intero.

## Limiti

`discard` lascia le due macchine diverse per scelta. Non provati: macOS, vault di lavoro veri. Il binario Linux non ha le suite eseguite su Linux.

## English

Release note, 22 December 2026, on top of v0.14.0. Retiring and restoring a knowledge node, and git-like import modes.
Attached: `arco-graphd.exe` (Windows x64) and `arco-graphd` (Linux x64) with their `.sha256`, unsigned.

**Changes.** The default changes: `import-conoscenza` without `--mode` only compares; `--mode merge` is the previous behaviour.
New modes `preview`, `ours`, `theirs`, `merge` with `--take`, `branch`. New `retire-knowledge` and `restore-retired`
commands. Folders with retirements or restores declare format `/2`, which 0.14.0 refuses as a whole.

**Limits.** `discard` leaves the two machines different by choice. Not tested: macOS, real working vaults. The test suites
were not run on Linux.
