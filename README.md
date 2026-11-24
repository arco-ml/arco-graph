# Arco Graph

Arco Graph è un database a grafo local-first con rami, revisioni e citazioni alle fonti. Conserva i documenti originali byte per byte e permette di cercarli, estrarre relazioni e interrogare il grafo secondo i permessi del lettore. Si può usare da Rust, da terminale o da un client MCP.

**Stato del progetto.** La versione locale è disponibile per prove. Il Gate 0 è in revisione per la decisione di rilascio. Il [whitepaper](docs/whitepaper.md) descrive l’architettura, le misure e il perimetro attuale.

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
- **Lettura corale.** Ogni chiamata seleziona un vault. Per cercare in più grafi, il client interroga i vault autorizzati e aggrega le risposte. La query federata in una sola chiamata resta da implementare.

`.arcopack` trasferisce lo snapshot autorizzato di un ramo, compresi i dati visibili ereditati dal padre. Per avere pacchetti tematici autonomi oggi puoi organizzare un vault per blocco. La selezione a richiesta per nodi, documenti, predicati o distanza nel grafo resta da implementare. [Modello e perimetro dell’esportazione](docs/whitepaper.md#portabilità-ed-esportazione-a-blocchi)

## Workspace Rust

| Crate | Responsabilità |
|---|---|
| `arco-core` | Vault Fjall, revisioni, fork e merge, ACL, query e indice persistente |
| `arco-proto` | Tipi condivisi, metadati del grafo e contesti di lettura |
| `arco-doc` | Estrazione dei documenti, proiezione delle relazioni, sync Markdown e pacchetti |
| `arco-graphd` | CLI, servizio multi-vault, MCP su stdio e JSON-RPC su HTTP locale |
| `arco-bench` | Prove di recupero, benchmark del grafo e della compressione |

## Verifiche

```sh
cargo test --locked --workspace --release
cargo clippy --locked --workspace --all-targets -- -D warnings
```

- [Specifica tecnica e requisiti del Gate 0](docs/specifica_tecnica_arco_graph.md)
- [Risultati del Gate 0 e confronto delle prestazioni](docs/risultati-quattro-blocchi.md)
- [Misure dell’indice persistente](docs/risultati-indice-ricerca.md)
- [Estrazione verificata su documenti reali](docs/risultati-estrazione-multi-ambito.md)
- [Board di sviluppo](docs/board-sviluppo.html)
