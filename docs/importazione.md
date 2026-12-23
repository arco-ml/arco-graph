# Modi di importazione della conoscenza · Knowledge import modes

`arco-graphd cli <config> <sessione> import-conoscenza <vault> <repo> [--formato arco|testo] [--operativo <vault>] [--mode <modo>]`

## Italiano

| `--mode` | che cosa scrive | sui conflitti |
|---|---|---|
| `preview` (predefinito, come `--prova`) | niente | li elenca; `conflict_versions` dà il mio (`mine`) e il loro (`theirs`) |
| `merge` | tutto, solo se non resta un conflitto senza scelta | `--take <chiave>=ours\|theirs`; quelli senza scelta aspettano sul ramo `conflitto/<chiave>` |
| `ours` | quello che non ha conflitti | tiene il vault, e se ne ricorda |
| `theirs` | tutto | prende la cartella |
| `branch` (serve `--operativo`) | niente su main | scrive su un ramo in attesa (`ramo_attesa`): `branch_control` diff, poi merge o discard |

- Le modifiche presenti solo nel vault restano anche con `theirs`. Se il nodo è cambiato solo nel vault e il conflitto è su un arco (verso un nodo ripristinato), `theirs` aggiunge l'arco e lascia il nodo com'è.
- Una scelta non supera le protezioni: un arco `Approved`, una conversione fra documento e nodo o una citazione non applicabile restano conflitti.
- Ogni scrittura fa prima il backup e lascia la ricevuta `receipt` (modo, scelte, impronta di `indice.json`, backup), anche in `receipts/<vault>/<id>.json` accanto a `backups`.
- Senza `--operativo` si scrive solo in un vault vuoto.
- Si ritirano note e documenti (`retire-knowledge`, `restore-retired`); un documento ritirato esce da ricerche e relazioni, e il ritiro viaggia con la cartella. Se l’altra copia lo aveva modificato, è un conflitto come per le note.
- Ritorno indietro: `restore-backup` (vedi [backup](backup.md)).

## English

`preview` is the default and writes nothing; `conflict_versions` gives `mine` and `theirs`. `merge` writes only when no conflict
is left without a `--take <key>=ours|theirs` (the others wait on `conflitto/<key>`), `ours` applies the rest and keeps the
vault, `theirs` takes the folder, `branch` writes on a waiting branch only. Changes made only in the vault stay: when a node changed only in the vault and the conflict is on an edge (toward a restored node), `theirs` adds the edge and leaves the node as it is. A choice does
not override protections (`Approved` edges, document/node conversion, unusable citations). Every write takes a backup first and
leaves a `receipt`, also saved in `receipts/<vault>/<id>.json`. Going back: `restore-backup`.

Notes and documents can be retired (`retire-knowledge`, `restore-retired`); a retired document leaves search and relations and the retirement travels with the folder. If the other copy had changed it, it is a conflict, as for notes.
