# Backup e ripristino di un vault (K8) · Vault backup and restore

## Italiano

- `vault_backup {"vault": "…"}` (permesso di gestione): copia il vault **mentre serve**, in `backups/<vault>/<millisecondi>/`
  accanto alla cartella del vault. La copia è uno snapshot coerente, confrontata voce per voce, con un `manifest.json` (voci,
  byte e BLAKE3 per spazio di chiavi) scritto per ultimo: una cartella senza manifesto è un backup non finito.
- Si tiene l'ultima copia di ciascuno degli ultimi 7 giorni e delle ultime 4 settimane (UTC) che ne hanno una; le altre copie
  complete si cancellano. Non è automatico: la chiamata la fa chi decide quando.
- `arco-graphd cli <config> <sessione> restore-backup <vault> <id> <cartella-nuova>`: ripristina solo in una cartella che non
  esiste, controlla i BLAKE3 del manifesto e rilegge tutto. Poi si cambia a mano `path` nella configurazione, a processo fermo.
- `import-conoscenza` (senza `--prova`) fa il backup di ogni vault che scrive, prima di scrivere, e lo riporta in `backup`.
- Il backup sta sullo stesso disco del vault: protegge da errori e importazioni sbagliate, non dalla perdita del disco. Copia
  anche i byte che `corpus_purge` lascia nel giornale. I vettori della ricerca per significato si ricostruiscono.

## English

- `vault_backup {"vault": "…"}` (management): copies the vault **while it serves**, into `backups/<vault>/<milliseconds>/`
  beside the vault folder. A consistent snapshot, compared entry by entry, with a `manifest.json` (entries, bytes and BLAKE3
  per keyspace) written last: a folder without it is an unfinished backup.
- The newest copy of each of the last 7 days and 4 weeks (UTC) that have one is kept; other complete copies are deleted.
  Nothing is automatic: whoever decides when makes the call.
- `arco-graphd cli <config> <session> restore-backup <vault> <id> <new-folder>`: restores only into a folder that does not
  exist, checks the manifest digests and reads everything back. Then change `path` in the configuration with the process stopped.
- `import-conoscenza` (without `--prova`) backs up every vault it writes, before writing, and reports it in `backup`.
- The backup is on the same disk as the vault: it protects from mistakes and bad imports, not from losing the disk. It also
  copies the bytes `corpus_purge` leaves in the journal. Semantic search vectors are rebuilt.

Le copie fatte prima di un import non sono mai rimosse né contate dalla conservazione (occupano spazio: si tolgono a mano).
Un import rifiutato perché il vault non è vuoto non fa nessuna copia.

Backups taken before an import are never removed or counted by the retention (they use disk: delete them by hand).
An import refused because the vault is not empty takes no copy.
