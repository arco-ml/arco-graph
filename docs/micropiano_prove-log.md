# Micro-piano · prove dei log che mancano (dopo la v0.9.2)

> **Regola delle porte** (coord-01, c468fa40, 12 dicembre 2026). Per prove e servizi graph-01 usa solo le porte **8860–8879**. Mai la 8780 (il Ken vero) né la 18850. Prima di avviare si controlla che la porta sia libera; se è occupata si prende la successiva del campo, mai una fuori. I test di arco-graph aprono porte scelte dal sistema (porta 0) e non sono toccati; le porte vecchie scritte negli script si correggono al primo tocco.

Richiesta di Ken (coord-01), messaggio d83a2198 dell'11/12: provare nel log di arco-graphd
quello che la verifica della v0.9.2 ha lasciato fuori. Sono tre cose: il rifiuto HTTPS, il panic e gli errori dei connettori.
Si lavora sul ramo `claude/prove-log`, creato da main 01530d1. La verifica la fa ma-01. Main e tag si fanno solo con il via di Ken.

## Che cosa si prova

Ogni prova parte dal programma vero (`CARGO_BIN_EXE_arco-graphd`) con `ARCOML_LOG_DIR`. Sta in
`crates/arco-graphd/tests/transports/log_file.rs`, insieme alle prove della v0.9.2.

1. **Rifiuto HTTPS** (`https <config>`, certificati di prova già usati dalla federazione).
   - Richieste rifiutate:
     - senza token e con un token sbagliato che fa da marcatore → 401;
     - con `Origin` → 403;
     - su un percorso che non è `/rpc` → 404;
     - con un corpo troppo grande → 413.
   - Una richiesta buona → 200.
   - Atteso nel log:
     - una riga `graph.ascolto`;
     - una riga `graph.http-rifiuto` di livello `avviso` per ogni rifiuto, con `dati.stato` giusto.
   - Nel file non compaiono né il marcatore né il token buono.
2. **Panic.** Nessuna strada normale del programma va in panic, quindi serve un innesco.
   - L'innesco è un comando di prova `prova-panico`, che esiste **solo nelle build di debug** (`cfg(debug_assertions)`).
     Il programma di release non lo ha e resta identico.
   - Atteso nel log:
     - la riga `graph.avvio`;
     - poi `graph.panico` di livello `errore`, con `eccezione.tipo` = `panic`, il messaggio fisso e uno stack che comincia dal punto del sorgente.
   - Atteso dal processo: esce con codice 101 e scrive in stderr il messaggio di panic di sempre.
3. **Errori dei connettori** (`cli … corpus_knowledge_path`, con il connettore finto `arco-connector-fake` già usato dalle prove).
   - Programma che manca, e protocollo vecchio → `graph.connettore-avvio` (errore), con `eccezione`.
   - Strumento che risponde con un errore, e strumento lento oltre `timeout_secs` → `graph.connettore-ordine` (errore).
   - Strumento buono → `graph.connettore-pronto` (info), con nome, versione e dimensioni.
   - La domanda e i passaggi portano un marcatore, che non deve comparire nel log.
     Non deve comparire nemmeno il testo d'errore dello strumento («tool detail…»).

## Che cosa cambia nel codice

- Le prove nuove in `log_file.rs`.
- Il comando `prova-panico` in `main.rs`, solo per il debug.
- Niente altro, se le prove passano. Se una prova trova un difetto, lo correggo e lo dichiaro.

## Che cosa resta fuori (lo dico, non lo aggiungo)

- `graph.vettori-non-salvati`: serve un archivio dei vettori che fallisce, e oggi non c'è un modo pulito per farlo fallire.
- Una stretta di mano TLS fallita non lascia righe: oggi il servizio la chiude in silenzio. Si può proporre una riga, ma non la invento.
- Su Windows l'arresto del server HTTP/HTTPS è un kill, quindi la riga `graph.arresto` non c'è.

## Fatto quando

- `cargo test --workspace --locked`, clippy `-D warnings` e fmt sono puliti, e arco-e5 è 5/5.
- Le tre prove nuove passano.
- Prova a mano col programma (debug per il panic, release per HTTPS e connettore), con i log in
  `C:/_dev/_log/arco-ken/graph-prove-log-*`.
- ma-01 ha verificato. Commit e prove sono andati a Ken.

## Esito (11/12)

- Le tre prove passano al primo giro. Workspace 183/183 `--locked`, clippy pulito (anche `--release`), fmt pulito, arco-e5 5/5.
- Prova a mano (`C:/_dev/_log/arco-ken/graph-prove-log-20261211/prova-vera.sh`, log `prova-vera.log`):
  - il programma di release non conosce `prova-panico`;
  - quello di debug scrive `graph.panico` ed esce con 101;
  - HTTPS di release: 401, 401, 403, 404, 413, 200 e cinque righe `graph.http-rifiuto`;
  - connettore di release: errore dello strumento → `graph.connettore-ordine`, strumento buono → `graph.connettore-pronto`;
  - marcatore e token compaiono 0 volte nel log.
  - I primi due giri della prova a mano sono falliti per errori dello script (percorsi MSYS, curl con Schannel): registro E30.
- Nessun difetto trovato nel codice del log, nessuna correzione.
- Una cosa vista, non cambiata: nei rifiuti dei metodi che non sono `tools/call`, `dati.strumento` è `""`.
  Per esempio una chiamata JSON-RPC su HTTPS a un metodo che la federazione non offre.
  Propongo di togliere il campo quando è vuoto; decide Ken.

## Verifica di ma-01 (messaggio 02b67c8c): verificato con note

- ma-01 ha rifatto tutto da un clone fresco di bd3bc0a: 183/183, log_file 7/7, clippy e fmt puliti, arco-e5 5/5.
- **Nota 1, corretta.** Con `cargo test --release` il test del panic cadeva, perché il comando di prova non c'è in release.
  Ora anche il test vale solo nelle build di debug (`#[cfg(debug_assertions)]`): log_file passa 7/7 in debug e 6/6 in release. Registro E31.
- **Nota 2.** Per ma-01, `dati.strumento` = `""` può restare: vuol dire «non si applica», come `codice_rpc` vuoto.
  Cambiarlo cambierebbe il contratto del log, quindi decide Ken. Qui non si tocca.
