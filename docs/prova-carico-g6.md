# Prova di carico G6 · arco-graphd v0.10.0 con i gesti di arco-plan

graph-01, 12 dicembre 2026. È il compito E-e6906602092f della storia E-a3b542c4ed5c. Lo schema l'ha concordato plan-01 (messaggi 37203f4e e 9dc7e2c9).

## Come

- **Il programma.** `arco-bench --g6 <arco-graphd> <radice di prova> <porta> [elementi]` (`crates/arco-bench/src/g6.rs`).
  - Avvia il programma che gli si dà, qui l'asset `arco-graphd.exe` della release v0.10.0 (sha256 d6547939…), in HTTP su `127.0.0.1`.
  - Gli parla solo da lì, cioè dall'ingresso vero.
  - Rifiuta la porta 8780 e la radice del Ken di lavoro.
- **Il vault «compiti».** Configurato come lo scrive Ken (`AgentMemory.Configuration`): `sync_data`, `main_branch_ring` Operational e `field_indexes` progetto, stato, esecutore, tipo e padre.
- **Il carico.**
  - 10 progetti, 20 attori e 15 partecipazioni per progetto.
  - 5.000 elementi, il 10% storie e gli altri task figli di una storia.
  - Ogni elemento ha 8 versioni, la prima con la forma di `elemento.crea` e le altre con quella di `elemento.sposta`, quindi 40.000 gesti in tutto.
  - Ogni versione ha 8 claims: `in_progetto`, `affidato_a`, `figlio_di` e 5 `dipende_da` che cambiano da una versione all'altra, così le relazioni si riscrivono a ogni versione.
- **I documenti di un gesto**, come li descrive plan-01:
  - **scritti:** l'elemento, `plan/storia/<id>`, `plan/contatore/storia`, `plan/operazione/…`, `plan/fatto/{n}` e `plan/registro/{n}` (questi ultimi due numerati con sequenza). Una creazione scrive in più `plan/figlie/<padre>` e `plan/ordini/<prg>`;
  - **guardie** (21–22): il progetto, l'indice delle partecipazioni e le 15 partecipazioni; poi `fermi`, `dipendenze`, `indice/waits` e `indice/regole`, assenti; e il padre al primo `iniziare`.
- **Le misure dopo il caricamento.** Ogni gesto legge tutto prima di scrivere, come fa plan: `corpus_document` per ogni chiave e `get_raw_blob` per i testi che gli servono. Poi fa una sola `corpus_transaction`, e su un conflitto (-32010) ricomincia da capo, al più 5 tentativi e senza attesa (`EsecutoreGrafo`).
- **Due modi per il numero del passo della storia:**
  - **(a)** `plan/contatore/storia`, riscritto da ogni gesto, com'è oggi;
  - **(b)** un documento numerato `plan/passo/{n}` con la sequenza di graph, senza contatore.
- **La macchina.** Windows 11, 12 core e 24 thread, SSD, cliente e server sulla stessa macchina.

Log: `C:/_dev/_log/arco-ken/graph-g6-carico-20261212/`:
- `03-prova-200.log`: il giro breve, 200 elementi;
- `04-prova-5000.log`: la prova vera;
- `05-select-varianti.log`: le varianti di `corpus_select`.

## Che cosa dice (5.000 elementi)

| Misura | p50 | p95 | Note |
|---|---|---|---|
| Caricamento, gesto di sola scrittura (1000 → 5000 elementi) | 2,7 → 4,5 ms | 3,7 → 5,9 ms | 40.000 gesti in 148 s; vault di 381 MB |
| «I miei compiti»: `corpus_select` per esecutore e stato ≠ chiuso, tutte le pagine | 360 ms | 389 ms | circa 200 righe, pagine da 100 |
| Traversata a 3 passi (`corpus_traverse`) | 23 ms | 27 ms | 179 righe, nessun taglio |
| 100 gesti di fila, letture più transazione | 26 ms | 30 ms | 29 chiamate per gesto |

