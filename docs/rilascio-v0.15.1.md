# arco-graph v0.15.1

## Italiano

Correzione di una perdita di dati della 0.15.0 (trovata in verifica). Non usare la 0.15.0.

**Caso.** A ritira `b`; B importa e ripristina `b`; A modifica `a`; A importa la cartella di B. Il conflitto su `a` riguarda solo l'arco `a`→`b`, ma la risposta `theirs` scriveva il file intero della cartella sopra il nodo, e la modifica fatta nel vault si perdeva con esito «ok». Lo stesso con `--take a=theirs` e unendo il ramo `conflitto/a`.

**Causa.** Un conflitto su `a` nasce anche quando il nodo è cambiato solo nel vault (la cartella porta un arco che il vault non ha più). Il codice trattava la risposta come quella di un nodo cambiato da tutte e due le parti e prendeva tutto il file.

**Correzione.** In quel caso si aggiungono solo gli archi mancanti; il nodo resta quello del vault.

**Limite.** Unendo i rami senza scelta, se anche `b` aspetta sul suo ramo, `a` può essere richiesto una seconda volta: non si perde nulla.

**Limite con tre o più copie.** Vale anche per la 0.15.0. Una terza copia rimasta indietro, che pubblica la sua cartella, riporta in vita una nota ritirata, anche nella copia che l’aveva ritirata. Finché le cartelle non hanno un ordine di versione, non usare lo strato condiviso fra tre o più macchine.

## English

Fixes a data loss in 0.15.0 (found in verification). Do not use 0.15.0.

**Case.** A retires `b`; B imports and restores `b`; A changes `a`; A imports B's folder. The conflict on `a` is only about the edge `a`→`b`, yet `theirs` wrote the folder's whole file over the node, and the change made in the vault was lost with a successful outcome. Same with `--take a=theirs` and with merging the `conflitto/a` branch.

**Cause.** A conflict on `a` also arises when the node changed only in the vault (the folder holds an edge the vault no longer has). The code answered it like a node changed on both sides and took the whole file.

**Fix.** In that case only the missing edges are added; the node stays as in the vault.

**Limit.** When merging branches without a choice, if `b` also waits on its branch, `a` may be asked a second time: nothing is lost.

**Limit with three or more copies.** Also true of 0.15.0. A third copy that lags behind and publishes its folder brings a retired note back to life, also in the copy that retired it. Until folders carry a version order, do not use the shared layer across three or more machines.
