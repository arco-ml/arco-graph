# arco-graph v0.16.0

23 dicembre 2026. Sopra la v0.15.2.

**Strati: conoscenza condivisa fra computer** (nuovo, opzionale). Un deposito in una cartella che un computer pubblica e gli altri applicano: `layer-init`, `layer-subscribe`, `layer-show`, `layer-sync`, `layer-publish`, `layer-check`, `layer-stamp`. Ogni pubblicazione ha un numero di generazione: una cartella più vecchia è rifiutata, e una nota ritirata non torna da una copia rimasta indietro. Chi non configura uno strato non vede cambiamenti.

**Documenti.** `retire-knowledge` e `restore-retired` accettano anche i documenti.

**Chiavi nelle zone condivise.** Una chiave non ammessa è rifiutata quando si scrive. I nomi veri di modelli, driver e motori non sono più scambiati per segreti. Una chiave vietata già presente è indicata nell'errore con un codice `@…`, che `retire-knowledge` accetta.

**Limiti.**
- Lo strato non è firmato: si usa solo fra computer che si fidano della cartella.
- Il subentro `layer-adopt` è rifiutato; se il computer che pubblica va perso non c'è ancora un comando per sostituirlo.
- Con il vault montato da un servizio acceso `layer-sync` risponde `vault_busy`.
- Una copia nuova non riceve il file dei ritiri precedenti alla sua iscrizione.
- Un `layer.json` rimesso alla versione precedente blocca `layer-stamp`.
- Il nome vietato di una sequenza non ha rimedio.
- La 0.15.x ignora il ritiro di un documento e non conosce gli strati.

Provato: suite su Windows e Linux (375 prove, 0 fallite); su una copia di vault veri, risposte e tempi uguali alla 0.15.2, ritorno alla 0.15.2 e nuovo aggiornamento senza differenze. Non provati: uno strato in uso fra due computer veri, MCP per gli strati.

## English

**Layers: knowledge shared between computers** (new, optional). A deposit in a folder that one computer publishes and the others apply: `layer-init`, `layer-subscribe`, `layer-show`, `layer-sync`, `layer-publish`, `layer-check`, `layer-stamp`. Each publication has a generation number: an older folder is refused, and a retired note does not come back from a lagging copy. With no layer configured nothing changes.

**Documents.** `retire-knowledge` and `restore-retired` also take documents.

**Keys in shared zones.** A key that is not allowed is refused when written. Real names of models, drivers and engines are no longer taken for secrets. A forbidden key already there is named in the error by an `@…` code that `retire-knowledge` accepts.

**Limits.**
- A layer is not signed: use it only between computers that trust the folder.
- The `layer-adopt` takeover is refused; if the publishing computer is lost there is no command yet to replace it.
- With the vault mounted by a running service `layer-sync` answers `vault_busy`.
- A new copy does not receive the file of retirements made before it subscribed.
- A `layer.json` put back to the previous version blocks `layer-stamp`.
- A forbidden sequence name has no remedy.
- 0.15.x ignores the retirement of a document and does not know layers.

Tested: suites on Windows and Linux (375 tests, 0 failed); on a copy of real vaults, same answers and timings as 0.15.2, going back to 0.15.2 and updating again with no difference. Not tested: a layer in use between two real computers, MCP for layers.