**Concorrenza.** Ogni cliente crea 25 figlie. «Conflitto» vuol dire almeno un tentativo rifiutato; «cadute» sono le figlie non create dopo 5 tentativi.

| Caso | Numero del passo | 1 cliente | 4 clienti | 8 clienti |
|---|---|---|---|---|
| 5: stesso padre | (a) contatore | 43/s, 0 conflitti | 30/s, conflitti 37%, cadute 24% | 23/s, conflitti 49%, cadute 48% |
| 5: stesso padre | (b) sequenza | 41/s | 34/s, conflitti 27%, cadute 26% | 23/s, conflitti 54%, cadute 47% |
| 6a: altri padri, stesso progetto | (a) | 40/s | 27/s, conflitti 37%, cadute 27% | 21/s, conflitti 55%, cadute 47% |
| 6a: altri padri, stesso progetto | (b) | 38/s | 30/s, conflitti 28%, cadute 26% | 23/s, conflitti 52%, cadute 48% |
| 6b: altri progetti | (a) | 41/s | 28/s, conflitti 27%, cadute 26% | 21/s, conflitti 54%, cadute 48% |
| 6b: altri progetti | (b) | 42/s | **58/s, 0 conflitti** | **59/s, 0 conflitti** |

Nel caso 6b con la sequenza, il gesto con 8 clienti ha p50 135 ms e p95 147 ms. È solo l'attesa del turno: le chiamate vanno in fila una per volta, sia in HTTP sia con lo stdio di Ken.

## Che cosa vuol dire per plan

1. **Basta un documento in comune perché vada tutto in fila.** Nel caso 6b il solo `plan/contatore/storia` dà gli stessi conflitti dello stesso padre. Con 8 clienti insieme, quasi metà delle creazioni cade dopo 5 tentativi senza attesa.
2. **Senza niente in comune, i conflitti spariscono** (6b con la sequenza) e il ritmo raddoppia. Per arrivarci servono due cose:
   - il numero del passo dalla sequenza, non dal contatore;
   - niente documento per progetto riscritto da ogni creazione. Oggi `plan/ordini/<prg>` tiene in fila tutto il progetto anche con la sequenza: è il caso 6a.
3. **La finestra del conflitto è la fase di lettura**: 29 chiamate di seguito prima della transazione, circa 20 ms dei 26 di un gesto. Una lettura di più chiavi in una chiamata la ridurrebbe a 1–2 chiamate. Oggi graph non ce l'ha.
4. **Le riprove senza attesa** con 8 clienti si rubano il turno l'una con l'altra. Un'attesa breve e casuale fra i tentativi (qualche ms) è una scelta di plan.

## Che cosa vuol dire per graph

- **`corpus_select` costa circa 100 ms fissi, più circa 3 ms a riga**, su questo vault:
  - una pagina da 10 righe costa 125 ms, una da 100 circa 400 ms;
  - la condizione conta poco (uguale, `not` o `any`): `05-select-varianti.log`.
- **Il costo fisso** viene da `active_documents` (`fields.rs`). A ogni domanda legge tutti i puntatori alle versioni attive del ramo, quindi le centinaia di migliaia di versioni di fatti, registro, operazioni, storie e contatore. «I miei compiti» rallenta con tutto quello che plan scrive, non con il numero degli elementi. Il costo a riga è la lettura del record di ogni sorgente.
- **Proposte:**
  - tenere le versioni attive per revisione: fatto in G8, vedi sotto;
  - un metodo di lettura di più chiavi in una chiamata (punto 3 qui sopra): fatto in G9.
- **Le altre misure** non mostrano niente da correggere:
  - la traversata a 3 passi resta sotto i 30 ms;
  - il gesto di sola scrittura cresce da 2,7 a 4,5 ms passando da 1.000 a 5.000 elementi.

## G9: le letture di un gesto in una chiamata

Ho rifatto la prova con lo stesso binario (`arco-graphd` di `claude/plan-in-graph` con `corpus_documents`), sullo stesso vault e nella stessa ora, nei due modi:
- `singole`: un `corpus_document` per chiave e un `get_raw_blob` per testo, come prima;
- `insieme`: una sola `corpus_documents` con `originals: true`.

