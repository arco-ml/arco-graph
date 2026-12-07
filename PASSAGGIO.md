# Passaggio

## K01-KEN · prima conoscenza con Ken (ramo `claude/conoscenza-ken`, da `dev` ec78441 = v0.2.1)
- Richiesta del titolare: rispondere per iscritto alle 9 domande di Ken (arco-ken `dev`, `_docs/conoscenza-ken_graph.md`,
  commit d2990be), niente codice, solo Windows. Adattatore di Ken al passo 3 della sua roadmap, non ora.
- Risposta: `docs/risposta-ken-conoscenza.md`. Misure (memoria piccola 500 note, vault bloccato da un secondo processo)
  nella cartella di log `graph-conoscenza-ken-20261207-211648`; script fuori dal repository.
- Il lavoro R12 (originali e allegati) prosegue sul ramo `claude/r12-originali-compressi`: vedi il suo PASSAGGIO.md.
- Nessun push: serve il via del titolare.

# Passaggio · R11-MAIL (ramo `claude/r11-posta-reale`, da `dev` 216791f)

## Stato al 2026-12-07
- Replica del push 216791f: test arco-core/arco-graphd verdi; `corpus_topic_context` dalla CLI come da guida;
  EUR-Lex holdout identico; pilota identico solo con `PYTHONUTF8=1` (difetto di codifica in `eurlex_search.py`, non corretto).
- Adattatore `crates/arco-bench/scripts/mail_archive.py` (extract/import) e bench `mail_bench.py` (struttura e ricerca lessicale).
- Casella del titolare: archivio `C:\_dev\_test-db\mail-archive-copia`, vault e dati di lavoro in `C:\_dev\_test-db\arco-graph-posta`
  (fuori dal repo, mai committati). Report: `extract-report.json`, `import-report.json`, `bench-structure.json`.

## Fatto
- 19.157/19.157 mail estratte, 0 fallimenti; 25.109 documenti (allegati con testo come documenti `#allegato/N`).
- Import 49,6 s, replay 0 scritture; bench di struttura 0 errori su cartelle, risposte, mittenti.

## Rilascio v0.2.0 per arco-ken
- Decisione del titolare: la memoria funziona anche se non fa tutto ciò che speravamo; si rilascia e si vede come ken la usa.
- dev + R11 portati su main in locale, `cargo test --workspace --locked` 123 superati, tag annotato `v0.2.0`.
- Contratto aggiornato con i limiti noti (`docs/contratto-consumatori.md#limiti-noti`).
- Push fatto con il via del titolare il 2026-12-07: `main`, `dev`, `claude/r11-posta-reale` a 7909a4b e tag `v0.2.0` su origin
  (log `C:\_dev\_log\arco-ken\graph-push-v0.2.0-20261207-170551`).
- Messaggio all'agente di ken NON inviato: arco-ken non ha profili di messaggistica né un agente di ken (E7).
  Testo pronto in `messaggio-ken.md` nella stessa cartella di log.
- v0.2.1 (approvata dal titolare): guida `docs/memoria-per-consumatori.md` (configurazione, salvataggio, ricerca, percorsi,
  aggiornamento e storico, processo stdio, ripiego) provata dalla CLI su un vault nuovo
  (log `C:\_dev\_log\arco-ken\graph-v0.2.1-guida-20261207-174054`). Contratto a `v0.2.1`, "(su dev)" → "(dalla v0.2.0)".
- Poi si riprende R11 (E5, classificazione all'import).

## Da fare
- Ricerca semantica E5 sull'intera casella (390.091 segmenti): costo di codifica e limite di 120 s del worker.
- Domande reali del titolare con mail attesa per misurare la qualità.
- Ricerca esaustiva (E4): corpus_search si ferma a 200 passaggi senza segnalarlo; copre 63 mail su 4.695 per «fattura».
- Richieste per concetto (E6): «tutti i preventivi di computer» → 0–1 mail su 735 candidate. Proposta: classificazione all'import come relazioni del grafo; servono ~10 preventivi noti dal titolare.
- Fatture IT/EN (E5): «fattura» non raggiunge le 423 mail che dicono solo «invoice».
- Appunto del titolare (compressione lossless degli originali). Misura su 1.000 mail a caso, seme 20261207
  (`C:\_dev\_log\arco-ken\graph-compressione-20261207-194201`): xz -9e sugli .eml interi porta il campione a 0,589,
  quindi circa 3,7 GB per l'intera casella. Il testo delle mail è il 7% dei byte e si riduce di 6 volte. Immagini, PDF
  e Office sono il 90% dei byte e sono già compressi (xz guadagna dal 3 al 19%). Allegati ripetuti (loghi nelle firme)
  sono il 7,7% dei byte decodificati del campione. Il vault attuale comprime gli originali con LZ4. Proposte da decidere:
  originali .eml compressi con zstd o xz e deduplicati; blob del vault in zstd (supporto in Fjall 3.1 da verificare).
- Decisioni aperte del titolare: correzione UTF-8 di `eurlex_search.py`; errore stdio oltre 2 MiB (E3).

## Registro errori
`C:\_dev\_log\arco-ken\graph-replica-20261207-102813\registro-errori.md` (E1 codifica, E2 Message-ID, E3 limite stdio, E4 ricerca non esaustiva, E5 fattura/invoice, E6 preventivi per concetto, E7 messaggio a ken non inviabile).
