# Fase A · Verifica della ricerca bilingue su articoli nuovi

Questo rapporto conserva il secondo esperimento storico con un articolo atteso per domanda. Le stesse 32 domande hanno poi ricevuto giudizi sui singoli passaggi nel banco R08. Le due serie di risultati hanno unità di valutazione diverse. [Risultati sui passaggi](risultati-r08-recupero-eurlex.md)

Il 7 dicembre 2026 la replica offline con il binario release di `21aa40a` (SHA-256 `28a7fcd6da2311014f8950ee9dc852552e9969b07667e1d842bc58793c0a72fd`) ha confermato i ranghi delle 24 domande del pilota e delle 32 domande di questa verifica con entrambi gli encoder. La ricostruzione delle quattro edizioni ha restituito lo stesso digest del corpus. Il replay dei 424 documenti ha conservato i 309 archi e le citazioni, con zero scritture. Le latenze nelle tabelle provengono dalle esecuzioni originali.

## Protocollo fissato prima della misura

Il primo pilota ha suggerito che la fusione a pesi uguali può arretrare un articolo trovato dall’encoder. Questa prova misura quanto costa interrogare il solo vettore e quando conviene aggiungere i risultati lessicali. Si usano le stesse edizioni pubbliche, gli stessi 212 articoli inglesi e la stessa segmentazione del pilota. [Primo esperimento](risultati-fase-a-eurlex.md)

- **Campione.** 32 domande italiane con un articolo atteso ciascuna. Tutti i bersagli sono distinti dai 24 del pilota. Per ciascun regolamento, otto domande usano l’italiano corrente e otto includono un termine tecnico presente in inglese. La classe serve soltanto per misurare i risultati.
- **Metodi.** Confrontare lessicale di Arco, solo vettore della domanda, fusione a pesi uguali e fusione condizionata. Quest’ultima si attiva se uno dei primi tre passaggi lessicali condivide con la domanda una parola di almeno tre caratteri che compare nel 5% o meno degli articoli inglesi. In assenza del segnale si usa la graduatoria vettoriale. Nessuna soglia viene regolata sulle risposte del test.
- **Modelli.** E5 multilingue small e base in locale, sulle stesse domande. Cronometrare per intero ciascun percorso dopo il riscaldamento. Il cronometro del solo vettore comprende codifica della domanda, scansione esatta e ordinamento.
- **Decisione.** La misura principale è nDCG@10. Per ogni encoder, portare la fusione condizionata al test successivo se migliora sul solo vettore e il limite inferiore dell’intervallo al 95% della differenza è maggiore di zero. Calcolare l’intervallo con 5.000 ricampionamenti appaiati per domanda, stratificati per atto e classe, con seme 20261203. Riportare anche successi nei primi 10, richiamo a 50, p50, p95 e numero di attivazioni. Valutare i due encoder su qualità e latenza insieme.

Il campione è stato congelato con SHA-256 `0166dffbbde6ef06e653afeb7ab0337c8e3b823b4ce89ac0bd34a1d9c6a9560e`. La ripartizione 50/50 serve a confrontare i due modi di formulare una richiesta. Le frequenze osservate nel traffico di un utente potrebbero essere diverse. [Domande e articoli attesi](../crates/arco-bench/fixtures/eurlex-holdout-it.json)

## Risultati

| Percorso | Encoder | Articolo nei primi 10 | nDCG@10 | Articolo nei primi 50 | p50 | p95 |
|---|---|---:|---:|---:|---:|---:|
| Lessicale Arco | Nessuno, prima serie | 4/32 | 0,072 | 14/32 | 1,96 ms | 2,11 ms |
| Solo vettore | Small | 26/32 | 0,650 | 30/32 | 8,94 ms | 9,57 ms |
| Fusione a pesi uguali | Small | 13/32 | 0,300 | 27/32 | 10,93 ms | 11,40 ms |
| Fusione condizionata | Small | 26/32 | 0,650 | 30/32 | 10,91 ms | 11,38 ms |
| Solo vettore | Base | 31/32 | 0,753 | 31/32 | 22,70 ms | 26,08 ms |
| Fusione a pesi uguali | Base | 14/32 | 0,323 | 31/32 | 24,71 ms | 28,43 ms |
| Fusione condizionata | Base | 31/32 | 0,753 | 31/32 | 24,88 ms | 28,19 ms |

