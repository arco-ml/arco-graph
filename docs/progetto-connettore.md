# Connettore per strumenti esterni e plugin `arco-e5` · proposta

Stato: **approvata dal titolare il 9 dicembre** (domande 1 e 2 della sezione 8: sì; `semantic.python` si toglie del tutto) e **realizzata** nel ramo; contratto in [connettore.md](connettore.md). Domanda 3: gli strumenti di prova e di misura possono essere in qualsiasi linguaggio, purché facciano il loro lavoro; il programma è solo Rust. Ramo `claude/codificatore-e5`, scheda E5-RUST.

## Decisioni del titolare (9 dicembre 2026)

- graph è scritto in Rust e resta solo in Rust. Ogni altro linguaggio o strumento si usa da fuori, attraverso un connettore.
- Il codificatore E5 esce da graph e diventa il primo strumento esterno, `arco-e5`.
- I plugin nostri stanno in `plugins/<nome>/`. Ognuno ha il suo `Cargo.toml` e il suo `Cargo.lock` ed è fuori dal workspace di graph. Nel repository si scrive solo in Rust.

## 1. Che cosa fa lo strumento e che cosa resta a graph

**Lo strumento fa una cosa sola:** trasforma testi in vettori.

**Tutto il resto resta in graph, in Rust:**
- quali passaggi si codificano, cioè solo quelli che la sessione vede;
- la cache dei vettori nel vault;
- la matrice in memoria della vista;
- il coseno, l'ordinamento stabile e il tetto dei risultati;
- il controllo dei vettori: dimensione, numeri finiti, norma 1;
- il timeout.

**Perché così:** le regole di sicurezza e di ordinamento sono scritte una volta sola, in graph, e valgono per qualsiasi strumento. Uno strumento nuovo, anche in un altro linguaggio, deve solo rispondere «testo → vettore». Oggi invece il worker Python fa anche cache e classifica, e graph deve sorvegliarlo con controlli fatti apposta.

## 2. Configurazione

```json
{
  "connectors": {
    "e5": {"command": "plugins/arco-e5.exe", "args": ["--model", "models/multilingual-e5-small"]}
  },
  "vaults": {
    "posta": {"path": "vault", "durability": "buffer",
              "semantic": {"connector": "e5", "persistent_cache": true, "timeout_secs": 120}}
  }
}
```

- **`connectors`**, alla radice della configurazione: gli strumenti, ciascuno con un nome, il programma (`command`) e gli argomenti (`args`). I percorsi relativi partono dalla cartella della configurazione. Più vault possono usare lo stesso strumento; ogni vault ha comunque il suo processo, come oggi.
- **`semantic.connector`**: il nome dello strumento.
- **`semantic.python` sparisce.** Una configurazione che lo ha ancora viene rifiutata all'avvio con un errore chiaro (`semantic.python is no longer supported: declare a connector`). È una **differenza incompatibile** con la v0.8.0, da scrivere nella nota di rilascio.
- **`semantic.model` sparisce.** Il modello è un affare dello strumento e si passa nei suoi `args`.

## 3. Protocollo (versione 1)

Righe JSON su stdin e stdout, una richiesta alla volta. Lo standard error dello strumento è ignorato. graph avvia lo strumento alla prima richiesta che ne ha bisogno, lo riavvia dopo un errore e lo chiude allo scadere del timeout.

**Apertura.** È la prima riga dopo l'avvio:

```text
graph → {"hello":{"protocol":1}}
tool  → {"protocol":1,"tool":"arco-e5","version":"0.1.0","capabilities":["encode"],
         "encode":{"dimension":384,"namespace":"<64 cifre esadecimali>"}}
```

- **`namespace`** è l'impronta di tutto ciò che decide i vettori: modello, tokenizer, prefissi, lunghezza, versione dello strumento. graph lo usa come spazio dei nomi della cache del vault. Se cambia lo strumento o il modello, i vettori vecchi non si riusano.
- **`capabilities`** dice che cosa sa fare lo strumento. Per ora solo `encode`. Altre capacità, per esempio l'estrazione di relazioni da un documento, si aggiungeranno con la loro scheda senza cambiare l'apertura.
- Se `protocol` non è 1, o se manca `encode`, graph rifiuta lo strumento.

