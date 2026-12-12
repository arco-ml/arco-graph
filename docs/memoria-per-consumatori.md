# Arco Graph · Usarlo come memoria

Questa pagina spiega a un prodotto come arco-ken come salvare e ritrovare ricordi in arco-graph. Vale per il tag **`v0.8.0`** (e per le `v0.7.0`, `v0.6.0`, `v0.5.0`, `v0.4.0` e `v0.3.0`, tranne ciò che è segnato «dalla v0.4.0», «dalla v0.5.0», «dalla v0.6.0», «dalla v0.7.0» o «dalla v0.8.0»).
- Cosa è stabile e cosa no: [contratto per i consumatori](contratto-consumatori.md).
- Misure, conferme e limiti: note di rilascio [v0.3.0](rilascio-v0.3.0.md), [v0.4.0](rilascio-v0.4.0.md), [v0.5.0](rilascio-v0.5.0.md), [v0.6.0](rilascio-v0.6.0.md), [v0.7.0](rilascio-v0.7.0.md) e [v0.8.0](rilascio-v0.8.0.md); tutti i limiti in [limiti.md](limiti.md).
- Tutti i parametri: [guida di arco-graphd](uso-arco-graphd.md).

I comandi qui sotto sono stati eseguiti il 7 dicembre 2026 su Windows 11, con il programma della release, su un vault nuovo. Le risposte riportate sono quelle ottenute. Lo script che li esegue e le risposte complete sono nella cartella di log `graph-rilascio-ken-20261207-230034` (`guida_v030.py`, `guida-v030.json`).

## Il modello in breve

- Un **ricordo** è un documento con una chiave stabile (per esempio `passaggi/ken/2026-12-05-iss-025`), un testo originale, uno o più passaggi ricercabili e le asserzioni che se ne ricavano.
- Un'**asserzione** è una tripla soggetto, predicato e oggetto fra entità `{"kind","name"}`. Cita il passaggio da cui nasce.
- Reimportare la stessa chiave con lo stesso contenuto non scrive nulla. Reimportarla con un contenuto diverso crea una nuova revisione: le asserzioni vecchie escono dalla vista corrente e restano leggibili nelle revisioni precedenti.
- La ricerca trova i passaggi per parole. Le relazioni si seguono per entità e predicato. Ogni risultato riporta la fonte: chiave, documento, righe e revisione.

## 1. Struttura e configurazione

**La struttura**
- **Un vault per progetto.** Un agente non raggiunge un altro progetto se la sua sessione non ha quel vault.
- **Scope 0** per ciò che è condiviso nel progetto: decisioni, consegne, passaggi.
- **Uno scope per agente** per le sue note private. Lo scope si crea con `scope_register` quando nasce l'agente, anche a processo acceso.
- Gli **anelli** servono per la sensibilità, non per l'identità. I segreti non si scrivono mai: vedi [Errori da non fare](#errori-da-non-fare).

**La configurazione**
- Due impostazioni rendono possibile la struttura:
  - `main_branch_ring` sul vault: il ramo principale accetta note di ogni scope fino a quell'anello. Senza, accetta solo `Public` dello scope 0;
  - `all_scopes` sulla sessione di Ken: la sessione vede anche gli scope registrati dopo l'avvio.
- La sessione `lettore` vede solo lo scope 0.
- I percorsi sono relativi al file di configurazione.

```json
{
  "vaults": {"ken": {"path": "vault-ken", "durability": "buffer", "create": true,
                     "main_branch_ring": "Operational",
                     "originals_compression": {"codec": "brotli", "level": 11}}},
  "sessions": {
    "ken": {"vaults": {"ken": {"write": true, "manage": true, "all_scopes": true,
            "context": {"max_ring": "Operational", "allowed_scopes": []}}}},
    "lettore": {"vaults": {"ken": {}}}
  }
}
```

Il programma è allegato alla release `v0.8.0` su GitHub (`arco-graphd.exe`, Windows x64, con il suo sha256), oppure si compila con `cargo build --locked --release -p arco-graphd`.

