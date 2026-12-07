# Arco Graph

Arco Graph è un database a grafo local-first con rami, revisioni e citazioni alle fonti. Conserva i documenti originali byte per byte e permette di cercarli, estrarre relazioni e interrogare il grafo secondo i permessi del lettore. Si può usare da Rust, da terminale o da un client MCP.

**Stato del progetto.** La versione locale è disponibile per prove. Il Gate 0 ha superato la verifica per il passaggio alle fasi successive del piano di sviluppo locale. Il [whitepaper](docs/whitepaper.md) descrive l’architettura, le misure e il perimetro attuale.

Il servizio registra ipotesi e tentativi scartati e li ritrova per nodo problema dopo un riavvio. Le query del grafo seguono anche le relazioni estratte dai documenti, finché almeno una fonte attiva è visibile al lettore. [Collaudo e benchmark di R05 e R04](docs/collaudo-r05-r04.md)

Su `dev` puoi porre una domanda in italiano e risalire dal passaggio pertinente al documento che attesta la decisione. Il modello locale seleziona i passaggi. Il grafo segue gli UID condivisi e permette di aprire l’originale citato per ogni arco. [Configurazione e chiamata di esempio](docs/uso-arco-graphd.md#dalla-domanda-alla-fonte-di-una-decisione) · [Misure del pilota](docs/risultati-percorso-conoscenza-r08.md)

Alla riapertura di un vault già interrogato, il servizio può riusare i vettori E5 dei testi visibili. Carica il modello locale e codifica la nuova domanda. Una modifica a un passaggio richiede di calcolare il vettore del nuovo testo. [Misure sui manuali e su AI Act/GDPR](docs/risultati-persistenza-embedding-r08.md)

Dato il nome di un argomento, `corpus_topic_context` mostra quali attività ha motivato, quali documenti hanno prodotto e quali soluzioni quei documenti propongono o verificano. Ogni passaggio rimanda alla fonte che lo dichiara. [Esempio sul rapporto della ricerca bilingue](docs/uso-arco-graphd.md#dallargomento-ai-documenti-e-alle-soluzioni)

Per creare archi da documenti di un nuovo ambito, puoi dichiarare le triple in tabella o fornire un estrattore esterno. Nel test cieco il servizio ha letto tutte le 11 relazioni in tabella e nessuna delle 31 annotate nella prosa. Ogni vault può attivare anche le regole del pilota per elettronica, software e banche. [Risultati e profili di estrazione](docs/risultati-estrazione-r03.md)

Su `dev`, importare due documenti Markdown basta per collegarli quando uno cita l’altro con un link relativo o un `[[wikilink]]`. Puoi caricare per primo il documento che cita. Quando arriva il destinatario, il rinvio diventa percorribile e conserva la riga della fonte. [Esempio di import e consultazione](docs/uso-arco-graphd.md#collegamenti-fra-documenti-markdown) · [Misura su 30 manuali](docs/risultati-rinvii-documentali-r09.md)

## Prima prova

Serve Rust **1.90**. Il file `rust-toolchain.toml` seleziona la versione del workspace. I comandi qui sotto usano una shell POSIX e creano un vault di prova temporaneo.

```sh
cargo build --locked --release -p arco-graphd

arco_demo="$(mktemp -d)"
cat > "$arco_demo/config.json" <<'JSON'
{
  "vaults": {
    "demo": {"path": "vault", "durability": "buffer", "create": true}
  },
  "sessions": {
    "autore": {"vaults": {"demo": {"write": true, "manage": true}}},
    "lettore": {"vaults": {"demo": {}}}
  }
}
JSON

cat > "$arco_demo/scheda.md" <<'MARKDOWN'
# Banco di prova

| Subject | Predicate | Object |
|---|---|---|
| component: ESP32 | comunica_via_spi | component: MFRC522 |
MARKDOWN

./target/release/arco-graphd cli "$arco_demo/config.json" autore \
  import demo 0 scheda "$arco_demo/scheda.md" public 0

./target/release/arco-graphd cli "$arco_demo/config.json" lettore \
  call corpus_search '{"vault":"demo","query":"MFRC522"}'

./target/release/arco-graphd cli "$arco_demo/config.json" lettore \
  call corpus_relations '{"vault":"demo","limit":10}'
```

La ricerca restituisce l’estratto con la riga di origine. La query del grafo restituisce l’arco `ESP32 → comunica_via_spi → MFRC522` e la citazione alla stessa riga. Per configurare MCP su stdio, JSON-RPC su HTTP locale o più vault, consulta la [guida operativa](docs/uso-arco-graphd.md).

## Più grafi e pacchetti

- **Grafi autonomi.** Lo stesso servizio può montare più vault. Ogni vault ha dati, revisioni e permessi propri.
- **Lavoro condiviso.** Più persone o agenti possono partire dalla stessa revisione in rami separati e integrare le modifiche con un merge a tre vie.
- **Vicini su più grafi.** Il pilota `graph_federated_neighbors` riunisce in una chiamata i vicini uscenti locali e quelli remoti confermati dai rispettivi vault. Si parte da un nodo identificato e da un predicato. Tra computer, i peer si collegano su una porta HTTPS configurabile. [Guida alla federazione](docs/uso-arco-graphd.md#vicini-federati)

`.arcopack` trasferisce lo snapshot autorizzato di un ramo, compresi i dati visibili ereditati dal padre. Per avere pacchetti tematici autonomi oggi puoi organizzare un vault per blocco. La selezione a richiesta per nodi, documenti, predicati o distanza nel grafo resta da implementare. [Modello e perimetro dell’esportazione](docs/whitepaper.md#portabilità-ed-esportazione-a-blocchi)

## Workspace Rust

| Crate | Responsabilità |
|---|---|
| `arco-core` | Vault Fjall, revisioni, fork e merge, ACL, query e indice persistente |
| `arco-proto` | Tipi condivisi, metadati del grafo e contesti di lettura |
| `arco-doc` | Segmentazione, tabelle di relazioni tipizzate, sync Markdown e pacchetti |
| `arco-extract-profiles` | Regole opzionali per i domini del pilota, selezionabili per vault |
| `arco-graphd` | CLI, servizio multi-vault, MCP su stdio e JSON-RPC su HTTP locale |
| `arco-bench` | Prove di recupero, benchmark del grafo e della compressione |

## Verifiche

```sh
cargo test --locked --workspace --release
cargo clippy --locked --workspace --all-targets -- -D warnings
```

- [Specifica tecnica e requisiti del Gate 0](docs/specifica_tecnica_arco_graph.md)
- [Risultati del Gate 0 e confronto delle prestazioni](docs/risultati-quattro-blocchi.md)
- [Merge, diff, cancellazione e decisione sul Gate 0](docs/risultati-revisioni-r01.md)
- [Fork e scarto sotto scrittura continua, compatibilità dei vault e misure del coordinatore](docs/risultati-coordinatore-scritture.md)
- [Batch con destinazioni sparse e costo delle letture inverse](docs/risultati-fanout-sparsi.md)
- [Misure dell’indice persistente](docs/risultati-indice-ricerca.md)
- [Qualità dell’estrazione su 19 documenti nuovi e compatibilità dei profili](docs/risultati-estrazione-r03.md)
- [Estrazione verificata su documenti reali](docs/risultati-estrazione-multi-ambito.md)
- [Board di sviluppo](docs/board-sviluppo.html)
- [Piano di federazione tra computer](docs/piano-federazione.md)
- [Analisi degli scostamenti, verifiche e piano di riallineamento](docs/analisi-scostamenti-e-riallineamento.md)

## Licenza

[Apache 2.0](LICENSE). Copyright 2026 Etzel Lava. Per contribuire: [CONTRIBUTING.md](CONTRIBUTING.md).
