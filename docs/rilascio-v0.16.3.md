# arco-graph v0.16.3

26 dicembre 2026. Sopra la v0.16.2.

**Purge di molti documenti in una volta.** `corpus_purge` accetta `keys` al posto di `key`: una scrittura e una sola compattazione, tutto o niente. Su una copia di prova, 100 documenti passano da 3210 s (uno per volta) a 19 s.

**Parametri da un file.** `call METODO @file` legge i parametri di qualunque chiamata da un file, per elenchi che non stanno sulla riga di comando. Il limite `max_request_bytes` vale per stdio, MCP e HTTP, non per questa via.

Formato su disco invariato: si può tornare alla 0.16.2.

Restano i limiti della 0.16.2.

## English

**Purging many documents at once.** `corpus_purge` takes `keys` instead of `key`: one write and one compaction, all or nothing. On a test copy, 100 documents go from 3210 s (one at a time) to 19 s.

**Parameters from a file.** `call METHOD @file` reads the parameters of any call from a file, for lists that do not fit a command line. The `max_request_bytes` limit applies to stdio, MCP and HTTP, not to this way.

No change to the on-disk format: going back to 0.16.2 works.

The limits of 0.16.2 still apply.
