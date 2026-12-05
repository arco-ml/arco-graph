# Arco Graph

**Un grafo documentale locale con fonti verificabili, rami e revisioni**

Whitepaper della versione 0.1.0 · aggiornato il 2 dicembre 2026

## Sintesi

Arco Graph affronta un problema pratico. Quando un assistente o un operatore ricava una relazione da un documento, chi legge deve poter sapere da dove proviene, a quale versione si riferisce e se la fonte è ancora accessibile. Quando una fonte cambia, il lettore deve poter ricostruire la risposta precedente. Arco Graph tiene insieme originali, relazioni, citazioni e revisioni in un vault locale interrogabile da applicazioni Rust, terminale e client MCP.

La versione attuale dimostra questo flusso su un corpus di prova proveniente da OneDrive. L’ultima elaborazione ha prodotto **74 relazioni e 101 citazioni su 56 documenti**. Le misure su scala sintetica e quelle sul corpus reale verificano aspetti diversi del sistema. [Risultati sul corpus](risultati-estrazione-multi-ambito.md) · [Prove del motore](risultati-quattro-blocchi.md)

## Modello dei dati

Un vault è una directory autonoma gestita dal motore di storage Fjall. I byte originali di un file sono identificati dal loro BLAKE3 e possono essere deduplicati. La compressione LZ4 opera sui blocchi di storage. Il recupero verifica l’integrità dell’originale e ne conserva anche BOM, terminatori di riga e formattazione. L’involucro del nodo contiene invece i metadati contestuali, fra cui tipo, classificazione e scope. Una vista testuale separata serve alla ricerca.