Con **E5-base**, il solo vettore ha recuperato l’articolo nei primi dieci per **15/16 domande ordinarie e 16/16 con termine tecnico**. E5-small ha ottenuto rispettivamente **11/16 e 15/16**. Per esempio, alla domanda sull’obbligo di avvertire i destinatari di un cognome corretto, l’art. 19 GDPR è passato dalla posizione 45 con small alla prima con base. Entrambi hanno mancato nei primi 50 l’art. 33 dell’AI Act, sulla responsabilità di un organismo che affida verifiche a una filiale.

La regola lessicale si è attivata per **2/32 domande**, entrambe con un termine tecnico. In entrambi i casi l’articolo era già primo. La differenza appaiata di nDCG@10 è stata zero per entrambi i modelli, con intervallo [0, 0]. Il ricampionamento contiene solo le differenze osservate e su altre domande la regola potrebbe comportarsi diversamente. **La fusione condizionata non supera il criterio fissato.**

Ogni p95 comprende 128 misure a caldo, quattro per domanda con ordine dei metodi ruotato. Il solo vettore comprende inferenza locale e scansione esatta nell’adattatore. I metodi ibridi comprendono anche la ricerca lessicale via MCP. Sullo stesso Mac ARM64 i modelli sono stati provati in sequenza, prima small e poi base. Per i 689 passaggi il caricamento del modello e il calcolo dei vettori hanno richiesto 11,12 s e 22,99 s. Le sole matrici dei vettori FP32 occupano rispettivamente 1.058.304 e 2.116.608 byte. Sono misure di un singolo lettore su due testi normativi pubblici. [Ranghi per domanda, tempi, digest e intervalli](misure-fase-a-ricerca-bilingue.json)

## Prossimo passo di sviluppo

Portare il **solo vettore** in un adattatore locale opzionale. Usare small come candidato per il percorso interattivo e base come riferimento di qualità. Prima di integrarlo nel servizio, confrontare ogni graduatoria con una scansione esatta limitata alla vista autorizzata del lettore. Inserire e ritirare sullo stesso ramo un passaggio riservato quasi identico alla domanda. Per il lettore escluso devono restare identici ordine, punteggi e citazioni. Ripetere su fork, revisione storica e dopo riapertura. Il core offre già l’elenco dei documenti visibili per snapshot e il servizio usa una cache separata per ramo, revisione, anello e scope. [Viste del corpus](../crates/arco-core/src/corpus.rs) · [Test del servizio](../crates/arco-graphd/tests/transports.rs) · [Test di fork e storico](../crates/arco-doc/tests/pipeline.rs)

## Relazioni dichiarate dagli autori

Queste righe rendono interrogabili la provenienza dei due documenti e la proposta riportata sopra. L’esito verificato riguarda esclusivamente il collaudo sui 32 articoli attesi.

L’argomento «Ricerca bilingue» ha motivato l’attività «Confronto E5 su 32 domande».

L’attività «Confronto E5 su 32 domande» ha prodotto il documento «docs/verifica-fase-a-ricerca-bilingue.md».

L’attività «Confronto E5 su 32 domande» ha prodotto il documento «docs/misure-fase-a-ricerca-bilingue.json».

Il documento «docs/verifica-fase-a-ricerca-bilingue.md» propone la soluzione «Adattatore vettoriale locale per Arco Graph».

Il documento «docs/misure-fase-a-ricerca-bilingue.json» conferma con esito positivo la soluzione «Recupero con E5-base di 31 articoli attesi su 32 nei primi dieci».

## Riproduzione

Preparare `work`, il corpus, il binario release e il checkpoint small nella cartella `$work/e5` con i comandi del primo esperimento. Scaricare la revisione fissata di E5-base e avviare il banco dalla radice del repository. Il banco verifica i digest, apre un vault Fjall temporaneo e calcola i vettori sulla CPU locale con quattro thread. [Procedura del primo esperimento](risultati-fase-a-eurlex.md#riproduzione) · [Manifest del secondo encoder](../crates/arco-bench/fixtures/eurlex-second-encoder.json) · [Script di confronto](../crates/arco-bench/scripts/eurlex_holdout.py)

```sh
hf download intfloat/multilingual-e5-base config.json model.safetensors tokenizer.json tokenizer_config.json special_tokens_map.json --revision d128750597153bb5987e10b1c3493a34e5a4502a --local-dir "$work/e5-base"
python3 -B crates/arco-bench/scripts/eurlex_holdout.py "$work/articles.json" target/release/arco-graphd "$work/e5" "$work/e5-base" "$work/holdout.json"
```
