# Arco Graph · Quattro blocchi di sviluppo

La board registra le funzioni implementate e conserva la revisione del Gate 0 come decisione di rilascio. Le prove sul corpus sono state eseguite nel vault locale già autorizzato. I benchmark a scala piena, il pruning e i round-trip di portabilità usano vault temporanei.

## Gate 0

Il benchmark conserva seed `0xa4c00001`, 1.000.000 di nodi, 5.000.000 di archi, Buffer, 8 lettori e 2 scrittori. La baseline è la build immediatamente successiva alla prova RFID. Il primo attraversamento dopo riapertura resta registrato separatamente.

I batch condividono la bitmap inversa per fan-out ordinato e riusano conteggi esatti delle patch per intervalli immutati. Le scritture sovrapposte, il merge e il pruning invalidano i conteggi interessati. I batch grandi ricevono un turno FIFO con una breve finestra per le operazioni leggere.

Il flush pubblica tabelle forward derivate raggruppate per pagina e riepiloghi per predicato. Un indice entra in uso solo quando corrisponde alla revisione effettiva del predicato. Per i vault nuovi, l’apertura porta in memoria fino a 48 MiB di pagine della radice. Le letture da revisioni e vault con indici assenti o disallineati usano il percorso storico esatto.

**Le due repliche finali rispettano tutte le soglie del Gate 0.**

| Operazione | p95 prima | p50 dopo | p95 dopo | p99 dopo | Soglia p95 |
|---|---:|---:|---:|---:|---:|
| Batch da 10.000 archi | 108.660 ms | 20.228–20.749 ms | 21.259–21.519 ms | 21.259–21.519 ms | < 25 ms |
| Attraversamento a quattro salti | 14.304 ms | 0.083–0.089 ms | 0.601–0.818 ms | 0.841–0.914 ms | < 2 ms |
| Intersezione di tre predicati | 8.059 ms | 0.237–0.246 ms | 0.328–0.357 ms | 0.328–0.357 ms | < 1.5 ms |
| Fork | 0.041 ms | 0.010 ms | 0.019–0.023 ms | 0.019–0.023 ms | < 1 ms |
| Discard | 0.023 ms | 0.008–0.009 ms | 0.014–0.017 ms | 0.014–0.017 ms | < 1 ms |
| Lettura originale | 0.670 ms | 0.395–0.424 ms | 1.686–1.868 ms | 2.124–2.265 ms | — |
| Scrittura originale | 27.177 ms | 0.042–0.043 ms | 0.565–0.690 ms | 0.565–0.690 ms | — |

Il primo attraversamento dopo la riapertura è passato da 9.029 ms a 1.965–2.409 ms. La RSS a riposo è passata da 17.9 MiB a 76.7–76.8 MiB, entro il limite di 150 MB. Nel carico misto i picchi osservati sono 697–742 MiB, con tre campioni RSS per replica.

Il caricamento e il flush hanno richiesto 76.2 s nella baseline e 99.2 s e 69.9 s nelle repliche. Per una parte del primo caricamento era in corso anche la suite di test. Il flush include la costruzione delle tabelle di lettura. Le soglie di latenza si valutano sul carico successivo alla riapertura.

Ogni replica include 16 batch, 96 attraversamenti e 8 intersezioni. Con 8 o 16 osservazioni il p95 coincide con il massimo della serie. Le repliche sono state eseguite con lo stesso binario release e vault temporanei distinti.

Superati **31 test release**, Clippy con warning trattati come errori e il controllo sintattico della board.

## Estrazione e modifica delle fonti

Nel ramo **3** del corpus sono stati elaborati **56 documenti** tra 29 PDF, 21 TXT, 5 Markdown e 1 foglio di calcolo. Le regole hanno prodotto **39 relazioni distinte e 46 citazioni**. Tre PDF inizialmente respinti dal lettore Rust sono stati recuperati con Poppler. Gli originali erano già nel vault e restano verificabili per contenuto.

L’ESP32 DevKit ha la stessa identità in più guide. Il collegamento al display OLED SH1106 via I²C ha quattro fonti, quello al MFRC522 via SPI ne ha due. Nel ramo di audit **4** una versione di prova ha ritirato una fonte OLED. Le fonti correnti sono passate da quattro a tre, gli UID degli endpoint sono rimasti uguali e la revisione storica conserva tutte e quattro le fonti. Il ramo 3 restituisce il risultato originale.

Le regole coprono schemi espliciti. Per altri documenti leggibili, l’indice conserva testo e posizione della fonte. Il riconoscimento di relazioni in prosa e l’OCR sono estensioni successive.

## Ricerca e strumenti operativi

`arco-graphd` espone CLI, MCP su stdio e JSON-RPC HTTP su loopback. I test eseguono montaggio, lettura, scrittura e attraversamento su due vault con UID sovrapposti. Il contesto ACL è determinato dalla sessione configurata. Le richieste HTTP senza token o con origine estranea ricevono un rifiuto.

Sul corpus reale, 30 invocazioni MCP della ricerca `ESP32` hanno restituito gli stessi risultati. La prima richiesta, che costruisce l’indice, ha richiesto **403,47 ms**. Le 29 richieste successive hanno registrato **0,145 ms di mediana** e **0,192 ms al p95**. La similarità usa conteggi lessicali quantizzati. La build della prova teneva l’indice in memoria per snapshot autorizzato. [Confronto successivo con l’indice persistente](risultati-indice-ricerca.md).

## Ritenzione, test, motivi e portabilità

- La manutenzione `Windowed` rimuove le versioni obsolete e pubblica la soglia nella stessa transazione. Sono protetti i pin, le basi dei fork, le viste citate e le ricevute. La politica tiene i blob condivisi. Nei vault storici senza orari completi la finestra temporale conserva le revisioni di età ignota.
- `proptest` confronta la sequenza di scritture, rimozioni, fork e merge con un modello di riferimento. Sono configurati 24 casi per storico e attraversamento e 12 casi per merge disgiunti e ACL.
- La verifica sperimentale `MotifHash` parte da tre esempi documentati e li rappresenta con gli stessi ruoli canonici. La rilevazione RFID è nella guida MFRC522, righe 211–227. Il controllo SIA è in `Errori_frequenti_RiBa_CBI.pdf`, pagina 1. La validazione MAUI è in `Enterprise-Application-Patterns-Using-.NET-MAUI`, pagina PDF 47. La prova ha dato tre veri positivi, tre veri negativi e un falso positivo su un gemello strutturale deliberato. L’analogia dipende dalla scelta dei ruoli e resta una proposta da verificare.
- La sincronizzazione Markdown preserva BOM e CRLF e segnala modifiche divergenti. `.arcopack` verifica gli originali, rimappa nodi e archi di uno snapshot e isola gli scope non riconosciuti. Le citazioni sono rimappate alle copie locali. I casi con fonti esterne allo snapshot o metadati nativi non ripristinabili vengono rifiutati.

[Guida operativa](uso-arco-graphd.md) · [Board](board-sviluppo.html)
