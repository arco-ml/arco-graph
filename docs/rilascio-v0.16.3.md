# arco-graph v0.16.3

26 dicembre 2026. Sopra la v0.16.2.

**Purge di molti documenti in una volta.** `corpus_purge` accetta `keys` al posto di `key`: una scrittura e una sola compattazione, tutto o niente. Su una copia di prova, 100 documenti passano da 3210 s (uno per volta) a 19 s.

**La copia di uno strato è in sola lettura.** Chi non pubblica non scrive nella copia: ogni scrittura risponde `layer_read_only` e nomina il quaderno. Il segno sta nei dati del vault, quindi vale con ogni nome, cartella e configurazione. Una copia iscritta prima lo riceve alla prima apertura o al primo `layer-sync`; `restore-backup` avvisa se il backup è precedente all'iscrizione. Una versione precedente di arco-graph non conosce il segno e scrive. Non c'è un comando per liberare una copia.

**Parametri da un file.** `call METODO @file` legge i parametri di qualunque chiamata da un file, per elenchi che non stanno sulla riga di comando. Il limite `max_request_bytes` vale per stdio, MCP e HTTP, non per questa via.

Formato su disco invariato: si può tornare alla 0.16.2.

Restano i limiti della 0.16.2.

## English

**Purging many documents at once.** `corpus_purge` takes `keys` instead of `key`: one write and one compaction, all or nothing. On a test copy, 100 documents go from 3210 s (one at a time) to 19 s.

**The copy of a layer is read-only.** A computer that does not publish does not write in the copy: every write answers `layer_read_only` and names the notebook. The mark is in the data of the vault, so it holds under any name, folder and configuration. A copy subscribed before gets it at its first opening or its first `layer-sync`; `restore-backup` warns when the backup predates the subscription. An earlier arco-graph does not know the mark and writes. There is no command to free a copy.

**Parameters from a file.** `call METHOD @file` reads the parameters of any call from a file, for lists that do not fit a command line. The `max_request_bytes` limit applies to stdio, MCP and HTTP, not to this way.

No change to the on-disk format: going back to 0.16.2 works.

The limits of 0.16.2 still apply.
