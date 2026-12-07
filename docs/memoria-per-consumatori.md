# Arco Graph · Usarlo come memoria

Questa pagina spiega a un prodotto come arco-ken come salvare e ritrovare ricordi in arco-graph. Vale per il tag `v0.2.1`. Cosa è stabile e cosa no è nel [contratto per i consumatori](contratto-consumatori.md). Tutti i parametri sono nella [guida di arco-graphd](uso-arco-graphd.md).

I comandi qui sotto sono stati eseguiti dalla CLI su un vault nuovo il 7 dicembre 2026. Le risposte riportate sono quelle ottenute.

## Il modello in breve

- Un **ricordo** è un documento con una chiave stabile (per esempio `ricordi/lingua`), un testo originale, uno o più passaggi ricercabili e le asserzioni che ne ricavi.
- Un'**asserzione** è una tripla soggetto, predicato e oggetto fra entità `{"kind","name"}`. Cita il passaggio da cui nasce.
- Reimportare la stessa chiave con lo stesso contenuto non scrive nulla. Reimportarla con un contenuto diverso crea una nuova revisione: le asserzioni vecchie escono dalla vista corrente e restano leggibili nelle revisioni precedenti.
- La ricerca trova i passaggi per parole. Le relazioni si seguono per predicato. Ogni risultato riporta la fonte: chiave, documento, righe e revisione.

## 1. Configurazione

Una sessione che scrive e gestisce il vault (qui `ken`) e una di sola lettura (`lettore`). Il percorso del vault è relativo al file di configurazione.

```json
{
  "vaults": {"memoria": {"path": "vault-memoria", "durability": "buffer", "create": true}},
  "sessions": {
    "ken": {"vaults": {"memoria": {"write": true, "manage": true,
            "context": {"max_ring": "Public", "allowed_scopes": []}}}},
    "lettore": {"vaults": {"memoria": {}}}
  }
}
```

```sh
cargo build --locked --release -p arco-graphd
arco-graphd cli config.json ken call vault_mount '{"vault":"memoria"}'
# {"mounted":true}
```

## 2. Salvare un ricordo

`corpus_import` riceve il documento già preparato dal chiamante. `original` è la lista dei byte UTF-8 del testo. Le righe in `location` sono quelle dell'originale. `segment` è l'indice del passaggio in `segments`.

```json
{"vault": "memoria", "document": {
  "key": "ricordi/lingua", "title": "Lingua delle risposte",
  "original": [73, 108, 32, "…byte UTF-8 del testo…"], "ring": "Public", "scope": 0,
  "segments": [{"text": "Il titolare preferisce le risposte in italiano.\nDeciso nella sessione del 7 dicembre 2026.",
                "location": {"Lines": {"first": 1, "last": 2}}}],
  "claims": [{"subject": {"kind": "persona", "name": "titolare"}, "predicate": "preferisce",
              "object": {"kind": "lingua", "name": "italiano"}, "segment": 0}]}}
```

Per la prova la richiesta è stata generata da questo script (`ricordo.py TESTO PREDICATO OGGETTO`). L'adattatore di ken la costruirà nel proprio codice.

```python
import json, sys
testo = open(sys.argv[1], encoding="utf-8").read().strip()
righe = testo.split("\n")
doc = {"vault": "memoria", "document": {
  "key": "ricordi/lingua", "title": "Lingua delle risposte",
  "original": list(testo.encode("utf-8")), "ring": "Public", "scope": 0,
  "segments": [{"text": testo, "location": {"Lines": {"first": 1, "last": len(righe)}}}],
  "claims": [{"subject": {"kind": "persona", "name": "titolare"}, "predicate": sys.argv[2],
              "object": {"kind": "lingua", "name": sys.argv[3]}, "segment": 0}]}}
print(json.dumps(doc, ensure_ascii=False))
```

```sh
arco-graphd cli config.json ken call corpus_import "$(python ricordo.py t1.txt preferisce italiano)"
# {"claims":1,"document":1,"revision":1,"written":true}
arco-graphd cli config.json ken call corpus_import "$(python ricordo.py t1.txt preferisce italiano)"
# {"claims":1,"document":1,"revision":1,"written":false}   stesso contenuto: nessuna scrittura
```

## 3. Ritrovarlo per parole

