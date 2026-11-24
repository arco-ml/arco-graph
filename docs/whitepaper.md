# Arco Graph

**Un grafo documentale locale con fonti verificabili, rami e revisioni**

Whitepaper della versione 0.1.0 · 24 novembre 2026

## Sintesi

Arco Graph affronta un problema pratico. Quando un assistente o un operatore ricava una relazione da un documento, chi legge deve poter sapere da dove proviene, a quale versione si riferisce e se la fonte è ancora accessibile. Quando una fonte cambia, il lettore deve poter ricostruire la risposta precedente. Arco Graph tiene insieme originali, relazioni, citazioni e revisioni in un vault locale interrogabile da applicazioni Rust, terminale e client MCP.

La versione attuale dimostra questo flusso su un corpus di prova proveniente da OneDrive. L’ultima elaborazione ha prodotto **74 relazioni e 101 citazioni su 56 documenti**. Le misure su scala sintetica e quelle sul corpus reale verificano aspetti diversi del sistema. [Risultati sul corpus](risultati-estrazione-multi-ambito.md) · [Prove del motore](risultati-quattro-blocchi.md)

## Modello dei dati

Un vault è una directory autonoma gestita dal motore di storage Fjall. I byte originali di un file sono identificati dal loro BLAKE3 e possono essere deduplicati. La compressione LZ4 opera sui blocchi di storage. Il recupero verifica l’integrità dell’originale e ne conserva anche BOM, terminatori di riga e formattazione. L’involucro del nodo contiene invece i metadati contestuali, fra cui tipo, classificazione e scope. Una vista testuale separata serve alla ricerca.

Il grafo espone archi nativi e relazioni proiettate dai documenti. Un arco nativo descrive un collegamento scritto nel grafo. Una relazione proiettata raggruppa asserzioni con lo stesso soggetto, predicato e oggetto nella vista autorizzata. Ogni asserzione rinvia a una versione della fonte e a una posizione precisa, come una pagina PDF, una riga di testo o una riga di foglio di calcolo. Più fonti possono sostenere lo stesso arco. Se una fonte viene aggiornata o ritirata, le altre continuano a sostenerlo. [Modello e contratto di archiviazione](specifica_tecnica_arco_graph.md#3-modello-dati-originali-lossless-e-layout-fisico-su-disco) · [Guida operativa](uso-arco-graphd.md#documenti-e-relazioni)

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

Il contesto di lettura combina anello massimo e scope autorizzati. Il motore usa questo contesto per l’accesso a rami, nodi, relazioni, risultati della ricerca e originali. Il lettore recupera un blob tramite un nodo visibile. La manutenzione a finestra è esplicita e preserva, fra le altre, le revisioni protette da pin, basi dei fork e citazioni. Le prove includono concorrenza, riapertura, crash recovery e casi di non-interferenza per lettori con permessi ristretti. [Contratto di concorrenza e ACL](specifica_tecnica_arco_graph.md#4-contratto-formale-di-concorrenza-storico-merge-e-non-interferenza) · [Risultati di correttezza](risultati-gate-0.md)

## Estrarre, cercare e interrogare

L’importazione deriva segmenti di testo e coordinate dalla fonte. Le regole estraggono relazioni da tabelle, pinout e formulazioni esplicite della prosa tecnica. Nel corpus di prova, per esempio, la guida MAUI sostiene l’arco `LoginView → collega_comando → LoginViewModel.RegisterCommand` a pagina 24 del PDF. Le estensioni successive hanno riconosciuto protocolli di trasporto, funzioni dei pin e codici di apertura e chiusura RiBa.

La ricerca lessicale usa trigrammi persistenti per versione del documento. La similarità lessicale confronta vettori quantizzati di conteggi di termini. La richiesta seleziona ramo e revisione. La sessione fornisce il contesto di lettura. Attraversamento del grafo, filtri e recupero dell’originale sono disponibili nelle stesse interfacce operative. `MotifHash` esplora analogie strutturali basate su predicati canonici e testimoni visibili. La sua utilità è ancora sperimentale. [Indice persistente](risultati-indice-ricerca.md) · [Prova di estrazione dalla prosa](risultati-estrazione-prosa.md) · [Valutazione di MotifHash](risultati-quattro-blocchi.md#ritenzione-test-motivi-e-portabilità)

## Evidenze

### Motore del grafo

Su **1 milione di nodi e 5 milioni di archi sintetici**, con modalità `Buffer`, otto lettori e due scrittori, due repliche hanno misurato i p95 seguenti. Le soglie appartengono a quel profilo di prova.

| Operazione | p95 osservato | Soglia |
|---|---:|---:|
| Commit di 10.000 archi | 21,259–21,519 ms | < 25 ms |
| Attraversamento a quattro salti | 0,601–0,818 ms | < 2 ms |
| Intersezione di tre predicati | 0,328–0,357 ms | < 1,5 ms |

Nel profilo sintetico la memoria residente a riposo era circa 77 MiB. La suite release successiva all’estensione documentale ha superato 41 test. Il Gate 0 resta in revisione per la decisione di rilascio. [Metodologia e misure del motore](risultati-quattro-blocchi.md#gate-0) · [Verifica dell’ultima estensione](risultati-estrazione-multi-ambito.md#controlli-di-accesso-fork-e-storico) · [Board](board-sviluppo.html)

### Corpus reale

Nel ramo di prova, l’elaborazione di 56 documenti ha portato il grafo da **45 a 74 relazioni** e da **52 a 101 citazioni**. Il campione comprendeva 12 documenti fra software, elettronica e banche. Sui quattro riservati alla verifica sono state ritrovate **11 relazioni attese su 11** con una citazione corrispondente, per i quattro predicati annotati. Il campione è ristretto e lo stesso operatore ha svolto annotazione e sviluppo. La copertura complessiva sul corpus resta da misurare. [Campione annotato](campione-estrazione-multi-ambito.json) · [Risultati e inventario delle relazioni](risultati-estrazione-multi-ambito.md)

Per la ricerca su `ESP32`, un confronto alternato su 30 riavvii per versione ha portato il p95 della prima query da **576,19 a 63,88 ms**. L’indice ha aggiunto circa **10,44 MiB** al vault e ha aumentato il costo di importazione di un documento sintetico da 120 KiB. In una verifica successiva su `servizio`, la prima query ha avuto un p95 di **207 ms** su 20 riavvii. Le soglie sulla ricerca richiedono quindi ulteriori verifiche su query e condizioni diverse. [Misure della ricerca e delle scritture](risultati-indice-ricerca.md)

## Perimetro attuale e prossime verifiche

- L’estrazione copre regole documentate sui formati supportati. OCR per scansioni e copertura più ampia della prosa restano da sviluppare.
- La similarità attuale è lessicale. La ricerca semantica multilingue, con citazioni originali e visibilità per revisione, resta in roadmap.
- `.arcopack` trasferisce uno snapshot autorizzato con originali, nodi, archi e citazioni. Il trasferimento dell’intero storico dei rami e delle revisioni resta da implementare.
- La prima versione è verificata per uso locale. Le prove in condizioni diverse e la revisione del Gate 0 determinano il passaggio al rilascio operativo.

[README e prova rapida](../README.md) · [Guida operativa](uso-arco-graphd.md) · [Board di sviluppo](board-sviluppo.html)
