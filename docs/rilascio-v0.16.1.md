# arco-graph v0.16.1

24 dicembre 2026. Sopra la v0.16.0.

**Pagine delle sequenze più veloci.** `corpus_sequence` leggeva tutta la coda della sequenza prima di restituire una pagina; ora si ferma appena la pagina è piena. Su una copia di un vault con circa 235 000 voci per sequenza, la mediana di una pagina da 100 documenti scende da 57–70 ms a 3–4 ms. Le pagine restituite sono le stesse (9954 risposte confrontate con la 0.16.0, identiche). Esportazione e unione dei rami continuano a leggere la sequenza intera.

Formato su disco e contratto invariati: si può tornare alla 0.16.0.

Provato: suite su Windows e Linux; il confronto e i tempi qui sopra su una copia. Restano i limiti della 0.16.0.

## English

**Faster sequence pages.** `corpus_sequence` read the whole tail of a sequence before returning a page; it now stops as soon as the page is full. On a copy of a vault with about 235,000 entries per sequence, the median for a page of 100 documents drops from 57–70 ms to 3–4 ms. The pages are the same (9954 answers compared with 0.16.0, identical). Export and branch merge still read the whole sequence.

No change to the on-disk format or the contract: going back to 0.16.0 works.

Tested: suites on Windows and Linux; the comparison and timings above on a copy. The limits of 0.16.0 still apply.
