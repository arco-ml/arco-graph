# Arco Graph v0.9.0 · nota di rilascio

9 dicembre 2026, per decisione del titolare. **graph è solo Rust e usa gli strumenti esterni attraverso un connettore.** Il codificatore E5 della ricerca semantica (`corpus_knowledge_path`) non è più un processo Python avviato da arco-graphd: è il plugin `arco-e5`, un programma Rust a sé, collegato col [connettore](connettore.md). Per chi non usa la ricerca semantica non cambia nulla: stesse chiamate, stesse risposte, stesso formato del vault. Per chi la usa c'è una rottura voluta: `semantic.python` non esiste più ([più sotto](#passare-dalla-v080)).

- Uso: [Dalla domanda alla fonte di una decisione](uso-arco-graphd.md#dalla-domanda-alla-fonte-di-una-decisione) · Contratto del connettore: [connettore.md](connettore.md) · Disegno approvato: [progetto-connettore.md](progetto-connettore.md)
- Plugin: [plugins/arco-e5](../plugins/arco-e5/README.md) · Contratto per i consumatori: [contratto-consumatori.md](contratto-consumatori.md) · Limiti: [limiti.md](limiti.md)
- Programmi per Windows x64 allegati alla release `v0.9.0` su GitHub, ciascuno con il suo `.sha256`. Non sono firmati.
  - `arco-graphd.exe`: dichiara `0.9.0` in `serverInfo`. sha256 `d785bbf29013227de7f7cc833bfda910f938e1e6f9d1d394fb350bcf879d2532`.
  - `arco-e5.exe`: plugin 0.1.0, protocollo 1. sha256 `b2236c755b22f3b545485e3dd7ef4147a41bb745173c1ae5330686351817a65b`. Serve solo per la ricerca semantica.

Tutto è stato provato su Windows 11 (Rust 1.90.0, MSVC). macOS e Linux non sono stati provati in questo rilascio.

## Che cosa c'è di nuovo

| Novità | Che cosa fa | Provato |
|---|---|---|
| `connectors` alla radice della configurazione | Dichiara gli strumenti esterni per nome: programma e argomenti. Protocollo 1: una riga JSON per richiesta su stdin e stdout, apertura (`hello`) e capacità (`encode`). | Prove con uno strumento finto: risposte giuste, errori, JSON rotto, vettori sbagliati o mancanti, uscita a metà, protocollo diverso, lentezza oltre il timeout. |
| `semantic.connector` nella voce del vault | Nomina lo strumento che codifica. Lo strumento fa solo testo → vettore; quali passaggi vede (solo quelli visibili alla sessione), cache, controllo dei vettori, classifica e timeout sono di arco-graphd. | La prova dei permessi controlla i testi ricevuti dallo strumento: il passaggio privato arriva solo nella chiamata della sessione che può leggerlo. |
| Plugin `arco-e5` | E5 in Rust (candle 0.9.1, tokenizers 0.22.2): modelli `bert` (E5 small) e `xlm-roberta` (E5 base), prefissi `query: `/`passage: `, media e normalizzazione, tutti i core. | Vettori uguali a torch entro 1,2·10⁻⁷; R08 identico alle classifiche congelate (sotto). |
| arco-graphd senza Python e senza librerie di machine learning | Tolti il worker Python incluso nel programma, il codificatore nel processo, candle e tokenizers. | `Cargo.lock` di graph senza candle; nessun file `.py` in `arco-graphd`. |

## Misure

Dall'ingresso vero col programma release, su questo PC (6 core). Log `C:/_dev/_log/arco-ken/graph-connettore-20261209-173429`.

| Prova | Risultato |
|---|---|
| R08 EUR-Lex, 689 passaggi, 32 domande, E5 small `614241f`, MCP | Prime 50 risposte identiche alle classifiche congelate di sentence-transformers in 32 domande su 32. |
| Prima codifica dei 689 passaggi | 47,1 s col connettore; 47,0 s col codificatore nel processo, rilanciato subito prima nelle stesse condizioni. Il connettore non costa nulla di misurabile. |
| Riavvio con la cache · domande a caldo | 1,07 s · p50 38 ms, p95 55 ms (codificatore nel processo: 0,91 s · p50 41 ms). |
| Casella di posta intera (390.091 passaggi) | Il plugin riusa la cache scritta dal codificatore nel processo del ramo di sviluppo: nessuna ricodifica. Classifiche identiche su 3 domande su 3. La prima domanda di un processo richiede circa 60 s, per leggere i vettori dalla cache. |

## Passare dalla v0.8.0

Una configurazione con `semantic.python` o `semantic.model` non si avvia e lo dice: `semantic.python and semantic.model are no longer supported: declare the encoder in connectors and name it in semantic.connector`. Si cambia così:

```json
// v0.8.0
{"vaults": {"prova": {"path": "prova", "durability": "sync_all",
  "semantic": {"python": "venv/Scripts/python.exe", "model": "models/multilingual-e5-base"}}}}
// v0.9.0
{"connectors": {"e5": {"command": "plugins/arco-e5.exe", "args": ["--model", "models/multilingual-e5-base"]}},
 "vaults": {"prova": {"path": "prova", "durability": "sync_all", "semantic": {"connector": "e5"}}}}
```

- `persistent_cache` e `timeout_secs` restano dove sono. `timeout_secs` ora vale per tutta la chiamata, codifica compresa.
- **I vettori calcolati dal worker Python non si riusano:** hanno un'altra impronta. Alla prima ricerca i passaggi si ricodificano con `arco-e5` (per la casella di posta circa 3 ore). Restano sul disco finché non c'è una manutenzione della cache.
- Senza ricerca semantica non c'è niente da cambiare. Ken non la usa: per lui la v0.9.0 è uguale alla v0.8.0.

## Compatibilità con la v0.8.0

Provata col programma della release v0.8.0 (sha256 `77194b94…`); log `C:/_dev/_log/arco-ken/graph-rilascio-v090-20261209-180117/compat`.
- La v0.8.0 scrive un vault come quello di Ken (Operational, task con campi, relazioni, `field_indexes`); la v0.9.0 lo apre con la stessa configurazione: stesso catalogo MCP (nomi e schemi) e stesse risposte a `corpus_select`, `corpus_field_values`, `corpus_document` e `corpus_search`.
- La v0.9.0 col connettore cerca nello stesso vault; un secondo processo rilegge i vettori dalla cache, con la stessa classifica.
- La v0.9.0 scrive; la v0.8.0 riapre il vault, che ora ha anche la cache dei vettori, e dà le stesse risposte. `verify` è sano con tutte e due.
- La configurazione con `semantic.python` è rifiutata dalla v0.9.0.

## Prove del workspace

- graph: 170 prove su 170 con `--locked`, clippy con `-D warnings` e rustfmt puliti.
- Plugin `arco-e5` (workspace a sé): 5 prove su 5 con `--locked`, clippy e rustfmt puliti. Le prove usano un BERT minuscolo generato al momento.

## Limiti noti

- **E5 base non è provato** con `arco-e5`: solo E5 small. Il pilota R08 usava E5 base col worker Python.
- **I vettori del worker Python non si riusano** (sopra).
- **Lo strumento parte per processo:** ogni invocazione separata della CLI avvia arco-graphd e quindi anche lo strumento, che ricarica il modello. Per più domande conviene un processo HTTP o MCP.
- **`verify` non legge la cache dei vettori** (com'era già prima): è un dato derivato, che si ricostruisce alla prima ricerca.
- Gli script di misura `r08_knowledge_eurlex.py` e `r08_passage_parity.py` sono adattati al connettore ma non sono stati rilanciati (il primo vuole E5 base). I tre script che misuravano il worker Python da dentro sono stati tolti; i documenti con le loro misure sono marcati «Storico».
- Limiti fissi nuovi: blocchi di 64 testi per richiesta, 64 KiB per la risposta di apertura di uno strumento, vettori da 1 a 4.096 dimensioni ([limiti.md](limiti.md)).

## Modifiche al contratto rispetto alla v0.8.0

- Nuovo campo `connectors` alla radice della configurazione; nuovo campo `semantic.connector`.
- **Tolti** `semantic.python` e `semantic.model`: una configurazione che li ha non si avvia.
- Messaggi d'errore di `corpus_knowledge_path` quando manca lo strumento: `cannot start the local C1 connector; check its configuration` (prima `cannot load local C1 model…`). Restano `local C1 encoder timed out` e `local C1 inference failed`.
- Nessuna chiamata tolta o cambiata; formato del vault invariato.
