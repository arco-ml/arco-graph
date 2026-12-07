# Fase A · Ricerca bilingue e rinvii fra AI Act e GDPR

Questo esperimento storico conta gli **articoli** recuperati e usa la sigla C1 per la fusione di lessicale e vettori. Il successivo collaudo R08 valuta i singoli **passaggi** e usa C1 per la sola ricerca vettoriale esatta. Per la revisione del servizio si applica il protocollo successivo. [Collaudo sui passaggi](risultati-r08-recupero-eurlex.md)

## Corpus pubblico

La prova usa le edizioni originali della Gazzetta ufficiale. L’AI Act ha 113 articoli e il GDPR 99. Gli stessi 212 articoli hanno un testo italiano e uno inglese. Restano fuori dall’indice i considerando e gli allegati. Le edizioni inglesi complete contano rispettivamente 144 e 88 pagine. [AI Act, UE 2024/1689](https://eur-lex.europa.eu/eli/reg/2024/1689/oj) · [GDPR, UE 2016/679](https://eur-lex.europa.eu/eli/reg/2016/679/oj)

## Domande e criteri

Il campione contiene 24 domande italiane formulate prima del test, 12 per regolamento. Ciascuna ha un solo articolo atteso e omette il suo numero. Nell’indice di ricerca entrano soltanto i 212 articoli inglesi. La prova chiede, per esempio, di distinguere una notifica al garante da una comunicazione alle persone i cui dati sono stati sottratti. I due bersagli sono gli articoli 33 e 34 del GDPR. [Domande e articoli attesi](../crates/arco-bench/fixtures/eurlex-queries-it.json)

La metrica principale è nDCG@10. Con un solo articolo atteso per domanda vale 1 se l’articolo arriva primo, diminuisce con la posizione e vale 0 oltre la decima. Il richiamo a 50 misura la frazione di domande per cui l’articolo compare nei primi 50 risultati. Entrambe le misure riguardano il recupero del riferimento scelto. Altri articoli che un lettore potrebbe ritenere utili non hanno ricevuto un giudizio di pertinenza.

## Identità, archi e secondo import

L’adattatore usa il codice CELEX dell’atto e il numero dell’articolo per assegnare la stessa identità alle due lingue. Conserva ciascun testo normalizzato col suo indirizzo ufficiale. Una regola riconosce i rimandi espliciti ai punti del GDPR nelle definizioni dell’art. 3 dell’AI Act. Arco Graph riceve i riferimenti strutturati tramite `corpus_import`, li riunisce e conserva le fonti che li sostengono.

Il lettore pubblico ha riletto dal vault tutti i **424 testi** e verificato i **212 nodi articolo**, ciascuno con due fonti. I **309 archi** comprendono 212 appartenenze di articoli a regolamenti, 94 appartenenze di punti ai due articoli di definizioni e 3 rinvii fra regolamenti. Il percorso dall’art. 3, punto 50, dell’AI Act all’art. 4, punto 1, del GDPR restituisce il punto corretto e due citazioni verificabili, una in ciascuna lingua. La riga 58 di ciascun articolo normalizzato contiene il rinvio. [Fonte italiana](https://publications.europa.eu/resource/cellar/dc8116a1-3fe6-11ef-865a-01aa75ed71a1.0013.03/DOC_1#art_3) · [Fonte inglese](https://publications.europa.eu/resource/cellar/dc8116a1-3fe6-11ef-865a-01aa75ed71a1.0006.03/DOC_1#art_3)

In un vault Fjall temporaneo con persistenza Buffer il primo import ha richiesto **1,042 s**. Dopo la riapertura, il reimport in ordine inverso ha richiesto **0,116 s** e prodotto **zero scritture**. UID, revisione finale 424, archi e citazioni coincidevano. Tempi di una singola esecuzione. [Prova di import e lettura](../crates/arco-bench/scripts/eurlex_graph.py)

## Ricerca dall’italiano all’inglese

| Metodo | Articolo nei primi 10 | nDCG@10 | Articolo nei primi 50 | p95 a caldo |
|---|---:|---:|---:|---:|
| C0 · Similarità lessicale di Arco | 1/24 | 0,042 | 7/24 | 2,09 ms |
| C1 · Lessicale e vettore della domanda | 4/24 | 0,097 | 20/24 | 11,72 ms |
| C5 · Lessicale e vettori dei primi tre passaggi lessicali | 1/24 | 0,026 | 3/24 | 2,46 ms |
| Solo vettore della domanda, controllo diagnostico | 16/24 | 0,487 | 23/24 | Nessuna misura separata |

Il lettore pubblico di Arco ha interrogato 689 passaggi inglesi tramite `corpus_similar` (limite del servizio di 200 passaggi). L’encoder multilingue E5-small ha elaborato gli stessi passaggi in locale su CPU, al massimo 285 token ciascuno, senza troncamenti. La scansione vettoriale esatta e la fusione sono eseguite dal banco esterno. C1 e C5 combinano le prime 50 posizioni delle due graduatorie di articoli con Reciprocal Rank Fusion a pesi uguali (`k=60`). Per ogni domanda sono state fatte tre ripetizioni, ruotando l’ordine dei metodi. Il p95 comprende la chiamata MCP, il calcolo richiesto dal metodo e l’ordinamento. Caricamento del modello e precalcolo dei vettori hanno richiesto 10,56 s fuori dal tempo di query. [Misure complete, ranghi e tempi per domanda](misure-fase-a-eurlex.json)

**Il punto debole di C5 è la scelta dei passaggi iniziali.** Tutte le domande hanno ricevuto tre passaggi, ma solo una aveva l’articolo atteso fra i tre. In nove casi nessuno dei tre passaggi condivideva una parola con la domanda. Il rapporto fra nDCG@10 di C5 e C1 è 0,27 sul campione. L’intervallo al 95% da ricampionamento appaiato va da 0 a 0,63 sui 1.982 campioni con denominatore positivo su 2.000. Per il solo GDPR il rapporto è indefinito perché entrambi hanno nDCG@10 pari a zero.

**Anche la fusione di C1 perde risultati.** Un controllo aggiunto dopo il confronto legge la graduatoria vettoriale già calcolata per C1, prima della fusione. Il vettore da solo trova 10/12 articoli AI Act e 6/12 GDPR nei primi dieci. Per la domanda sulla copia dei propri dati, l’art. 15 GDPR passa dal primo posto al sedicesimo nella graduatoria combinata. Il pilota giustifica una prova della ricerca vettoriale da sola e di una fusione condizionata alla qualità dei primi risultati lessicali su *nuove* domande. La decisione di prodotto richiede ancora altri testi, altri giudizi e il confronto con un secondo encoder. Il collaudo sui permessi resta nella storia R08.

## Riproduzione

Dalla radice del repository, con Rust 1.90 e Python 3.11 in un ambiente dedicato, i comandi seguenti scaricano le quattro fonti pubbliche e i cinque file del modello. Gli script verificano i digest. Dopo il primo scaricamento l’estrattore accetta `--offline` e la ricerca carica il modello dal disco. [Estrattore delle edizioni originali](../crates/arco-bench/scripts/eurlex_corpus.py) · [Banco di ricerca](../crates/arco-bench/scripts/eurlex_search.py)

```sh
cargo build --locked --release -p arco-graphd
python3 -m pip install numpy==2.2.6 torch==2.9.1 transformers==4.57.3
work=$(mktemp -d)
scripts=crates/arco-bench/scripts
python3 -B "$scripts/eurlex_corpus.py" "$work"
python3 -B "$scripts/eurlex_graph.py" "$work/articles.json" target/release/arco-graphd > "$work/graph.json"
hf download intfloat/multilingual-e5-small config.json model.safetensors tokenizer.json tokenizer_config.json special_tokens_map.json --revision 614241f622f53c4eeff9890bdc4f31cfecc418b3 --local-dir "$work/e5"
python3 -B "$scripts/eurlex_search.py" "$work/articles.json" crates/arco-bench/fixtures/eurlex-queries-it.json target/release/arco-graphd "$work/e5" "$work/search.json"
```
