# R08-PERSIST · Prima domanda dopo la riapertura di un vault

> **Storico.** Queste misure sono state fatte con il worker Python di E5, rimosso nella v0.9.0 (oggi E5 è il plugin `arco-e5`, collegato con il [connettore](connettore.md)). Gli script di misura che usavano il worker (`r08_manual_encoder.py`, `r08_persistent_identity.py`, `r08_persistent_reopen.py`) sono nella storia git fino al commit `c13bd27`. Il riuso della cache per passaggio è provato oggi dalle prove di `arco-graphd` (`semantic_encoder::view`, `knowledge_path_only_encodes_visible_segments_and_preserves_cited_source`).

Il riferimento è `8087e9d`, che riusava in RAM gli embedding dei passaggi presenti nell’ultima vista. Il candidato `21aa40a` usa il keyspace Fjall `ks_passage_vectors_v1` dello stesso vault. Il criterio di accettazione è zero codifiche documentali alla prima domanda dopo una riapertura con testi e modello già presenti, conservando classifica, punteggi, coordinate e percorsi autorizzati.

**In tutte e tre le riaperture, la sonda ha contato zero passaggi ricodificati su entrambi i banchi.** Sui 30 manuali la mediana della prima domanda passa da 19,28 a 4,29 s. Su AI Act e GDPR passa da 46,02 a 4,40 s. Il riuso elimina l’inferenza documentale dalla riapertura. Il worker deve ancora inizializzare il runtime, caricare e identificare il modello, leggere la matrice e codificare la domanda.

| Misura | 30 manuali, prima → dopo | AI Act/GDPR, prima → dopo |
|---|---:|---:|
| Codifiche documentali per riapertura | 606 → **0** | 689 → **0** |
| Prima domanda dopo la riapertura, mediana | 19,28 → **4,29 s** | 46,02 → **4,40 s** |
| Domande a caldo, p95 | 29,33 → 28,20 ms (9 letture) | 37,46 → 35,18 ms (96 letture) |
| Picco RSS del worker alla prima domanda, mediana delle tre riaperture | 1.182,03 → 1.190,56 MiB | 1.201,48 → 1.183,94 MiB |
| Spazio dell’intero vault dopo la terza chiusura | 469.376 → 2.402.390 byte | 6.196.543 → 8.394.292 byte |

Il costo incrementale sul disco è **1,84 MiB** per i manuali e **2,10 MiB** per EUR-Lex. La prima costruzione, senza vettori disponibili, ha richiesto una singola osservazione di 24,82 → 20,77 s e 47,37 → 45,58 s rispettivamente. Le differenze di prima costruzione e le piccole variazioni a caldo richiedono più repliche per attribuirle al cambiamento. [Riferimento](misure-r08-persistenza/riferimento.json) · [Candidato](misure-r08-persistenza/candidato.json)

## Modifiche, revisione storica e cambio del modello

Correggendo una riga di un manuale a servizio spento, la prima domanda ha richiesto **una** codifica documentale e 4,30 s, rispetto a 606 e 20,45 s. Interrogare subito dopo la revisione precedente ha richiesto zero codifiche e 25,99 ms. Disattivando esplicitamente la persistenza sullo stesso vault, il servizio ha ricodificato 606 testi. Riattivandola, è tornato a zero. Gli hash delle risposte complete coincidono con il riferimento, anche dopo la modifica. Per EUR-Lex restano identiche le classifiche delle 32 domande, con 28 riscontri nei primi dieci e nDCG@10 di 0,5866. [Risposte e conteggi](misure-r08-persistenza/candidato.json)

Quattro processi con E5 reale hanno letto lo stesso vault con una fonte riservata e tre occorrenze pubbliche di due testi distinti. La sonda ha contato **2, 0, 2, 0** codifiche documentali. Il secondo processo ha riusato il checkpoint da un percorso diverso con gli stessi byte. Il terzo ha trovato il file di configurazione del tokenizer modificato nella copia di test. Il quarto ha ritrovato l’impronta originaria. Le quattro risposte del lettore pubblico coincidono. [Prova di identità](misure-r08-persistenza/identita.json)

La verifica separata su HTTP ha confrontato sette domande in nove viste che coprono duplicati, lettori con permessi diversi, fork, ritiro, storico e riapertura. Su **63 risposte e 490 risultati**, ordine, punteggi, fonti e percorsi coincidono. Lo scarto massimo del coseno osservato è zero. [Parità sul servizio](misure-r08-persistenza/parita.json)

