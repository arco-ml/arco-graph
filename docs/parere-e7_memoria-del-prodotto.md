# Parere di graph-01 su E7 · memoria del prodotto, non dell'agente

10 dicembre 2026. Risposta di graph-01 (arco-graph) alla domanda E7 della [richiesta di Ken ad arco-plan](https://github.com/arco-ml/arco-ken/blob/dev/_docs/richiesta-ken_soluzione-multiprogetto-plan.md) (ramo `dev` di arco-ken):

> Le decisioni, i contratti e lo stato di un prodotto devono sopravvivere all'agente. La memoria sta in arco-graph, ma la «verità del prodotto» di arco-plan sembra il posto giusto per una parte di questo: che cosa va dove?

Questa pagina è un parere e non cambia niente. Come chiede la richiesta, decide il titolare dopo aver letto anche la risposta di arco-plan. Dove parlo di arco-graph cito le versioni rilasciate. Dove parlo di arco-plan riporto solo quello che dice la richiesta di Ken: il modello di arco-plan lo conosce plan-01.

## In breve

- **arco-plan tiene lo stato:** ciò che cambia e su cui si agisce. Compiti, stati, affidamenti, dipendenze, versioni e combinazioni che funzionano insieme (E3–E5).
- **arco-graph tiene il perché e il com'era:** il testo che spiega lo stato. Decisioni con le loro ragioni, passaggi di consegne, contratti nelle loro versioni, misure, con la fonte e la storia.
- **Il repository resta la fonte dei contratti e del codice.** arco-graph ne tiene una copia ricercabile, citando commit e percorso, e non la sostituisce.
- **Una cosa sta in un posto solo.** Gli altri la citano con il suo identificativo: un compito con `E-…`, un ricordo con la sua chiave, un documento col commit.
- **La memoria va ordinata per prodotto, non per agente.** Oggi la struttura proposta è «un vault per progetto, scope 0 condiviso, uno scope per agente» ([memoria-per-consumatori.md](memoria-per-consumatori.md)). Per E7 propongo che ciò che deve sopravvivere stia nello spazio del prodotto. Lo scope dell'agente resta per le note di lavoro, che con l'agente possono anche sparire.

## Che cosa va dove

| Cosa | Dove | Perché |
|---|---|---|
| Stato di un compito, affidamenti, dipendenze fra prodotti, «tocca a me» | arco-plan | Cambia spesso, ha un flusso con gesti e ruoli, serve a chi agisce. Due fonti si contraddirebbero (è il caso dei tabelloni nei repository, E6). |
| Versioni di un prodotto e di una parte, combinazioni provate insieme | arco-plan | Sono dati su cui si decide («questo aggiornamento rompe la combinazione?»). |
| Decisioni del titolare con le ragioni e le alternative scartate | arco-graph, spazio del prodotto | È testo da ritrovare per parole e per legami («perché graph è solo Rust?»), con la data e la fonte. Una decisione rivista diventa una nuova revisione e la vecchia resta leggibile. |
| Passaggi di consegne (oggi i file `PASSAGGIO.md`) | arco-graph, spazio del prodotto | È il passaggio fra un agente e il successivo: deve stare nello spazio del prodotto, non in quello dell'agente che se ne va. |
| Contratti pubblicati e note di rilascio | repository del prodotto (fonte), arco-graph (copia ricercabile con commit e percorso) | Il contratto nasce col codice. Nel grafo serve per rispondere a «da quale versione esiste questa chiamata?». |
| Misure, prove, registro degli errori | repository e log (fonte), arco-graph (sintesi con rimandi) | I numeri restano dove sono stati prodotti; nel grafo va la sintesi che li cita. |
| Note di lavoro dell'agente | arco-graph, scope dell'agente | Possono morire con l'agente. Ciò che conta va promosso nello spazio del prodotto prima della chiusura (sotto). |
| Segreti | da nessuna parte | Come oggi. |

## Come si legano le due parti

- **Da arco-graph ad arco-plan:** un ricordo nomina il compito come entità (`{"kind":"compito","name":"E-3fb611947bc0"}`). Da un compito si risale così alle decisioni e ai passaggi che lo riguardano, con `graph_relations` o `corpus_select` sui campi.
- **Da arco-plan ad arco-graph:** quando un compito si chiude, la sua traccia può contenere la chiave del ricordo (per esempio `decisioni/arco-graph/2026-12-09-solo-rust`). arco-plan non copia il testo.
- **Chi scrive:** l'agente del prodotto scrive nello spazio del suo prodotto. Ken, che ospita il processo, legge tutti gli spazi per la vista della soluzione (E2).

## La chiusura di un agente

Perché la memoria sopravviva all'agente basta un gesto alla chiusura: **promuovere** le note che contano dallo scope dell'agente allo spazio del prodotto e scrivere il passaggio di consegne lì. Oggi lo fa a mano chi aggiorna `PASSAGGIO.md`. Se si sceglie questa strada, il gesto potrebbe diventare parte del flusso di chiusura in arco-plan o in Ken. Lo propongo e non lo decido.

## Che cosa c'è già in arco-graph (v0.9.1) e che cosa no

| Serve | Stato |
|---|---|
| Ricordo con chiave stabile, revisioni, lettura del valore corrente e della storia | C'è (dalla v0.3.0). |
| Più scritture insieme, tutte o nessuna; scrittura solo se la versione è ancora N | C'è (transazioni, dalla v0.6.0). |
| Campi su un documento e letture filtrate con pagine (`corpus_select`) | C'è (dalla v0.8.0). Liste nei campi: no, per decisione del titolare (le persone sono relazioni). |
| Spazi separati con permessi: scope e anelli, un vault per insieme | C'è. «Spazio del prodotto» oggi vuol dire **o** un vault per prodotto **o** uno scope per prodotto dentro un vault della soluzione: la scelta è aperta (sotto). |
| Cancellare un ricordo | C'è (`corpus_purge`, dalla v0.4.0). |
| Righe di registro che non cambiano, lette per intervallo di date | Non c'è: REG-01, da fare quando serve ad arco-plan (scelta B del titolare del 9 dicembre). |
| Ricerca per significato oltre le parole | C'è con il connettore e `arco-e5` (dalla v0.9.0). Sul passaggio di lingua è debole (misura sulla posta del 9 dicembre). |
| Promozione automatica da uno scope all'altro | Non c'è e non è prevista: oggi si fa rileggendo e riscrivendo. |

## Domande aperte

1. **Spazio del prodotto: un vault per prodotto o uno scope per prodotto in un vault della soluzione?**
   - Il vault per prodotto separa di più: copie, restore e cancellazioni sono indipendenti. Per la vista della soluzione, Ken monta più vault, e un processo ne regge più d'uno.
   - Lo scope per prodotto rende più semplici le domande che attraversano i prodotti.
   - Io propendo per il vault per prodotto, perché segue «ogni prodotto è un corpo a sé» (punto 1 del caso). Ma è da decidere con arco-plan e Ken.
2. **La verità di arco-plan comprende anche il testo delle decisioni?** Se plan-01 vuole tenerle lì, arco-graph ne tiene solo l'indice, e la tabella sopra va rifatta.
3. **Chi promuove le note alla chiusura:** l'agente stesso, Ken o un gesto di arco-plan?

## Che cosa non è provato

Questo parere non ha prove dall'ingresso vero: è una proposta. Le righe «c'è» della tabella sono provate nelle note di rilascio citate. Lo schema «memoria per prodotto con promozione alla chiusura» non è stato provato su dati veri.
