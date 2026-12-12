# Micro-piano G13 · `cli rebuild`: ricostruire un vault con le stesse voci

Approvato da coord-01 (e219d86a) dopo G12. Ramo `claude/plan-in-graph`.

## Perché

- **G10**: i keyspace creati dopo G10 hanno indice e filtro a blocchi piccoli. fjall però tiene la scelta fatta quando il keyspace nasce, quindi un vault creato prima resta lento con la cache predefinita. Sul vault di prova, «i miei compiti» fa 603 ms.
- **G12**: export e restore danno i blocchi piccoli (15 ms), ma cambiano chiavi, UID e revisioni, e perdono la storia.

Serve una ricostruzione che lasci il vault **identico voce per voce**.

## Che cosa

```text
arco-graphd cli CONFIG SESSIONE rebuild VAULT DESTINAZIONE
```

1. **Chi può.** Serve la gestione del vault. La destinazione non deve esistere; deve esistere la cartella che la contiene.
2. **Montaggio.** Il vault si monta come ogni comando della CLI. Se un arco-graphd lo tiene aperto, fjall rifiuta l'apertura con il messaggio di sempre sul proprietario: la ricostruzione si fa a servizio fermo.
3. **Copia.** Da **una sola fotografia** (snapshot) del vault si copiano tutte le voci di ogni keyspace, chiave e valore così come sono, in un database nuovo. Lì i keyspace nascono con le impostazioni di oggi: blocchi piccoli, stessa compressione. Le scritture vanno a lotti senza sincronizzazione, poi c'è una sola persistenza `SyncAll` alla fine.
4. **Confronto voce per voce.** La destinazione si rilegge e si confronta con la stessa fotografia del sorgente, keyspace per keyspace, nello stesso ordine: stessa chiave, stesso valore, stesso numero di voci. Se c'è anche una sola differenza, il comando dice qual è la prima ed esce con 1.
5. **verify.** La destinazione si apre come vault e passa `verify_storage`, cioè ogni voce e ogni originale contro il suo BLAKE3.
6. **Risposta.** Per keyspace: voci, byte di chiave e di valore, tempi della copia e del confronto, `ok`, e l'esito di verify.

Un keyspace del sorgente che il vault non conosce fa fallire la ricostruzione, invece di essere lasciato fuori in silenzio.

**Che cosa fa chi ricostruisce.** Il comando non tocca il sorgente. Il vault vecchio resta com'è e la sostituzione la fa chi gestisce: si ferma il servizio, si cambia `path` nella configurazione, oppure si spostano le cartelle, e poi si riavvia. Una sostituzione automatica è una proposta per dopo, non la faccio adesso.

## Che cosa resta uguale

Restano tutte le chiavi dei documenti, gli UID, i numeri di documento, le revisioni, la storia, i rami, i pin, le sequenze, gli scope e gli originali, perché sono tutti voci dei keyspace. Cambiano solo il formato interno delle tabelle e i file di fjall.

## Prove

- **arco-core, test interno.** Un vault con storia vera: più revisioni dello stesso documento, un ramo, una sequenza, un originale grande. Dopo `rebuild_into`, nella destinazione:
  - le letture della testa e di una revisione vecchia sono uguali;
  - UID e chiavi sono uguali;
  - il confronto dice ok.

  Rifiuti: una destinazione che esiste già.
- **Mutazioni.** Un keyspace saltato nella copia e una voce cambiata devono far rosso il confronto.
- **Dall'ingresso vero.** Un test di trasporto con il binario compilato: `cli rebuild` e poi il servizio avviato sulla destinazione. Devono dare le stesse risposte di `corpus_document` (anche a una revisione vecchia) e di `corpus_select`.
- **Misure.** Sulla copia del vault G6 vecchio da 202 MB: tempo della ricostruzione, poi il banco `--g10` con la cache predefinita sul vecchio e sul ricostruito. Questa volta anche le letture puntuali, perché le chiavi sono le stesse.
- **Suite.** La suite intera una volta, quando la macchina è libera, poi clippy e fmt.

## Non in G12/G13

- la sostituzione automatica del vault;
- una ricostruzione a servizio acceso.

Stima: 3–4 ore.
