# E2 · Markdown reimportabile (K4, ramo conoscenza)

Gli stessi comandi E1 accettano `VAULT REPO --formato testo`; `--formato arco` seleziona
E1, che resta il predefinito. Il permesso richiesto è `manage`.

```sh
arco-graphd cli config.json operatore export-conoscenza memoria repo --formato testo
arco-graphd cli config.json operatore import-conoscenza vuoto repo --formato testo
```

E2 sta in `conoscenza/testo/<tipo>/<nome>.md`, con `indice.json` (versione
`arco-conoscenza-testo/1`, chiavi/file/sequenze; niente hash che impedisca di modificare i file).
La codifica dei nomi è la stessa, reversibile, di E1; cambia solo l'estensione.

## Intestazione e corpo

Intestazione YAML nel sottoinsieme JSON: un campo per riga, valore JSON, delimitatori
`---`. L'export usa LF; l'import accetta anche CRLF nell'intestazione. Non è un lettore
YAML generale. Chiave/tipo/stato/anello/scope e tutti i metadati rappresentati in E1
restano nell'intestazione. `origine` riflette `campi.valori.origine` dei documenti, oppure
è `null`: non inventa una provenienza e non promuove lo stato ad Approved. Il contratto
della provenienza obbligatoria arriverà con K9. Modificare `origine` aggiorna quel campo
del documento; sui nodi nativi senza campi resta `null`.

`relazioni` è un elenco JSON di oggetti, con
`"collegamento":"dipende_da:: [[arco-graph:nota/esempio]]"` e stato/confidenza/costo/
attributi/citazione. `%`, parentesi quadre e CR/LF dentro le componenti sono codificati
`%XX`, reversibilmente; anche `:` nel predicato (non nella chiave). Si modifica il
collegamento per cambiare predicato o destinazione.

Il corpo è l'originale: nessun LF aggiunto e nessuna interpretazione delle proprietà
citate nel testo. Gli originali binari o non NFC già rappresentati da E1 in base64
restano `testo_base64` nell'intestazione, con corpo vuoto. Segmenti e riferimenti sono
metadati distinti: modificare l'originale non li ricalcola automaticamente.

## Importazione e limiti

E2 conserva più del minimo K4: anche campi, citazioni e sequenze già presenti in E1.
Il giro E2→vault vuoto→E2 conserva i byte esportati; la proiezione E1 conserva i byte
dell'E1 iniziale nei casi senza archi esterni saltati. Restano i limiti K3c sugli archi
esterni, gli scope, lo staging e il vault vuoto. E1 resta il riferimento completo.

E1 ed E2 diversi nello stesso repository danno `E1/E2 conflict` importando E2, prima
delle scritture. Una cartella E2 separata può contenere l'edizione da importare. Il
confronto a tre vie su vault non vuoto è K5, non una sovrascrittura implicita di K4.
File non indicizzati, duplicati e chiavi incongruenti sono rifiutati.

Non è stata provata un'apertura dentro Obsidian o Logseq: è adottata la sintassi di
riferimento, non un plugin per quei programmi. Filtro segreti/percorsi è ancora K6.
Non ci sono nuove dipendenze, formati del vault o modifiche al catalogo MCP: la nuova
opzione riguarda la CLI locale; gli strumenti di conoscenza per gli agenti sono K9.

La raccolta della vista e lo staging sono comuni con E1, senza file E1 intermedi sul
disco. L'export prepara tutti i byte in memoria prima di pubblicare la cartella intera.
La pubblicazione ora ripristina la vecchia cartella se il rename finale fallisce;
questo vale anche per E1. Memoria/picco e velocità su vault grandi non misurati.
L'import E1 ora valida la cartella prima di controllare che il vault sia vuoto:
cambia soltanto quale errore viene mostrato per primo quando sono sbagliati entrambi.

Il primo blocco del [confronto K5](conoscenza-confronto.md) aggiunge `--prova` e la base
nel vault operativo. K5 nel suo insieme non è ancora consegnato.
