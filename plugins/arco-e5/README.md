# arco-e5

Il codificatore E5 come strumento esterno di arco-graphd, collegato con il [connettore](../../docs/connettore.md) (protocollo 1). Fa una cosa sola: trasforma testi in vettori E5. Permessi, cache, classifica e timeout sono di arco-graphd.

È un programma a sé: ha il suo workspace e il suo `Cargo.lock`, ed è escluso dal workspace di graph. Le sue dipendenze (candle 0.9.1, tokenizers 0.22.2) non entrano in arco-graphd.

## Compilare e provare

```sh
cd plugins/arco-e5
cargo build --release      # target/release/arco-e5.exe
cargo test
cargo clippy --all-targets -- -D warnings
```

Le prove usano un BERT minuscolo generato al momento: non serve scaricare modelli.

## Uso

```sh
arco-e5 --model <cartella del modello>
```

La cartella è nel formato Hugging Face: `config.json`, `model.safetensors`, `tokenizer.json`, ed eventualmente `modules.json`, `sentence_bert_config.json`, `1_Pooling/config.json`. Architetture `bert` (E5 small) e `xlm-roberta` (E5 base); se c'è `modules.json` deve descrivere Transformer, Pooling a media e Normalize.

- Il modello si carica all'avvio, prima della risposta di apertura: se manca o non è valido, l'apertura risponde `{"error":"cannot load the E5 model"}` e la causa va su stderr.
- Prefissi `query: ` e `passage: `; testi troncati a `max_seq_length` (altrimenti 512 token, non oltre le posizioni del modello); media sui token e normalizzazione.
- Usa tutti i core; i vettori sono identici bit per bit qualunque sia il numero di thread.
- Al massimo 256 testi per richiesta (arco-graphd ne manda 64).

## Impronta

Lo spazio dei nomi che dichiara all'apertura è il blake3 di: formato (`arco-e5-passage/f32le-native-v1`), prefissi, pooling, normalizzazione, lunghezza, dimensione, versioni di candle e tokenizers, funzioni della CPU e impronte dei file del modello. Se una di queste cose cambia, arco-graphd ricodifica i passaggi invece di riusare la cache. Cambiando versione di candle o tokenizers va aggiornata la costante `RUNTIME` in `src/model.rs`.

## Provato

Dall'ingresso vero, attraverso arco-graphd (9 dicembre, log `C:/_dev/_log/arco-ken/graph-connettore-20261209-173429`):
- R08 EUR-Lex con E5 small `614241f`: 32 domande su 32 con le prime 50 identiche alle classifiche congelate di sentence-transformers;
- casella di posta intera: riusa la cache scritta dal codificatore nel processo (390.091 passaggi, nessuna ricodifica), classifiche identiche.

E5 base non è ancora provato.
