# K5b · Confronto e applicazione selettiva E1/E2

```sh
arco-graphd cli config.json operatore import-conoscenza condivisa repo --operativo operativo --formato testo --prova
arco-graphd cli config.json operatore import-conoscenza condivisa repo --operativo operativo --formato testo
arco-graphd cli config.json operatore import-conoscenza condivisa repo --operativo operativo --formato testo --umano
```

`--formato arco` (predefinito) legge E1; `testo` legge E2. `--umano` sceglie il
resoconto leggibile, anche insieme a `--prova`; senza questa opzione stdout resta
JSON. Un conflitto produce comunque un resoconto e uscita non zero. Errori sintattici
o di accesso precedenti al confronto sono segnalati su stderr.

## Base e confronto

`--operativo` indica il vault operativo di S1, distinto dal condiviso, con permesso
manage. La base sta lì, in META `knowledge_alignment_v1/<project>`, per chiave e
digest BLAKE3: nessun percorso né originale. Non entra in E1/E2, non consuma revisioni
del grafo e viaggia solo con una copia completa del vault operativo. Non è stato
riprovato un vecchio binario su questo record.

Il digest è della rappresentazione E1 canonica, anche per E2. Si uniformano insiemi
di archi/alias/riferimenti e rappresentazione testo/base64, **non i byte originali**,
dopo averne controllato l'hash. I costi degli archi usano il `f32` conservato dal core:
scrivere `0.3` non genera un falso conflitto al retry. Due archi con la stessa tripla
ma metadati differenti sono rifiutati, non scelti secondo l'ordine del file.

| Esito | Significato | Applicazione |
|---|---|---|
| `nuovo` | assente e mai allineato | crea |
| `uguale` | file e vault coincidono, anche senza base | conserva il contenuto; può confermare la base |
| `cambiato_nel_file` | vault uguale alla base, file diverso | aggiorna sul ramo di attesa |
| `cambiato_nel_vault` | file uguale alla base, vault diverso o ritirato | conserva vault e vecchia base |
| `conflitto` | divergenza reciproca o vincolo incompatibile | non sovrascrive |

Senza base non si inventa una parentela fra contenuti diversi. Un file mancante non
cancella nodi, documenti, righe di sequenza o vecchi digest.

## Applicazione

L'intero insieme è letto e validato prima delle scritture, riusando parser E1/E2 e
controlli del core su contenuti, campi, link, classificazione, chiavi, archi e sequenze.
I motivi applicativi sono indicati in `problemi`.

**Un conflitto impedisce l'applicazione dell'intero lotto e la base non avanza**,
neppure per altre righe indipendenti. Questa versione mantiene il merge unitario
del ramo di attesa; non promette applicazioni parziali fra righe divergenti.

In assenza di conflitti si apre `arco-conoscenza` e si ricalcola il piano sulla
fotografia del fork. Soltanto i nuovi/cambiati nel file vengono applicati:

- documenti con transazioni e versione attesa; titolo, originale, segmenti, claim,
  campi e link appartengono alla nuova versione;
- contenuto nativo conservando UID, chiave e storia di envelope/blob/testo;
- archi per differenza, con proprietà e citazione. Quelli identici non vengono
  riscritti, conservando anche la provenienza fissata;
- sequenze per estensione monotona: slot esistenti invariati, righe omesse conservate,
  nuovi slot oltre il contatore precedente, contatore mai ridotto. Il solo aumento
  del contatore è una modifica anche se tutte le righe sono `uguale`.

Non si rimuove e ricrea un arco `Approved` per aggirarne l'immutabilità. Proprietà,
citazione o identità documentale incompatibili danno conflitto già in prova. JSON
equivalente non cambia i byte dell'approvazione conservata. Revisionare un documento
non deve nascondere archi di sorgenti assenti dal lotto o cambiate soltanto nel vault:
questa dipendenza viene segnalata come conflitto.

Il merge controlla le scritture concorrenti. Un ramo lasciato attivo da un import
interrotto è indicato con il numero, non scartato automaticamente: va ispezionato
prima dell'eventuale scarto esplicito tramite `branch_control`.

## Resoconto e ripresa

Il JSON di applicazione mantiene i contatori K3 al primo livello e aggiunge:

- `confronto`: esiti per chiave, numero di **chiavi** in conflitto, motivi ed esterni;
- `applicato`: merge confermato; falso non promette un rollback;
- `base_confermata`: CAS e flush della base operativa confermati;
- `esito_incerto`: risultato della scrittura condivisa non determinabile dall'errore;
- `ramo_attesa`: ramo ancora da ispezionare, quando noto;
- `errore` e `testo`: causa e riassunto leggibile dello stesso risultato.

`digest_base`/`digest_vault` descrivono le chiavi/digest visibili, **non** i file
fisici di storage. La base si conferma dopo merge e flush condiviso, con CAS sulla
base letta inizialmente. Avanza solo per i contenuti che coincidono con la proiezione
finale del vault; le altre vecchie righe restano.

I due vault non hanno una transazione fisica comune. Merge riuscito e conferma
operativa fallita producono `applicato:true`, `base_confermata:false` e un errore
esplicito: non un annullamento. Un retry uguale può confermare senza riscrivere il
contenuto. Non si presume che un errore I/O significhi «niente scritto». Un merge
non confermato conserva il ramo per l'ispezione.

## Limiti distinti

`--prova` non imposta il project, non scrive base o repository e non apre rami. Un
database assente non viene creato neppure con `create:true`. Su database esistenti
evita backfill, nota proprietario e lavori in background. Fjall può toccare lock o
journal all'apertura: non è promessa l'identità fisica dei suoi file, né una nuova
prova di ogni migrazione storica. La prova non riserva i dati contro scritture future
e non simula guasti I/O, merge futuri o tutte le condizioni di storage.

Gli esterni sono attualmente elencati ma **non persistono né vengono ri-esportati**
quando il destinatario manca: questo è K5c, non un risultato di K5b.
Senza `--operativo`, l'import K3/K4 conserva il contratto originario: solo vault vuoto.
Nessun nuovo metodo MCP, formato fisico o rilascio è introdotto da questa applicazione.