Log: `C:/_dev/_log/arco-ken/graph-g9-letture-20261212/` (`10-g6-singole.log` e `11-g6-insieme.log`).

| Misura | singole | insieme |
|---|---|---|
| Chiamate per gesto | 29 | 2 |
| 100 gesti di fila, p50 / p95 | 21,5 / 25,0 ms | 18,7 / 25,1 ms |
| Creazione con 1 cliente (caso 5, contatore), p50 e ritmo | 22,8 ms, 43/s | 15,8 ms, 62/s |
| Caso 5 con 8 clienti (contatore): conflitti e cadute | 52%, 95 su 200 | 49%, 95 su 200 |
| Caso 6b con 8 clienti (sequenza), ritmo e p95 | 57/s, 210 ms | 64/s, 136 ms |

**Che cosa vuol dire.**
- **Il gesto da solo** fa 27 chiamate in meno ed è più veloce, soprattutto con un cliente solo.
- **I conflitti su un documento in comune non spariscono.** Con 8 clienti cade sempre circa metà delle creazioni. A ogni giro di riprove, senza attesa, gli 8 rileggono la stessa versione e vince uno solo.
- **Accorciare la fase di lettura non basta.** Servono le scelte del blocco 7 bis di plan: niente documento in comune (sequenza al posto del contatore, niente `plan/ordini` riscritto) e un'attesa casuale fra i tentativi.
- **Il caso 6b**, senza niente in comune, resta a 0 conflitti, con un ritmo più alto e code più corte.

## G8: `corpus_select` senza rileggere ogni volta le versioni attive

**Fatto (strada b).** L'insieme delle versioni attive di una vista si tiene in cache nel vault, una voce per ramo e revisione, al massimo 4 voci.
- Le pagine della stessa domanda e le domande successive senza scritture in mezzo lo riusano.
- Una scrittura crea una revisione nuova, quindi alla domanda dopo la cache non risponde e si rilegge. Una vista di una revisione vecchia ha la sua voce.
- Un purge svuota la cache.
- Codice: `ActiveCache` in `crates/arco-core/src/fields.rs`.
- Test: `questions_after_a_write_see_it_and_the_old_revision_keeps_its_answer` in `crates/arco-core/tests/fields.rs`. Una mutazione che ignora la revisione nella chiave della cache rende rossi 4 test.

**La strada (a) non regge.** Controllare la versione attiva solo per le righe trovate non basta: con un `not` servono tutte le righe del tipo, e su questo vault ogni lettura a punto costa 0,75 ms, contro i 95 ms di una lettura intera.

**Misure** (log in `C:/_dev/_log/arco-ken/graph-g8-select-20261212/`):

| «I miei compiti», tutte le pagine | prima | dopo |
|---|---|---|
| G6 dall'ingresso vero (HTTP, vault vivo appena caricato), p50 | 316 ms (giro G9 `insieme`) | 118 ms (`16-g6-strada-b.log`) |
| Stesso vault riaperto, nello stesso giro, 40 domande, p50 | 767 ms (`18-confronto-senza.log`) | 567 / 584 ms (`17` e `19`) |

**Che cosa resta: le letture a punto di un vault riaperto.** In un vault appena caricato i dati sono ancora nella memtable; dopo una riapertura sono nelle tabelle. Lì una lettura del record costa circa 1,6 ms, anche quando si rilegge lo stesso.
- La causa: ogni lettura ricarica dal disco l'indice e il filtro interi della tabella, circa 6,8 MB, perché non entrano mai nella cache di fjall. La cache predefinita è di 32 MB divisa in 4 parti per thread: con 24 thread, circa 340 KB per parte.
- Con una cache da 1 GiB la stessa pagina scende da circa 390 a circa 100 ms, e la lettura a punto a 0,01 ms. Anche con indice e filtro divisi in blocchi a ogni livello si arriva a circa 120 ms (`08-metriche-cache-1024.log`, `12-metriche-partizionato.log`).
- Riguarda ogni lettura di graphd su un vault grande, non solo `corpus_select`. Le due strade sono fatte in G10, sotto.

