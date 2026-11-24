# Arco Graph · Uso locale

`arco-graphd` espone lo stesso servizio dalla CLI, da MCP su stdio e da JSON-RPC su HTTP locale. I vault, le sessioni e gli scope si dichiarano in una configurazione JSON. I percorsi relativi sono riferiti alla directory della configurazione. Un nuovo vault richiede `create: true` e una sessione con permesso `manage`.

## Configurazione

```json
{
  "vaults": {
    "prova": {"path": "vault-prova", "durability": "buffer", "create": true}
  },
  "sessions": {
    "operatore": {
      "vaults": {
        "prova": {
          "write": true,
          "manage": true,
          "context": {"max_ring": "Public", "allowed_scopes": []}
        }
      }
    },
    "lettore": {"vaults": {"prova": {}}}
  }
}
```

Per HTTP, aggiungere alla sessione `token_hash` con il BLAKE3 del token. Il comando `hash-token` legge il token da stdin. Il client invia `Authorization: Bearer …` al listener di loopback. Il server applica i controlli su host, origine e sessione prima di accedere al vault. MCP usa messaggi JSON-RPC delimitati da newline su stdio. [Specifica dei trasporti MCP](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports)

```sh
cargo build --locked --release -p arco-graphd
arco-graphd cli config.json operatore call vault_mount '{"vault":"prova"}'
arco-graphd stdio config.json lettore
arco-graphd http config.json 127.0.0.1:8765
```

HTTP accetta JSON-RPC su `POST /rpc`. I metodi includono montaggio, stato e smontaggio, commit batch, attraversamento, pattern, originali, guardia e gestione dei rami. L’azione `prune` richiede il permesso di gestione e una finestra esplicita.

## Documenti e relazioni

```sh
arco-graphd cli config.json operatore import prova 0 scheda-a ./scheda.md public 0
arco-graphd cli config.json lettore call corpus_search '{"vault":"prova","query":"ESP32"}'
arco-graphd cli config.json lettore call corpus_similar '{"vault":"prova","query":"collegamento display"}'
arco-graphd cli config.json lettore call corpus_relations '{"vault":"prova","limit":20}'
```

`import` carica un file e `derive` rilegge un originale già presente nel vault. Lo stesso identificatore di documento crea una nuova versione quando il contenuto o le relazioni cambiano. Le citazioni usano riga Markdown, pagina PDF o foglio e riga. L’identità delle entità combina tipo, nome normalizzato e classificazione. `corpus_traverse` segue le relazioni estratte e restituisce tutte le fonti per arco.

Le regole coprono tabelle di relazioni dichiarate, schemi selezionati ESP32, campi PDF «Master Chip» e fogli pinout. Il testo estraibile dai documenti supportati entra nell’indice. In PDF, Markdown e TXT alcune formulazioni esplicite della prosa tecnica generano anche relazioni fra viste, comandi, proprietà e interfacce. [Verifica sul corpus OneDrive](./risultati-estrazione-prosa.md). Le regole riconoscono inoltre dichiarazioni su protocolli e trasporti, funzioni dei pin con modello identificato e codici dei record di testa e coda RiBa. Ogni risultato cita la pagina o riga originale. [Campione e misure in tre ambiti](./risultati-estrazione-multi-ambito.md). Quando il lettore PDF Rust fallisce, il programma può usare `pdftotext` da Poppler tramite stdin. La similarità confronta conteggi di termini quantizzati con hashing. I risultati dipendono dai documenti visibili allo snapshot della sessione.

Trigrammi, testo normalizzato e vettori vengono conservati in Fjall con la versione del documento. Import e sostituzioni pubblicano l’indice nello stesso commit. Il ritiro del nodo documento tramite `Vault::delete_node_on` lo esclude dalle viste successive. I fork e le revisioni precedenti conservano le proprie fonti, incluse le coordinate delle citazioni.

Per un vault creato con una versione precedente, eseguire una volta il comando locale con una sessione di gestione, mentre il vault è smontato dagli altri processi.

```sh
arco-graphd cli config.json operatore reindex-search prova
```

Il comando prepara tutte le versioni conservate, si può ripetere e non crea revisioni. Una versione storica ancora priva dell’indice rimane ricercabile tramite ricostruzione in memoria. [Misure e verifiche sul corpus locale](./risultati-indice-ricerca.md)

## Sincronizzazione e portabilità

```sh
arco-graphd cli config.json operatore sync prova 0 scheda-a ./scheda.md ./scheda.sync.json public 0
arco-graphd cli config.json operatore export prova 0 ./prova.arcopack organizzazione-prova
arco-graphd cli config.json operatore restore prova 0 ./prova.arcopack ./scope-map.json
```

`sync` opera una volta. Un intervallo in secondi abilita il controllo periodico. Due modifiche divergenti producono un conflitto. L’originale conserva BOM e CRLF. Lo stato è legato al vault, al ramo, all’identificatore e al percorso del documento.

Il pacchetto esporta uno snapshot autorizzato con originali verificati da hash, nodi, archi nativi, citazioni e proiezioni. Il ripristino usa nuovi UID locali in un ramo dedicato. Il metodo `scope_register` registra i nomi in un vault con permesso di gestione. La mappa degli scope usa un oggetto JSON `{"scopes":{}}`. Gli scope senza mapping ricevono un compartimento di quarantena. I mapping espliciti puntano a scope già registrati e autorizzati. Le citazioni sono rimappate alla copia locale della fonte. I riferimenti a originali esterni allo snapshot e i metadati nativi privi di un formato di ripristino causano il rifiuto dell’esportazione.
