# arco-graph v0.16.2

25 dicembre 2026. Sopra la v0.16.1.

**La prima lettura dopo una scrittura è molto più veloce.** Dopo ogni scrittura la prima richiesta ricalcolava da capo l'insieme delle versioni attive dei documenti. Ora lo aggiorna dalla revisione precedente. Su una copia di un vault con circa 725 000 documenti la prima lettura dopo una scrittura piccola scende da 345–452 ms a 1,9–2,5 ms; il risultato è lo stesso del ricalcolo intero.

Ricalcolano ancora tutto, come prima: il primo accesso dopo l'apertura, purge, potatura, cancellazione e ripristino di un nodo, operazioni cognitive, estensione di una sequenza e unione dei rami.

Per confrontare i due modi c'è l'impostazione `full_active_set_recompute` (predefinita `false`): con `true` si ricalcola sempre.

**Correzione.** Una vista aperta prima di un purge poteva rimettere nella memoria di appoggio i documenti appena tolti. Ora non può.

Formato su disco e contratto dei metodi invariati: si può tornare alla 0.16.1 (togliendo `full_active_set_recompute` dalla configurazione, se è stata aggiunta).

Provato: suite su Windows; confronto con il ricalcolo intero su sequenze casuali di scritture; tempi su una copia. Restano i limiti della 0.16.1.

## English

**The first read after a write is much faster.** After every write the next request rebuilt the set of active document versions from scratch. It is now updated from the previous revision. On a copy of a vault with about 725,000 documents the first read after a small write drops from 345–452 ms to 1.9–2.5 ms; the result is the same as a full recompute.

A full recompute still happens, as before, on the first access after opening and after purge, prune, node delete and restore, cognition operations, sequence extension and branch merge.

To compare the two, the `full_active_set_recompute` setting (default `false`) recomputes every time.

**Fix.** A view opened before a purge could put the purged documents back into the cache. It no longer can.

No change to the on-disk format or the method contract: going back to 0.16.1 works (remove `full_active_set_recompute` from the configuration if you added it).

Tested: suite on Windows; comparison with the full recompute over random write sequences; timings on a copy. The limits of 0.16.1 still apply.
