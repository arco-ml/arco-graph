# Aggiornare la vetrina pubblica

La vetrina `arco-ml/arco-graph-public` contiene una copia selezionata del rilascio, non la storia del repository privato. Il repository originale resta privato.

1. Partire dall'albero del tag del rilascio autorizzato, in una cartella separata; applicare le correzioni necessarie alla copia senza includere la storia privata.
2. Controllare tutto l'albero, inclusi file nascosti, binari e metadati: percorsi personali, indirizzi email, credenziali, nomi ritirati, contenuti riservati e collegamenti a repository privati. Verificare anche i vincoli delle licenze di terzi e non alterarne gli avvisi obbligatori. Risolvere ogni contrasto prima di pubblicare.
3. Verificare README, istruzioni, licenze, link e differenze rispetto al tag; documentare le modifiche della copia e le prove effettive. Non dichiarare effettuati controlli non svolti.
4. Preparare il commit sulla storia propria della vetrina, senza aggiungere remoti o commit del repository privato. Riesaminare il contenuto del commit e pubblicare soltanto dopo i controlli previsti.
5. Aprire la pagina pubblica senza autenticazione e controllare README, licenza e collegamenti; registrare versione, commit, esiti e limiti nel piano di rilascio.

La prima pubblicazione deve avere un solo commit; gli aggiornamenti successivi conservano la storia pubblica della vetrina e non riscrivono quella privata.
