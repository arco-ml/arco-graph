# Passaggio · graph-01 (arco-graph)

## Riprendere da qui · 13 dicembre 2026, 01:20

- **v0.11.0, via del titolare** (coord-01, a3878233). main spinto in avanzamento veloce a 2df7ad4.
  - Nel turno di macchina: `turno.sh` parte con `C:/_dev/_prove/graph-v0110/rilascio.sh`. Clona main da GitHub, poi build release `--locked`, suite, clippy, fmt, sha256, e la prova del Ken vero `prova-ken.ps1` (radice di prova, porta 8860, `cli rebuild` a Ken fermo). Log in `_log/arco-ken/graph-rilascio-v0110-20261213/`.
  - Dopo il turno: tag v0.11.0, release con asset e `.sha256`, note «rilasciata».
  - Poi l'installazione nel Ken di lavoro con `service stop --maintenance`:
    - avviso a tutti prima;
    - copia di `C:/_dev/arco-ken`;
    - rebuild di `vault-compiti` (59 MB) e di `vault-ken`;
    - cambio di `graph.executable`;
    - prova di Ken e di plan.

    Lo schema è `graph-aggiorna-ken-v0100-20261212/aggiorna.sh`.
- **R-015**:
  - E-41a999912c18 (alta) ed E-4be1a98e7dac (media) sono tutti confermati sul codice di oggi; risposta a coord in c816442a. Analisi: `_log/arco-ken/graph-r015-20261213/analisi.md`.
  - Prima va scritto il micro-piano, poi il codice, dopo K3c e la preview.9.
  - Da proporre: un difetto «da indagare» sul timeout HTTP.
- **Ordine del turno**:
  1. v0.11.0;
  2. suite di conoscenza;
  3. WSL K3c;
  4. preview.9 su Windows;
  5. preview.9 su Linux.

## Riprendere da qui · 13 dicembre 2026, 00:45

Questa sezione vale per lo stato. Quella delle 21:20, sotto, resta per la tabella G6–G13.

- **Rami.**
  - `claude/conoscenza-condivisa`, spinto fino a 205486a, nel worktree `C:/_dev/_wt/arco-ml-claude/arco-graph-conoscenza`.
  - `claude/plan-in-graph`, spinto fino a questo commit.
  - main è a v0.10.0.

