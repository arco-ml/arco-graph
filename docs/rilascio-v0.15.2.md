# arco-graph v0.15.2

23 dicembre 2026. Sopra la v0.15.1: un solo cambio.

Su `stdio`, `vault_backup` non ferma più le altre richieste: la copia gira a parte, una alla volta. **La sua risposta può arrivare dopo quelle di richieste mandate dopo**: chi usa il server deve abbinare le risposte per `id` (JSON-RPC). Alla fine dell’ingresso il processo finisce le copie chieste. Una copia interrotta resta senza manifest e non si ripristina.

Provato su Windows con un vault di 340 MB: durante la copia 60 letture e scritture su 60 hanno avuto risposta (con la 0.15.1 nessuna). Non provati: una copia di 60 secondi, Linux oltre all’avvio. L’annullamento a richiesta non c’è.

Restano i limiti della 0.15.1, compreso quello con tre o più copie.

## English

Over `stdio`, `vault_backup` no longer holds back the other requests: the copy runs aside, one at a time. **Its reply may arrive after those of later requests**, so clients must pair replies by `id` (JSON-RPC). At the end of the input the process finishes the copies asked. An interrupted copy has no manifest and cannot be restored.

Tested on Windows with a 340 MB vault: 60 reads and writes out of 60 were answered during the copy (none with 0.15.1). Not tested: a 60 second copy, Linux beyond start-up. There is no cancellation on request.

The limits of 0.15.1 remain, including the one with three or more copies.