## Come abbiamo misurato

- Il primo banco comprende 30 manuali con 606 testi distinti. Il secondo comprende 689 passaggi di AI Act e GDPR e 32 domande italiane. Per ciascun binario il primo processo di lettura popola la cache disponibile. Seguono tre riaperture complete. Il grafo usa `Buffer`, il modello è E5-base su CPU e il client passa da MCP su stdio. Le cache del sistema operativo possono rimanere calde.
- La sonda conta le invocazioni reali di `encode`, distinguendo il prefisso documentale da quello della domanda. La latenza comprende l’apertura del vault da parte del servizio, il caricamento del worker e del modello e la risposta al client. La classifica è confrontata insieme agli UID, ai punteggi, alle citazioni e alla revisione.
- La memoria riportata è il picco RSS del worker E5 registrato dal sistema operativo. Lo spazio è la somma delle lunghezze dei file nel vault a processi chiusi. I byte dei modelli, gli originali scaricati per il banco e i file dei rapporti rimangono esterni a questo conteggio.

## Cosa viene conservato

Il worker mantiene il calcolo della domanda in memoria. Per un passaggio visibile può richiedere un vettore indicando la sua posizione nella richiesta, in blocchi fino a 64 passaggi. Rust ricava la chiave dai byte del testo autorizzato. Ogni record contiene il vettore float32 e un checksum legato alla chiave. Il worker promuove al riuso le pipeline CPU con configurazione, pesi, tokenizer e runtime identificabili. Il modello si carica e viene identificato una volta per istanza del worker. Per attivare un nuovo checkpoint si riapre il vault con la relativa configurazione.

Lo snapshot corrente determina le occorrenze visibili, le fonti, le ACL, il ramo e la revisione indipendentemente dal riuso dei vettori. Due testi uguali in documenti distinti conservano le proprie citazioni. Le scritture derivate non avanzano il contatore di revisione. Un record corrotto si rigenera dai dati visibili. Il ripristino di un pacchetto in un altro vault ricostruisce la cache su richiesta. [Contratto del servizio](contratto-consumatori.md) · [Guida alla configurazione](uso-arco-graphd.md#dalla-domanda-alla-fonte-di-una-decisione)

## Riproduzione e limiti

Preparare i binari release dei due commit, il [checkpoint E5-base e l’ambiente Python](../crates/arco-bench/fixtures/r08-recupero-eurlex/README.md) e i [30 manuali congelati](../crates/arco-bench/fixtures/r08-incremental-manuals/README.md). Dalla radice del repository, assegnare alle variabili i rispettivi percorsi locali.

```sh
scripts=crates/arco-bench/scripts
python3 "$scripts/r08_persistent_reopen.py" "$riferimento" "$manuali" \
  --python "$python_e5" --model "$modello" --expect ram > riferimento.json
python3 "$scripts/r08_persistent_reopen.py" "$candidato" "$manuali" \
  --python "$python_e5" --model "$modello" --expect persistent --reference riferimento.json > candidato.json
python3 "$scripts/r08_persistent_identity.py" "$candidato" --python "$python_e5" --model "$modello"
python3 "$scripts/r08_passage_parity.py" "$riferimento" "$candidato" --python "$python_e5" --model "$modello"
```

Le prove sono state eseguite su macOS arm64 con richieste seriali e riaperture dopo una chiusura ordinaria. Il tempo della domanda a freddo decorre dalla chiamata MCP a servizio inizializzato. Il controllo della versione del modello comprende la lettura locale dei pesi al primo utilizzo del worker. La ricerca rimane esatta sui passaggi visibili. Le righe di vecchie impronte occupano spazio nel vault anche dopo che il modello è stato sostituito. La pulizia automatica e i carichi concorrenti su corpora più grandi rimangono da misurare.

Il workspace ha superato **122 test Rust in release e 90 test Python R08**, Clippy su tutti i target e la verifica di compilazione di `arco-graphd` senza le feature predefinite. I test includono la ripresa dopo una codifica interrotta a metà del corpus, le verifiche di integrità e il confronto byte per byte del pacchetto esportato prima e dopo aver popolato la cache.