```sh
arco-graphd cli config.json ken call vault_mount '{"vault":"ken"}'
# {"mounted":true}
arco-graphd cli config.json ken call scope_register '{"vault":"ken","name":"plan-01"}'
# {"scope":1}
```

## 2. Salvare un passaggio di consegne

L'esempio è una voce vera di `_active/PASSAGGIO.md` di arco-ken (ramo `dev`, commit ee44e54): «5 dicembre 2026 · risposta di Ken ad arco-ma (ISS-025)». L'originale è la voce intera, 12 righe dal titolo a «Prossimo passo».

**Come si divide in passaggi.** Un passaggio per blocco di senso, con le righe dell'originale:

| Passaggio | Righe | Contenuto |
|---|---|---|
| 0 | 1 | titolo con data e scheda |
| 1 | 3–8 | risposta di arco-ma e le decisioni accettate, con l'elenco |
| 2 | 10 | «Fatto: …» |
| 3 | 12 | «Prossimo passo: …» |

**Quali asserzioni se ne ricavano.** Ognuna cita il passaggio da cui nasce:

| Soggetto | Predicato | Oggetto | Passaggio |
|---|---|---|---|
| progetto `arco-ken` | `ha_scheda` | scheda `ISS-025` | 0 |
| scheda `ISS-025` | `ha_decisione` | decisione `la finestra la apre arco-ma` | 1 |
| scheda `ISS-025` | `ha_decisione` | decisione `un custode per sessione` | 1 |
| scheda `ISS-025` | `ha_decisione` | decisione `sforzo in sette livelli comuni` | 1 |
| scheda `ISS-025` | `ha_fatto` | lavoro `agent request scrive lo sforzo nel vocabolario comune` | 2 |
| scheda `ISS-025` | `apre` | scheda `B02-017` | 2 |
| scheda `ISS-025` | `prossimo_passo` | passo `arco-ma scrive lo schema JSON di ma/1.0 sul suo main` | 3 |

I nomi dei predicati e dei tipi li sceglie Ken; arco-graph li tratta tutti allo stesso modo. Conviene un vocabolario piccolo e fisso.

**La richiesta.** L'originale viaggia come `original_base64`: è più compatto della lista di byte. I testi dei passaggi sono le righe indicate, copiate dall'originale.

```json
{"vault": "ken", "document": {
  "key": "passaggi/ken/2026-12-05-iss-025",
  "title": "5 dicembre 2026 · risposta di Ken ad arco-ma (ISS-025)",
  "original_base64": "IyMgNSBkaWNlbWJyZSAyMDI2IMK3IHJpc3Bvc3Rh…",
  "ring": "Public", "scope": 0,
  "segments": [
    {"text": "## 5 dicembre 2026 · risposta di Ken ad arco-ma (ISS-025)", "location": {"Lines": {"first": 1, "last": 1}}},
    {"text": "arco-ma ha risposto alla proposta (…)\n- la finestra la apre arco-ma, …", "location": {"Lines": {"first": 3, "last": 8}}},
    {"text": "Fatto: `agent request` scrive lo sforzo nel vocabolario comune (…)", "location": {"Lines": {"first": 10, "last": 10}}},
    {"text": "Prossimo passo: arco-ma scrive lo schema JSON di `ma/1.0` sul suo main; …", "location": {"Lines": {"first": 12, "last": 12}}}],
  "claims": [
    {"subject": {"kind": "progetto", "name": "arco-ken"}, "predicate": "ha_scheda", "object": {"kind": "scheda", "name": "ISS-025"}, "segment": 0},
    {"subject": {"kind": "scheda", "name": "ISS-025"}, "predicate": "ha_decisione", "object": {"kind": "decisione", "name": "la finestra la apre arco-ma"}, "segment": 1},
    "… le altre cinque come nella tabella …"]}}
```

```text
corpus_import            → {"claims":7,"document":1,"revision":1,"written":true}
corpus_import (di nuovo) → {"claims":7,"document":1,"revision":1,"written":false}   stesso contenuto: nessuna scrittura
```