Il grafo espone archi nativi e relazioni proiettate dai documenti. Un arco nativo descrive un collegamento scritto nel grafo. Una relazione proiettata raggruppa asserzioni con lo stesso soggetto, predicato e oggetto nella vista autorizzata. Ogni asserzione rinvia a una versione della fonte e a una posizione precisa, come una pagina PDF, una riga di testo o una riga di foglio di calcolo. Più fonti possono sostenere lo stesso arco. Se una fonte viene aggiornata o ritirata, le altre continuano a sostenerlo. [Modello e contratto di archiviazione](specifica_tecnica_arco_graph.md#3-modello-dati-originali-lossless-e-layout-fisico-su-disco) · [Guida operativa](uso-arco-graphd.md#documenti-e-relazioni)

Le interrogazioni native attraversano entrambi i tipi di arco nello stesso snapshot. Un indice persistente collega ogni tripla alle versioni dei documenti che la sostengono. La query verifica la fonte attiva, la visibilità degli estremi e i permessi sulla fonte. Le versioni storiche dei vault precedenti ricevono l’indice alla prima apertura con il nuovo motore.

```mermaid
flowchart LR
    A[Documento] --> B[Originale identificato da hash]
    A --> C[Testo e posizioni]
    C --> D[Indice full-text per versione]
    C --> E[Asserzioni con citazioni]
    E --> F[Relazioni del corpus]
    G[Ramo, revisione e contesto ACL] --> H[Vista autorizzata]
    B --> H
    D --> H
    F --> H
```

## Storico, concorrenza e permessi

Un fork registra la revisione del padre da cui eredita i dati. Le scritture successive sul padre lasciano intatta quella base. Le posting list versionate e i checkpoint riducono il lavoro necessario per ricostruire una vista storica. Il merge confronta base comune, padre e figlio, valida i vincoli del ramo di destinazione e rileva conflitti strutturali. Le scritture sono serializzate per vault e la revisione pubblica dati, contatori e indici coinvolti in un unico batch atomico. Le letture lavorano su uno snapshot.

Il commit registra anche le identità native modificate nel ramo. Merge e diff consultano questo registro nell’intervallo fra le viste e rileggono i valori alle revisioni interessate. Per cancellare un nodo il motore consulta le liste entranti e uscenti dei predicati. La potatura elimina le voci del registro fino alla nuova soglia di ritenzione. Per confronti che risalgono a prima dell’aggiornamento del vault o attraversano quella soglia, il motore può scorrere le chiavi storiche dei rami interessati e recuperare le nascite dei gruppi compatti. [Implementazione del registro](../crates/arco-core/src/change_log.rs)

Un agente può registrare un nodo come ipotesi, indicarne l’orizzonte e collegare il ramo di un tentativo al problema. La guardia restituisce le premesse già esplorate e, dopo lo scarto, il motivo dichiarato. Una lettura storica prima dello scarto conserva il tentativo ancora attivo. Un aggiornamento esplicito dello stato di un nodo conserva il suo UID e i byte originali.

Il contesto di lettura combina anello massimo e scope autorizzati. Il motore usa questo contesto per l’accesso a rami, nodi, relazioni, risultati della ricerca e originali. Il lettore recupera un blob tramite un nodo visibile. La manutenzione a finestra è esplicita e preserva, fra le altre, le revisioni protette da pin, basi dei fork e citazioni. Le prove includono concorrenza, riapertura, crash recovery e casi di non-interferenza per lettori con permessi ristretti. [Contratto di concorrenza e ACL](specifica_tecnica_arco_graph.md#4-contratto-formale-di-concorrenza-storico-merge-e-non-interferenza) · [Risultati di correttezza](risultati-gate-0.md)

## Grafi autonomi e lavoro condiviso

Un'istanza di `arco-graphd` può montare più vault, per esempio `elettronica`, `software` e `banche`. Ogni vault ha uno spazio di identificativi, uno storico e permessi di sessione propri. Un ramo rappresenta invece una linea di lavoro dentro lo stesso vault. Più persone o agenti possono partire da una base comune, lavorare in rami distinti e integrare modifiche compatibili con il merge del vault.

Le query del servizio ricevono il nome del vault di partenza. Il pilota `graph_federated_neighbors` combina in una sola chiamata i vicini uscenti locali e quelli raggiungibili attraverso un collegamento esplicito tra vault. Il proprietario controlla l’accesso al nodo sorgente e al collegamento. Il servizio remoto conferma la visibilità della destinazione secondo le proprie ACL. Ogni risultato identifica autorità, vault, ramo e revisione, con la citazione quando disponibile. I peer possono collegarsi su una porta HTTPS configurata nel servizio Arco Graph. La prova Windows–Linux e l’attraversamento a più salti sono tracciati nella board. [Guida ai vicini federati](uso-arco-graphd.md#vicini-federati) · [Piano e criteri di verifica](piano-federazione.md)

## Portabilità ed esportazione a blocchi

La CLI esporta come `.arcopack` la vista corrente autorizzata di un ramo. L’API Rust permette anche di scegliere una revisione interrogabile. Lo snapshot include i dati visibili ereditati dagli antenati, i nodi, gli archi, gli originali e le citazioni. Il ripristino crea un ramo dedicato e rimappa gli identificativi locali. Gli scope privi di mapping sono isolati in quarantena. Se una citazione di un arco nativo richiede un originale fuori dallo snapshot esportabile, l’esportazione viene rifiutata.

Per distribuire moduli tematici già organizzati, si può esportare un vault per blocco. Per ritagliare a richiesta un sottografo esistente, per esempio ESP32, i componenti a un salto e le fonti relative, manca un selettore di esportazione per nodi, documenti, predicati o distanza. Tale selettore deve preservare gli estremi degli archi e le fonti necessarie nel perimetro autorizzato. Il trasferimento di rami e revisioni completi rimane un’estensione dello snapshot attuale. [Guida a esportazione e ripristino](uso-arco-graphd.md#sincronizzazione-e-portabilità)

## Estrarre, cercare e interrogare

L’importazione deriva segmenti di testo e coordinate dalla fonte. Le regole estraggono relazioni da tabelle, pinout e formulazioni esplicite della prosa tecnica. Nel corpus di prova, per esempio, la guida MAUI sostiene l’arco `LoginView → collega_comando → LoginViewModel.RegisterCommand` a pagina 24 del PDF. Le estensioni successive hanno riconosciuto protocolli di trasporto, funzioni dei pin e codici di apertura e chiusura RiBa.

La ricerca lessicale usa trigrammi persistenti per versione del documento. La similarità lessicale confronta vettori quantizzati di conteggi di termini. La richiesta seleziona ramo e revisione. La sessione fornisce il contesto di lettura. Attraversamento del grafo, filtri e recupero dell’originale sono disponibili nelle stesse interfacce operative. `MotifHash` esplora analogie strutturali basate su predicati canonici e testimoni visibili. La sua utilità è ancora sperimentale. [Indice persistente](risultati-indice-ricerca.md) · [Prova di estrazione dalla prosa](risultati-estrazione-prosa.md) · [Valutazione di MotifHash](risultati-quattro-blocchi.md#ritenzione-test-motivi-e-portabilità)

## Evidenze

Su `dev` la ricerca semantica opzionale usa E5 locale per ordinare i passaggi visibili. Il grafo ricostruisce i percorsi documentati nella revisione richiesta. Fjall conserva per vault i vettori di passaggio, indicizzati per impronta del modello e del testo, mentre ciascuna occorrenza mantiene permessi, revisione e citazione propri. Dopo un riavvio il servizio può ricostruire la matrice della vista dai vettori già verificati. [Dal passaggio alla decisione](risultati-percorso-conoscenza-r08.md) · [Collaudo del riavvio](risultati-persistenza-embedding-r08.md)

Il [collaudo di R05 e R04](collaudo-r05-r04.md) misura la rilettura di un tentativo dopo riavvio e la ricerca di relazioni documentali su 100, 1.000 e 5.000 documenti sintetici. Include i costi della scrittura e la memoria dei processi di import e consultazione.

### Motore del grafo

Su **1 milione di nodi e 5 milioni di archi sintetici**, con modalità `Buffer`, otto lettori e due scrittori, le due repliche di novembre hanno misurato i p95 seguenti. Le misure del candidato R05/R04 del 2 dicembre sono riportate nel [controllo a scala piena](collaudo-r05-r04.md#controllo-del-motore-a-scala-piena), incluso uno scarto di ramo oltre soglia in una delle due repliche.

| Operazione | p95 osservato | Soglia |
|---|---:|---:|
| Commit di 10.000 archi | 21,259–21,519 ms | < 25 ms |
| Attraversamento a quattro salti | 0,601–0,818 ms | < 2 ms |
| Intersezione di tre predicati | 0,328–0,357 ms | < 1,5 ms |

Nel profilo sintetico la memoria residente a riposo era circa 77 MiB. La suite release successiva all’estensione documentale ha superato 41 test. Il Gate 0 ha superato la revisione del 3 dicembre 2026 per lo sviluppo locale. [Misure e decisione](risultati-revisioni-r01.md) [Metodologia e misure del motore](risultati-quattro-blocchi.md#gate-0) · [Verifica dell’ultima estensione](risultati-estrazione-multi-ambito.md#controlli-di-accesso-fork-e-storico) · [Board](board-sviluppo.html)

Con lo scrittore continuo di batch da 10.000 archi verso UID consecutivi, due prove da 256 cicli sul coordinatore FIFO hanno misurato un p95 del fork di **0,527 e 0,656 ms** e dello scarto di **0,534 e 0,764 ms**. Il motore conserva un primo gruppo omogeneo come intervallo versionato e indicizza le destinazioni per pagina. Nel profilo originario il p95 del batch è sceso da 23,573 ms a 1,653 e 1,153 ms. In quel candidato i batch con UID sparsi usavano ancora la rappresentazione puntuale. [Misure, compatibilità dei vault e prove di recupero](risultati-coordinatore-scritture.md)

Per gruppi iniziali con destinazioni sparse, il motore indicizza l’insieme esatto dei destinatari. Nelle due prove con 10.000 archi per sorgente distribuiti su 977 pagine del vault, il p95 del fork è stato 0,372 e 0,606 ms, quello dello scarto 0,433 e 0,338 ms. Il costo della ricerca inversa dipende da quanti insiemi distinti insistono sulla stessa regione. [Collaudo B06 e costi delle letture](risultati-fanout-sparsi.md)

### Corpus reale

Nel ramo di prova, l’elaborazione di 56 documenti ha portato il grafo da **45 a 74 relazioni** e da **52 a 101 citazioni**. Il campione comprendeva 12 documenti fra software, elettronica e banche. Sui quattro riservati alla verifica sono state ritrovate **11 relazioni attese su 11** con una citazione corrispondente, per i quattro predicati annotati. Il campione è ristretto e lo stesso operatore ha svolto annotazione e sviluppo. La copertura complessiva sul corpus resta da misurare. [Campione annotato](campione-estrazione-multi-ambito.json) · [Risultati e inventario delle relazioni](risultati-estrazione-multi-ambito.md)

Per la ricerca su `ESP32`, un confronto alternato su 30 riavvii per versione ha portato il p95 della prima query da **576,19 a 63,88 ms**. L’indice ha aggiunto circa **10,44 MiB** al vault e ha aumentato il costo di importazione di un documento sintetico da 120 KiB. In una verifica successiva su `servizio`, la prima query ha avuto un p95 di **207 ms** su 20 riavvii. Le soglie sulla ricerca richiedono quindi ulteriori verifiche su query e condizioni diverse. [Misure della ricerca e delle scritture](risultati-indice-ricerca.md)

### Estrazione su domini nuovi

Una prova cieca su 19 brevi documenti, con 42 relazioni annotate prima dell’esecuzione, ha distinto la lettura di tabelle dall’interpretazione della prosa. L’estrattore ha ricostruito e citato tutte le 11 relazioni nelle quattro tabelle tipizzate. Nei 15 testi in prosa ha lasciato inespressi tutti i 31 fatti annotati. Il precedente 11/11 nei tre ambiti del pilota descrive quindi la copertura di quelle regole specifiche. Le regole sono ora un profilo opzionale selezionabile per vault. [Corpus, metodo di valutazione e risultati R03](risultati-estrazione-r03.md)

## Perimetro attuale e prossime verifiche

- L’estrazione copre regole documentate sui formati supportati. OCR per scansioni e copertura più ampia della prosa restano da sviluppare.
- Su `dev`, un encoder locale opzionale cerca passaggi multilingui. Il grafo collega ciascun passaggio alle asserzioni documentate e conserva le citazioni delle singole relazioni. La misura su corpus operativo e la scalabilità dell’indice restano aperte. [Percorsi con fonti](risultati-percorso-conoscenza-r08.md)
- La prima versione è verificata per uso locale. Il Gate 0 ha superato le verifiche di correttezza e prestazioni del motore locale. La prova della federazione su due computer resta nel piano.

[README e prova rapida](../README.md) · [Guida operativa](uso-arco-graphd.md) · [Board di sviluppo](board-sviluppo.html)
