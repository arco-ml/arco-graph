# K5a · Confronto locale, primo blocco di K5 (cronologia)

**Questo documento descrive il checkpoint K5a.** Per il contratto attuale, con
applicazione selettiva sul vault popolato, resoconto JSON e `--umano`, leggere
[Confronto e applicazione K5b](conoscenza-applicazione.md). I limiti futuri descritti
qui sotto sono storici e non sostituiscono quella guida. K5c e K7 restano separati.

13 dicembre 2026. **K5 è ancora in corso**: applicazione selettiva e riferimenti esterni
persistenti arrivano con K5b/K5c; rami di conflitto e ritiri con K7.

```sh
arco-graphd cli config.json operatore import-conoscenza condivisa repo --operativo operativo --formato testo --prova
```

`--operativo` indica il vault operativo di S1, distinto da quello condiviso, con permesso
manage. La base sta lì, in un record locale META `knowledge_alignment_v1/<project>`,
per chiave e digest BLAKE3; nessun percorso e nessun originale. È un record persistente
nuovo, non una modifica dei nodi o delle revisioni. Non entra in E1/E2 e viaggia solo
con una copia completa del vault operativo. Non è stato fatto un nuovo collaudo con
vecchi binari su questo record.

Senza base precedente non se ne inventa una. Sono confrontate le rappresentazioni E1
canoniche, anche quando il file d'ingresso è E2. Esiti:

- `nuovo`: assente nel vault e mai allineato;
- `uguale`: file e vault coincidono, anche se la base mancava;
- `cambiato_nel_file`: solo il file è diverso dalla base;
- `cambiato_nel_vault`: solo il vault è diverso (anche un nodo prima noto ora assente);
- `conflitto`: entrambi diversi, o diversi senza una base comune;
- `riferimenti_esterni`: elenco separato `{da,predicato,a}` per le destinazioni non risolte.

Il JSON include `digest_base` e `digest_vault`, impronte degli ingressi del confronto
(chiavi/digest dei nodi visibili, **non** checksum dei file di storage), `nodi` e
`conflitti`. In conflitto il JSON è comunque scritto, poi il comando esce diverso da0.

`--prova` non imposta il project, non scrive la base, non crea rami e non scrive il
repository. Un database assente è un insieme vuoto: non viene creato neppure con
`create:true`. Per database esistenti evita il backfill dei campi, la nota proprietario
e il lavoro in background del montaggio ordinario. La normale apertura di Fjall può
toccare file di lock/journal: non è promessa l'identità fisica dei suoi file. Le prove
coprono vault già inizializzati da questo codice, non una prima apertura/migrazione
di ogni vecchia versione del vault. Il confronto non è ancora la simulazione completa
di tutti i rifiuti dell'applicazione (per esempio una policy di creazione o uno scope
non registrato): la validazione condivisa dell'applicazione viene completata in K5b.

## Inizializzazione della base

Senza `--prova`, `--operativo` in K5a importa soltanto tramite K3c (vault vuoto), poi
conferma nella base i nodi effettivamente coincidenti. Un retry già uguale non riscrive
il grafo e può confermare una base che mancava dopo un'interruzione. Il confronto e
la conferma della base usano compare-and-swap sotto writer: una base divenuta obsoleta
non è sovrascritta. Nessuna revisione del grafo è consumata dalla sola base.

I due vault non hanno una transazione fisica comune. Se la conferma fallisce dopo
l'importazione, l'errore lo dichiara: `knowledge applied, but operational alignment not
confirmed`. Non si tratta di un import completamente annullato. Il retry uguale è la
via di ripresa. Su un vault popolato diverso K5a conserva il rifiuto esplicito K3c:
**nessuna applicazione selettiva ancora**, né sovrascrittura silenziosa. Senza parametri
nuovi i comandi K3/K4 funzionano come prima. Esito testuale umano e validazione completa
sono da completare con K5b; il JSON è l'esito attuale.