```sh
arco-graphd cli config.json lettore call corpus_search '{"vault":"memoria","query":"risposte in italiano","limit":5}'
# {"hits":[{"branch":0,"document":1,"excerpt":"Il titolare preferisce le risposte in italiano.\nDeciso nella sessione del 7 dicembre 2026.",
#   "key":"ricordi/lingua","location":{"Lines":{"first":1,"last":2}},"revision":1,"title":"Lingua delle risposte"}],"revision":1}
```

La ricerca è lessicale: le parole della domanda devono comparire nello stesso passaggio. Non conosce sinonimi né traduzioni e restituisce al massimo 200 passaggi senza segnalare il taglio. Vedi i [limiti noti](contratto-consumatori.md#limiti-noti).

## 4. Ritrovarlo per relazioni

`corpus_paths` parte da un'entità e segue da uno a quattro predicati. È la strada per gli elenchi completi: `truncated: true` segnala che ci sono altri percorsi oltre `limit` (massimo 100).

```sh
arco-graphd cli config.json lettore call corpus_paths '{"vault":"memoria","topic":{"kind":"persona","name":"titolare"},"steps":["preferisce"]}'
# {"paths":[[{"object":{"kind":"lingua","name":"italiano"},"object_uid":3,"predicate":"preferisce",
#   "sources":[{"branch":0,"document":1,"key":"ricordi/lingua","location":{"Lines":{"first":1,"last":2}},"revision":1}],
#   "subject":{"kind":"persona","name":"titolare"},"subject_uid":2}]],"revision":1,"truncated":false}
```

Per leggere il testo completo della fonte usa `get_raw_blob` con `sources[].document`. Restituisce i byte dell'originale.

```sh
arco-graphd cli config.json lettore call get_raw_blob '{"vault":"memoria","uid":1}'
```

## 5. Aggiornare un ricordo e leggere lo storico

Reimporta la stessa chiave con il testo nuovo.

```sh
arco-graphd cli config.json ken call corpus_import "$(python ricordo.py t2.txt preferisce inglese)"
# {"claims":1,"document":4,"revision":2,"written":true}
arco-graphd cli config.json lettore call corpus_paths '{"vault":"memoria","topic":{"kind":"persona","name":"titolare"},"steps":["preferisce"]}'
# un solo percorso: preferisce → inglese, fonte document 4, revision 2
arco-graphd cli config.json lettore call corpus_search '{"vault":"memoria","query":"italiano","limit":5}'
# {"hits":[],"revision":2}   il testo vecchio non è più nella vista corrente
arco-graphd cli config.json lettore call corpus_paths '{"vault":"memoria","revision":1,"topic":{"kind":"persona","name":"titolare"},"steps":["preferisce"]}'
# preferisce → italiano, fonte document 1, revision 1
```

Ogni versione ha il proprio UID di documento. `get_raw_blob` con `"uid":1,"revision":1` restituisce ancora il testo del 7 dicembre.

## 6. Tenere vivo un processo

Ogni chiamata della CLI apre il vault e, alla prima ricerca, carica l'indice. Su un vault grande questo costa circa 2,5 s. Un consumatore che fa molte domande tiene aperto un processo MCP su stdio (o HTTP locale) e manda le chiamate come `tools/call`. Il risultato arriva come testo JSON in `result.content[0].text`.

```sh
printf '%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}' \
  '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"corpus_search","arguments":{"vault":"memoria","query":"inglese","limit":5}}}' \
  | arco-graphd stdio config.json lettore
```

Una richiesta oltre 2 MiB fa terminare il processo stdio. Dividi i documenti lunghi e resta sotto 1,5 MiB per richiesta: `original` come lista di byte JSON occupa circa quattro volte il testo.

## 7. Quando graph non c'è

Il processo può mancare, il vault può non esistere o non essere montabile. La CLI esce con codice diverso da zero e un messaggio su stderr, per esempio con un vault non creato:

```text
Error: "vault has not been created"
```

Via stdio il processo può chiudersi o non avviarsi. In tutti i casi il consumatore continua con il proprio ripiego (per arco-ken, SQLite) e riprova più tardi. Poiché un reimport identico non scrive, ken può reinviare i ricordi salvati nel ripiego senza creare duplicati.

## Esempio su dati reali

`crates/arco-bench/scripts/mail_archive.py` usa questo schema per 19.157 mail del titolare: 25.109 documenti, 298.169 asserzioni, import in 50 s e replay senza scritture. Mostra come dividere i documenti lunghi, come scegliere chiavi stabili e quali predicati usare per persone, cartelle, date, risposte e allegati.
