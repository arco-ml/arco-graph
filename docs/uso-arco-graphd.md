# Arco Graph · Uso locale

Per usare arco-graph come memoria di un prodotto, parti da Usarlo come memoria (documento interno).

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

In ciascuna voce di `vaults`, il campo opzionale `forward_cache_bytes` limita i byte delle pagine dell’indice in avanti conservate in memoria. Il valore predefinito è 67.108.864 byte (64 MiB), fino a 48 MiB caricati all’apertura e 16 MiB per le letture successive. Il valore `0` disabilita entrambe le cache di pagine. La configurazione si applica al montaggio del vault. La memoria del processo comprende anche gli indici della cache, le altre strutture del motore e Fjall. Con Rust si può impostare lo stesso limite tramite `VaultOptions::forward_cache_bytes` e `Vault::open_with_options`.

**La cache dei blocchi di un vault: `cache_mb`** (dopo la v0.10.0, G10; sul ramo `claude/plan-in-graph`, non ancora rilasciato). È la cache in cui fjall, il motore sotto il vault, tiene i blocchi delle tabelle già letti.
- **Valori.** Si imposta in MiB in ciascuna voce di `vaults`, da 1 a 65.536. Il predefinito è 64 (scelta di coord-01, nel seguito di G10). Prima di G10 era fissa a 32 MiB. `vault_status` di un vault montato dice in `cache_bytes` la cache con cui è stato aperto.
- **Memoria.** È un tetto: la memoria si occupa solo con i blocchi letti davvero. Un vault piccolo, come quello della memoria degli agenti, resta piccolo anche con il predefinito.
- **Più vault grandi.** Ogni vault ha la sua cache, perché fjall non la divide fra vault. Un servizio con N vault grandi può arrivare a N × 64 MiB col predefinito, o a N × `cache_mb`. Per abbassarla o alzarla basta scriverlo nella voce del vault, per esempio `"cache_mb": 32`; vale dal riavvio di arco-graphd.
- **Perché serve.** fjall divide la cache in parti, quattro per ogni thread della macchina, e un blocco più grande di una parte non ci resta mai. Con 32 MiB e 24 thread, una parte tiene circa 340 KB. Così, su un vault da qualche centinaio di MB riaperto, ogni lettura a punto ricaricava dal disco l'indice e il filtro interi della tabella, alcuni MB.
- **Vault nuovi.** I keyspace creati da questa versione hanno indice e filtro divisi in blocchi piccoli a ogni livello, che passano dalla cache come i dati. Bastano anche 32 MiB. fjall tiene la scelta fatta quando il keyspace nasce: un vault che esiste già non la prende finché non lo si ricostruisce con `cli rebuild` ([sotto](#ricostruire-un-vault-cli-rebuild-g13)). Export e restore non servono a questo, perché cambiano chiavi, UID e storia ([G12](prova-carico-g6.md#g12-ricostruire-un-vault-vecchio-con-export-e-restore)).
- **Vault creati prima.** Conta solo la cache, che deve tenere i blocchi grandi. Con 512 MiB ogni parte ne tiene uno solo, e due blocchi della stessa parte si scacciano. Sul vault di prova da 202 MB, «i miei compiti» va a 596 ms con 512 MiB e a 38 ms con 1024 MiB ([misure](prova-carico-g6.md#g10-la-cache-dei-blocchi-e-i-blocchi-piccoli)). Per un vault grande creato prima, la strada è `cli rebuild`: sullo stesso vault, «i miei compiti» va a 41 ms con il predefinito ([G13](prova-carico-g6.md#g13-cli-rebuild-la-ricostruzione-voce-per-voce)). Altrimenti `"cache_mb": 1024`.
- **Con Rust**: `VaultOptions::block_cache_bytes`.

**Scope, agenti e contesto per chiamata (dalla v0.3.0)**
- `main_branch_ring` in una voce di `vaults`, per esempio `"Operational"`, fa accettare al ramo principale documenti di ogni scope fino a quell'anello. Senza, il ramo principale accetta solo documenti `Public` dello scope 0. Chi legge vede solo gli scope e gli anelli del proprio contesto.
- `"keep_history": true` in una voce di `vaults` (dalla v0.10.0) impedisce le due chiamate che accorciano la storia del vault: `corpus_purge` e `branch_control` con `prune` sono rifiutati anche alla gestione, con l'errore `<chiamata> is refused: vault <nome> keeps its history ("keep_history": true)`. Non rende il vault immutabile: `branch_control` con `discard` di un ramo secondario resta ammesso, e lascia intatta la storia di main e dei rami uniti. Serve ai vault con audit, come quello del piano. Senza l'impostazione, tutto è come prima.
- **Zona condivisa di un progetto: `"shared_zone": true`** in una voce di `vaults` (K2, dopo la v0.10.0, sul ramo `claude/conoscenza-condivisa`).
  - **A che cosa serve.** Fa del vault la zona condivisa di un progetto, quella che si allinea fra le macchine. Per convenzione si chiama `<progetto>.condivisa`, accanto al vault operativo `<progetto>`; il nome però non decide niente, decide l'impostazione.
  - **Che cosa accetta.** Solo gli anelli Public e Operational. Un documento (`corpus_import`, `corpus_transaction`, sync), un nodo (`graph_put_batch`), un ramo aperto con una policy più alta (`branch_control` `fork`) o il restore di un pacchetto che contiene di più vengono rifiutati, senza scrivere niente, con l'errore `shared zone: ring <anello> is refused, a shared zone accepts only Public and Operational`. In JSON-RPC il codice è `-32011`, con `data: {"refused":"shared_zone","ring":<anello>}`; in MCP gli stessi dati sono in `structuredContent`, come per il conflitto (`-32010`).
  - **Quando non si monta.** Il vault non si monta come zona condivisa, e la prima chiamata dà errore (`-32011`), in tre casi:
    - `main_branch_ring` è più alto di Operational;
    - il vault ha un ramo più alto;
    - il vault contiene già un documento o un nodo più alto, in qualunque ramo o revisione, anche cancellato. L'errore dice quanti sono e, solo a una sessione con `manage`, i primi 20 nomi (chiave del documento, chiave del nodo o UID), in `data: {"refused":"shared_zone","above":N,"first":[…]}`. Una sessione senza `manage` ha solo il numero (`first` vuoto). I nomi non vanno nel log del servizio.

    Per controllare, il montaggio legge tutte le versioni dei nodi. Su un vault con 267.378 voci di nodi (quello di G6, 216 MB) il montaggio dura circa 1,2 s, come senza zona: la differenza sta nel rumore (difetto E-94e0b29d0a08).
  - **Configurazione tipica.** Le scritture Operational su main vogliono `"main_branch_ring": "Operational"`, come per ogni vault.
  - **Compatibilità.** Senza l'impostazione, tutto è come prima. Una v0.10.0 rifiuta il campo (`unknown field shared_zone`).
- **Project del vault ed export della conoscenza condivisa** (K3a e K3b, dopo la v0.10.0, sul ramo `claude/conoscenza-condivisa`).
  - **Il project.** È il nome sotto cui il vault esporta: le chiavi esportate sono `<project>:…`. Sta nel vault, come documento `arco-graph/progetto` del ramo main, e quindi viaggia con il vault e ha la sua storia.
    - Si mette con `vault_set_project {vault, project, replace?}`, con il permesso `manage`. Il nome è fatto di lettere ASCII minuscole e cifre, con `-`, `_` o `.`.
    - Lo stesso project una seconda volta non scrive niente (`changed: false`). Un project diverso vuole `replace: true`.
    - Ogni cambio scrive, nella stessa transazione, una riga numerata `arco-graph/registro/{n}` con `{"da","a","sessione"}` (la sessione per nome).
    - `vault_status` lo dice in `project` mentre il vault è montato, come `disk_bytes`; da smontato vale `null`.
  - **Chiavi riservate.** Le chiavi di documento che cominciano con `arco-graph/` sono del vault. Le scritture dei consumatori lì sono rifiutate, senza scrivere niente: `document keys under arco-graph/ are kept by the vault for its project and register`. Così un cambio di project non passa da un `corpus_import`.
  - **L'export E1.** `arco-graphd cli CONFIG SESSIONE export-conoscenza VAULT REPO`, con il permesso `manage`, scrive `REPO/conoscenza/arco/`:
    - un file per ogni nodo con chiave del project (K1), in `<tipo>/<nome>.json`. Nel nome, `%`, `/`, `:` e i caratteri che Windows rifiuta diventano `%XX`; un nome che Windows tiene per i dispositivi (`CON`, `NUL`, `COM1`…) o che finisce con un punto ha il primo o l'ultimo carattere codificato. Così il percorso è lo stesso su Windows e su Linux e torna alla chiave uno a uno;
    - nel file: `chiave`, `tipo`, `stato`, `orizzonte`, `anello`, `scope` (per nome), `testo` (oppure `testo_base64` se non è UTF-8 o se la forma NFC lo cambierebbe), `blake3` dell'originale e `archi` verso altri nodi con chiave (`predicato`, `a`, `stato`, `confidenza`, `costo`, `attributi`). Non c'è nessun UID né numero di predicato o di scope;
    - un file per ogni documento del project (K3b), con la sua chiave E1:
      - `plan/<tipo>/<id>` diventa `arco-plan:<tipo>/<id>`, quindi è del project arco-plan;
      - una chiave che ha già la forma `<progetto>:<tipo>/<nome>` resta com'è;
      - ogni altra chiave diventa `<project>:documento/<key>`, e così anche una chiave che il ritorno leggerebbe in un altro modo. La strada inversa ridà sempre la chiave del vault;
      - le chiavi riservate `arco-graph/` (project e registro) non sono conoscenza e non si esportano.
    - nel file di un documento c'è quanto serve a riscriverlo:
      - `titolo`, `segmenti` (`luogo`: `righe`, `pagina` o `foglio` e `riga`; `testo`);
      - `affermazioni` (`soggetto` e `oggetto` come `{tipo, nome}` scritti, `predicato`, `segmento`);
      - `campi` (`soggetto` e `valori`) e `riferimenti` (`alias`, e `a` con il `documento` per chiave E1 o l'`alias`, e la `riga`), se ci sono;
      - `sequenza` (`nome`, `numero`) per un documento numerato;
      - poi, come per i nodi, `stato`, `orizzonte`, `anello`, `scope`, `testo` o `testo_base64`, `blake3` e `archi`.
    - **Le entità non hanno un file.** Vivono dentro i documenti che le nominano. Un arco verso un'entità la nomina con `<project>:<tipo>/<nome>`, con tipo e nome come il corpus distingue le entità: minuscole e spazi ridotti a uno. Due entità diverse (di un altro anello o scope) che darebbero la stessa chiave fermano l'export, senza scrivere niente: `entities of different scopes or rings give the same key: "…"`.
    - Un arco verso un documento usa la chiave E1 del documento, anche quella di un altro project (`arco-plan:…`). Un arco con una citazione la scrive come `citazione` (`documento`, `righe`), se cita la versione attiva del documento.
    - `indice.json`, con `formato: "arco-conoscenza/1"`, il project, per ogni file chiave, file e `blake3` del file, e `sequenze` (`nome` e `ultimo` numero dato; non quella del registro del vault);
    - JSON canonico: ogni stringa in NFC, chiavi in ordine di byte a ogni livello, senza spazi, una riga finale. Due export dello stesso vault danno gli stessi byte;
    - la cartella è scritta accanto (`conoscenza/.arco-nuovo`) e sostituita intera, quindi un file lasciato lì a mano sparisce e un export fallito lascia la cartella com'era.
  - **Che cosa resta fuori, e lo dice il risultato.**
    - `nodi_senza_chiave`: i nodi senza chiave restano locali.
    - `nodi` e `documenti`: quanti file di ciascun genere.
    - `nodi_di_altri_progetti`: i nodi e i documenti con chiave di un altro project.
    - `archi_saltati`: ogni arco non esportato, con `da`, `predicato` e `motivo` (arrivo senza chiave, citazione di una versione che non è più quella attiva).
  - **L'import E1 su un vault vuoto** (K3c). `arco-graphd cli CONFIG SESSIONE import-conoscenza VAULT REPO`, con il permesso `manage` e `--mode merge` (senza `--mode` non scrive: [modi](importazione.md)), scrive `REPO/conoscenza/arco/` in un vault vuoto. Il giro export → import → export dà gli stessi byte.
    - **Vuoto** vuol dire: nessun documento e nessun nodo, in nessun ramo e in nessuna revisione, tranne i documenti del vault `arco-graph/` (project e registro). Un ramo scartato non conta: quello che conteneva non è mai arrivato su main, e un import fallito scarta così il suo ramo di attesa. Altrimenti: `the vault is not empty (N documents or nodes): K3c imports only into an empty vault`. L'import con confronto (nuovo, uguale, cambiato, conflitto) arriva con K5.
    - **Il project.** Un vault senza project prende quello di `indice.json`, con la sua riga nel registro. La riga si scrive dopo tutti i controlli e prima del ramo di attesa, perché il registro è numerato e le sequenze stanno solo su main. Se poi l'import si ferma durante la scrittura, il vault resta vuoto ma con il project: l'import della stessa cartella si rifà, quello di un altro project è rifiutato (E-23a74e01f325). Un vault con lo stesso project va bene; con un altro project rifiuta.
    - **Prima legge e controlla tutto, e se rifiuta non scrive niente.** Rifiuta quando:
      - `formato` non è `arco-conoscenza/1`;
      - un file dell'indice manca, oppure il suo `blake3` non è quello dell'indice;
      - il `blake3` dell'originale non torna;
      - nella cartella c'è un file che l'indice non nomina;
      - uno `scope` (per nome) non è registrato nel vault (li elenca: nessuno scope viene creato da solo) o è fuori dalla sessione;
      - un anello è sopra Operational.
    - **Poi scrive tutto in un ramo di attesa** e alla fine lo fonde su main. Se qualcosa fallisce, il ramo si scarta e main resta com'era.
      - L'ordine: documenti (chiave del vault ripresa dalla chiave E1, riferimenti tradotti allo stesso modo, campi, poi lo stato e l'orizzonte del documento); sequenze (ultimo numero e numeri dei documenti, così la numerazione continua); nodi con chiave; archi, anche quelli con citazione.
      - Le entità le ricreano i documenti, e gli archi le trovano per chiave E1.
    - **Gli archi verso un nodo di un altro project** (`arco-plan:…`, `arco-ken:…`), che non è né nella cartella né nel vault, non si scrivono. L'esito li elenca in `archi_esterni` (`da`, `predicato`, `a`), e una riesportazione non li ha.
    - L'esito: `progetto`, `cartella`, `documenti`, `nodi`, `archi`, `sequenze`, `archi_esterni`.
    - `testi_normalizzati`: i documenti con un titolo, un segmento, un nome o un campo non in NFC. Nel file sono in NFC, quindi quel testo non torna identico byte per byte; l'originale sì.
  - **Solo Public e Operational.** Se nel vault c'è anche un solo documento o nodo sopra Operational, di qualunque progetto o di nessuno, in qualunque ramo o revisione, anche cancellato, l'export non scrive niente, qualunque cosa veda la sessione (coord-01). Un arco non ha un anello suo: è sopra Operational per un nodo che tocca, e quindi è contato. L'errore dice quanti sono, `the vault holds N documents or nodes above Operational: shared knowledge takes only Public and Operational`, e a una sessione con `manage` anche i primi 20 nomi, come il montaggio della zona condivisa. La lettura è la stessa del montaggio: circa 1,2 s sul vault di G6. Per togliere un documento sopra Operational c'è `corpus_purge`: toglie la chiave da ogni ramo e revisione, e dopo l'export va (verifica di vault-01). Una semplice cancellazione invece non basta, perché le revisioni vecchie restano.
  - **Rifiuti.** Non esporta un vault senza project (`the vault has no project: set it with vault_set_project`). Non esporta nemmeno due chiavi che differiscono solo per le maiuscole, perché su Windows sarebbero un solo file; in una zona condivisa queste chiavi sono già rifiutate alla scrittura. In tutti e due i casi non scrive niente.
- `"all_scopes": true` nel permesso di una sessione le fa vedere tutti gli scope registrati nel vault, anche quelli registrati con `scope_register` dopo l'avvio.
- Ogni chiamata, tranne `vault_mount`, `vault_unmount`, `vault_status`, `vault_pack_originals` e `graph_federation_probe`, accetta `"context": {"max_ring": …, "allowed_scopes": [...]}`. La chiamata può solo restringere la sessione: uno scope o un anello in più produce un errore. Il contesto vale anche per le scritture.
- Chi apre un vault scrive `arco-graphd-owner.json` nella sua cartella (pid, versione, servizio o riga di comando, ora UTC). Un secondo processo lo legge e lo nomina nell'errore di vault occupato.

Il ramo conoscenza aggiunge [E2 Markdown reimportabile](conoscenza-e2.md):
`export-conoscenza VAULT REPO --formato testo`, importazione analoga. E1 resta il predefinito.

### Che cosa ferma l'esportazione (K6)

Prima di scrivere un byte, E1 ed E2 controllano ogni testo. Se trovano uno di questi casi non scrivono nulla ed
escono con errore: file, nodo, campo e tipo, mai il valore.

- segreti in forma nota: token GitHub, chiavi AWS, `AccountKey=`/`SharedAccessKey=`, `-----BEGIN … PRIVATE KEY-----`,
  `password`, `passwd` e `pwd` seguiti da `=` o `:` e da un valore (anche con spazi o in JSON), e i campi con quei
  nomi; maiuscole e minuscole valgono uguale;
- testo ad alta entropia: almeno 32 caratteri con maiuscole, minuscole e cifre, almeno 4,3 bit per carattere;
- segreti dichiarati e loro frammenti, anche codificati una volta in base64, esadecimale o percent (UTF-8 o UTF-16);
- anelli Secret o Coordination (controllo già presente: dà il conteggio e, con `manage`, le chiavi);
- percorsi assoluti fuori dal repository: `X:\`, `X:/`, `\\server\`, `/Users/`, `/home/`, `/root/`, `/mnt/<lettera>/`, `~/`, e gli indirizzi `file://` con un server o con uno di questi.

Un percorso **dentro** il repository di destinazione diventa relativo con `/`; l'esito lo elenca in
`relativized_paths` (`key`, `field`; dalla v0.13.0 anche `percorsi_resi_relativi` con `chiave`, `campo`). Il testo esportato è quindi diverso da quello nel vault. Una regola che parla di percorsi
si scrive in forma neutra (`<radice>\…`, `password=<valore>`).

I segreti dichiarati stanno nella configurazione del vault condiviso, solo come hash BLAKE3 e lunghezza in byte:

```json
"declared_secrets": [{"blake3": "<64 cifre esadecimali>", "bytes": 22}]
```

La voce si ricava con il comando, che legge il valore dallo standard input (mai dalla riga di comando) e stampa
solo hash: quello dell'intero e quelli di ogni finestra di 8 byte, così si riconosce ogni frammento di almeno 8 byte.

```
arco-graphd cli config.json operatore declare-secret < file-con-il-valore
```

I nomi della v0.13.0, `dichiara-segreto` e `percorsi_resi_relativi`, restano validi almeno fino alla v0.15.0.

Gli hash di finestre di 8 byte si possono indovinare a forza bruta: la configurazione che li contiene va protetta
come un segreto.


Esempi e misure nella guida per la memoria (documento interno) e nella [nota di rilascio v0.3.0](rilascio-v0.3.0.md).

Per HTTP, aggiungere alla sessione `token_hash` con il BLAKE3 del token. Il comando `hash-token` legge il token da stdin. Il client invia `Authorization: Bearer …` al listener di loopback. Il server applica i controlli su host, origine e sessione prima di accedere al vault. MCP usa messaggi JSON-RPC delimitati da newline su stdio. [Specifica dei trasporti MCP](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports)

```sh
cargo build --locked --release -p arco-graphd
arco-graphd cli config.json operatore call vault_mount '{"vault":"prova"}'
arco-graphd stdio config.json lettore
arco-graphd http config.json 127.0.0.1:8765
```

HTTP accetta JSON-RPC su `POST /rpc`. I metodi includono montaggio, stato e smontaggio, commit batch, attraversamento, pattern, originali, guardia e gestione dei rami. L’azione `prune` richiede il permesso di gestione e una finestra esplicita.

## Ipotesi e tentativi precedenti

Un nodo di un batch accetta `status` e `horizon` (0–255). Un arco accetta `status`, `weight_cost` finito, `confidence` (0–100) e `attrs_json` come byte di un valore JSON. I campi omessi prendono i valori `Extracted`, orizzonte 0, costo 0, confidenza 100 e attributi vuoti. Lo spazio dei nomi `arco_citation_v1` è riservato alle citazioni verificate. `graph_get_node` e `graph_get_edge` restituiscono i metadati visibili nella vista richiesta.

**Chiave stabile di un nodo (dopo la v0.10.0, sul ramo `claude/conoscenza-condivisa`).**
- Un nodo di un batch accetta anche `key`, nella forma `<progetto>:<tipo>/<nome>`:
  - progetto e tipo in minuscole ASCII, cifre e `-_.`;
  - nome senza spazi;
  - NFC, al più 512 byte.
- La chiave è unica nella storia del ramo e non si libera mai. Una chiave già usata (`node key already used`) o di forma sbagliata fa rifiutare tutto il batch, che non scrive niente.
- `graph_get_node` prende `uid` oppure `key`, mai tutti e due:
  - per UID risponde come prima, con `key` in più solo se il nodo ce l'ha;
  - per chiave risponde `{"node":…,"uid":…}`, con tutti e due nulli se nessun nodo visibile ha quella chiave.
- I nodi senza chiave restano come sono. La v0.9.2 apre un vault che ha nodi con chiave e li legge, senza vederne la chiave.
- **Una chiave nascosta si scopre dal rifiuto, ed è voluto.** Per le letture, una chiave tenuta da un nodo fuori dagli anelli o dagli scope della sessione non c'è: `graph_get_node` risponde null. Ma la chiave è unica in tutto il ramo, quindi chi prova a prenderla riceve `node key already used`, e il restore di un `.arcopack` riceve `node key … is already used in the destination`. Così una sessione sa che quella chiave esiste, anche se non vede il nodo e non ne legge niente: l'unicità vale più del segreto sul nome. Chi tiene segreto anche il nome non lo mette nella chiave.

I batch JSON precedenti continuano a usare i valori predefiniti. Nel client Rust embedded, chi costruisce direttamente `NewNode` aggiunge `status: Default::default()` e `horizon: 0`, oppure usa `NewNode::public` per un nodo pubblico. Il letterale `NewEdge` richiede `properties: Default::default()` per i metadati predefiniti.

Per ricordare un tentativo si passa a `branch_control` il nodo del problema come `anchor_uid`. La policy del ramo deve rientrare nei permessi della sessione. L’esempio usa UID e ID di ramo illustrativi. Nelle chiamate successive si usano gli identificativi ricevuti da `graph_put_batch` e dal fork.

```sh
arco-graphd cli config.json operatore call branch_control '{"vault":"prova","action":"fork","branch":0,"anchor_uid":1,"name":"tentativo A","premise":"Verificare il percorso alternativo"}'
arco-graphd cli config.json operatore call graph_put_batch '{"vault":"prova","branch":1,"batch":{"nodes":[{"kind":"ipotesi","original":[65],"access_ring":"Public","scope_id":0,"status":"Inferred","horizon":9}],"edges":[{"source":{"Existing":1},"predicate":"verifica","target":{"New":0},"status":"Inferred","confidence":75}]}}'
arco-graphd cli config.json operatore call graph_get_edge '{"vault":"prova","branch":1,"source":1,"predicate":"verifica","target":2}'
arco-graphd cli config.json operatore call graph_index_motif '{"vault":"prova","branch":1,"vertices":[1,2],"predicates":["verifica"]}'
arco-graphd cli config.json operatore call graph_update_node '{"vault":"prova","branch":1,"uid":2,"status":"DeadEnd"}'
arco-graphd cli config.json operatore call branch_control '{"vault":"prova","action":"discard","branch":1,"outcome":"Il percorso supera il costo previsto"}'
arco-graphd cli config.json lettore call graph_orthogonal_guard '{"vault":"prova","uid":1}'
```

`graph_update_node` aggiorna lo stato o l’orizzonte di un nodo del ramo attivo conservandone UID e originale. Ripetere la stessa modifica restituisce la revisione corrente. Un tentativo scartato conserva la propria premessa e la nota di esito. Lo stato delle singole ipotesi si assegna esplicitamente prima di scartare il ramo. La guardia restituisce i tentativi consentiti anche dopo la riapertura. Per ricostruire il momento precedente allo scarto con `graph_orthogonal_guard`, indica il ramo del problema e la revisione del tentativo. Anche se il ramo del problema è rimasto fermo, la guardia usa il catalogo dei tentativi visibili a quell’istante. Le letture storiche del ramo rispettano la ritenzione e i pin. Un tentativo riservato resta invisibile anche per chi specifica esplicitamente la sua revisione.

`graph_index_motif` richiede scrittura e un cammino di archi nativi visibili con stato epistemico. L’hash restituito si interroga con `graph_pattern_intersect`, usando il pattern `{"Motif":[…]}` con i 16 byte ricevuti. Un cambiamento successivo dello stato di un nodo o di un arco del cammino può invalidare quell’occorrenza nella nuova revisione.

## Dall’argomento ai documenti e alle soluzioni

Per rispondere a «quali documenti sono nati dal lavoro su questo argomento, e a quali soluzioni hanno portato?», invoca `corpus_topic_context` con il nome dell’argomento. Per riprodurre l’esempio, dalla radice del progetto importa il rapporto del confronto sulla ricerca bilingue nel vault di prova configurato sopra.

```sh
arco-graphd cli config.json operatore import prova 0 docs/verifica-fase-a-ricerca-bilingue.md docs/verifica-fase-a-ricerca-bilingue.md public 0
arco-graphd cli config.json lettore call corpus_topic_context '{"vault":"prova","topic":"Ricerca bilingue"}'
```

Il servizio segue gli UID degli estremi e restituisce tre elenchi di percorsi nello stesso ramo e nella stessa revisione.

| Elenco | Collegamenti seguiti | Risposta nell’esempio |
|---|---|---|
| `documents` | L’argomento `motiva` un’attività che `produce` un documento. | Il rapporto di verifica e il file JSON delle misure. |
| `proposed` | Dal documento, un passo `propone` raggiunge una soluzione. | Un adattatore vettoriale locale per Arco Graph. |
| `verified` | Dal documento, un passo `verifica` raggiunge una soluzione con un esito positivo documentato. | E5-base ha recuperato 31 articoli attesi su 32 nei primi dieci del benchmark. |

Per ripetere il collaudo, parti da un vault di prova vuoto con il profilo `compatibility`. L’import del rapporto restituisce `claims: 5`. La query restituisce due percorsi in `documents.paths`, uno in `proposed.paths` e uno in `verified.paths`, ciascuno con la riga della fonte. Ripetendo l’import con la stessa chiave si ottiene `written: false` e la query restituisce la stessa risposta.

Ogni passo conserva in `sources` la chiave e l’UID del documento che lo sostiene, la sua revisione e le coordinate della citazione. Nel rapporto gli autori dichiarano le relazioni in cinque frasi. Il profilo predefinito `compatibility` riconosce in Markdown e TXT le quattro formulazioni presenti nell’esempio, ciascuna su una riga, con gli estremi fra virgolette e il punto finale. Una dichiarazione può trovarsi in un documento diverso dalle altre. Le tabelle di relazioni tipizzate restano disponibili anche nel profilo `structural`. Il riferimento a un documento prodotto rimane consultabile come entità anche quando il file citato non è stato importato. Per leggere l’originale di una **fonte** presente nel vault, usa `get_raw_blob` con `sources[].document` nella stessa vista. [Dichiarazioni del rapporto](verifica-fase-a-ricerca-bilingue.md#relazioni-dichiarate-dagli-autori)

La convenzione usa i tipi `argomento`, `attivita`, `documento` e `soluzione`. Un documento citato soltanto per affinità tematica non compare fra i prodotti. Se manca una verifica visibile, la proposta può comunque comparire. Il significato di `verifica` dipende dall’asserzione della fonte. Il servizio non esegue nuovamente il collaudo descritto. La vista parte dall’identità dell’argomento per nome e tipo. L’estrazione delle relazioni da prosa libera e l’associazione fra sinonimi richiedono un estrattore adatto.

Per altri vocabolari usa `corpus_paths` con un’entità di partenza e da uno a quattro predicati uscenti. Entrambi gli strumenti sono disponibili tramite CLI, MCP e HTTP e accettano `branch`, `revision` e `limit` (da 1 a 100, predefinito 50). Per ciascun elenco, `truncated: true` segnala che esistono altri percorsi completi oltre il limite richiesto oppure che proseguire richiederebbe esaminare più di 4.096 archi visibili. Il budget include i candidati scartati per tipo. [Collaudo con due lettori, fork e ritiro di una fonte](../crates/arco-graphd/tests/transports/corpus_paths.rs)

```sh
arco-graphd cli config.json lettore call corpus_paths '{"vault":"prova","topic":{"kind":"argomento","name":"Ricerca bilingue"},"steps":["motiva","produce","propone"]}'
```

## Vicini federati

`graph_federated_neighbors` restituisce i vicini uscenti per un predicato. Nel vault di partenza segue archi nativi e relazioni sostenute da documenti visibili. Per queste ultime il vicino riporta in `sources` la chiave e la posizione delle fonti autorizzate con il riferimento qualificato al documento. Un collegamento remoto dichiarato abilita un salto tra due autorità, con ramo e revisione fissati a entrambe le estremità. Il proprietario configura catalogo e indirizzi. La sessione seleziona le credenziali.

Sul computer remoto configura l’autorità `"federation":{"authority":"software"}` e una sessione di sola lettura per il vault destinatario. Il comando `hash-token` prepara il suo `token_hash`. Aggiungi alla stessa configurazione una sezione `https` con l’indirizzo della macchina, la porta e il nome DNS o l’IP riportato nel certificato.

```json
{
  "bind": "192.0.2.25:9766",
  "host": "software.example.test",
  "certificate": "server.pem",
  "private_key": "server.key"
}
```

I valori illustrati sono segnaposto. Il certificato e la chiave PEM sono relativi alla configurazione e usano Ed25519 o ECDSA. Su Unix la chiave deve avere accesso limitato al proprietario. Su Windows usa le ACL del file per dare accesso all’account che esegue Arco Graph. Il destinatario esegue un singolo processo.

```sh
arco-graphd https config.json
```

La porta HTTPS serve i metodi federati `graph_federation_probe` e `graph_federated_neighbors`. Il destinatario verifica il token e le ACL, mentre il chiamante verifica il nome o l’IP e la catena del certificato. Limita l’apertura della porta nel firewall ai computer autorizzati quando la rete lo consente. [Identità del servizio TLS](https://www.rfc-editor.org/rfc/rfc9525.html)

Sul servizio di partenza puoi aggiungere questa configurazione, adattando UID, revisioni e nomi ai due vault. In questo esempio il documento 7 sostiene il collegamento da riga 3 a riga 4. Il campo `citation` è facoltativo. Quando è presente, il collegamento richiede un originale UTF-8 visibile con le righe indicate.

```json
{
  "authority": "elettronica",
  "peers": {"software": {"address": "software.example.test:9766", "ca_certificate": "software-ca.pem"}},
  "links": [
    {
      "source": {"vault": "schede", "branch": 0, "revision": 12, "uid": 4},
      "predicate": "usa_driver",
      "target": {"authority": "software", "vault": "codice", "branch": 0, "revision": 8, "uid": 5},
      "ring": "Operational",
      "required_scopes": [2],
      "citation": {"document": 7, "lines": {"first": 3, "last": 4}}
    }
  ]
}
```

Inserisci l’oggetto sotto la chiave `federation`. Nella sessione di partenza aggiungi `"peer_token_files":{"software":"software.token"}`. Il percorso è relativo alla configurazione. Su Unix il file deve essere privato al suo proprietario, per esempio con permessi `0600`. Il token deve identificare una sessione di sola lettura sul vault remoto. Gli scope del collegamento sono identificativi del vault di partenza.

Il chiamante deve avere il certificato della CA che firma il peer, in formato PEM. L’indirizzo del peer deve riportare lo stesso nome o indirizzo IP presente nel certificato. La configurazione stringa di un peer, per esempio `"127.0.0.1:9766"`, resta disponibile per prove HTTP in loopback.

```sh
arco-graphd cli config.json lettore call graph_federated_neighbors \
  '{"vault":"schede","branch":0,"revision":12,"uid":4,"predicate":"usa_driver","limit":20}'
```

La risposta conserva il riferimento alla vista di partenza e la provenienza dei vicini. Un collegamento compare solo se sono autorizzati la sorgente, il collegamento, l’eventuale citazione e il nodo di destinazione. Quando il peer è indisponibile, restano i vicini già confermati. Il limite massimo è 100 risultati e la configurazione può dichiarare fino a otto collegamenti remoti per nodo, predicato e vista. [Piano federazione](piano-federazione.md)

## Documenti e relazioni

```sh
arco-graphd cli config.json operatore import prova 0 scheda-a ./scheda.md public 0
arco-graphd cli config.json lettore call corpus_search '{"vault":"prova","query":"ESP32"}'
arco-graphd cli config.json lettore call corpus_similar '{"vault":"prova","query":"collegamento display"}'
arco-graphd cli config.json lettore call corpus_relations '{"vault":"prova","limit":20}'
```

`import` carica un file e `derive` rilegge un originale già presente nel vault. Lo stesso identificatore di documento crea una nuova versione quando il contenuto o le relazioni cambiano. Le citazioni usano riga Markdown, pagina PDF o foglio e riga. L’identità delle entità combina tipo, nome normalizzato e classificazione.

Per confermare che un altro documento cita due entità già identificate, usa gli UID restituiti da `corpus_relations`. Aggiungi al livello principale della chiamata `corpus_import` un campo come il seguente.

```json
{"entity_refs":[{"entity":{"kind":"part","name":"Pompa"},"uid":2},{"entity":{"kind":"part","name":"Vasca"},"uid":3}]}
```

Entrambi i riferimenti devono appartenere al ramo o alla sua base ed essere compatibili con tipo, nome e classificazione del documento. L’operatore può così confermare, per esempio, che una scheda riservata cita la stessa pompa della guida pubblica. Il lettore abilitato alla scheda trova entrambe le citazioni nel ramo riservato. Il lettore della guida su `main` vede soltanto quella pubblica. Il controllo ACL del ramo precede la lettura. I successivi aggiornamenti della stessa chiave conservano gli UID confermati. Se uno di questi viene cancellato, per mantenere l’asserzione indicando un sostituto occorre confermare il nuovo UID. L’import ordinario continua a distinguere gli omonimi fra classificazioni.

I predicati degli archi nativi e delle asserzioni documentali usano Unicode NFC. Maiuscole e spazi interni sono significativi. Nei vecchi vault una revisione conserva la grafia effettivamente archiviata, spesso minuscola e con gli spazi contratti. Reimportare il documento con la grafia originale la registra nella vista corrente e conserva la revisione precedente. La riapertura aggiorna automaticamente l’indice delle proiezioni.

`graph_traverse` e `graph_pattern_intersect` includono le relazioni dei documenti attive nella vista richiesta. `corpus_traverse` e `corpus_relations` restituiscono le citazioni. Dalla v0.10.0 ogni riga di `corpus_traverse` ha la sua `distance`, e le righe sono in ordine di distanza, soggetto, predicato e oggetto, per tipo e nome. `limit` (al più `limits.relations`) taglia in quell'ordine e `truncated` dice se ne restano. Con soggetto, predicato e oggetto noti, `graph_get_edge` restituisce in `sources` le fonti documentali visibili della tripla. Il campo `edge` contiene gli eventuali metadati scritti sull’arco nativo. Per ritirare l’asserzione di una fonte, reimporta la stessa chiave con il testo aggiornato. Se la stessa tripla ha un’altra fonte visibile, rimane percorribile. Un arco nativo scritto indipendentemente continua a esistere anche dopo il ritiro di tutte le fonti documentali.

`corpus_search` accetta `"include_native":true`. In una sola risposta `hits` contiene i passaggi documentali correnti alla revisione richiesta e `node_uids` gli identificativi dei nodi visibili con testo normalizzato corrispondente. Quest’ultima ricerca comprende anche gli originali che esistono ancora come nodi nel grafo. Il limite si applica separatamente ai due elenchi. A parità di vista, gli UID corrispondono alla ricerca nativa con `Pattern::Text` sulla stringa privata degli spazi iniziali e finali, fino al limite richiesto.

### Più documenti insieme e versione attesa (dalla v0.6.0)

Stato: **dalla v0.6.0** ([nota di rilascio](rilascio-v0.6.0.md)), primo pezzo di P01. Proposta completa: [progetto-indici-e-transazioni.md](progetto-indici-e-transazioni.md).

`corpus_document` legge la versione attiva di una chiave, con il suo UID (`document`), il titolo, la revisione della versione (`version_revision`) e la revisione letta (`revision`). Accetta `branch`, `revision` e `context` come le altre letture. Una chiave assente, oppure fuori dagli anelli e dagli scope della sessione, risponde `"document": null`: le due cose non si distinguono.

```sh
arco-graphd cli config.json plan call corpus_document '{"vault":"plan","key":"plan/task/E-1"}'
```
```text
{"claims":1,"document":1,"key":"plan/task/E-1","revision":3,"ring":"Public","scope":0,"title":"E-1","version_revision":1}
```

**Più chiavi in una chiamata** (`corpus_documents`, dopo la v0.10.0, G9; sul ramo `claude/plan-in-graph`, non ancora rilasciato). Serve alle letture di un gesto: invece di un `corpus_document` per chiave, più un `get_raw_blob` per ogni testo, è una chiamata sola, e tutte le chiavi si leggono nella stessa vista.
- **Come risponde.** `keys` va da 1 a `limits.transaction_operations` chiavi. Per ognuna, nell'ordine chiesto, la riga dà quello che dà `corpus_document`, senza `revision`, che è una sola per tutta la risposta. Una chiave assente o che la chiamata non vede ha `"document": null`.
- **`originals: true`** aggiunge l'originale di ogni documento visibile, in base64 standard in `original_base64`.
- **Accetta** `branch`, `revision` e `context` come le altre letture. Un campo sconosciuto è rifiutato e l'errore lo nomina.
- **Per una transazione:** le versioni lette vanno in `expected` delle chiavi da scrivere e in `guards` delle altre.

```sh
arco-graphd cli config.json plan call corpus_documents '{"vault":"plan","keys":["plan/task/E-1","plan/manca"],"originals":true}'
```
```text
{"documents":[{"claims":1,"document":1,"key":"plan/task/E-1","original_base64":"…","ring":"Public","scope":0,"title":"E-1","version_revision":1},
              {"document":null,"key":"plan/manca"}],"revision":3}
```

`expected`, in `corpus_import` e in ogni operazione di `corpus_transaction`:
- un numero: la versione attiva deve essere ancora quell'UID (lo dà `corpus_import`, `corpus_transaction` o `corpus_document`);
- `"absent"`: la chiave non deve avere una versione attiva;
- omesso: nessun controllo, come prima.

Se il controllo non passa, non si scrive niente e l'errore dice quale chiave è cambiata e che cosa c'è adesso: `document plan/task/E-1 changed: active version is 7` (oppure `is absent`). Si rilegge con `corpus_document` e si riprova.

`corpus_transaction` scrive più documenti in **un turno, un batch, una revisione**: tutti o nessuno. Ogni operazione ha i campi di `corpus_import` (`document`, `document_format`, `entity_refs`, `expected`).

**Guardie** (`guards`, dalla v0.10.0). Sono i documenti che la transazione ha letto e su cui decide, ma che non scrive. Ogni guardia ha `key` ed `expected`, come sopra, e lo scrittore la controlla nello stesso turno delle scritture.
- Se una guardia non torna, non si scrive niente. L'errore è quello di `expected`, con la chiave della guardia: `document plan/storia/P changed: active version is 9`.
- Le guardie si controllano anche quando le scritture non cambiano niente.
- Un documento che la chiamata non può vedere (anelli e scope della sessione, o il `context` della chiamata) vale come assente: una guardia fallita non ne dice la versione.
- Ogni chiave si guarda una volta sola. Le operazioni più le guardie stanno in `limits.transaction_operations`.
- Un campo sconosciuto di `corpus_transaction` è rifiutato e l'errore lo nomina: un refuso come `guard` non passa per una transazione senza guardie. Un arco-graphd v0.9.2 invece ignora `guards`. Prima di contarci, cercare `inputSchema.properties.guards` di `corpus_transaction` in `tools/list`.

**Guardie su una ricerca** (G11, sul ramo `claude/plan-in-graph`, non ancora rilasciate). Una guardia può essere anche una `corpus_select` che la transazione ha letto: `{"select":{"kind":…,"where":…},"revision":R}`.
- **I campi.** `kind` e `where` sono quelli di `corpus_select`, senza `limit`, `after` e `fields`: conta l'insieme intero, tutte le pagine. `R` è la `revision` della prima pagina.
- **Che cosa si controlla.** Nel turno dello scrittore, le entità che la ricerca dà alla testa del ramo devono essere quelle che dava alla revisione `R`, viste con gli anelli e gli scope della chiamata. Se un'entità è entrata (per esempio una figlia nata dopo la lettura) o è uscita, non si scrive niente.
- **Il conflitto.** È quello delle guardie per chiave: codice `-32010` e testo `document select:<kind> changed: active version is absent`. `data` è `{"conflict":"document_changed","key":"select:<kind>","active":null,"guard":"select","revision":R,"entered":n,"left":m}`, con il numero delle entità entrate e uscite, mai quali.
- **Che cosa non vede.** Un cambio dentro l'insieme, per esempio lo stato di una figlia che c'era già, non è un conflitto: per quello serve una guardia per chiave sul suo documento.
- **Rifiuti.**
  - Una guardia ha `key` ed `expected` oppure `select` e `revision`; ogni altra combinazione è rifiutata.
  - Una `R` dopo la testa è rifiutata, e anche una non più tenuta dal ramo.
- **Costo.** Due valutazioni della ricerca nel turno dello scrittore, che intanto resta occupato. Per le figlie di un padre sono poche righe; una ricerca larga, come tutto un tipo, costa come una `corpus_select` intera.
- **Come lo si riconosce.** Prima di contarci, cercare `select` in `inputSchema.properties.guards.items.properties` di `corpus_transaction` in `tools/list`. Un arco-graphd v0.10.0 rifiuta la guardia con un campo sconosciuto (prova vera: `unknown field `revision`, expected `key` or `expected``); una v0.9.2 ignora `guards`.

```json
{"vault":"plan","guards":[{"select":{"kind":"elemento","where":{"all":[
    {"field":"progetto","equals":"PRG-1"},{"field":"padre","equals":"E-1"}]}},"revision":41}],
 "operations":[{"document":{"key":"plan/elemento/E-1", … "stato":"chiuso" …}}]}
```

Esempio: un figlio si accetta solo se il padre è ancora aperto. Senza la guardia, un'altra chiamata può chiudere il padre in mezzo (il write skew).
```sh
arco-graphd cli config.json plan call corpus_transaction '{"vault":"plan","guards":[{"key":"plan/storia/P","expected":4}],"operations":[{"document":{"key":"plan/task/C","title":"C","ring":"Public","scope":0,"original":[],"segments":[],"claims":[]},"expected":"absent"}]}'
```

```json
{"vault":"plan","operations":[
  {"document":{"key":"plan/task/E-1", … affidato_a Ken …},"expected":1},
  {"document":{"key":"plan/registro/1", … "spostato" …},"expected":6}]}
```
```text
{"documents":[{"claims":1,"document":7,"key":"plan/task/E-1","revision":4,"written":true},
              {"claims":0,"document":9,"key":"plan/registro/1","revision":4,"written":true}],
 "revision":4,"written":true}
```

- Le entità nuove nominate da più operazioni (per esempio la stessa persona) diventano un solo nodo.
- Un documento identico alla sua versione attiva non viene riscritto (`written: false`, con la sua revisione). Se nessuno cambia, non nasce una revisione.
- La stessa chiave due volte nella stessa transazione, un documento non valido, un anello o uno scope fuori dalla sessione: la transazione è rifiutata intera.
- Al massimo `limits.transaction_operations` operazioni (predefinito 100). `corpus_purge` non entra in una transazione.
- Il vault non cambia formato: la v0.5.0 lo riapre e legge anche i documenti scritti in transazione.

### Documenti numerati: la sequenza (dalla v0.7.0)

Stato: **dalla v0.7.0** ([nota di rilascio](rilascio-v0.7.0.md)), secondo pezzo di P01.

Un'operazione di `corpus_transaction` con `"sequence": "<nome>"` numera un documento nuovo con il numero successivo di quella sequenza. `{n}` nella chiave (obbligatorio) e nel titolo diventa il numero. I numeri partono da 1, seguono l'ordine delle operazioni e avanzano solo se la transazione entra: una transazione rifiutata non lascia buchi. Un documento numerato è sempre nuovo (`expected` può mancare o essere `"absent"`).

```json
{"vault":"plan","operations":[
  {"document":{"key":"plan/registro/{n}","title":"riga {n}", …},"sequence":"registro/arco-ken"},
  {"document":{"key":"plan/task/E-2", …}},
  {"document":{"key":"plan/registro/{n}","title":"riga {n}", …},"sequence":"registro/arco-ken"}]}
```
```text
{"documents":[{"key":"plan/registro/1","number":1,"sequence":"registro/arco-ken", …},
              {"key":"plan/task/E-2", …},
              {"key":"plan/registro/2","number":2,"sequence":"registro/arco-ken", …}], …}
```

`corpus_sequence` legge i documenti di una sequenza con un numero maggiore di `after` (predefinito 0), in ordine di numero, a pagine (`limit` fino a `limits.relations`, predefinito 100). Finché c'è `next_after`, si ripassa come `after` con la stessa `revision`. Ogni pagina legge solo i numeri che restituisce.

```sh
arco-graphd cli config.json plan call corpus_sequence '{"vault":"plan","sequence":"registro/arco-ken","after":1,"limit":1}'
```
```text
{"documents":[{"document":4,"key":"plan/registro/2","number":2,"title":"riga 2","version_revision":2}],"next_after":2,"revision":3,"sequence":"registro/arco-ken"}
```

- **Solo su `main`.** In un altro ramo la richiesta è rifiutata: `sequences are only on the main branch`.
- **Permessi e storia.** Un numero il cui documento la sessione non vede viene saltato; con `revision` si leggono i numeri dati fino ad allora.
- **Cancellazione.** `corpus_purge` toglie anche il numero del documento; il numero resta usato e non torna.
- **Export e restore.** Il pacchetto porta le sequenze (ultimo numero e numeri dei documenti esportati). Il restore le ricrea nel ramo di import, sotto lo stesso spazio dei nomi delle chiavi (la risposta di `restore` le elenca in `sequences` e, dopo la v0.11.0, in `sequence_names` con il nome di origine accanto a quello ripristinato; un nome troppo lungo per stare sotto lo spazio dei nomi diventa `<spazio>/h/<blake3 del nome>`); dopo il merge la numerazione riprende dall'ultimo numero. Un ripristino interrotto a metà lascia un ramo `arcopack` attivo senza la nota `completo: …`: l'elenco dei rami lo segna `incomplete`, il merge lo rifiuta, si scarta e si rifà il ripristino. Un pacchetto con sequenze non si ripristina con la v0.6.0 o precedenti (`unknown field sequences`); uno senza sequenze sì.
- **Con la v0.6.0** il vault si riapre e i documenti numerati si leggono come gli altri; il programma nuovo continua la numerazione. Ma un `corpus_purge` fatto con la v0.6.0 non toglie il numero del documento: la chiave resta nella sequenza (non il contenuto) e la lettura la salta.

#### Ripristinare una sequenza da un altro archivio (dopo la v0.10.0, G7)

Stato: **sul ramo `claude/plan-in-graph`, non ancora rilasciato.**

Serve a chi sposta in graph un registro che ha già i suoi numeri, come plan da SQLite (blocco 18). Le righe si scrivono con il numero già nella chiave (`plan/registro/3`), senza `sequence`. Poi `corpus_sequence_restore`, che è un metodo di **gestione**, ricrea la sequenza: le righe restano quelle e la riga successiva numerata prende `last + 1`.

```sh
arco-graphd cli config.json plan call corpus_sequence_restore '{"vault":"plan","sequence":"plan/registro","last":7,"entries":[{"number":3,"key":"plan/registro/3"},{"number":5,"key":"plan/registro/5"},{"number":7,"key":"plan/registro/7"}]}'
```
```text
{"branch":0,"entries":3,"last":7,"revision":2,"sequence":"plan/registro"}
```

- **`entries`.** I numeri da 1 a `last` e le chiavi che li hanno presi. I numeri che mancano restano buchi: `corpus_sequence` li salta.
- **Rifiuti**, gli stessi del ripristino da un pacchetto, e nessuno scrive niente:
  - la sequenza c'è già nel ramo: `the sequence already exists in this branch`;
  - un numero è 0 o sopra `last`: `a sequence number is outside its counter`;
  - una chiave non è un documento del ramo: `a sequence entry names a missing document`;
  - lo stesso numero compare due volte in `entries`: `sequence number <n> appears twice in entries`, perché resterebbe solo l'ultima chiave;
  - la stessa chiave compare sotto due numeri: `key <chiave> appears twice in entries`, perché lo stesso documento starebbe due volte nella sequenza;
  - `last` è 0: `last must be at least 1: there is nothing to restore` (senza questo controllo, lo stesso ripristino vuoto passerebbe ogni volta, ognuna con una revisione vuota);
  - un campo sconosciuto, anche dentro una voce di `entries`.
- **`branch`** (predefinito 0, cioè `main`). Le transazioni numerano solo su `main`, quindi si ripristina lì.
- **Le voci non hanno un tetto proprio:** le limita solo la grandezza della richiesta (`max_request_bytes`). Un registro di migliaia di righe passa in una chiamata.

### Campi, indice per valore e `corpus_select` (dalla v0.8.0)

Stato: **dalla v0.8.0** ([nota di rilascio](rilascio-v0.8.0.md)), terzo pezzo di P01.

Un documento può dire quale entità descrive (`subject`) e darle dei campi (`fields`): testo, intero, booleano o `null`. Sia `corpus_import` sia le operazioni di `corpus_transaction` li accettano nel `document`:

```json
{"key":"plan/arco-ken/task/E-42","title":"E-42", …,
 "subject":{"kind":"task","name":"E-42"},
 "fields":{"stato":"aperto","priorita":2,"bloccato":false}}
```

- I campi appartengono alla versione: cambiare lo stato vuol dire scrivere una versione nuova (anche con `expected`). Con `revision` si legge com'era. Un documento identico, campi compresi, non viene riscritto.
- `fields` senza `subject` è rifiutato (`document fields need a subject`); un numero con la virgola anche. Il soggetto si risolve come le entità delle asserzioni (stesso anello e scope del documento).
- In un documento numerato (`sequence`), un campo che vale esattamente `"{n}"` diventa il numero intero; `{n}` dentro un testo più lungo diventa le sue cifre.
- `corpus_document` restituisce anche `subject` e `fields`, quando ci sono.

**Indice.** Nella voce del vault, `"field_indexes": ["stato","priorita"]` dichiara i campi da indicizzare. Al montaggio arco-graphd costruisce l'indice dei campi dichiarati da poco, leggendo i documenti già scritti; poi lo tiene aggiornato a ogni scrittura. Un campo non dichiarato si filtra lo stesso, leggendo i documenti del tipo richiesto: la risposta è completa ma più lenta, e lo dice in `unindexed`.

**In un vault creato prima** (per esempio con la v0.7.0): si aggiunge `field_indexes` alla sua voce e si riavvia; poi si scrive una versione nuova di ogni documento che deve avere campi, con la stessa chiave, `subject` e `fields`. I documenti scritti prima non hanno soggetto, quindi non compaiono in `corpus_select` finché non hanno una versione con `subject`. [Passi provati](rilascio-v0.8.0.md#dichiarare-i-campi-in-un-vault-creato-prima)

**`corpus_select`.** Le entità di un tipo (`kind`, obbligatorio: quelle che un documento visibile e attivo descrive come `subject`) che soddisfano una condizione, in ordine di UID, a pagine.

```json
{"vault":"plan","kind":"task",
 "where":{"all":[{"field":"stato","equals":"aperto"},
                 {"related":"affidato_a","to":{"kind":"persona","name":"Etzel"}},
                 {"related":"appartiene_a","to":{"kind":"progetto","name":"arco-ken"}}]},
 "fields":["stato","priorita"],"limit":200}
```
```text
{"kind":"task","revision":12,"next_after":57,
 "entities":[{"uid":41,"kind":"task","name":"E-42",
   "sources":[{"key":"plan/arco-ken/task/E-42","document":40,"version_revision":9,"fields":{"priorita":2,"stato":"aperto"}}]}, …]}
```

- Condizioni: `all`, `any`, `not`; `{"field":…,"equals":…}`; `{"related":predicato,"to":entità}` (chi ha quella relazione verso l'entità) oppure `"from"` (l'altra direzione). `not` vale rispetto alle entità del tipo. Senza `where` si hanno tutte le entità del tipo.
- `fields` sceglie i campi da restituire; senza, tutti. Ogni entità ha in `sources` i documenti attivi che la descrivono. Se sono più di uno, l'entità ha un valore quando almeno uno di loro lo dà.
- Pagine: `limit` fino a `limits.relations` (predefinito 100); finché c'è `next_after`, lo si ripassa come `after` con la stessa `revision`.
- Permessi: si contano solo i documenti e le entità che la sessione vede; un'entità nascosta non compare e non pesa sui conteggi.

**`corpus_field_values`.** I valori di un campo con il numero di entità che hanno ciascuno, dal più frequente: `{"vault":"plan","field":"stato"}` risponde `{"field":"stato","indexed":true,"values":[{"value":"aperto","entities":2044}, …]}`. Con `kind` conta solo le entità di quel tipo; per un campo non indicizzato `kind` è obbligatorio.

- **Rami, merge e cancellazione.** I campi seguono la versione del documento: in un ramo si vedono quelli del ramo, il merge li porta su `main`, `corpus_purge` li toglie con il documento (e toglie il soggetto se nessun altro lo nomina).
- **Export e restore.** Il pacchetto porta soggetto e campi di ogni documento (campo `fields`). Un pacchetto con campi non si ripristina con la v0.7.0 o precedenti (`unknown field fields`).
- **Con la v0.7.0** il vault si riapre e i documenti si leggono come prima, senza campi; la sua configurazione non deve avere `field_indexes`, che la v0.7.0 rifiuta (`unknown field field_indexes`). Due cose la v0.7.0 non le sa fare: un documento che cambia con la v0.7.0 ha una versione nuova senza campi (un reimport identico invece non scrive niente e i campi restano); un `corpus_purge` fatto con la v0.7.0 lascia sul disco soggetto e campi del documento (nessuna chiamata li restituisce, perché il documento non c'è più; si tolgono con export e restore in un vault nuovo).

### Dalla domanda alla fonte di una decisione

Dalla v0.2.0, il metodo sperimentale `corpus_knowledge_path` cerca i passaggi con E5 locale e segue le relazioni documentali attive nella vista del lettore.

**Dalla v0.9.0 E5 è uno strumento esterno** ([nota di rilascio](rilascio-v0.9.0.md)), il plugin `arco-e5`, collegato con il [connettore](connettore.md). graph resta solo Rust e non avvia più Python. Lo strumento si dichiara una volta in `connectors`, alla radice della configurazione; il vault lo nomina in `semantic.connector`. I percorsi relativi si risolvono rispetto al file di configurazione.

```json
{
  "connectors": {"e5": {"command": "plugins/arco-e5.exe", "args": ["--model", "models/multilingual-e5-small"]}},
  "vaults": {"prova": {"path": "prova", "durability": "sync_all",
                       "semantic": {"connector": "e5", "timeout_secs": 120}}}
}
```

- **Cambio rispetto alla v0.8.0:** `semantic.python` e `semantic.model` non esistono più. Una configurazione che li ha non si avvia e lo dice: `semantic.python and semantic.model are no longer supported: declare the encoder in connectors and name it in semantic.connector`. Il modello ora è un argomento del plugin (`--model`).
- **Chi fa cosa:** lo strumento trasforma i testi in vettori e basta. Quali passaggi può vedere (solo quelli visibili alla sessione), la cache dei vettori nel vault, il controllo di ogni vettore ricevuto, il coseno, la classifica e il timeout sono di graph.
- **Avvio:** lo strumento parte alla prima ricerca con passaggi da classificare e resta acceso per le domande successive dello stesso processo HTTP o MCP. Ogni invocazione separata della CLI avvia un nuovo processo, quindi anche lo strumento. Un vault vuoto o una vista senza passaggi non lo avviano. Una domanda per volta per vault.
- **Timeout:** `timeout_secs` (1–86.400, predefinito 120) vale per tutta la chiamata, codifica compresa. graph manda i testi a blocchi di 64 e controlla il tempo a ogni blocco. Allo scadere la chiamata risponde `local C1 encoder timed out` e lo strumento viene chiuso; i blocchi già codificati restano nella cache, quindi la chiamata successiva riparte da lì.
- **Errori:** un programma che manca o non risponde al protocollo dà `cannot start the local C1 connector; check its configuration`; un errore o una risposta non valida durante la codifica dà `local C1 inference failed`. Le parole dello strumento vanno solo nel log di arco-graphd, mai ai client: potrebbero citare i testi.
- **Il plugin `arco-e5`**: modelli Hugging Face `bert` (E5 small) o `xlm-roberta` (E5 base) con `config.json`, `model.safetensors`, `tokenizer.json`; prefissi `query: ` e `passage: `, testi troncati a `max_seq_length` (da `sentence_bert_config.json`, altrimenti 512 token); usa tutti i core e i vettori non cambiano col numero di thread. [Come si compila e si prova](../plugins/arco-e5/README.md)
- **Provato** con E5 small (revisione `614241f`) contro le classifiche congelate di sentence-transformers del pilota R08: 32 domande su 32 hanno le prime 50 risposte identiche. E5 base non è ancora provato.

Lo strumento mantiene il modello in memoria; graph mantiene in RAM i vettori dell'ultima vista interrogata e, con la cache persistente, li scrive come float32 in Fjall, separati per vault. A ogni ricerca il servizio identifica i passaggi ammessi dal ramo, dalla revisione e dai permessi. Riusa i vettori dei testi identici e ricostruisce le occorrenze con UID e citazioni distinti. Dopo il riavvio rilegge dalla cache i passaggi già codificati e allo strumento chiede solo la domanda e i testi nuovi. Una vista vuota svuota la matrice in memoria. [Collaudo dei riavvii](risultati-persistenza-embedding-r08.md)

La cache persistente è attiva per impostazione predefinita. Con `"persistent_cache":false` dentro `semantic`, il servizio usa solo la RAM e conserva sul disco gli eventuali vettori già memorizzati. I vettori sono separati per **spazio dei nomi**, l'impronta che lo strumento dichiara all'avvio: per `arco-e5` comprende i byte del modello e del tokenizer, i prefissi, la lunghezza, le versioni delle librerie e le funzioni della CPU. Se l'impronta cambia, i passaggi si ricodificano alla prima lettura. `arco-e5` 0.1.0 ha la stessa impronta del codificatore nel processo provato nel ramo di sviluppo, quindi ne riusa la cache.

Il keyspace contiene digest e vettori dei passaggi e segue la durabilità del vault. Le query, gli estratti, i permessi e i risultati della ricerca restano fuori dalla cache su disco. Gli import da soli non la popolano. Le sostituzioni e i ritiri agiscono subito sulla vista, mentre le righe derivate rimangono disponibili per i testi ancora visibili nello storico. I vecchi vettori e i namespace di modelli sostituiti occupano spazio fino a una futura manutenzione. Lo snapshot `.arcopack` trasferisce i dati del grafo: nel vault ripristinato la cache viene ricostruita al primo utilizzo.

```sh
arco-graphd cli config.json lettore call corpus_knowledge_path \
  '{"vault":"prova","query":"Quale rimedio fu adottato dopo l’allagamento?","limit":3}'
```

La risposta indica la revisione interrogata. Ogni elemento di `hits` contiene il passaggio, la sua posizione nel documento, la revisione della fonte e il coseno `score`. Il limite predefinito è 5 passaggi, con valori ammessi da 1 a 20. Per ripetere una lettura, specifica `branch` e `revision`.

- `paths[].anchor` riporta una tripla attestata nel segmento restituito. Quando disponibile, `next` riporta una seconda tripla in uscita dall’entità `via_uid`, che può essere il soggetto o l’oggetto della prima. Leggi il verso e il predicato di ciascuna tripla. Le due fonti possono appartenere a documenti diversi.
- Ogni arco porta le proprie `sources`. Per leggere l’originale, passa `uid: source.document`, `branch: source.branch` e `revision: source.revision` a `get_raw_blob`. Usa `location` e `segment` per ritrovare il passaggio. L’eventuale `native` espone i metadati della tripla nativa e la sua citazione.
- `paths: []` indica che il passaggio trovato manca di un’asserzione documentale attiva e visibile. Un arco con `next: null` ha prova diretta ma nessun proseguimento esposto. Il metodo restituisce fino a 16 percorsi per passaggio. Il modello ordina i testi, mentre il grafo fornisce predicati, identità e prove.

### Scegliere le regole di estrazione

Il campo opzionale `extraction_profile` appartiene al singolo vault nella configurazione del servizio. Per esempio, una voce con `"extraction_profile": "structural"` usa la segmentazione e legge le relazioni dichiarate nelle tabelle. In Markdown l’intestazione è `| Subject | Predicate | Object |` oppure `| Soggetto | Relazione | Oggetto |`. Ciascun estremo ha la forma `tipo: nome`. Il parser riconosce le tabelle anche nelle righe di un foglio e nelle pagine PDF con testo delimitato da barre verticali. Nei TXT il profilo strutturale conserva le righe per la ricerca.

Il binario standard usa `compatibility` come valore predefinito. Questo profilo aggiunge le regole del pilota per elettronica e pinout, prosa software, protocolli e record bancari RiBa/CBI. Per distribuire il solo estrattore strutturale, compilare con `cargo build --locked --release -p arco-graphd --no-default-features`. In questa build il valore predefinito diventa `structural`. Una configurazione che richiede esplicitamente un profilo non disponibile produce un errore al caricamento. [Prova su domini nuovi e indicazioni per estendere le regole](risultati-estrazione-r03.md)

`import`, `derive` e la lettura delle modifiche locali da parte di `sync` usano il profilo configurato. Per ricalcolare le relazioni di un originale esistente, richiamare `import` o `derive` con la stessa chiave, classificazione e nome del file. Una modifica alle asserzioni crea una revisione. Cambiare soltanto la configurazione lascia consultabile lo storico e un file sincronizzato con byte identici risulta ancora `current`. La chiamata JSON `corpus_import` accetta segmenti e asserzioni già elaborati dal chiamante.

### Collegamenti fra documenti Markdown

Usa come chiave il percorso logico del documento, per esempio `officina/procedure/ispezione.md`. Il primo componente identifica la pubblicazione. Due pubblicazioni nello stesso vault possono così avere ciascuna un manuale chiamato `Freni.md`. I collegamenti Markdown sono relativi alla cartella della fonte. Un wikilink come `[[Freni#Manutenzione|guida]]` cerca il titolo del file nella pubblicazione. Se il lettore vede due file con quel titolo, il rinvio per titolo rimane in sospeso. Un percorso esplicito permette di distinguerli.

```sh
arco-graphd cli config.json operatore import prova 0 officina/procedure/ispezione.md ./ispezione.md public 0
arco-graphd cli config.json operatore import prova 0 officina/manuali/Freni.md ./Freni.md public 0
arco-graphd cli config.json lettore call corpus_document_links '{"vault":"prova","target_key":"officina/manuali/Freni.md"}'
```

Il primo file può citare il secondo prima che sia importato. Dopo il secondo import la risposta indica chiave e UID dei due documenti, riga fisica (a partire da 1), ramo e revisione della fonte. Per aprire l’originale citato si possono passare `source_branch`, `source_revision` e `source_uid` a `get_raw_blob`. Per leggere la situazione precedente si passa `revision` alla query. La scorciatoia `document-links VAULT BRANCH [REVISION]` restituisce una riga per citazione su un massimo di 1.000 coppie. La chiamata JSON accetta anche `source_key`, `target_key` e `limit` (50 coppie per impostazione predefinita).

Il predicato `references_document` si può usare in `graph_traverse`, `graph_pattern_intersect`, `corpus_traverse` e `corpus_relations`. Il verso va dal documento che cita al documento citato. Identifica un rinvio scritto nella fonte. Il lettore deve avere accesso a entrambi i documenti nella vista richiesta.

L’import da file riconosce automaticamente il formato Markdown. Con JSON o MCP, aggiungere `"document_format":"markdown"` alla chiamata `corpus_import` per ricavare i rinvii dai byte UTF-8 dell’originale. I vecchi vault acquisiscono i nuovi rinvii quando si reimportano i Markdown interessati. Per le schede comando in stile tldr si può impostare `"document_reference_profile":"tldr"` nel singolo vault. Questo aggiunge i comandi citati nella descrizione iniziale di una scheda con intestazione corrispondente al nome del file. Il valore predefinito è `structural`. [Prova su 30 manuali](risultati-rinvii-documentali-r09.md)

Quando il lettore PDF Rust fallisce, il programma può usare `pdftotext` da Poppler tramite stdin. La similarità confronta conteggi di termini quantizzati con hashing. I risultati dipendono dai documenti visibili allo snapshot della sessione. [Prova su OneDrive](risultati-estrazione-prosa.md) · [Misure del pilota in tre ambiti](risultati-estrazione-multi-ambito.md)

Trigrammi, testo normalizzato e vettori vengono conservati in Fjall con la versione del documento. Import e sostituzioni pubblicano l’indice nello stesso commit. Il ritiro del nodo documento tramite `Vault::delete_node_on` lo esclude dalle viste successive. I fork e le revisioni precedenti conservano le proprie fonti, incluse le coordinate delle citazioni.

Per un vault creato con una versione precedente, eseguire una volta il comando locale con una sessione di gestione, mentre il vault è smontato dagli altri processi.

```sh
arco-graphd cli config.json operatore reindex-search prova
```

Il comando prepara tutte le versioni conservate, si può ripetere e non crea revisioni. Una versione storica ancora priva dell’indice rimane ricercabile tramite ricostruzione in memoria. [Misure e verifiche sul corpus locale](./risultati-indice-ricerca.md)

## Originali grandi e compressi

Sul ramo `dev` un vault può conservare originali grandi, per esempio le mail `.eml` con gli allegati, e comprimerli al massimo dopo l'ingestione. Le parti sono sperimentali. [Contratto](contratto-consumatori.md#sperimentale)

```json
{
  "max_request_bytes": 134217728,
  "vaults": {
    "posta": {
      "path": "vault-posta", "durability": "buffer", "create": true,
      "originals_compression": {"codec": "brotli", "level": 11},
      "native_text_max_bytes": 16384
    }
  }
}
```

- `max_request_bytes` vale per l'intero file e limita una richiesta JSON-RPC su stdio e HTTP locale, da 1 KiB a 1 GiB. Il valore predefinito resta 2 MiB. Una riga stdio troppo grande riceve l'errore `-32600` `request exceeds max_request_bytes` e la sessione continua.
- In `corpus_import` il documento può portare l'originale in `original_base64` (base64 standard) invece della lista di byte `original`. Uno solo dei due campi è ammesso. Il base64 occupa circa un terzo in più dei byte, la lista circa quattro volte.
- `originals_compression` sceglie il codec e il livello: `brotli` da 0 a 11 (predefinito 11) oppure `xz` da 0 a 9 (predefinito 9). Entrambi sono scritti in Rust puro. L'ingestione salva comunque l'originale in LZ4 e non rallenta. Nei processi che restano aperti (`stdio`, `http`, `https`) un lavoro in background per ogni vault montato sposta gli originali nel codec scelto, a gruppi di 64, ciascuno con un batch atomico. Un originale che il codec non riduce viene conservato così com'è. Ogni lettura decomprime e verifica lunghezza e BLAKE3. Lo smontaggio ferma il lavoro, e un'interruzione lascia ogni originale leggibile.
- La CLI non avvia il lavoro in background. `vault_pack_originals` (permesso `manage`, `max` facoltativo) comprime subito e restituisce quanti originali ha spostato, i byte prima e dopo e `done`.
- `vault_status` riporta in `originals` il codec configurato e, se il vault è montato nel processo, l'avanzamento (`packed`, `stored`, `raw_bytes`, `packed_bytes`, `done`, `error`).
- `native_text_max_bytes` esclude dalla copia di testo normalizzato gli originali più grandi della soglia. La ricerca nativa per sottostringa (`Pattern::Text`, `corpus_search` con `include_native`) non li vede più. I passaggi dei documenti e `get_raw_blob` restano invariati. Senza il campo ogni originale UTF-8 ha la sua copia, come prima.
- `full_active_set_recompute` (predefinito `false`): con `true` l'insieme delle versioni attive si rilegge per intero a ogni revisione nuova, invece di aggiornare quello di una revisione precedente. Serve a confrontare i due modi; le risposte sono le stesse.
  / `full_active_set_recompute` (default `false`): when `true` the set of active versions is read in full at every new revision instead of being updated from an earlier one. For comparing the two; answers are the same.

Mentre gli originali vengono spostati, il disco occupa temporaneamente anche le copie LZ4 e il journal. Fjall le libera con le compattazioni successive. Se l'originale di un documento è un `.eml`, le righe citate dai passaggi si riferiscono al testo normalizzato inviato dal chiamante e non alle righe del file `.eml`. [Prova sulla casella analizzata](../crates/arco-bench/scripts/mail_originals.py)

## Limiti, pagine successive ed errori (dalla v0.5.0)

Ogni limite operativo si imposta dalla configurazione, con i valori della v0.4.0 come predefiniti: blocco `limits` alla radice, `originals_compression.threads`, `semantic.timeout_secs`, campi di `https` e `federation.limits`. Le chiamate con un tetto accettano `offset` e rispondono con `next_offset` finché ci sono altri risultati. Elenco completo, intervalli e costo delle pagine: [limiti.md](limiti.md).

La CLI stampa il messaggio dell'errore, lo stesso testo che riceve un chiamante MCP o JSON-RPC: per esempio `Error: graph mutation exceeds the branch access policy` invece di `Error: AclBranchViolation`, e `Error: vault not authorized` senza virgolette. Il codice di uscita resta 1.

## Cancellare un documento e controllare un vault

Più chiavi insieme: `{"vault","keys":[…]}` le toglie con una sola scrittura atomica e una sola compattazione (tutto o niente: una chiave sconosciuta o un arco nativo rifiuta l'intero elenco, e niente è tolto). Si passa `key` oppure `keys`. / Several keys at once: `{"vault","keys":[…]}` removes them with one atomic write and one compaction (all or nothing: an unknown key or a native edge refuses the whole list). Give `key` or `keys`.

`corpus_purge` (`{"vault","key"}`, solo con permesso di gestione) toglie una chiave di documento da ogni ramo, revisione ed export, con le entità nominate solo da lei. `arco-graphd cli CONFIG SESSIONE verify VAULT` legge ogni voce del vault e ricontrolla gli originali. Che cosa resta sul disco e come ricostruire il vault senza nessun byte: [cancellazione.md](cancellazione.md). Dalla v0.4.0.

**Molte chiavi insieme.** `corpus_purge` accetta `keys` al posto di `key`: una scrittura e una compattazione, tutto o niente. Dalla riga di comando i parametri si possono leggere da un file, `arco-graphd cli CONFIG SESSIONE call corpus_purge @purge.json` (`{"vault":"…","keys":["…"]}`), per elenchi che non stanno sulla riga di comando; vale per ogni `call`. La risposta ripete le chiavi: con elenchi lunghi mandarla in un file. Un vault con `keep_history` rifiuta il purge anche da qui: per compattare si lavora su una **copia**, con il servizio fermo e una configurazione temporanea senza `keep_history`; l'originale non si tocca.

*English:* `corpus_purge` takes `keys` for many documents at once (one write, one compaction, all or nothing). `call METHOD @file` reads the parameters of any call from a file. A vault with `keep_history` refuses the purge: compact a copy, with the service stopped and a temporary configuration without it.

### Ricostruire un vault: `cli rebuild` (G13)

Dopo la v0.10.0, sul ramo `claude/plan-in-graph`, non ancora rilasciato.

```text
arco-graphd cli config.json ken rebuild compiti ./vault-compiti-nuovo
```

1. Da una sola fotografia, il comando copia ogni voce di ogni keyspace del vault, chiave e valore come sono, in un vault nuovo. La destinazione non deve esistere.
2. Rilegge la copia e la confronta voce per voce con la stessa fotografia.
3. Apre la copia come vault e la passa a `verify`.

**Che cosa resta uguale.** Chiavi dei documenti, UID, numeri, revisioni, storia, rami, sequenze, scope e originali. Cambia solo il formato interno delle tabelle: è quello di oggi, a blocchi piccoli (G10).

**Che cosa non tocca.** Il vault di partenza.

**Il risultato.** La risposta dice voci e byte per keyspace, `rebuild.ok`, `rebuild.difference` (la prima differenza, se c'è), `verify` e `ok`. Se la copia non è uguale, il comando esce con 1.

**Quando si fa.** Solo a servizio fermo; in Ken, `service stop --maintenance`. Il rifiuto `vault is in use by another process` arriva solo se un arco-graphd ha già montato il vault: un servizio acceso che non lo ha ancora montato (si monta alla prima chiamata) non si vede: finita la copia può montarlo e scriverci, e quelle scritture restano nel vault vecchio, che poi si toglie. Per questo non basta che il comando passi.

**Dopo.** Si ferma il servizio, si mette la cartella nuova in `path` (o si scambiano le cartelle) e si riavvia.

**Quanto costa.** Sul vault di prova da 202 MB, con 2,5 milioni di voci nel corpus, ci ha messo 15 s ([misure](prova-carico-g6.md#g13-cli-rebuild-la-ricostruzione-voce-per-voce)).

**Purge.** La copia ha solo le voci vive, quindi dopo un `corpus_purge` non porta i byte che restano nel giornale e nei file blob ([cancellazione.md](cancellazione.md)).

## Sincronizzazione e portabilità

```sh
arco-graphd cli config.json operatore sync prova 0 scheda-a ./scheda.md ./scheda.sync.json public 0
arco-graphd cli config.json operatore export prova 0 ./prova.arcopack organizzazione-prova
arco-graphd cli config.json operatore restore prova 0 ./prova.arcopack ./scope-map.json
```

`sync` opera una volta. Un intervallo in secondi abilita il controllo periodico. Due modifiche divergenti producono un conflitto. L’originale conserva BOM e CRLF. Lo stato è legato al vault, al ramo, all’identificatore e al percorso del documento.

Il pacchetto esporta uno snapshot autorizzato con originali verificati da hash, nodi, archi nativi, citazioni e proiezioni. Il ripristino usa nuovi UID locali in un ramo dedicato. Il metodo `scope_register` registra i nomi in un vault con permesso di gestione. La mappa degli scope usa un oggetto JSON `{"scopes":{}}`. Gli scope senza mapping ricevono un compartimento di quarantena. I mapping espliciti puntano a scope già registrati e autorizzati. Le citazioni sono rimappate alla copia locale della fonte. I riferimenti a originali esterni allo snapshot e i metadati nativi privi di un formato di ripristino causano il rifiuto dell’esportazione.

Il writer di sviluppo sceglie il formato dalle proprietà degli archi visibili. Un grafo con archi predefiniti usa `arco.snapshot.v2`, comprese le citazioni già supportate da v2. Un arco con stato, confidenza, peso o attributi personalizzati richiede `arco.snapshot.v3`. Il reader di sviluppo ripristina v2 e v3. Il reader precedente rifiuta il pacchetto v3. Entrambi i formati ricreano le entità alla classificazione del documento. Le proiezioni che citano UID di un’altra classificazione restano fuori dal perimetro del trasferimento. [Contratto per i consumatori](contratto-consumatori.md)

Con i rinvii Markdown di R09-LINK, v2/v3 trasferiscono i byte degli originali. Gli alias e i selettori che risolvono `references_document` rimangono nel vault di origine. Un ripristino del solo pacchetto perde questa proiezione, compresi i rinvii ancora in attesa di un destinatario.

## Leggere la cartella di uno strato con altri strumenti

Chi legge la cartella di uno strato con strumenti diversi da arco-graph usa il commit di git e non i file di lavoro: durante una pubblicazione, fra i due rinomini, `conoscenza/` può mancare. `layer-sync`, `layer-subscribe` e `layer-check` leggono comunque la generazione intera.

## Copia di uno strato in sola lettura

Sul computer che non pubblica uno strato, il vault iscritto non si scrive: ogni scrittura risponde `layer_read_only` e nomina il quaderno. Si scrive nel quaderno; la copia si aggiorna con `layer-sync`. Il segno sta nei dati del vault; una versione precedente di arco-graph non lo conosce e scrive. Dettagli: [contratto degli strati](contratto-strati-distribuiti.md).

## Read-only copy of a layer

On a computer that does not publish a layer, the subscribed vault is not written: every write answers `layer_read_only` and names the notebook. Write in the notebook; the copy is updated by `layer-sync`. The mark is in the data of the vault; an earlier arco-graph does not know it and writes. Details: [layer contract](distributed-layers-contract.md).

## Reading a layer folder with other tools

Read a layer folder with tools other than arco-graph from the git commit, not from the working files: during a publication, between the two renames, `conoscenza/` may be missing. `layer-sync`, `layer-subscribe` and `layer-check` still read a whole generation.