**La nota privata di un agente.** Va nello scope dell'agente:

```text
corpus_import  key "note/plan-01/2026-12-07-1", scope 1,
               "Nota di plan-01: rileggere la scheda ISS-025 prima del passo 2."
               asserzione agente plan-01 → ha_nota → nota "rileggere ISS-025"
→ {"claims":1,"document":10,"revision":2,"written":true}
```

## 3. Caricare la memoria all'avvio di un agente

La chiamata stabile è `corpus_entity_relations`: trova un'entità da tipo e nome e restituisce le sue relazioni con le fonti. `truncated` dice se ce ne sono altre oltre `limit` (da 1 a 1.000, predefinito 100).

**Le decisioni di una scheda.**

```sh
arco-graphd cli config.json ken call corpus_entity_relations \
  '{"vault":"ken","entity":{"kind":"scheda","name":"ISS-025"},"predicate":"ha_decisione"}'
```
```text
{"entities":[3],"truncated":false,"revision":2,"relations":[
  {"subject":{"kind":"scheda","name":"ISS-025"},"predicate":"ha_decisione","object":{"kind":"decisione","name":"la finestra la apre arco-ma"},
   "sources":[{"branch":0,"document":1,"key":"passaggi/ken/2026-12-05-iss-025","location":{"Lines":{"first":3,"last":8}},"revision":1}], …},
  … "un custode per sessione" …, … "sforzo in sette livelli comuni" …]}
```

**Varianti della chiamata**
- Con `"limit":2` arrivano 2 relazioni su 6 e `"truncated":true`.
- Con `"direction":"Reverse"` arrivano le relazioni entranti: il progetto `arco-ken` → `ha_scheda` → `ISS-025`, fonte riga 1.
- Il testo completo di una fonte si legge con `get_raw_blob` e il `document` della fonte (qui `1`), che restituisce i byte dell'originale.

**La memoria di un agente, vista da lui.** Ken usa una sola sessione e restringe ogni chiamata con `context` allo scope dell'agente:
- la chiamata vede lo scope 0 più quello indicato;
- non può allargare la sessione.

```sh
arco-graphd cli config.json ken call corpus_search \
  '{"vault":"ken","query":"ISS-025","limit":5,"context":{"allowed_scopes":[1]}}'
# hits: la nota di plan-01 (document 10) e i passaggi della voce condivisa (document 1); "truncated":false
arco-graphd cli config.json lettore call corpus_search '{"vault":"ken","query":"ISS-025","limit":5}'
# hits: solo i passaggi della voce condivisa; la nota di plan-01 non c'è
arco-graphd cli config.json ken call corpus_search \
  '{"vault":"ken","query":"ISS-025","context":{"allowed_scopes":[1,99]}}'
# Error: "call context scope 99 is not allowed to this session"
```

`context` vale anche per le scritture: con `"context":{"allowed_scopes":[1]}`, una nota nello scope di un altro agente viene rifiutata con `document classification is outside this context`.

**Il troncamento della ricerca**
- `corpus_search` risponde con `truncated`. Con `"limit":1` sulla stessa domanda arriva un passaggio e `"truncated":true`.
- La ricerca restituisce al massimo 200 passaggi.
- È lessicale: le parole devono comparire nello stesso passaggio, senza sinonimi né traduzioni.

## 4. Aggiornare un ricordo e leggere lo storico

Reimporta la stessa chiave con il testo nuovo: nasce una nuova revisione. La vista corrente mostra solo la versione nuova. Con `"revision": N` una chiamata legge la vista di allora, per esempio `corpus_entity_relations` o `get_raw_blob`. Ogni versione ha il proprio UID di documento.

## 5. Tenere vivo un processo

Consiglio **arco-graphd come processo figlio di Ken su MCP stdio**:
- Ken lo avvia, lo sorveglia e lo chiude;
- non servono porte né token;
- ogni chiamata è una riga `tools/call`, e il risultato arriva come testo JSON in `result.content[0].text`.