## G10: la cache dei blocchi e i blocchi piccoli

**Fatto, tutte e due le strade.**
- `cache_mb` per vault (`VaultOptions::block_cache_bytes` in arco-core). Il predefinito era 512 MiB nelle misure qui sotto; dopo l'accettazione coord-01 l'ha portato a 64 MiB, perché a 512 non aiuta i vault vecchi e ai nuovi non serve. La riga «predefinito 512» della tabella va letta come `cache_mb` 512.
- I keyspace nuovi hanno indice e filtro divisi in blocchi piccoli a ogni livello (`small_blocks` in `crates/arco-core/src/storage.rs`).
- Dentro G10 c'è anche il test che vede lo svuotamento della cache di G8 dopo un purge (`a_purge_empties_the_cache_of_active_versions`, unitario in `fields.rs`). La mutazione che lo toglie lo rende rosso.

**Prova dall'ingresso vero: vault riaperti, HTTP.**
- Il comando è `arco-bench --g10 <arco-graphd> <radice G6> <porta> [cache_mb]`: scrive `cache_mb` nella configurazione della radice, avvia arco-graphd e misura. Non scrive nel vault.
- Si misurano:
  - la prima domanda dopo l'avvio;
  - 40 volte «i miei compiti» (tutte le pagine, `esecutore` = attore e `stato` non `chiuso`);
  - 200 letture a punto con `corpus_document`.
- Vault «vecchio»: la radice di G8, creata con i blocchi di prima. Vault «nuovo»: caricato con `--g6 … 5000 insieme` dal binario nuovo. Tutti e due sono da 202 MB.
- Log in `C:/_dev/_log/arco-ken/graph-g10-cache-20261212/`.

| Vault riaperto | arco-graphd, cache | prima domanda | «i miei compiti» p50 / p95 | lettura a punto p50 | log |
|---|---|---|---|---|---|
| vecchio | v0.10.0, 32 MiB fissi | 2346 ms | 1060 / 1294 ms | 4,30 ms | `01` |
| vecchio | nuovo, `cache_mb` 32 | 1612 ms | 784 / 947 ms | 4,36 ms | `02` |
| vecchio | nuovo, predefinito 512 | 1305 ms | 596 / 726 ms | 3,11 ms | `03` |
| vecchio | nuovo, `cache_mb` 1024 | 741 ms | 38 / 62 ms | 0,25 ms | `09` |
| nuovo | nuovo, `cache_mb` 32 | 1261 ms | 36 / 53 ms | 0,25 ms | `05` |
| nuovo | nuovo, predefinito 512 | 681 ms | 42 / 53 ms | 0,28 ms | `06` |
| nuovo | v0.10.0, 32 MiB fissi | 1843 ms | 255 / 371 ms | 0,29 ms | `10` |

**Che cosa dice.**
- Sono i blocchi piccoli a risolvere: su un vault nuovo bastano 32 MiB. «I miei compiti» passa da 1060 a 36–42 ms, la lettura a punto da 4,3 a 0,25 ms.
- Sul vault vecchio, 512 MiB aiutano solo in parte (596 ms). Ogni parte della cache tiene circa 5,5 MB, cioè un solo blocco grande da 3,4 MB, e due blocchi che cadono nella stessa parte si scacciano. Con 1024 MiB il vault vecchio va come il nuovo.
- Il vault nuovo si apre anche con v0.10.0 e risponde giusto (`10`), solo più lento senza G8. Il formato non cambia.
- La riga `02` contiene anche G8: il confronto con `01` mescola i due.

