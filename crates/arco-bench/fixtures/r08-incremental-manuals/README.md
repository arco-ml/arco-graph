# R08 · Manuali per il collaudo incrementale

Il banco comprende 30 originali Markdown in inglese. I primi 10 rappresentano una raccolta già presente. I successivi 20 hanno almeno un rimando entrante o uscente con un'altra pagina della raccolta finale. L'ordine di inserimento, lo SHA Git della fonte, l'URL dei byte originali, la dimensione e lo SHA-256 di ciascun documento sono congelati nel [manifest](manifest.json).

| Fonte | Ambiti | File | Revisione |
|---|---|---:|---|
| tldr-pages | Grafica, audio/video, strumenti per dati tabellari | 26 | [Raccolta di schede](https://github.com/tldr-pages/tldr/tree/c8b50794015be9f1a25e51aaaeb584f622be0d8a/pages/common) |
| Data Carpentry | Organizzazione e controllo di qualità dei dati ecologici in un foglio di calcolo | 2 | [Capitoli della lezione](https://github.com/datacarpentry/spreadsheet-ecology-lesson/tree/56957b89e3ef57756459761d69a44d4b46f9c571/episodes) |
| Obsidian Help | Archiviazione di allegati e inclusione di file nelle note | 2 | [Manuale in inglese](https://github.com/obsidianmd/obsidian-help/tree/dfcde45808a911f65e64de4337eb9d479a8d51bc/en) |

Le schede tldr sono scritte dalla comunità del progetto. I due capitoli Data Carpentry e i due capitoli Obsidian provengono dai rispettivi autori. L'esperimento conserva in locale i file Markdown integrali. Le immagini e i file dati cui rimandano alcune pagine restano collegamenti esterni.

| Lotto | Originali | Byte originali | Righe non vuote |
|---|---:|---:|---:|
| Base | 10 | 19.535 | 325 |
| Successivo | 20 | 20.710 | 339 |
| Totale | 30 | 40.245 | 664 |

La dimensione di un file va da 130 a 9.032 byte, con mediana di 840 byte. La distribuzione privilegia schede brevi con rimandi riconoscibili. Per estendere il risultato a manuali impaginati di centinaia di pagine servono altre misure sui relativi formati e ordini di grandezza.

## Acquisizione

Eseguire dalla radice del repository. Il primo comando scarica i byte dai tre repository pubblici, verifica ogni impronta e riusa i file già verificati. Il secondo esegue la verifica offline.

```sh
python3 crates/arco-bench/fixtures/r08-incremental-manuals/prepare.py /tmp/arco-manuals
python3 crates/arco-bench/fixtures/r08-incremental-manuals/prepare.py /tmp/arco-manuals --offline
```

## Rimandi controllabili

L'adattatore del banco associa ogni riga originale ai rimandi espliciti che citano un'altra pagina della stessa pubblicazione presente nel manifest. Per tldr legge i nomi di comando tra backtick nelle righe descrittive iniziate da `> `. Per Data Carpentry legge i link Markdown ai capitoli adiacenti nella stessa cartella. Per Obsidian legge il titolo di destinazione dei link tra doppie parentesi quadre. I riferimenti a pagine fuori dalla raccolta vengono omessi. L'identità dei possibili destinatari è fissata per l'intero banco prima dell'import. Una pagina della base può quindi nominare una guida il cui originale verrà caricato solo nel lotto successivo.

L'adattatore produce **25 coppie direzionali distinte da 28 citazioni di riga**. Due coppie collegano pagine della base, quattro partono dalla base verso pagine successive, undici vanno dai nuovi documenti alla base e otto collegano pagine successive tra loro. La relazione attesta il rimando testuale e la sua fonte. Il banco non assegna etichette semantiche a nuove relazioni per somiglianza. [Regole di lettura](prepare.py)

## Import nativo R09

```sh
python3 crates/arco-bench/scripts/r09_manual_links.py /percorso/arco-graphd /tmp/arco-manuals --repeats 3
```

Il banco presenta al comando `import` un solo file alla volta, con nome originale e chiave logica `proprietario--repository/percorso`, per esempio `tldr-pages--tldr/pages/common/vlc.md`. Ogni pubblicazione ha una prima componente distinta. Usa un vault Fjall temporaneo in modalità Buffer e abilita il profilo editoriale `tldr`. La lista delle relazioni attese entra soltanto nel verificatore. Ogni processo termina dopo una chiamata e la copia del file usata per l'import viene rimossa prima di presentare il successivo.

Il controllo confronta ciascuna citazione con chiave di partenza, destinazione e numero di riga attesi. Verifica gli UID e le revisioni mediante le ricevute di import. Le quattro citazioni attivate dalla seconda consegna appartengono a `magick`, `magick-convert` e `vlc`. Confronta inoltre la ripetizione del lotto, il ritiro di `convert` → `magick` alla riga 4, le letture storiche e la ricerca mirata dei rinvii a `mpv`. L'opzione `--baseline-binary /percorso/arco-graphd-precedente` misura gli stessi import con un secondo binario, alternando l'ordine delle repliche.
