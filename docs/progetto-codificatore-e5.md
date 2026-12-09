# Codificatore E5 in Rust · piano

Stato: **superato dalla decisione del titolare del 9 dicembre**: graph resta solo Rust e il codificatore non vive dentro graph. Diventa uno strumento esterno (`arco-e5`), collegato a graph con un connettore. Il codice di questo ramo (`native.rs`) è diventato `plugins/arco-e5/src/model.rs`; vista, cache e classifica sono rimaste in graph (`semantic_encoder/view.rs`). Scheda E5-RUST. Via del titolare il 9 dicembre 2026 («Procedi», dopo la richiesta del via al piano e alle dipendenze `candle` e `tokenizers`).

## Perché

`corpus_knowledge_path` oggi codifica domande e passaggi con un processo Python (`semantic_worker.py`), che richiede sentence-transformers e torch installati. Il titolare non vuole Python nel prodotto. Su questo PC sentence-transformers non c'è, e la ricerca semantica sulla casella è ferma da E20.

## Che cosa cambia per chi usa arco-graphd

- **`"semantic": {"model": "…"}` senza `python`:** arco-graphd codifica da solo, nello stesso processo. Si usa la stessa chiamata, con le stesse risposte e la stessa cache sul disco, senza Python.
- **Con `python`:** resta il processo Python di prima, così le configurazioni di oggi continuano a funzionare. **Proposta:** toglierlo in un rilascio successivo, se il titolare è d'accordo.
- `persistent_cache` e `timeout_secs` valgono come prima. Il timeout si controlla tra un passaggio e l'altro: allo scadere la chiamata risponde con l'errore e il lavoro si ferma al passaggio successivo.

## Modelli

- **Cartella del modello** in formato Hugging Face: `config.json`, `model.safetensors` e `tokenizer.json`.
- **Architetture:** `bert` (E5 small) e `xlm-roberta` (E5 base).
- **Pooling:** se c'è `modules.json` di sentence-transformers, deve descrivere Transformer, Pooling a media e Normalize; altrimenti il modello è rifiutato. Senza `modules.json` valgono le regole di E5: media sui token e normalizzazione.
- **Lunghezza massima:** `max_seq_length` da `sentence_bert_config.json`, altrimenti 512.
- **Prefissi:** `query: ` per la domanda e `passage: ` per i passaggi, come oggi.

## Cache dei vettori

Stesso keyspace e stesse chiavi di oggi: l'impronta del testo del passaggio. Lo spazio dei nomi è proprio del codificatore Rust. Lo calcola dai byte dei file del modello, dal tokenizer, dalla lunghezza massima, dalla dimensione, dalle versioni di candle e tokenizers e dalle istruzioni della CPU che il calcolo usa (AVX2, FMA, AVX-512). I vettori del processo Python non si riusano: alla prima ricerca col codificatore Rust i passaggi si calcolano di nuovo.

## Dipendenze nuove (via del titolare)

- `candle-core`, `candle-nn` e `candle-transformers` **0.9.1**. La 0.11.1 non compila con Rust 1.90, la versione del workspace (E22 nel registro).
- `tokenizers` **0.22**, senza le funzioni predefinite e con `fancy-regex`: niente codice C.
- Tutte e quattro sono in Rust puro; nel lock arrivano circa 30 crate nuove.

## Prova a parte, prima del codice (log `graph-e5-rust-20261209-080122/spike`)

- **Vettori:** su 8 testi (italiano, inglese, un testo troncato a 512 token, caratteri speciali), E5 small in Rust contro transformers e torch 2.9.1 del PC: coseno peggiore 0,9999996, differenza massima 1,2·10⁻⁷.
- **Velocità:** 300 passaggi di 60 parole uno per volta. Rust su un passaggio alla volta 13,7 s; con 6 passaggi in parallelo 3,8 s; torch 3,2 s. Il programma userà tutti i core per i passaggi.
- **Stabilità:** i vettori sono identici bit per bit con 1, 2, 3 o 6 thread. Una build con le istruzioni native della CPU dà differenze di 10⁻⁷ e non è portabile: il programma del rilascio resta generico.

## Prove previste per dire «fatto»

1. Vettori uguali a torch (coseno ≥ 0,99999) su E5 small e, se il titolare lo permette, su E5 base, che va scaricato: 1,1 GB fuori dal repository.
2. Prove del workspace, comprese quelle nuove: caricamento, rifiuto di un pooling diverso, cache, timeout.
3. `corpus_knowledge_path` dall'ingresso vero (CLI e MCP) col programma release: ranghi uguali a torch sulle domande R08 EUR-Lex.
4. Riavvio con la cache: i passaggi già calcolati si rileggono.
5. Casella di posta (copia del vault, E5 small): «fattura» raggiunge le mail che dicono solo «invoice» (E5 ed E20 del registro). Misura del tempo su 390.091 segmenti.
6. Una configurazione con `python` funziona come prima.