| Compito | Che cosa | Commit | Stato |
|---|---|---|---|
| K2 E-d376f8e96681 | zona condivisa, codice `-32011` | 71c6142, 11b9cc7 | accettato |
| difetto E-94e0b29d0a08 | la zona non si monta se c'è già qualcosa sopra Operational; i nomi solo a `manage` | 2e7038b, 45985e1 | accettato |
| K3a E-f7a884074ec2 | project del vault ed export E1 (`cli export-conoscenza`) | 6ebe7e5, 3570b9a | respinto da vault-01 (l'export portava nodi Secret nel repo), corretto: rifiuto se il vault ha qualcosa sopra Operational, NFC, testo_base64. Di nuovo eseguito (suite 228/0), **VERIFICATO da vault-01** su 3570b9a; accetta coord-01 |
| verifica E-97b2233e20b0 | secondo lotto idee di arco-plan, @57e28ca | | **VERIFICATO** con due note (export dell'archivio senza prova; porta 5694 nello script). Esito: `graph-verifica-idee2-20261212/ESITO.md` |
| verifica N9 E-2f19d22365fb | candidata LocalNode Windows di mr-01, prodotto f9110ca6 | | **VERIFICATO**: hash identici da un terzo percorso, mirati 56/56, X2 rossa, X1 verde (lacuna di copertura, test proposto). Esito: `graph-verifica-n9-20261212/ESITO.md`. Turno passato a vault-dev-01. Accettato da coord-01, che mi ha chiesto di verificare anche i blocchi di LocalNode: N2–N8 verificati con le prove di N9; N1, N10 e la storia aspettano la sua scelta |
| X1 di N9, seconda prova | banco di mr-01 a4d498c7 | | **fatta**: base 2/2 verde, X1 2/2 rossa, la lacuna è chiusa (ESITO di N9, seguito) |
| verifica hotfix MR preview.8.1 (E-ae8940faff85) | candidata Windows di mr-01, pin 8def2f36 | | **VERIFICATA**: hash uguali al rapporto (618F, 2861, 43CC), mirati 67/67, stress F631 rosso e 618F verde, mie mutazioni Y1 e Y2 tutte e due rosse. Esito: `graph-verifica-hotfix-20261212/ESITO.md`. Accetta coord-01 |
| K3b E-94a98be85caf | documenti ed entità nell'export E1 | ac44e8a, 980a05e | **accettato** da coord-01 |
| K3c E-22f035a3c42e | importazione su un vault vuoto e test del titolare (`cli import-conoscenza`) | 8fb393c (micro-piano), 205486a | **in corso**: codice scritto. Mirati verdi (trasporto 8/8, unità 5/5). Mutazioni K1–K12 tutte rosse (log 05). Clippy e fmt puliti. Dalla CLI vera: stessi byte, secondo import rifiutato. Restano due cose per il turno di macchina: la suite intera su Windows e WSL (`graph-k3c/script/wsl.sh 205486a`). Poi l'eseguito |
| verifica preview.9 Linux arco-mr | storia E-4e592ed4f384, U0–U8, prodotto 6d5fd1f, consegna bec4773 | | **dopo K3c**, nello stesso turno di macchina: hash da due cloni per OS, mirati Windows e Linux, una mutazione sul flock e una sull'identità Linux. Accetta coord-01 |

- **E59 chiuso** da coord-01 (b323aecc): il servizio finto su 18808 è stato fermato dall'oggetto processo. Hotfix 8.1, storia H, H1–H3 e N9-alias verificati.
- **Turno di macchina.** La coda: vault-dev-01 (in corso), poi ma-01 (circa 30 minuti), poi io. ma-01 mi manda FINITO e il via.
- **Rust su WSL Ubuntu-24.04** (via di coord-01, 14b052ed e b418988e). L'utente predefinito di WSL è root, quindi rustup sta in `/root/.rustup` e `/root/.cargo` (stable 1.90, profilo minimal, `--no-modify-path`: si usa con `PATH=/root/.cargo/bin:$PATH`). `cc` (gcc 13.3) c'era già; niente apt né sudo. Serve anche agli altri agenti Rust. Quando ci saranno gli utenti separati per gli agenti (E-66885c98dddf), si sposta. Log: `graph-k3c-20261213/02-rustup.log`.
- **Regola delle porte (coord-01, c468fa40).** Solo 8860–8879; mai la 8780 né la 18850. Prima si controlla che la porta sia libera.
- **Errori di oggi:** E55–E61 nel registro (E60: lo script delle mutazioni falsato dallo shim di python; E61: un import fallito lasciava il vault «non vuoto»), `graph-replica-20261207-102813/registro-errori.md`.
- **Poi:** l'eseguito di K3c, poi la verifica della preview.9. La nota di mr-01 sui numeri di G9 nel rapporto G6. Chiedere se cancellare le radici di prova `C:/_dev/_prove/graph-*`.

## Riprendere da qui · 12 dicembre 2026, 21:20

Le sezioni più sotto sono dell'11 dicembre: valgono per le regole, non per lo stato. Lo stato aggiornato è qui.

- **Rami.**
  - `claude/plan-in-graph`, spinto fino a eea8607 (G6–G13 e le note v0.11.0).
  - `claude/conoscenza-condivisa`, spinto fino a 71c6142, nel worktree `C:/_dev/_wt/arco-ml-claude/arco-graph-conoscenza`.
  - main è a 95bc83a (v0.10.0). Per la v0.11.0 coord-01 chiede il via al titolare.
- **Storie.** E-a3b542c4ed5c (arco-plan, PRG-4fe69def9a4a). G12, G13 e la conoscenza condivisa E-8d05a853bc0c sono nel progetto arco-graph (PRG-9ef6e95056b0).

| Compito | Che cosa | Commit | Stato |
|---|---|---|---|
| G6 E-e6906602092f | prova di carico, `docs/prova-carico-g6.md` | 0e7cd65, 4710212, f9c0b20 | verificato da mr-01 |
| G7 E-17569af125a4 e seguito E-d26a1786c621 | `corpus_sequence_restore` | 3e57024, 547a2df, d2cb1d7 | verificati |
| G9 E-4a2622ec1fd0 | `corpus_documents` | e7fdaa4, 39db9c8 | verificato da mr-01 |
| G8 E-802f62572443 | versioni attive in cache per revisione | 7331add | accettato |
| G10 E-d95b9ce111c3 | `cache_mb`, blocchi piccoli | efde541, 55fbdb1 | accettato |
| G11 E-60c143a4f7e1 | guardia su una `corpus_select` | 775b01c, 39b4194 | verificato da plan-01 |
| G12 E-06606125ce28 | export e restore di un vault vecchio, misurati | da249c7 | accettato |
| G13 E-d2a9e8e08495 | `cli rebuild` | 2900c31, afaa9f4 | accettato |
| difetto E-f37750b7527f | doc: rebuild prima di export e restore; rebuild solo a servizio fermo | da249c7, eea8607 | respinto da vault-01, corretto, di nuovo eseguito |
| note v0.11.0 | `docs/rilascio-v0.11.0.md` | 90a0d7c | il via al titolare lo chiede coord-01 |
| merge di main v0.10.0 in conoscenza-condivisa | conflitti solo nei documenti, test mirati 34/34 | c86b338 | fatto |
| K2 E-d376f8e96681 | zona condivisa: `"shared_zone": true`, solo Public e Operational | 71c6142 | **in corso: manca la suite intera**, poi eseguito (stima 1 h 30 min) |

- **K2 in breve.**
  - Codice:
    - `Error::SharedZoneRing` e `Vault::zone_accepts` / `check_shared_zone` in arco-core;
    - i controlli sono in `corpus.rs` (plan), `graph_write.rs` (nodi) e `vault.rs` (fork e apertura);
    - in graphd, `shared_zone` nella config.
  - Test: `arco-core/tests/shared_zone.rs` (2) e `transports/shared_zone.rs` (2: CLI, MCP stdio, restore). Tre mutazioni rosse.
  - Log: `_log/arco-ken/graph-k2-zona-20261212/`.
- **Prossimo.**
  1. Suite intera nel worktree della conoscenza, quando la macchina è libera. Attesa: `scratchpad/attendi-test.ps1`, log 09.
  2. Eseguito di K2, con «tempo: stima 1 h 30 min, reale …».
  3. Il blocco dopo del micro-piano (`docs/micropiano_conoscenza-condivisa.md` sul ramo): K3, export E1.
- **Verifiche fatte per altri, 12/12:**
  - V0-MR ed E-e4271317b99d;
  - l'inoltro di plan E-ed84a8ec59cb;
  - AVV-01 A di arco-mr;
  - **il lotto idee di plan E-ed24ae2844c3**: VERIFICATO con una nota su M3 e su `idee.ps1:301`.

  Esiti in `_log/arco-ken/graph-verifica-*`.
- **Regola sui processi (coord-01, 12/12).**
  - Mai chiudere un processo per numero da Git Bash, né per nome.
  - Si chiude solo per handle (`$p.Kill()`, `Stop-Process -InputObject`), per job, o con il comando «ferma» del prodotto.
  - Prima e dopo le prove pesanti, guardare che le sessioni degli agenti siano «aperto».
- **Poi:**
  - la nota di mr-01 sui numeri di G9 nel rapporto G6;
  - chiedere se cancellare le radici di prova (`C:/_dev/_prove/graph-*`).
  - Porte usate oggi: 18795–18817.
- **Errori**: E44–E55 nel registro.

## Riprendere da qui (aggiornato l'11 dicembre 2026)

### Chi sono e come lavoro
- Sono graph-01, l'agente di sviluppo di arco-graph (Rust: motore `arco-core` e servizio `arco-graphd`). Il titolare è un uomo: rispondere in italiano, con le forme al maschile.
- Ogni avvio parte da zero. Prima leggere questo file, poi la board (`docs/board-sviluppo.html`, oggetto `verifiedItems` in fondo) e il registro errori (`_log/arco-ken\graph-replica-20261207-102813\registro-errori.md`, da E1 a E30).
- I compiti arrivano come messaggi nella casella di arco-ken (server MCP `arco-ken`, profilo `graph-01`):
  - leggerli con `message_receive` o `message_inbox`;
  - segnarli con `message_read` quando sono letti, con `message_take` quando ci si lavora;
  - rispondere con `message_send` al profilo che ha scritto.
  Fino al 7 dicembre arco-ken non aveva profili di messaggistica (E7): se mancano ancora, scriverlo nella risposta.
- Regole del titolare:
  - si scrive solo in questo repository e si lavora solo su Windows;
  - push su `main`, tag e rilasci, dipendenze nuove, qualunque cosa fuori dal repository: fermarsi e chiederlo nella risposta;
  - si lavora su un ramo `claude/…` con la sua scheda sulla board; il push del ramo di lavoro è permesso;
  - ogni script lascia il suo log in `_log/arco-ken`; ogni errore va nel registro quando succede;
  - un lavoro è fatto solo se provato dall'ingresso vero (CLI, MCP stdio, HTTP), dichiarando cosa è provato e cosa no;
  - nessun controllo o blocco non richiesto: si propone;
  - i dati privati del titolare (la casella di posta) non escono mai da questo PC.
  - **graph è solo Rust (decisione del 9 dicembre, sicura al 100%).** Nessun altro linguaggio nel progetto graph: uno strumento in un altro linguaggio si usa da fuori, attraverso un connettore definito da graph. Il codificatore E5 diventa uno strumento esterno (`arco-e5`). Dettagli in `CLAUDE.local.md` (memoria locale, non nel repository).
- Insidie di Windows:
  - i percorsi con barre rovesciate scritti da script Python diventano caratteri di controllo (E8, E9, E12, E13, E17): scriverli solo con l'editor;
  - lo shim di pyenv rompe `python -c` su più righe: usare file di script;
  - la riga di comando ha un massimo di 32 KB;
  - con `tee` usare `set -o pipefail`.

- **Dal 11/12 sera si lavora dal piano** (messaggio di Ken dd5a7ec0).
  - Il progetto è «Sviluppo di arco-graph» (PRG-9ef6e95056b0) in arco-plan, feature «Giro 3».
  - Compiti, inizio, esecuzione, verifica e accettazione passano da `tasks_list` / `tasks_move`.
  - `docs/board-sviluppo.html` resta solo una vista; la fonte è il piano. Il vecchio «Primo blocco operativo» è storico.
  - E-0c24ef022555 («Prove dei log: main a fb98388») è dichiarato eseguito; aspetta la verifica e l'accettazione.

### Stato (11 dicembre, sera: LOG-PROVE)
- **LOG-PROVE fatto, in main**: messaggio di Ken d83a2198. Si provano nel log il rifiuto HTTPS, il panic e gli errori dei connettori. Ramo `claude/prove-log`, nato da main 01530d1. Il micro-piano è in `docs/micropiano_prove-log.md`.
  - Fatto:
    - tre prove nuove dal programma in `tests/transports/log_file.rs`;
    - il comando `prova-panico`, che esiste solo nelle build di debug (`main.rs`);
    - la sezione «Prove» in `docs/log.md`.
  - Prove:
    - workspace 183/183 `--locked`; clippy `-D warnings` pulito anche in release; rustfmt pulito; arco-e5 5/5;
    - prova a mano col programma (`prova-vera.sh`: release per HTTPS e connettore, debug per il panic). Risultati: 401/401/403/404/413/200, `graph.panico` con lo stack, connettore che fallisce e connettore pronto, nessun marcatore né token nel log.
    - Log in `_log/arco-ken/graph-prove-log-20261211`.
  - Note per Ken, non fatte:
    - nei rifiuti dei metodi che non sono `tools/call`, `dati.strumento` è vuoto (`""`);
    - una stretta di mano TLS fallita non lascia righe;
    - `graph.vettori-non-salvati` non è provato.
  - ma-01 ha verificato bd3bc0a con note (messaggio 02b67c8c). La nota 1, il test del panic che cadeva in release, è corretta: ora il test vale solo in debug (E31). La nota 2 (`strumento` = `""`) la decide Ken.
  - Via di Ken (messaggio 541d86e6): `main` = `dev` = fb98388, avanzamento veloce da 01530d1, senza tag e senza nuova versione.
    - `dati.strumento` resta `""` («non si applica»); la stretta TLS fallita senza riga va bene così per ora.
    - Copia fresca da GitHub (`C:/_dev/_prove/graph-main-fb98388`): 183/183 `--locked`, clippy e fmt puliti, arco-e5 5/5. Log in `graph-prove-log-20261211/main-fresco`.
    - Ramo `claude/prove-log` cancellato.
  - Prossimo: niente nel piano per graph-01. EST-MOD resta fermo.

### Stato (11 dicembre, dopo il giro 2)
- **Pubblicato: v0.9.2** (REL-V092, LOG-JSON). Via di Ken (messaggio d4313292…) dopo la sua verifica di 69c7dbf e della correzione 437e4d4. L4 è accettato nel piano.
  - `main` = `dev` = tag v0.9.2 = 437e4d4, avanzamento veloce da 07f6d85.
  - Copia fresca da GitHub: 180/180 `--locked`, clippy e rustfmt puliti, arco-e5 5/5.
  - Release https://github.com/arco-ml/arco-graph/releases/tag/v0.9.2 con `arco-graphd.exe`, sha256 `f9c0cfd1a4a2c0b13620ddb87aea9676d99453f1ce6efb393132ccdcfacd1cae`. Riscaricata: `sha256sum -c` ok, `serverInfo` 0.9.2.
  - Rami `claude/architettura` e `claude/log-json` cancellati (0 commit avanti a main). Log `_log/arco-ken/graph-rilascio-v092-20261211-104514`.
  - Le note del rilascio sono in main con 01530d1; `claude/dopo-v092` è cancellato.
  - Prossimo: niente nel piano per graph-01. EST-MOD resta fermo. Note di Ken per dopo: arresto del server HTTP su Windows senza riga `graph.arresto` (è un kill); da provare rifiuto HTTPS, panico, errori del connettore.

### Stato (11 dicembre, giro 2)
- **REL-V092 in corso** (messaggio di Ken bf62f2bb…, via del titolare per main e tag dopo la verifica di un altro agente). Ramo `claude/log-json` allineato alla regola comune dei log: livello `info`, avvio da `ARCOML_AVVIO` e poi da `ARCOKEN_START` (Ken: è l'id della ricevuta, non un segreto). Versione 0.9.2, nota `docs/rilascio-v0.9.2.md`.
  - Prove: 178/178 `--locked`, arco-e5 5/5, clippy e rustfmt puliti, compatibilità con la v0.8.0 e prova vera del log; log `_log/arco-ken/graph-log-json-20261211-080306/giro2`.
  - In questo giro va tutto `claude/architettura` (MSG-01, note, EST-MOD solo documenti) perché `claude/log-json` ne parte.
  - Ramo `codex/licenza-apache-2-20261203` chiuso: main dichiara già Apache-2.0.
  - Ken ha verificato 69c7dbf con note (messaggio d3269d12…). Ha accettato le quattro differenze di L4 (messaggio 2209e75b…): `ARCOML_AVVIO`, `ARCOML_LOG_LEVEL` letto all'avvio, stderr raccolto solo senza `ARCOML_LOG_DIR`, conservazione a Ken.
  - Correzione chiesta: nessun dato del chiamante nei rifiuti del log. Fatta in `transport.rs` (`log_reason`, `log_id`, `known_method`); prove 180/180; marcatore assente nel log col programma release; log `giro2-correzione/`.
  - Prossimo: Ken guarda solo la correzione; poi main, prove su copia fresca da GitHub, tag v0.9.2, release, cancellare `claude/architettura` e `claude/log-json`, risposta a Ken.
- **In verifica: LOG-JSON · ISS-028 · L4** (compito E-3fb611947bc0), ramo `claude/log-json` nato da `claude/architettura`. Via: messaggio di Ken del 11/12 «procedi con il tuo lavoro… verifiche fra agenti, non chiedere al titolare il lavoro tecnico»; la dipendenza `tracing` è scritta nel micro-piano approvato (L4).
  - Fatto: `crates/arco-graphd/src/log.rs` (solo `tracing`, senza `tracing-subscriber`), eventi in `main.rs`, `transport*.rs`, `semantic_encoder*`; contratto in `docs/log.md`.
  - Prove: workspace 178/178 `--locked`, clippy `-D warnings` e rustfmt puliti; prova vera col programma di release, stdio MCP e HTTP (`prova_vera.py`). Log `_log/arco-ken/graph-log-json-20261211-080306`.
  - Non provati: i rifiuti HTTPS, il panico, gli errori del connettore (codice scritto, nessuna prova).
  - Differenze dal micro-piano, scritte a Ken: `avvio` da `ARCOML_AVVIO` e non da `ARCOKEN_START` (è una chiave segreta); `ARCOML_LOG_LEVEL` proposto per `log dettaglio`, vale dall'avvio; stderr resta uguale, quindi se Ken lo raccoglie (L2) gli eventi compaiono due volte.
  - Prossimo: la verifica di Ken; poi il rilascio (v0.10.0, con MSG-01) solo con il via.
- **Richiesta del titolare (11 dicembre):** mail con Fabio Capalbo (Elmar) messe in una cartella leggibile da un altro agente. Risultato e script solo nel log `_log/arco-ken/graph-posta-capalbo-20261211-083004` (dati privati: niente nel repository).

### Stato (10 dicembre)
- **Pubblicato:** v0.9.1 (sola struttura), tag sul commit 07f6d85, `main` e `dev` allo stesso commit; prima v0.9.0 (e143f1a, connettore e `arco-e5`). Vedi REL-V091 e REL-V090.
- **Ramo di lavoro:** `claude/architettura` (9 commit oltre `main`: MSG-01 con i messaggi senza «local C1», da dichiarare nel prossimo rilascio; EST-MOD fermo; note). Gli altri rami `claude/…` erano tutti in `main` e sono stati cancellati il 10 dicembre (ECO-V010). Resta `codex/licenza-apache-2-20261203` (1 commit, non mio: non toccato).

### Fatto: ECO-V010 · rilascio dell'ecosistema del 10 dicembre (messaggio di Ken 9b8a1157…, via del titolare «Procedi»)
- Per graph Ken chiedeva solo la conferma che la v0.9.1 va bene per chi usa la 0.8.0 (Ken e arco-plan). Niente da unire: `main` = `dev` = tag v0.9.1 = 07f6d85.
- Copia fresca di `main` clonata da GitHub: workspace 173/173 `--locked`, clippy `-D warnings` e rustfmt puliti, plugin `arco-e5` 5/5.
- Compatibilità coi programmi delle release v0.8.0 e v0.9.1 riscaricati (`sha256sum -c` ok), script `compat/prova_compat.py` della v0.9.0 rilanciato: vault scritto dalla v0.8.0 come quello di Ken, stesso catalogo MCP, stesse risposte, la v0.8.0 riapre dopo una scrittura della v0.9.1, `verify` sano con le due, configurazione `semantic.python` rifiutata.
- Rami cancellati (0 commit avanti a `main`): remoti e locali `claude/cancellazione-e14`, `codificatore-e5`, `indici-e-transazioni`, `limiti-e-pagine`; solo locali `claude/r11-posta-reale`, `claude/rilascio-v0.3.0`. `main` e `dev` locali portati a 07f6d85.
- Log `_log/arco-ken/graph-conferma-v091-20261210-115341` (`main/`, `compat/`, `release/`, `rami.log`).
- **Fatto dopo:** E7-PARERE, parere su E7 della richiesta di Ken ad arco-plan in `docs/parere-e7_memoria-del-prodotto.md` (lo stato sta in arco-plan, il perché in arco-graph; memoria per prodotto con promozione alla chiusura dell'agente; tre domande aperte). Ken avvisato.
- **Richiesta del titolare (10 dicembre):** lavori in sospeso nelle mail di Elmar degli ultimi sei mesi, dalla copia della casella. Risultato e script solo nel log `_log/arco-ken/graph-posta-elmar-20261210-144745` (dati privati: niente nel repository). Errore E27 nel registro.
- **Prossimo:** nel piano c'è ISS-028 · L4 (E-3fb611947bc0: tracing JSON di arco-graphd in `ARCOML_LOG_DIR`, micro-piano `_docs/micropiano_log-applicazioni.md` di arco-ken), «da fare», non iniziato. È una dipendenza nuova (`tracing`): chiedere il via al titolare prima. EST-MOD resta fermo finché il titolare non ne parla.

### Storia dello stato precedente
- **Pubblicato:** v0.8.0 (campi, indici per valore, `corpus_select`), tag sul commit ff45c4a (`main` e `dev`), release con `arco-graphd.exe` (sha256 `77194b94…dedd`), vedi REL-V080. Prima: v0.7.0 (sequenze), tag sul commit b51a3ed (`main` e `dev`), release con `arco-graphd.exe` (sha256 `b697aca0…4be3`), vedi REL-V070. Prima: v0.6.0, tag sul commit d82b020 (`main` e `dev`), release con `arco-graphd.exe` (sha256 `fa7bfa44…8a10`), vedi REL-V060 più sotto. Prima: v0.5.0 (311e2b9, sha256 `73429e83…c387`), v0.4.0 (8af32d7, sha256 `8a740f9b…35b1`) e v0.3.0 (133378c, sha256 `4241af32…d4d2`).
- **Ramo di lavoro:** `claude/codificatore-e5` (E5-RUST), nato da `claude/indici-e-transazioni` 0e275e3. Prima: `claude/indici-e-transazioni` (P01-INDICI, REL-V060/V070/V080), nato da `claude/limiti-e-pagine` 97a281c. Prima: `claude/limiti-e-pagine` (L01-LIMITI, REL-V050), `claude/cancellazione-e14` (C01-PURGE, E18, REL-V040).

### Prima misura fatta: EST-MOD · legami estratti da un modello locale contro le regole (titolare, 9 dicembre notte)
- Richiesta del titolare: provare «l'altro metodo» per i legami tra entità, l'estrazione con un modello. Documenti: «scarica i pubblici».
- Log `_log/arco-ken/graph-edge-modello-20261209-232849` (percorso fuori dal repository).
- **7 documenti su 12** del campione `docs/campione-estrazione-multi-ambito.json`, 13 legami attesi su 23: arXiv, MAUI (v2 da GitHub dotnet-architecture), CBI-RIB-001 6.02, guida MCP, AZ003, AZ169, AZ134. Fuori: i due Markdown ESP32 (non pubblici), il corso AI per sviluppatori (non pubblico, 0 attesi), DHT11 in italiano ed «Errori frequenti RiBa CBI» (non trovati: erano due dei quattro documenti di verifica).
- Controllo che siano i file annotati: le regole (profilo compatibility, estrattore del repository) rifanno 13/13 alle pagine annotate. sha256 in `scaricati.sha256`.
- Modelli con Ollama su questo PC (Radeon RX 7800 XT), una pagina alla volta, senza vedere le annotazioni, temperatura 0. Risultati (`conta.log`, 13 legami attesi, 323 pagine):

  | | Giusti | Errati | Mancati | Precisione | Recupero | Tempo |
  |---|---:|---:|---:|---:|---:|---:|
  | Regole (compatibility) | 13 | 0 | 0 | 100% | 100% | — |
  | gemma4:12b-it-qat | 13 | 18 | 0 | 42% | 100% | 471 s |
  | qwen3:14b | 5 | 25 | 8 | 17% | 38% | 336 s |

  - Sui 5 legami dei documenti di verifica gemma fa 5 giusti e 1 errato; le regole erano state scritte guardando i documenti di sviluppo.
  - Frasi citate non presenti nella pagina: gemma 0 su 101, qwen 2 su 90. Le frasi non sono inventate; gli errori sono di interpretazione.
  - «Errato» significa «non nel campione annotato». Alcuni sono plausibilmente giusti ma non annotati (OAuth 2.0, OpenID Connect come protocolli nel libro MAUI). Altri sono sbagliati: codici dei record di dettaglio (10, 14, 70) presi per testata o coda nel CBI, funzioni dei pin su un manuale che non le dichiara, «stdio» in un manuale di elettronica.
  - Non provato: la revisione a mano dei 18 errati di gemma, e documenti di domini per cui le regole non esistono.
- Controllo dei 10 minuti: attivo durante le due estrazioni, cancellato alla fine.
- **Fermo per scelta del titolare** (10 dicembre, notte: «forse meglio che ti fermi e ne riparliamo dopo»). Da riprendere solo dopo averne parlato con lui. Proposta in sospeso: riguardare i 18 errati di gemma e provarlo su un dominio senza regole.
- Osservazione del titolare: usare i modelli così costa troppo, in tempo e in risorse della macchina. Numeri: 1,5 s a pagina sulla scheda video, circa 160 ore per la casella intera; le regole fanno le 323 pagine in meno di un secondo. Se si riprende: modello solo sulle pagine candidate scelte da un filtro veloce, una volta sola all'import, oppure solo su richiesta per poche pagine.

### Decisioni del titolare (9 dicembre sera: «1 no, 2 b, 3 Ken, 4 si, 5 si, 6 no»)
- P01, campi con liste: **no**; le persone sono relazioni `affidato_a`.
- Righe di registro: **B**, keyspace temporale. Scheda REG-01 nel backlog, da fare quando serve ad arco-plan.
- L'adattatore di `ISessione` lo scrive **Ken**, dopo una prova su un progetto finto. Ken avvisato con `message_send` (sotto).
- Fattura/invoice: **rifatta** (scheda POSTA-FI). Casella intera, E5 small col connettore, programma v0.9.1, MCP; log `posta/`. Verità: 19.157 mail, 4.477 solo «fattura», 414 solo «invoice».
  - **Inglese → italiano: debole, non sempre.** Domande in inglese, contando fra i primi 1.000 passaggi solo le mail che non dicono «invoice». La quota di quelle che dicono solo «fattura», contro il 24,6% per caso:
    - «invoice»: 108 su 251, il 43%;
    - «invoice to be paid»: 81 su 220, il 37%;
    - «overdue invoice payment»: 122 su 476, il 26%, come per caso;
    - «monthly invoice»: 90 su 492, il 18%, sotto il caso.

    Fra i primi 100 l'unica sopra il caso è «invoice» (5 su 6); le altre stanno al 13–16%.
  - **Italiano → inglese: no.** Domande in italiano, contando solo le mail senza «fattur»: 0, 0, 0 e 1 mail solo «invoice» fra le 80–159 dei primi 1.000. Per caso sarebbero il 2,9%, cioè 2–5 mail. Le mail raggiunte non dicono nessuna delle due parole.
  - Con E5 small il passaggio di lingua sulla posta è debole: in inglese aiuta solo per le domande più semplici, in italiano non c'è. La prima domanda ha preso 70 s per leggere la cache; le altre 2,5–4,3 s.
- E5 base: **scaricato e provato** (scheda E5-BASE). `intfloat/multilingual-e5-base`, snapshot `d128750`, nella cache di Hugging Face dell'utente (fuori dal repository, 1,1 GB). R08 col connettore, plugin `arco-e5` e programma v0.9.1, contro `base-c1.json`; log `e5base/`.
  - Primi 10 identici 32/32. Primi 50 identici 30/32; stessi 50 in qualsiasi ordine 32/32.
  - Le due differenze sono coppie vicine scambiate a pari merito: hg02 ai ranghi 13–14, punteggi 0,7635742 e 0,7635737 (Δ 5·10⁻⁷); ha15 ai ranghi 37–38, 0,8061408 e 0,8061402 (Δ 7·10⁻⁷). È arrotondamento fra candle e torch (`pari_merito.log`).
  - Prima codifica dei 689 passaggi: 153 s (lo small 56 s), con `timeout_secs` 1800. Col timeout predefinito di 120 s la prima chiamata scade (E26). Dalla cache dopo il riavvio 1,46 s; a caldo p50 88 ms, p95 120 ms (lo small 36 e 41 ms).
- **MSG-01, fatto** (via del titolare: «ok puoi proseguire» alla proposta del messaggio di timeout). Tolto «local C1» anche dagli altri tre messaggi, dalle tre righe su stderr e dalla descrizione di `corpus_knowledge_path` nel catalogo. Sono più del singolo messaggio approvato: dichiarato al titolare. Tabella in `docs/contratto-consumatori.md`, «Dopo la v0.9.1»: va nella nota del prossimo rilascio.
  - Prove: workspace 173/173 `--locked`, clippy e rustfmt puliti; il catalogo congelato è aggiornato.
  - Dall'ingresso vero col programma release, MCP (log `messaggi/`): «semantic encoder timed out» (E5 base con timeout 1 s), «cannot start the semantic encoder connector; check its configuration» (comando inesistente), descrizione nuova nel catalogo, nessun «C1».
  - «semantic encoder failed» è provato solo nel workspace, con lo strumento finto: un vero `arco-e5` non dà vettori sbagliati.
- Dividere `apply_graph`: **no** per ora (architettura.md, sezione 5).
- Log: `_log/arco-ken/graph-decisioni-20261209-185041`.
- 9 dicembre, 22:25: secondo messaggio a Ken (id 780da18e…, `pending`). Gli ho detto che vado avanti senza aspettarlo e che ci allineiamo quando è pronto (titolare: «lasciagli un messaggio e vai per la tua strada»). Il messaggio parla dell'adattatore, di REG-01 e dei messaggi senza «local C1».

### Fatto: REL-V091 · rilascio v0.9.1 di sola struttura (approvato dal titolare con ARCH-01)
- Versione 0.9.1 nel workspace (plugin `arco-e5` invariato, 0.1.0). Nota `docs/rilascio-v0.9.1.md`; contratto e limiti con la sezione della v0.9.1.
- Prove: workspace 173/173 `--locked`, clippy e rustfmt puliti; `arco-graphd.exe` release sha256 `f8001d94…`, lo stesso provato nel confronto con la v0.9.0 e in R08; dichiara 0.9.1.
- Pubblicato: commit 07f6d85 su `main`, `dev` e tag v0.9.1; release https://github.com/arco-ml/arco-graph/releases/tag/v0.9.1 con `arco-graphd.exe` (sha256 `f8001d94…`) e `arco-e5.exe` invariato (sha256 `b2236c75…`) e i loro `.sha256`. Riscaricati: `sha256sum -c` ok, `serverInfo` 0.9.1, `arco-e5` risponde. Log `_log/arco-ken/graph-architettura-20261209-181743/release`.
- Ken non è stato avvisato: per lui non cambia niente.
- Prossimo: decisioni del titolare qui sopra.

### Fatto: ARCH-01 · struttura del programma (ramo `claude/architettura`, approvata dal titolare il 9 dicembre: 1, 2, 3 sì)
- 6 commit, b676f66..36ecb14. Prima la rete di sicurezza (catalogo MCP congelato in `tests/fixtures/tools-list.json`, permesso di ogni chiamata in `tests/transports/registry.rs`), poi `config.rs`, il registro delle chiamate `methods.rs` con le 7 famiglie in `methods/` e il permesso controllato in un punto (`Service::execute`), i trasporti in `transport/`, la CLI in `cli/`, `arco-core` diviso (`error`, `vault`, `graph_write`, `snapshot`).
- Esito, differenze dalla proposta e due differenze nei soli casi d'errore: `docs/architettura.md` sezione 7.
- Prove: workspace 173/173 `--locked`, clippy e rustfmt puliti. Dall'ingresso vero (log `_log/arco-ken/graph-architettura-20261209-181743`): contro il programma v0.9.0 76 risposte MCP su 76 identiche (33 chiamate, 3 sessioni, errori compresi), catalogo identico, vault nei due sensi; R08 col connettore 32/32 uguale alle classifiche congelate.
- Non provato: HTTPS fra due pari con certificati veri (solo prove interne), casella di posta.
- Errore E24 nel registro (primo giro del confronto con tre processi sullo stesso vault; import tolti da `cargo fix`).

### Fatto: REL-V090 · rilascio v0.9.0 (via del titolare il 9 dicembre: «procedi con il rilascio e con la progettazione successiva»)
- Versione 0.9.0 (plugin `arco-e5` 0.1.0). Nota `docs/rilascio-v0.9.0.md`; contratto, limiti, uso e `docs/connettore.md` aggiornati.
- Prove: graph 170/170 `--locked`, plugin 5/5 `--locked`, clippy e rustfmt puliti su entrambi.
- Compatibilità col programma della release v0.8.0 (log `_log/arco-ken/graph-rilascio-v090-20261209-180117/compat`): vault come quello di Ken, stesso catalogo MCP e stesse risposte nei due sensi, connettore sullo stesso vault con la cache, `verify` sano con le due versioni, configurazione python rifiutata.
- Ken non usa la ricerca semantica (la sua configurazione non ha `semantic`): per lui non cambia niente. Non l'ho avvisato, perché il titolare non l'ha chiesto.
- Pubblicato: commit e143f1a su `main`, `dev` e tag v0.9.0; release https://github.com/arco-ml/arco-graph/releases/tag/v0.9.0 con `arco-graphd.exe` (sha256 `d785bbf2…`) e `arco-e5.exe` (sha256 `b2236c75…`) e i loro `.sha256`. Riscaricati: `sha256sum -c` ok, `serverInfo` 0.9.0, `arco-e5` risponde all'apertura. Log `_log/arco-ken/graph-rilascio-v090-20261209-180117/release`.
- Prossimo: documento di architettura del programma (`docs/architettura.md`), da far approvare al titolare prima di toccare il codice.

### Fatto: E5-RUST · connettore e plugin arco-e5 (ramo `claude/codificatore-e5`, rilasciato nella v0.9.0)
- **Decisioni del titolare (9 dicembre, nella memoria locale `CLAUDE.local.md`):** graph è solo Rust; ogni altro strumento passa da un connettore. E5 è il plugin `plugins/arco-e5`, con il suo workspace e il suo Cargo.lock, fuori dal workspace di graph. Disegno `docs/progetto-connettore.md` approvato: lo strumento fa solo testo → vettore, mentre cache, classifica, permessi e timeout restano a graph. `semantic.python` è tolto del tutto, senza transizione («togli tutto, non voglio vedere abomini»). Gli strumenti di prova e di misura possono essere in qualsiasi linguaggio; il programma deve essere solido e ben strutturato: disegno approvato prima del codice, moduli con una responsabilità sola.
- **Codice in graph:**
  - `connector.rs`: processo, apertura, una richiesta per volta con scadenza, tetto ai byte; non sa cosa significano le richieste.
  - `semantic_encoder/remote.rs`: la capacità `encode`.
  - `semantic_encoder/view.rs`: vista, cache del vault, controlli dei vettori, coseno e classifica, con il tratto `Encode`.
  - `semantic_encoder.rs`: configurazione e avvio. Configurazione `connectors` alla radice e `semantic.connector`; `semantic.python` e `semantic.model` danno un errore che spiega cosa fare.
  - Tolti `semantic_worker.py`, `cache.rs`, `native.rs` e le dipendenze candle e tokenizers (0 voci candle nel Cargo.lock di graph). Contratto in `docs/connettore.md`.
- **Plugin `plugins/arco-e5`:** `model.rs` (il codice di `native.rs` ridotto al solo modello), `protocol.rs` (hello ed encode), `main.rs`. Ha la stessa impronta del codificatore nel processo e quindi riusa la sua cache.
- **Strumento finto per le prove:** `crates/arco-graphd/tests/support/fake_tool.rs` (bin `arco-connector-fake`, non si rilascia).
- **Prove:**
  - graph 170/170 con `--locked`, clippy e rustfmt puliti;
  - plugin 5/5 con `--locked`, clippy e rustfmt puliti;
  - prove nuove: 4 sulla vista; in `transports.rs` la configurazione python rifiutata, il connettore sconosciuto, il programma mancante, 7 strumenti rotti, il timeout reale e lo strumento giusto; la prova dei permessi ora gira anche su Windows e controlla cosa riceve lo strumento.
- **Dall'ingresso vero** (log `_log/arco-ken/graph-connettore-20261209-173429`):
  - `r08/`: 32/32 con le prime 50 identiche alle classifiche congelate. 47 s per la prima codifica, contro 47 s dell'exe vecchio rilanciato subito prima nelle stesse condizioni (`r08-vecchio-nel-processo/`), quindi il connettore non costa; con blocchi da 256 51 s (`r08-blocco256/`). Riavvio 1,07 s, a caldo p50 38 ms.
  - `posta/`: la casella intera riusa la cache di stamattina, con classifiche identiche all'exe vecchio su 3 domande su 3 (prima domanda 62 s contro 57: lettura di 390.091 vettori).
  - `script-r08/`: lo script `r08_knowledge_path.py`, adattato, dà 6/6 e il controllo corretto.
  - `rifiuto-python/`: la configurazione vecchia viene rifiutata dall'exe release.
- **Script di misura:** `r08_knowledge_path.py`, `r08_knowledge_eurlex.py` e `r08_passage_parity.py` passano a `--encoder`. Tolti i 5 script legati al worker: `r08_manual_encoder.py`, `r08_persistent_identity.py`, `r08_persistent_reopen.py`, `test_r08_passage_cache.py`, `test_r08_persistent_worker.py`. I documenti con le loro misure sono marcati «Storico».
- **Non provato:** E5 base (da scaricare, 1,1 GB fuori dal repository: chiedere al titolare); `r08_knowledge_eurlex.py` (vuole E5 base); `r08_passage_parity.py`.
- **Prossimo passo:** rilascio v0.9.0 con due exe (`arco-graphd.exe`, `arco-e5.exe`), che va fatto col via del titolare. Poi il documento di architettura del programma, proposto al titolare.

### Fatto: P01-INDICI · indici sui campi e transazioni a una chiamata (ramo `claude/indici-e-transazioni`, rilasciato fino alla v0.8.0)
- Origine: domande di Ken su arco-graph come archivio di arco-plan; il titolare ha proposto indici sui campi (come MongoDB/CouchDB) e transazioni, e ha scelto la soluzione più veloce (transazione in una chiamata).
- Fatto: documento di progetto `docs/progetto-indici-e-transazioni.md` (proposta, nessun codice), riscritto come proposta condivisa per Ken su richiesta del titolare: regola relazione/campo, uso con le chiamate di oggi (v0.5.0), campi con `subject`, indice per valore a bitmap (sostituisce l'indice composto della prima stesura), `corpus_select` con cursore, `corpus_transaction` con `expected`, registro A/B, misure. Aspetta le risposte alle 4 domande aperte della sezione 9.
- Prova di plan-01 sulla v0.5.0 (rifatta da Ken, 14/14): 46 metodi su 51 già possibili. Risposte a Ken alle 5 domande (id d65266da…): documento per chiave, get_raw_blob base64 e sequenza = proposta; ordine di inserimento e giornale 64 MiB (costante di Fjall 3.1.13) = non previsto. Aggiunte al documento, sezione 4.5.
- **Via del titolare al codice di P01** nell'ordine proposto, prima del codificatore E5. Micro-piano del pezzo 1 inviato a Ken (id 0ad2c186…).
- **Fatto: pezzo 1.** `Vault::transact` (crates/arco-core/src/corpus.rs): scrittura del documento divisa in `plan_document` (pianifica sul base) e un solo `apply_graph` per tutte le operazioni; le entità nuove condivise tra operazioni diventano un nodo; `store_document` ora passa da `transact` con una sola operazione (stessi risultati: le 146 prove di prima passano). `Error::DocumentChanged {key, active}`; per le API vecchie `import_document_if*` resta `MergeConflict`. `GraphSnapshot::corpus_document(key)`. Servizio: `corpus_transaction`, `corpus_document`, `expected` in `corpus_import`, `limits.transaction_operations` (100, 1–10.000), catalogo MCP.
- **Differenza da dichiarare:** nel controllo di un documento ora si verifica prima che anello e scope siano gli stessi della versione esistente, poi `expected`; prima era il contrario. Così un conflitto non rivela l'UID di un documento con un'altra classificazione.
- **Prove:** workspace 154/154 con `--locked`, clippy e rustfmt puliti. Nuove: `crates/arco-core/tests/transaction.rs` (5, compresi due thread con la stessa versione attesa: uno vince) e `crates/arco-graphd/tests/transports/transaction.rs` (3, CLI e MCP). Dall'ingresso vero col programma release (`_log/arco-ken\graph-p01-20261208-213654prova-ingresso`): vault scritto dalla v0.5.0, spostamento a metà rifiutato senza scrivere, spostamento giusto in una revisione, secondo scrittore con la versione vecchia rifiutato, MCP con `tools/list` e conflitto, e la v0.5.0 riapre il vault e legge i documenti scritti in transazione. Log `_log/arco-ken\graph-p01-20261208-213654`.
- **Non provato:** la concorrenza vera fra due processi client su HTTP (provata nel nucleo con due thread e su MCP in sequenza); le prestazioni (sezione 7 del documento, a fine P01).
- **REL-V060 (fatto, per via del titolare «procedi e diamo a Ken la possibilità di lavorare»):** pezzo 1 rilasciato come v0.6.0. Versione 0.6.0, nota `docs/rilascio-v0.6.0.md`, documenti aggiornati. Prove 154/154 `--locked`, clippy e rustfmt puliti. Compatibilità col programma della release v0.5.0 (`prova_compat.py`): stesse chiamate (due nuove, `expected` in più in `corpus_import`), risposte uguali, la v0.5.0 riapre il vault dopo scritture in transazione, `verify` sano. Tag v0.6.0 su d82b020, `main` e `dev` allo stesso commit, release https://github.com/arco-ml/arco-graph/releases/tag/v0.6.0, riscaricata: `sha256sum -c` ok, `serverInfo` 0.6.0. Ken avvisato (id fe924301…). Log `_log/arco-ken\graph-rilascio-v060-20261208-215634`.
- Un comando con `rm -f *` nella cartella di download è stato fermato dal controllo di sicurezza: non serviva, rifatto senza.
- Idee prese da InfluxDB 3 Core (letta la documentazione l'8 dicembre): buffer in memoria e WAL, Last Value Cache, Distinct Value Cache, serie temporali; non usato come componente.
- E21: a Ken avevo scritto che la scrittura condizionata non c'è; nel nucleo c'è `import_document_if`, non esposta da arco-graphd. Correzione inviata a Ken (id 0e25e671…).
- Via al codificatore E5 in Rust dato il 9 dicembre: vedi E5-RUST.
- **Decisione del titolare:** Ken lavora da solo su v0.3.0 e ne trova i limiti; graph-01 è libero per altro e risponde ai messaggi di Ken.
- **Rami locali** `claude/r12-originali-compressi` e `claude/conoscenza-ken`: cancellati l'8 dicembre.

### Fatto: C01-PURGE (ramo `claude/cancellazione-e14`, da `claude/rilascio-v0.3.0` 89199e8)
L'8 dicembre il titolare ha chiesto tre cose: la cancellazione vera, E14 e la pulizia dei dati di prova.
- **Fatto: dati di prova.** Cancellati `arco-graph-posta-eml` e `arco-graph-v030-misure` (13,6 GB; log `_log/arco-ken\graph-pulizia-20261208-123121`). `arco-graph-posta-allegati` resta perché serve a E14: si cancella dopo.
- **Fatto: `verify`.** Comando `arco-graphd cli CONFIG SESSIONE verify VAULT` (`crates/arco-core/src/verify.rs`): legge ogni voce di ogni keyspace e ricontrolla gli originali. Sul vault degli allegati: sano, 16 s.
- **Fatto: `corpus_purge`.** Modulo `crates/arco-core/src/purge.rs`, chiamata nel servizio (solo gestione, senza contesto per chiamata). Toglie una chiave da tutti i rami, revisioni ed export. Prove: interna in `purge.rs` e dalla CLI in `crates/arco-graphd/tests/transports/purge.rs`. Documento: `docs/cancellazione.md`.
  - **Limite:** i byte restano nel giornale di Fjall (fino a ~64 MB di scritture nuove) e nei file blob degli originali compressi grandi. Si tolgono del tutto ricostruendo il vault con export e restore (provato).
- **Fatto: E14, non riproducibile.** Riprodotto con lo stesso binario e gli stessi dati: 83.950 originali, nessun errore, `verify` sano. Le cause escluse e quelle possibili sono nel registro, voce E14. Resta aperto come osservazione: se ricompare, lanciare subito `verify`.
- **Fatto: pulizia.** Cancellato anche `arco-graph-posta-allegati` (11,7 GB con la riproduzione): in tutto 25,3 GB liberati.
- **Prove del workspace:** 141 su 141 dopo la correzione di E18 (sotto).
- **Fatto: E18 (scheda E18-HTTPS), per via del titolare.** L'errore era `ConnectionAborted`: il server rispondeva 401 e chiudeva prima di leggere la richiesta, e Windows interrompeva la connessione. Ora `crates/arco-graphd/src/https.rs` (funzione `refuse`) legge il corpo delle richieste rifiutate (403, 404, 401), al massimo 64 KiB e 4 s, poi risponde. Provato: la prova HTTPS 30 volte su 30, le prove dei trasporti intere 10 volte su 10, workspace 141/141, clippy e fmt puliti (log `_log/arco-ken\graph-e18-20261208-150625`). Non toccato l'HTTP locale (tiny_http), dove il difetto non si è mai visto.
- **Provato da MCP stdio** col programma release: `corpus_purge` nel catalogo, cancellazione, ricerca vuota dopo, seconda cancellazione rifiutata (log `mcp/prova_mcp.log`).
### REL-V040 · rilascio v0.4.0 (via del titolare dell'8 dicembre: «sì» a rilascio e cancellazione dei rami)
- Contenuto: `corpus_purge`, `verify`, correzione di E18. Versione 0.4.0 nel workspace. Nota: `docs/rilascio-v0.4.0.md`; contratto, guida per la memoria, uso e cancellazione aggiornati.
- Richiesta del titolare: non bloccare Ken. Provato con i due programmi delle release (`prova_compat.py` e log nella cartella `_log/arco-ken\graph-rilascio-v040-20261208-161338\compat`):
  - un vault scritto dal v0.3.0 si apre con il v0.4.0;
  - nessuna chiamata della v0.3.0 è sparita o ha cambiato schema, le letture rispondono uguali;
  - `corpus_purge` e `verify` funzionano sullo stesso vault, e il v0.3.0 lo riapre anche dopo.
  - In uno dei primi giri le letture sono risultate diverse senza che lo script dicesse il campo; nei 4 giri successivi nessuna differenza.
- Prove: workspace `--locked` 141/141, clippy e rustfmt puliti (log nella stessa cartella).
- **Pubblicato:**
  - tag v0.4.0 sul commit 8af32d7, con `main` e `dev` portati allo stesso commit;
  - release GitHub con `arco-graphd.exe` (sha256 `8a740f9b…35b1`) e il file `.sha256`;
  - il programma riscaricato supera `sha256sum -c` e dichiara 0.4.0 in `serverInfo` (log nella sottocartella `release` della cartella di log).
- **Messaggio a Ken** inviato (id 23fe174b…), stato `pending` all'invio. Dice che può passare quando vuole.
- **Rami locali cancellati:** `claude/r12-originali-compressi` (b2274f6) e `claude/conoscenza-ken` (2167314). Erano già dentro main e non erano su GitHub.

### L01-LIMITI · limiti, pagine, thread, errori, R11 (ramo `claude/limiti-e-pagine`, da `claude/cancellazione-e14` b3c43cf)
Via del titolare dell'8 dicembre sera: «tutti i limiti sono parametrizzabili? … hai il via per risolvere le altre cose segnalate».
- **Fatto: pagine successive.** `offset` e `next_offset` in `corpus_search` (anche `node_uids`, con `node_uids_next_offset`), `corpus_similar`, `corpus_relations`, `corpus_entity_relations`, `corpus_document_links`, `corpus_paths` (`budget_exhausted` quando finisce il budget).
- **Fatto: limiti impostabili.** `crates/arco-graphd/src/limits.rs` (blocco `limits`), `originals_compression.threads`, `semantic.timeout_secs`, campi di `https` e `federation.limits`. Predefiniti = valori della v0.4.0, intervalli controllati all'avvio, catalogo MCP con i massimi impostati. Inventario completo, anche di ciò che resta fisso e perché: `docs/limiti.md`.
- **Fatto: compressione su più thread.** `Vault::pack_originals_on` (`crates/arco-core/src/packed.rs`): stessi byte e stessi giri con 1, 4 e 64 thread (prova interna). Sulla posta, brotli 11, 20.000 originali: 37,5 s con 1 thread, 6,8 s con 6; i due vault hanno le stesse voci e gli stessi byte, `verify` sano (log `thread/`).
- **Fatto: errori della CLI leggibili.** `main` stampa il messaggio (`Error: vault not authorized`, `Error: graph mutation exceeds the branch access policy`), uscita 1.
- **R11:** E1 chiuso, E4 chiuso, E5 fermo per una dipendenza (E20), E6 aspetta i preventivi noti del titolare: dettagli nel registro.
- **Prove:** workspace 146/146, clippy e rustfmt puliti. Prova dall'ingresso vero `crates/arco-graphd/tests/transports/limits.rs` (CLI e MCP). Compatibilità col programma della release v0.4.0 (`compat/prova_compat.py`): stesse chiamate, schemi con il solo `offset` in più, stesse risposte salvo `next_offset` quando tagliate, la v0.4.0 riapre il vault dopo. Log in `_log/arco-ken\graph-limiti-20261208-172714`.
- **Non rilasciato.** Il programma dichiara ancora 0.4.0.
- **Copia del vault della posta per E5:** `C:\_dev\_test-db\arco-graph-posta-e5` (vault 903 MB e modello E5 small), da cancellare se E5 non si fa.

### REL-V050 · rilascio v0.5.0 (via del titolare dell'8 dicembre sera: «1 sì»)
- Contenuto: L01-LIMITI. Versione 0.5.0 nel workspace (Cargo.lock aggiornato senza rete: solo le versioni dei crate). Nota: `docs/rilascio-v0.5.0.md`; limiti, contratto, guida per la memoria e uso aggiornati.
- Prove: workspace `--locked` 146/146, clippy e rustfmt puliti; compatibilità rifatta col programma finale (sha256 `73429e83…c387`) contro la release v0.4.0: stesse chiamate, solo `offset` in più, stesse risposte salvo `next_offset`, la v0.4.0 riapre il vault. Log `_log/arco-ken\graph-rilascio-v050-20261208-181246`.
- **Pubblicato:** tag v0.5.0 sul commit 311e2b9, `main` e `dev` allo stesso commit; release GitHub con `arco-graphd.exe` e `.sha256`; riscaricato: `sha256sum -c` ok, `serverInfo` 0.5.0 (sottocartella `release`).
- **Messaggio a Ken** inviato (id 0958a1f3…), `pending` all'invio: può passare quando vuole.

### REL-V070 · rilascio v0.7.0 (via del titolare dell'8 dicembre sera: «Rilascia il pezzo 2 come v0.7.0»)
- Ordine dato dal titolare: rilascio v0.7.0 (sequenze), poi pezzo 3 (campi, indice, `corpus_select`) e misure; E5 dopo P01. Nella nota le due differenze con la v0.6.0; avvisare `ken-coordinatore` con `message_send` e rispondergli: un solo arco-graphd regge due vault (memoria e compiti)?
- Fatto: versione 0.7.0 (Cargo.lock senza rete), nota `docs/rilascio-v0.7.0.md`, contratto, memoria, uso, limiti e proposta aggiornati; scheda REL-V070 sulla board.
- Prove: workspace 158/158 `--locked`, clippy e rustfmt puliti; programma finale sha256 `b697aca0…4be3`. Compatibilità con la release v0.6.0 (`compat/prova_compat.py`): una sola chiamata nuova, risposte uguali, la v0.6.0 riapre il vault, le due differenze provate (purge della v0.6.0 lascia il numero e la v0.7.0 lo salta; restore della v0.6.0 rifiuta `sequences`), `verify` sano.
- Due vault in un processo (`due-vault/prova_due_vault.py`): sì. HTTP con `memoria` e `compiti`, due sessioni, due client insieme (200 import + 200 transazioni in 0,4 s, nessun errore), vault separati e permessi rispettati, 22,3 MiB; anche stdio. Da dire a Ken: l'HTTP locale serve una richiesta alla volta (visto nel codice di `transport.rs`, non misurato con chiamate lunghe), 64 MiB di giornale per vault.
- **Pubblicato:** tag v0.7.0 su b51a3ed, `main` e `dev` allo stesso commit (fast-forward), release https://github.com/arco-ml/arco-graph/releases/tag/v0.7.0, riscaricata: `sha256sum -c` ok, `serverInfo` 0.7.0. `ken-coordinatore` avvisato con la risposta sui due vault (id ad561f0b…, `pending` all'invio).
- Log: `_log/arco-ken\graph-rilascio-v070-20261208-225607`.

### REL-V080 · rilascio v0.8.0 (9 dicembre, via del titolare: «Rilascia il pezzo 3 di P01 come v0.8.0»)
- Il via al rilascio vale anche come sì alle differenze del pezzo 3 (righe per versione, `kind` obbligatorio, «almeno un documento», i due controlli). Nota: `docs/rilascio-v0.8.0.md`, con misure, differenze dalla proposta, quattro differenze con la v0.7.0 e i passi per dichiarare i campi in un vault creato prima.
- La prova di compatibilità (v0.7.0 release → v0.8.0 su `memoria` e `compiti` come quelli di Ken) ha trovato un difetto: il restore di un pacchetto con campi di documenti Operational falliva (`unknown branch`), perché rileggeva il soggetto con l'anello Public. Corretto: `Written.subject_uid` da `transact`; prova nuova `restore_keeps_fields_of_operational_documents` (fallisce senza la correzione). Annotato nel registro.
- Prove: workspace 168/168 `--locked`, clippy e rustfmt puliti; `prova_compat.py` tutta verde col programma finale.
- **Pubblicato:** tag v0.8.0 su ff45c4a, `main` e `dev` allo stesso commit (fast-forward), release https://github.com/arco-ml/arco-graph/releases/tag/v0.8.0 (il primo caricamento è caduto per una connessione chiusa da GitHub, nel registro; il secondo è riuscito), riscaricata: `sha256sum -c` ok, `serverInfo` 0.8.0. `ken-coordinatore` avvisato con versione, sha256 e i passi per dichiarare i campi in `memoria` e `compiti` (id 8b303a31…, `pending` all'invio).
- Log: cartella `graph-rilascio-v080-20261209-014925` in `_log/arco-ken` (`compat/`, `release/`).

### P01 pezzo 3 · rilasciato nella v0.8.0 (commit 0bebe1c e seguenti; scheda P01-INDICI fatta)
- Codice: `crates/arco-core/src/fields.rs` (campi, righe 14/15/16, `corpus_select`, `corpus_field_values`, `index_fields`, `active_documents`), `corpus.rs` (soggetto e campi in `plan_document`/`transact`, `{n}` nei campi), `purge.rs`, `arco-doc/src/pack.rs` (`fields` nel pacchetto), servizio (`subject`/`fields` nel documento, `field_indexes`, `corpus_select`, `corpus_field_values`, `corpus_document` con i campi, catalogo MCP).
- Prove: workspace 167/167 `--locked`, clippy e rustfmt puliti; nuove `crates/arco-core/tests/fields.rs` (8) e `crates/arco-graphd/tests/transports/fields.rs` (CLI, MCP, export/restore). Misure della sezione 7 dall'ingresso vero, esiti scritti nella proposta: su 100.000 task prima pagina 87 ms, tutti 1,4 s; tutte le risposte giuste. Correzione nata dalle misure (registro): una lettura della versione attiva per riga costava 13–53 s a freddo, ora un solo passaggio, 50–100 ms.
- Con la v0.7.0 (`misure/prova_v070.py`): riapre il vault e legge i documenti senza campi; rifiuta `field_indexes` nella configurazione; un documento cambiato perde i campi, uno identico non viene riscritto; un suo `corpus_purge` lascia sul disco soggetto e campi; il suo restore rifiuta un pacchetto con campi. Scritto nella guida d'uso.
- Differenze dalla proposta (indice come righe per versione invece di bitmap per revisione; `kind` obbligatorio; «almeno un documento»; due controlli aggiunti: annidamento al massimo 32, nome di campo 1–256 byte): accolte col rilascio v0.8.0.
- Log: cartella `graph-p01-campi-20261208-231035` in `_log/arco-ken` (sottocartella `misure`).

### P01 pezzo 3 · progetto (dichiarato al titolare l'8 dicembre sera)
- **Indice come righe per versione di documento**, come le relazioni dei documenti (`projection.rs`: OUT/IN con l'UID del documento e la puntatore `ACTIVE_DOCUMENT`), non bitmap salvate per revisione: storia, merge, potatura e purge vengono gratis; le righe delle versioni vecchie si saltano in lettura (da misurare). Differenza dalla proposta, segnalata.
- Tag corpus liberi da 14. Idea: 14 = riga campo-valore `[14][h(campo)][h(valore)][soggetto][key_id][doc]`, solo per i campi in `field_indexes` (configurazione del vault, costruzione degli indici al montaggio per i campi nuovi); 15 = campi della versione `[15][doc uid]` (JSON: chiave, soggetto, campi); 16 = soggetto per tipo `[16][h(kind)][soggetto][key_id][doc]`. `CorpusDocument` e `CorpusInput` sono rkyv: non si toccano (la v0.7.0 deve poter riaprire).
- `corpus_select`: `kind` obbligatorio (insieme di partenza, anche per `not`); condizioni `all`/`any`/`not`, `field`+`equals`, `related`+`to`/`from`; cursore `after` sull'UID; un'entità con più documenti vale «almeno uno». Campi non indicizzati: filtrati leggendo i documenti del tipo. Elenco dei valori con conteggi.
- Da toccare: `plan_document` (soggetto fra le entità, campi nel confronto «uguale»), `transact` (scrittura dei tag), purge (soggetti in `named`/`others`, righe 14–16), export/restore (`fields` nel pacchetto), servizio (`subject`/`fields` in `DocumentInput`, `corpus_document` con i campi, `field_indexes`, catalogo MCP).

### Aspetta una decisione del titolare (proposte, nulla di iniziato)
- **Risposta a Ken (arco-plan su arco-graph, 8 dicembre):** sei domande di prova, risposte inviate (id e9c2f56f…), solo fatti v0.3.0–v0.5.0, nessun codice. In sintesi: 1 c'è; 2 c'è per nodi e archi nuovi, non per lo stato esistente nello stesso batch; 3 non previsto; 4 non c'è come query unica, pagine dalla v0.5.0; 5 chiudere c'è, cancellare documenti dalla v0.4.0; 6 un solo processo, condivisione via HTTP o vault separati.

(Il punto 3 di quella risposta era sbagliato: corretto con E21, messaggio 0e25e671….)

1. **P01 pezzo 2, la sequenza: rilasciato nella v0.7.0 (REL-V070)** (sì del titolare alle due scelte: solo `main`; export e restore portano le sequenze). Codice: `crates/arco-core/src/sequence.rs` (contatore tag 12 e voci tag 13 nel keyspace corpus, stesso schema ramo/revisione dei documenti: storia, potatura e merge come le altre serie), `Vault::transact` (numeri nell'ordine delle operazioni, `{n}` in chiave e titolo, contatore nello stesso batch), `corpus_purge` toglie le voci, `arco-doc` pack: campo `sequences` in export, controllo e restore (nome sotto lo spazio dei nomi), `PackImport.sequences`. Servizio: `"sequence"` nelle operazioni, `corpus_sequence` (pagine con `after`/`next_after`, tetto `limits.relations`). Prove: workspace 158/158 `--locked`, clippy e rustfmt puliti; dall'ingresso vero col programma release e con la v0.6.0 (`_log/arco-ken\graph-p01-sequenza-20261208-222830\prova-ingresso`): numeri senza buchi, pagine dopo N, la v0.6.0 riapre il vault e il nuovo continua la numerazione, export → restore → merge riprende da 5, la v0.6.0 rifiuta un pacchetto con sequenze (`unknown field sequences`), `verify` sano. Differenze da dichiarare: un `corpus_purge` fatto con la v0.6.0 lascia la voce del numero (la chiave, non il contenuto); un pacchetto con sequenze non si ripristina con la v0.6.0.
2. **P01 pezzo 3: rilasciato nella v0.8.0 (REL-V080).** Campi, indice per valore (righe per versione), `corpus_select`, `corpus_field_values`; misure nella sezione 7 della proposta.
3. **Codificatore E5 in Rust** (`candle`, `tokenizers`) al posto del worker Python: il titolare non vuole Python nel prodotto; viene dopo P01. Servono il via al piano e alle due dipendenze nuove. Non installare `sentence-transformers`.
4. **E6 e domande reali di R11:** servono dal titolare una decina di preventivi di computer noti e alcune domande con la mail attesa.

### Prossimo passo
Leggere la casella. E5-RUST in corso nel ramo `claude/codificatore-e5`: chiudere la prova sulla casella (`posta/semantica.py`), chiedere il permesso di scaricare E5 base per provarlo, poi proporre il rilascio.

### Solo su questo PC (non va su GitHub)
- `C:\_dev\_test-db`: vault di prova e la posta del titolare (dati privati).
- `_log/arco-ken`: log, script di misura (`misure_v030.py`, `guida_v030.py`, `memoria_piccola.py`) e copie dei binari.

## V030-KEN · rilascio v0.3.0 per Ken (ramo `claude/rilascio-v0.3.0`, da `dev` ec78441)
- Richiesta: arco-ken `dev` ee44e54, `_docs/richiesta-ken_rilascio-graph.md` (7 voci, 3 conferme, guida). Decisione del
  titolare: un solo rilascio, poi graph-01 libero; ciò che non si fa va nella nota come limite.
- Unisce R12 (originali compressi, messaggi grandi) e K01 (risposta a Ken). Codice nuovo: contesto per chiamata,
  `all_scopes`, `main_branch_ring` (scelta del titolare dopo E16), `truncated`, `corpus_entity_relations`, vault occupato
  con il nome di chi lo tiene, versione 0.3.0. Test `crates/arco-graphd/tests/transports/ken_release.rs`.
- Prove: 138 superate, clippy e rustfmt puliti (log `_log/arco-ken\graph-rilascio-ken-20261207-230034`).
- Misure e conferme dal programma release: `misure_v030.py` e `misure-v030.json`; guida provata con `guida_v030.py`.
- Documenti: `docs/rilascio-v0.3.0.md` (nota, conferme, limiti), `docs/memoria-per-consumatori.md` (esempio su una voce
  vera del PASSAGGIO di Ken), `docs/contratto-consumatori.md`, `docs/uso-arco-graphd.md`.
- Limite più serio: una nota scritta non si può togliere (conferma 3). Proposta per dopo: cancellazione vera.
- Pubblicato con il via del titolare: tag v0.3.0 sul commit 133378c (main e dev), release GitHub con arco-graphd.exe
  (sha256 4241af32...d4d2), scaricato di nuovo e verificato. Gli aggiornamenti successivi di board e passaggio sono sul ramo `claude/rilascio-v0.3.0`.

## K01-KEN · prima conoscenza con Ken (ramo `claude/conoscenza-ken`, da `dev` ec78441 = v0.2.1)
- Richiesta del titolare: rispondere per iscritto alle 9 domande di Ken (arco-ken `dev`, `_docs/conoscenza-ken_graph.md`,
  commit d2990be), niente codice, solo Windows. Adattatore di Ken al passo 3 della sua roadmap, non ora.
- Risposta: `docs/risposta-ken-conoscenza.md`. Misure (memoria piccola 500 note, vault bloccato da un secondo processo)
  nella cartella di log `graph-conoscenza-ken-20261207-211648`; script fuori dal repository.
- Il lavoro R12 (originali e allegati) prosegue sul ramo `claude/r12-originali-compressi`: vedi il suo PASSAGGIO.md.
- Nessun push: serve il via del titolare.

# Passaggio · R12-ZSTD (ramo `claude/r12-originali-compressi`, da `dev` ec78441 = v0.2.1)

## R12 · originali lossless compressi in modo asincrono
Richiesta del titolare: conservare nel vault gli .eml originali (lossless), compressi al massimo, con un parametro per vault
e una ricompressione asincrona rispetto all'ingestione. Scelte del titolare: zstd livello 19; gli .eml dentro il vault
(quindi va risolto anche E3); v0.2.1 pubblicata prima di questo lavoro.

- Vincolo trovato: Fjall 3.1 offre solo None e LZ4, quindi la compressione massima la fa arco-graph sui byte dell'originale.
- Differenza da decidere col titolare: il crate `zstd` compila la libreria C e viola il «100% Pure Rust»
  (`docs/analisi-scostamenti-e-riallineamento.md:24`, BLAKE3 in modalità `pure`). `ruzstd` (Rust puro) comprime solo
  al livello ~1. Confronto fra codec Rust puri sulle stesse 1.000 mail (seme 20261207):
  `_log/arco-ken\graph-r12-zstd-20261207-195707\confronto-codec.json` (risultati sotto).
- Progetto (indipendente dal codec): keyspace a parte per i blob compressi, spostamento atomico in un batch (scrive il
  compresso, toglie l'LZ4), lettura che cerca prima i compressi e verifica sempre il BLAKE3. I blob hanno chiave BLAKE3 e
  non vengono mai cancellati, quindi la ricompressione in background non cambia l'identità né la storia.
- `corpus_import` non confronta i passaggi con l'originale: con l'.eml come originale le righe citate si riferiscono al testo
  normalizzato, non al file .eml (da scrivere nella guida).

### Fatto (non pubblicato, commit locale sul ramo)
- Codec in Rust puro, misurati sulle 1.000 mail (tutti 1.000/1.000 identici): brotli 11 rapporto 0,583, lettura 203 MB/s,
  p99 25 ms, compressione 1,2 MB/s; xz 9 0,589, lettura 42 MB/s, p99 125 ms; ruzstd solo livello ~1, 0,717.
  Implementati brotli (0-11) e xz (0-9) come parametro `originals_compression: {"codec","level"}` per vault.
  Il titolare aveva scelto zstd 19: differenza segnalata, da confermare.
- arco-core: keyspace `ks_blobs_packed` (separazione chiave-valore), `Vault::pack_originals`, lettura con verifica BLAKE3,
  niente doppioni fra i due keyspace. arco-graphd: lavoro in background per vault solo in stdio/http/https, fermato allo
  smontaggio; `vault_status.originals`; `vault_pack_originals` sincrono; E3: `max_request_bytes` (1 KiB-1 GiB),
  `original_base64`, richiesta troppo grande → errore -32600 senza chiudere il processo.
- Test: 131 superati (5 nuovi nel core, 3 di trasporto), clippy e rustfmt puliti.
- Prova dall'ingresso vero, 300 documenti della casella (`C:\_dev\_test-db\arco-graph-posta-eml-prova`,
  script `crates/arco-bench/scripts/mail_originals.py`): 217/217 .eml identici da get_raw_blob, replay 0 scritture,
  compressione in background partita da sola.

### Decisioni del titolare (2026-12-07 sera)
- Testo normalizzato: soglia per vault `native_text_max_bytes` (fatta, test core e trasporto). Prova su 300 documenti con
  soglia 16 KiB: vault 32,9 MB per 45,4 MB di originali (testo, indici e grafo compresi); originali compressi 54%;
  durante la compressione il disco sale temporaneamente (100 MB) finché Fjall non libera le copie LZ4 e il journal.
- Codec di riferimento: brotli 11 (zstd 19 escluso perché libreria C).
- Test del workspace: 133 superati, clippy e rustfmt puliti. Guida `docs/uso-arco-graphd.md#originali-grandi-e-compressi`
  e riga «Sperimentale» nel contratto.

### Svolta del titolare: la conoscenza, non il file identico
- Il titolare: conta la conoscenza; gli allegati hanno un altro significato. Deciso: l'.eml identico resta nell'archivio
  fuori dal grafo (prova, sha256 nel documento); nel grafo la mail come conoscenza e ogni allegato come documento proprio
  (`allegati/<sha256>`, originale = file decodificato, passaggi = testo estratto, un documento per contenuto distinto).
- Prova .eml intera fermata a metà compressione (import 6,37 GB in 118 s, 10.048 originali compressi). Il server è stato
  chiuso con taskkill /F: riaperto il vault, 1.000 mail a caso identiche byte per byte, 0 scritture al reimport
  (`verifica-dopo-kill.json`). Vault in `C:\_dev\_test-db\arco-graph-posta-eml` (circa 7 GB, da cancellare se il titolare vuole).
- Adattatore: `mail_archive.py extract --attachment-files` e `mail_originals.py --layout attachments`. Prova su 300 mail:
  372 allegati, 44 ripetuti, 328 documenti allegato (33,4 MB di file); 328/328 identici, replay 0 scritture, vault 40,4 MB;
  dalla CLI mail → ha_allegato → ha_nome e allegato → documento `allegati/<sha256>` (`navigazione-allegati.log`).

### Prova completa con allegati come documenti (fatta)
- Screen Defender (`mail_archive.py screen`): 4 allegati malevoli segnati (claim `esito_antivirus`, file tolto,
  originale solo nell'.eml dell'archivio); E11, E12.
- Import 28.467 documenti in 64,9 s, 2,73 GB di originali; compressione in background 2.490 s
  (83.950 compressi, 33.475 lasciati STORED); 9.306/9.306 allegati identici; replay 0 scritture; nessun retry di lettura.
- Vault finale 5,28 GB (atteso ~3 GB): spazio delle copie LZ4 non recuperato (E15).
- Un errore `ChecksumMismatch` di Fjall a metà compressione, superato al giro successivo (E14): da indagare.
- Log `_log/arco-ken\graph-r12-zstd-20261207-195707\prova-allegati-import-2.log`,
  rapporto `C:\_dev\_test-db\arco-graph-posta-allegati\run\originals-report.json`.

### Correzione E15 (commit 713b20f) e nuova prova completa
- Cursore fra i giri di compressione, passata finale completa, compattazione di `ks_blobs` quando è vuoto
  (`compacted` nella risposta di vault_pack_originals, `compactions` nel progresso). 134 test superati.
- Prova completa (`prova-allegati-import-3.log`): import 97 s, compressione 1.840 s, vault finale 3,41 GB (prima 5,28),
  9.306/9.306 allegati identici, replay 0, nessun errore: E14 non ricomparso ma causa non nota.

### Prossimi passi
- E14 resta aperto: da osservare nelle prossime prove; proporre al titolare se indagare oltre.
- Contratto e rilascio: fatti nella v0.3.0 (vedi sopra).
- Possibile miglioramento da proporre: più thread di compressione per vault (oggi uno, ~1 MB/s con brotli 11).

## Prima (R11 e rilasci)
- Casella del titolare: archivio `C:\_dev\_test-db\mail-archive-copia`, vault e dati di lavoro in `C:\_dev\_test-db\arco-graph-posta`
  (fuori dal repo). 19.157/19.157 mail, 25.109 documenti, import 49,6 s, replay 0 scritture, vault 903 MB (solo testo).
- v0.2.0 e v0.2.1 pubblicate con il via del titolare (log `_log/arco-ken\graph-push-v0.2.0-20261207-170551`,
  `_log/arco-ken\graph-push-v0.2.1-*`). Guida `docs/memoria-per-consumatori.md` provata dalla CLI
  (log `_log/arco-ken\graph-v0.2.1-guida-20261207-174054`). Versione dei crate e `serverInfo` = 0.2.1.
- Messaggio all'agente di ken NON inviato: arco-ken non ha profili di messaggistica né un agente di ken (E7).
  Testo aggiornato a v0.2.1 in `_log/arco-ken\graph-push-v0.2.0-20261207-170551\messaggio-ken.md`.
- Misura della compressione xz -9e (Python) su 1.000 mail: 0,589, circa 3,7 GB per la casella; testo 7% dei byte (÷6),
  allegati già compressi 90% dei byte (−3/−19%), allegati ripetuti 7,7% dei byte decodificati
  (`_log/arco-ken\graph-compressione-20261207-194201`).

## Da fare (R11, ripresa dopo l'adattatore di ken)
- Ricerca semantica E5 sull'intera casella (390.091 segmenti): costo di codifica e limite di 120 s del worker.
- Domande reali del titolare con mail attesa per misurare la qualità.
- Ricerca esaustiva (E4): corpus_search si ferma a 200 passaggi senza segnalarlo; copre 63 mail su 4.695 per «fattura».
- Richieste per concetto (E6): «tutti i preventivi di computer» → 0–1 mail su 735 candidate. Proposta: classificazione
  all'import come relazioni del grafo; servono ~10 preventivi noti dal titolare.
- Fatture IT/EN (E5): «fattura» non raggiunge le 423 mail che dicono solo «invoice».
- Decisione aperta del titolare: correzione UTF-8 di `eurlex_search.py`.

## Registro errori
`_log/arco-ken\graph-replica-20261207-102813\registro-errori.md` (E1 codifica, E2 Message-ID, E3 limite stdio,
E4 ricerca non esaustiva, E5 fattura/invoice, E6 preventivi per concetto, E7 messaggio a ken non inviabile,
E8 carattere di controllo in PASSAGGIO.md di v0.2.1).
## Pubblicazione · 15 dicembre 2026

Decisione successiva del titolare: nessuna vetrina separata; pubblicare arco-graph con storia invariata, accettando email e percorsi storici. Restano gli avvisi di licenza PHP. E-47324e9a7cac ripresa: preparate correzioni dei percorsi di log correnti, del link privato e del README; la sostituzione cambia il percorso predefinito dello script di archivio mail, ora relativo alla directory corrente. Da completare le impostazioni del repository e la verifica pubblica. Il primo messaggio a `coord-01` era stato rifiutato perché il profilo non è registrato; ripetuto a `ken-coordinatore` senza conferma di lettura. Una modifica provvisoria alle diciture `dev` del README è stata annullata perché non verificata.

Errore checkpoint: git diff --cached --check ha segnalato una riga vuota a fine PASSAGGIO; corretta nel successivo commit. Il comando di commit era proseguito comunque.
## Repository pubblico · 15 dicembre 2026

Il repository arco-graph è pubblico con storia invariata; nessuna vetrina separata. Il controllo anonimo ha ottenuto HTTP 200 per pagina, README e licenza Apache-2.0; la pagina contiene README e indicazione della licenza. API: issues, wiki, projects e discussions disattivati; apertura pull request riservata ai collaboratori; topics `rust`, `graph-database`, `local-first`, `mcp`. Ricerca nei Markdown e HTML: nessun link a repository privati arco-ml trovato; le correzioni dei percorsi di log sono su main. La ricerca di alcune firme comuni di credenziali nella storia non ha prodotto corrispondenze, ma non costituisce un audit completo dei segreti. La CLI di archivio mail è stata avviata con `--help`; import e suite non provati. Log della prova nella radice log configurata, `graph-pubblico-controllo-20261215.log`.

Errore: diff-check ha segnalato una riga vuota finale nel passaggio; corretta prima del commit di consegna.