**Non provato.**
- Un vault vecchio ricostruito con export e restore: è stato provato poi, in [G12](#g12-ricostruire-un-vault-vecchio-con-export-e-restore), e non è una ricostruzione trasparente.
- La memoria del processo con la cache piena.
- Più vault grandi nello stesso servizio.

## G12: ricostruire un vault vecchio con export e restore

Compito E-06606125ce28, ordinato da coord-01 come seguito di G10. Il vault vecchio è una copia di quello di G10, 202 MB, creato da arco-graphd v0.10.0 con i blocchi grandi. Binario 39b4194, porte 18810–18812, log in `C:/_dev/_log/arco-ken/graph-g12-ricostruzione-20261212/`.

**Come.**
1. `cli plan export compiti 0 compiti.arcopack plan`;
2. `cli plan restore compiti 0 compiti.arcopack mappa.json` in un vault vuoto, con `{"scopes":{}}` come mappa;
3. `branch_control` `merge` del ramo ripristinato in main;
4. `verify` su tutti e due;
5. il banco `--g10` su tutti e due, uno alla volta.

**Quanto costa.**

| Passo | Tempo | Note |
|---|---|---|
| export | ≈ 80 s | pacchetto da 114 MB |
| restore | 7 min 12 s | 138.424 documenti e 267.378 nodi; poco processore, la durata la fa il disco (`sync_data`) |
| merge | 15 s | |
| vault ricostruito | — | 198 MB; `verify` ok |

**Che cosa dice («i miei compiti», 40 domande, tutte le pagine).**

| Vault | Cache | Prima domanda | p50 | p95 | Righe per domanda |
|---|---|---|---|---|---|
| vecchio | 64 MiB (predefinito) | 1307 ms | 603 ms | 743 ms | 265 |
| ricostruito | 64 MiB (predefinito) | 182 ms | 15 ms | 20 ms | 265 |
| ricostruito | 32 MiB | 182 ms | 14 ms | 21 ms | 265 |

Le righe sono le stesse: 1274 alla prima domanda e 265 per domanda. Con i blocchi piccoli la cache predefinita basta, e basta anche 32 MiB. Le letture a punto del vecchio fanno p50 3,28 ms. Sul ricostruito il banco non le può misurare, perché cerca chiavi che lì non ci sono più (vedi sotto).

**Ma non è una ricostruzione trasparente.** Il restore è fatto per portare in un vault i dati di un'altra organizzazione, e lo fa così:

- **le chiavi cambiano.** Ogni chiave va sotto `blake3(namespace del pacchetto)/` (`arco-doc`, `pack.rs`). `plan/elemento/E-0-1` diventa `29fde71e…/plan/elemento/E-0-1`, e così le sequenze. Chi legge per chiave, come plan e la memoria di Ken, non trova più i suoi documenti;
- **UID, numeri di documento e revisioni sono nuovi.** La testa passa da 41.452 a 138.549;
- **la storia non passa.** Il pacchetto è una fotografia della testa: `ks_corpus` scende da 2.502.332 a 1.345.554 voci. Per un vault con `keep_history`, come quello del piano, vuol dire perdere la storia;
- **il merge copia i nodi del ramo in main.** `ks_nodes` va da 267.378 a 534.756 voci.

Quindi export e restore **non** sono la strada per ricostruire un vault vecchio di un consumatore che legge per chiave o tiene la storia. Per questo c'è `cli rebuild` ([G13](#g13-cli-rebuild-la-ricostruzione-voce-per-voce)).

## G13: `cli rebuild`, la ricostruzione voce per voce

Compito E-d2a9e8e08495, [micro-piano](micropiano-g13-ricostruzione.md).
- **Vault**: lo stesso vecchio di G12, copia da 202 MB.
- **Binario**: del lavoro di G13, sha256 4b4db8ab….
- **Porte**: 18813–18815.
- **Log**: in `C:/_dev/_log/arco-ken/graph-g13-rebuild-20261212/` (`06-misure.log`, `rebuild.json`).
- **Macchina**: occupata da altri agenti (turno di MA).

**La ricostruzione.**

| | |
|---|---|
| Comando | `cli plan rebuild compiti <nuovo>/vault-compiti` |
| Tempo totale | 14,9 s |
| Copia | 5,1 s |
| Confronto voce per voce | 4,5 s |
| verify | 1,7 s |
| Esito | `ok`, nessuna differenza |
| Vault ricostruito | 216 MB |

| Keyspace | Voci | Byte (chiavi + valori) |
|---|---|---|
| `ks_corpus` | 2.502.332 | 473 MB |
| `ks_nodes` | 267.378 | 34 MB |
| `ks_blobs` | 178.527 | 27 MB |
| `ks_norm_text` | 178.527 | 20 MB |
| `ks_meta` | 124.371 | 6,6 MB |
| `ks_acl_motifs` | 82.904 | 60 MB |
| `ks_branches` | 1 | — |

Sono le stesse voci del vecchio, storia compresa. Con export e restore (G12) `ks_corpus` scendeva a 1,35 milioni di voci, e ci volevano più di 8 minuti.

**Che cosa dice (cache predefinita di 64 MiB, poi 32).**

| Vault | Cache | Prima domanda | «i miei compiti» p50 | p95 | Letture a punto p50 | Trovati |
|---|---|---|---|---|---|---|
| vecchio | 64 MiB | 1751 ms | 749 ms | 1111 ms | 3,75 ms | 200/200 |
| ricostruito | 64 MiB | 1240 ms | 41 ms | 98 ms | 0,25 ms | 200/200 |
| ricostruito | 32 MiB | 1244 ms | 43 ms | 117 ms | 0,29 ms | 200/200 |

- **Le chiavi sono le stesse.** Le letture a punto trovano tutti i 200 documenti: su G12 non ne trovavano nessuno.
- **I tempi.** «I miei compiti» resta sopra i 15 ms del vault di G12, che non aveva la storia. Il vecchio fa 749 ms invece dei 603 di G12 perché la macchina era più carica.
- **verify.** Dopo i banchi, sul ricostruito dice ancora ok.

**Prove di G13.**
- **arco-core, 3 test interni (`rebuild::tests`):**
  - un vault con storia, un originale da 8 KiB e una sequenza: dopo la ricostruzione testa, revisione 1, UID, verify e numero seguente della sequenza sono uguali;
  - una destinazione che esiste è rifiutata;
  - il confronto vede una voce mancante, una cambiata e una in più.
- **Dall'ingresso vero (`transports::rebuild`):**
  - un servizio che tiene il vault fa rifiutare la ricostruzione (`vault is in use by another process`);
  - dopo, arco-graphd avviato sulla copia risponde via HTTP esattamente come il sorgente a `corpus_documents`, alla testa e alla revisione vecchia con gli originali, e a `corpus_select`;
  - una seconda ricostruzione nella stessa destinazione è rifiutata.
- **`transports::purge`:** dopo un `corpus_purge`, il vault sorgente ha ancora il segreto nel giornale, quello ricostruito non lo ha in nessun file.
- **Mutazioni:**
  - M1, la copia salta `ks_corpus`: 2 test interni rossi e anche quello di trasporto;
  - M2, il confronto non guarda niente: rosso il test del confronto.

**Non provato.**
- La memoria del processo durante la copia. Le scritture vanno a lotti di 32 MB.
- Un vault molto più grande di 200 MB.
- La sostituzione della cartella, che resta a chi gestisce.

## Che cosa non è provato

- **Quanto sono ripetibili i numeri.** mr-01 ha rifatto la prova su una copia nuova, con lo stesso asset, sulla stessa macchina ma piena di agenti al lavoro. Le misure della tabella principale («i miei compiti», traversata, gesti di fila) tornano entro il 20%. Non sono garantiti invece:
  - il tempo del caricamento (+50% nella sua prova);
  - i percentili grezzi della concorrenza (fino a +52% su alcuni p95).

  Dipendono da quanto è occupata la macchina. Le quote dei conflitti e delle cadute vanno lette come ordine di grandezza.

- Il gesto è costruito da me con la forma descritta da plan-01, non è il codice di plan.
- Solo Windows e solo questa macchina.
- Il server è stato avviato a parte, non dentro Ken; il percorso stdio di Ken non è misurato.
- I numeri dicono come stanno le cose rispetto all'una e all'altra scelta. Una soglia accettabile non c'era, e non ne ho inventata una.