**Codifica:**

```text
graph → {"encode":{"kind":"passage","texts":["…","…"]}}
tool  → {"vectors":["<base64 float32 little-endian>","…"]}
graph → {"encode":{"kind":"query","texts":["…"]}}
tool  → {"vectors":["…"]}
```

- **`kind`** vale `passage` o `query`. I prefissi di E5 (`passage: `, `query: `) li mette lo strumento, perché dipendono dal modello.
- **Blocchi:** graph manda al massimo 64 testi per richiesta e controlla il timeout tra un blocco e l'altro. Ogni blocco codificato entra subito nella cache: dopo un timeout la richiesta successiva riparte da lì.
- **Errore:** `{"error":"<parola>"}`. graph non riporta al client il testo dell'errore dello strumento, perché potrebbe contenere i passaggi; lo traduce in `local C1 inference failed`.

## 4. Il plugin `plugins/arco-e5`

- Un programma Rust con il suo workspace (`plugins/arco-e5/Cargo.toml` e `Cargo.lock`). Il workspace di graph lo esclude.
- Il codice viene da `semantic_encoder/native.rs` di questo ramo: caricamento di BERT o XLM-RoBERTa, controllo di `modules.json`, pooling a media, uso di tutti i core. Le dipendenze sono candle 0.9.1 e tokenizers 0.22.2, solo nel plugin.
- **Argomenti:** `--model <cartella>`.
- **L'impronta (`namespace`)** si calcola come in `native.rs` di oggi. Così i 390.091 vettori della casella, già calcolati in 3 ore e 15 minuti, si riusano senza ricodificare, se i byte coincidono. Da verificare con la prova.

## 5. Che cosa esce da graph

- `crates/arco-graphd/src/semantic_worker.py`, il percorso Python di `semantic_encoder.rs` e le sue prove.
- `semantic_encoder/native.rs` e le dipendenze candle e tokenizers da `arco-graphd`: si spostano nel plugin.
- Gli altri 53 file `.py` del repository (script di misura, preparazione dei dati, pre-analisi) non sono plugin. **Da decidere col titolare:** dove spostarli, o se riscriverli in Rust in `arco-bench`. Non li tocco in questo lavoro.

## 6. Prove per dire «fatto»

1. **Prove del workspace di graph** con uno strumento finto scritto in Rust e compilato nelle prove. Coprono apertura, codifica, errore, risposta sbagliata (dimensione, norma, numero di vettori), timeout con chiusura e riavvio, permessi (lo strumento riceve solo passaggi visibili) e cache.
2. **Prove del plugin** nel suo workspace, con il BERT minuscolo che già c'è.
3. **Dall'ingresso vero, col programma release e il plugin release:**
   - R08 EUR-Lex, con le prime 50 risposte identiche alle classifiche congelate;
   - la casella, che riusa la cache senza ricodificare;
   - una configurazione con `semantic.python`, rifiutata con l'errore atteso.
4. **Il codice di graph è solo Rust:** in `crates/` e `plugins/` non resta nessun file `.py`, e `arco-graphd` non contiene più il worker.

## 7. Rilascio

**v0.9.0**, con due programmi allegati, `arco-graphd.exe` e `arco-e5.exe`, ciascuno con il suo sha256. La nota di rilascio dice la differenza incompatibile: `semantic.python` non c'è più. Dice anche come passare a `connectors`. Prima del rilascio, avviso a Ken se usa la ricerca semantica.

## 8. Domande per il titolare

1. Va bene che lo strumento faccia solo «testo → vettore», e che cache, classifica e permessi restino a graph (sezione 1)?
2. Va bene togliere `semantic.python` senza un periodo di transizione, visto che su questo PC il percorso Python non funziona già oggi (E20)?
3. I 53 script Python di misura: dove vanno?