```sh
printf '%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}' \
  '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"corpus_entity_relations","arguments":{"vault":"ken","entity":{"kind":"agente","name":"plan-01"},"context":{"allowed_scopes":[1]}}}}' \
  | arco-graphd stdio config.json ken
# result.content[0].text: {"entities":[11],"relations":[{… "predicate":"ha_nota","object":{"kind":"nota","name":"rileggere ISS-025"} …}],"truncated":false,…}
```

**Comportamento del processo**
- **Un vault ha un solo processo proprietario.** Mentre il servizio lo tiene, la CLI lanciata a mano riceve:
  ```text
  Error: "vault is in use by another process: arco-graphd 0.3.0 pid 51108 (service) since 2026-12-07T22:27:32Z"
  ```
  L'ora è UTC.
- **Richieste grandi.** Una richiesta oltre `max_request_bytes` (predefinito 2 MiB) riceve l'errore `-32600` e la sessione continua.
- **Originali compressi.** Gli originali si comprimono in background secondo `originals_compression`.

## 6. Quando graph non c'è

Il processo può mancare, e il vault può non esistere o non essere montabile. La CLI esce con codice diverso da zero e un messaggio su stderr, per esempio:

```text
Error: "vault not authorized"        vault che non è nella configurazione
Error: "vault has not been created"  vault dichiarato senza "create": true e non ancora creato
```

In tutti i casi il consumatore continua con il proprio ripiego (per arco-ken, SQLite) e riprova più tardi. Un reimport identico non scrive: Ken può reinviare i ricordi salvati nel ripiego senza creare duplicati.

**Vault di progetti nuovi**
- Un vault nuovo deve essere nella configurazione letta all'avvio.
- Dichiarato con `"create": true`, si crea con `vault_mount` a processo acceso.
- Un vault che non c'è nella configurazione richiede di riavviare il processo.

## Errori da non fare

- **Non scrivere segreti.** Se succede, dalla v0.4.0 `corpus_purge` (`{"vault":"ken","key":"…"}`, sessione con `manage`) toglie la chiave da ogni ramo, revisione ed export. Nessuna chiamata la restituisce più, ma i byte possono restare per un po' sul disco. Per non lasciarne nessuno: a servizio fermo, `cli rebuild` in un vault nuovo (dopo la v0.10.0), che tiene chiavi, UID, revisioni e storia. Export e restore in un vault nuovo sono il ripiego, ma cambiano le chiavi (prendono un prefisso) e gli UID, e perdono la storia: chi legge per chiave non ritrova i documenti. Dettagli: [cancellazione.md](cancellazione.md). Con la v0.3.0 l'unica via è ricreare il vault reimportando le fonti senza quella nota.
- **Non sovrascrivere senza controllo quando più agenti scrivono la stessa chiave.** Dalla v0.6.0: leggi la versione con `corpus_document`, poi scrivi con `"expected": <uid>` (o `"absent"` per una chiave nuova). Più scritture che devono entrare insieme (per esempio un elemento e la sua riga di registro) vanno in una sola `corpus_transaction`. Dettagli: [uso-arco-graphd.md](uso-arco-graphd.md#più-documenti-insieme-e-versione-attesa-dalla-v060).
- **Non scrivere la stessa entità in scope diversi** se deve unire più agenti: l'identità di un'entità comprende la sua classificazione. Ciò che è comune va nello scope 0.
- **Per avere tutto, segui le pagine.** Con un tetto (200 passaggi, 1.000 relazioni, o quello impostato in `limits`) la risposta dà `truncated: true` e, dalla v0.5.0, `next_offset`: ripassalo come `offset` con la stessa `revision` finché non manca. Con la v0.4.0 c'è solo `truncated`: restringi la domanda. Dettagli: [limiti.md](limiti.md).

## Esempio su dati reali

`crates/arco-bench/scripts/mail_archive.py` usa questo schema per le 19.157 mail del titolare: 28.467 documenti con gli allegati, import in 97 s e replay senza scritture. Mostra come dividere i documenti lunghi, come scegliere chiavi stabili e quali predicati usare per persone, cartelle, date, risposte e allegati.
