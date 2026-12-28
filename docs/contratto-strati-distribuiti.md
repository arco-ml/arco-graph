# Contratto degli strati distribuiti

[English version](distributed-layers-contract.md) · [Prova di oggi](prova-strati/oggi.py) · [Modello del passaggio](prova-strati/passaggio.py) · [Modi di importazione](importazione.md) · [Contratto per i consumatori](contratto-consumatori.md)

**23 dicembre 2026 · versione 3, proposta da verificare.** Schede E-890afa508703 e E-e557f8af3bd6. La versione 3 riunisce le forme dei comandi scritte da chi ha costruito i blocchi G4, G5 e G6 (capitoli 4, 5 e 12; nella 0.16.0; lo stato di verifica di ogni blocco sta nella sua scheda) e fissa portata e durata del consenso di `layer-adopt` (capitolo 2, casi L37–L40). Dove il programma fa diversamente dal testo di prima, la differenza è scritta accanto, in una riga che comincia con **Differenza**. La versione 2 ha riscritto il cambio di `publisher` (capitoli 2, 3, 4, 5, 9), che nella prima si contraddiceva con tre copie: causa e controllo sono in fondo al capitolo 9. È un contratto in parte realizzato: **la 0.16.0 porta i blocchi G3–G6 (manifesto, generazione, iscrizione, allineamento, pubblicazione) e il ritiro dei documenti; firma, proposte con esito e subentro `adopt` non esistono ancora**. Che cosa c'è e che cosa manca è nel capitolo 13, con dieci casi rilanciabili. «Deve» indica un obbligo; **[APERTA Qn]** indica una scelta che spetta al titolare, elencata nel capitolo 16. Dove serve un comportamento prima della risposta, il testo indica quello prudente, senza darlo per deciso.

## 1. Scopo e confini

Più copie di arco-graph, su computer diversi o sullo stesso, tengono allineato uno **strato**: un insieme di note condivise con un nome, un solo computer che pubblica e un numero di versione. Bastano due o più arco-graph: nessun altro prodotto è necessario.

- arco-graph **produce e consuma una cartella** (capitolo 3). Non la sposta, non apre porte, non manda posta.
- Un'**applicazione ospite**, uno script a orario o una persona decidono quando allinearsi e spostano la cartella. Il contratto non ne presuppone nessuno.
- Il contratto non dipende dal trasporto (capitolo 10) né da chi emette le chiavi (capitolo 11).
- Restano fuori: archi fra strati diversi, lettura in diretta dei vicini (la federazione sperimentale resta com'è), più computer che pubblicano lo stesso strato, cifratura del contenuto.

I nomi nuovi di campi, comandi, stati e codici sono in inglese. Quelli che esistono (`export-conoscenza`, `import-conoscenza`, `indice.json`, gli esiti `nuovo`, `uguale`, `cambiato_nel_file`, `cambiato_nel_vault`, `conflitto`) non cambiano con questo contratto.

## 2. Strato, copia, chi pubblica

| Termine | Che cos'è |
|---|---|
| `layer` | Lo strato: un nome uguale su ogni computer, per esempio `hw-intel-b60` o `llm-comune` |
| copia | Il vault a zona condivisa che tiene lo strato su un computer |
| quaderno | Il vault operativo del computer: resta locale e non viaggia. Le note nascono qui |
| `publisher` | **Il computer** che pubblica le generazioni dello strato. Uno solo per strato |
| deposito | La cartella da cui le copie leggono e in cui il `publisher` scrive (capitolo 10) |
| base | La generazione, con la sua impronta, che una copia ha applicato o pubblicato per ultima. Sta nella configurazione locale |
| discendenza | La catena delle generazioni da cui uno stato viene (capitolo 3). Uno stato **discende** da un altro se la sua catena lo contiene, con lo stesso numero, la stessa impronta e lo stesso `publisher` |

- **Chi approva è una persona, chi pubblica è un computer.** arco-graph riconosce il computer, non la persona né il programma che lo usa: con la firma sa *da quale computer* viene una generazione (capitolo 11), e l'esito di una revisione porta il nome di chi l'ha fatta come **dichiarato**, mai come attestato.
- La parola `owner` qui non si usa: nei contratti delle chiavi e della posta indica la persona o l'organizzazione a cui appartengono i computer. Lo strato ha un `publisher`.
- Il `publisher` è scritto nel manifesto. Ogni copia tiene il **`publisher` atteso**: quello del primo manifesto che ha applicato, poi quello che le regole qui sotto le fanno accettare. Cambia in due soli modi.
- **Passaggio dichiarato** (`layer-transfer <strato> <computer>`). Il vecchio `publisher` pubblica una generazione il cui manifesto nomina il `successor`; da quel momento non pubblica più e la sua copia è in sola lettura. Il nuovo diventa `publisher` quando ha applicato quella generazione: riparte da lì, e la sua prima generazione è la successiva. Le altre copie lo accettano senza comandi locali, anche se hanno saltato la generazione del passaggio: lo provano la catena e il manifesto del vecchio `publisher`, conservato nel deposito (capitoli 3 e 4). Un passaggio non si ritira: per tornare indietro il nuovo ne fa un altro.
- **Subentro senza passaggio** (`layer-adopt`), quando il vecchio è perso. È sempre un comando locale di un operatore, mai l'effetto di una cartella ricevuta, e ha due forme. Sul computer che subentra, `layer-adopt <strato> --self`: è accettato **solo se la sua copia è alla stessa generazione e impronta del deposito**; se è più indietro riceve `takeover_behind` con i due numeri e deve prima allinearsi. Su ogni altra copia, `layer-adopt <strato> <computer> --generation <n>`: la copia dà il suo **consenso** al subentro di quel computer, e di nessun altro, nei limiti scritti qui sotto.
- **Il consenso al subentro ha una portata e una durata.** *(Decisione di coord-01 del 23/12/2026, scheda E-e557f8af3bd6: è una scelta tecnica, il titolare può cambiarla.)* `layer-adopt <strato> <computer> --generation <n>` registra nello stato locale un consenso per **quel computer** e **quella generazione**: `n` è la generazione in cui la catena cambia `publisher`, cioè la prima del nuovo, quella che `publisher_changed` nomina insieme al computer; si può dare anche prima che sia pubblicata. Senza `--generation` il comando è rifiutato (`layer_config`). Il consenso giustifica un solo cambio di `publisher` (capitolo 4): quello la cui voce di catena porta `takeover: "adopt"`, quel computer e quel numero.
  - **Si consuma al primo subentro applicato.** Quando un allineamento che lo usa è applicato, il `publisher` atteso diventa il nuovo e il consenso è tolto dallo stato. Un rifiuto non lo consuma.
  - **Scade.** Vale 24 ore dal comando, secondo l'orologio di questo computer. 24 è il valore di partenza del parametro `adopt_consent_hours` della configurazione locale; la scadenza è calcolata e scritta al momento del comando, e cambiare il parametro dopo non la sposta.
  - **Uno solo.** Una copia tiene un consenso per strato: un nuovo `layer-adopt` sostituisce il precedente. Sta in `layers/<strato>.json`, campo `consent` (`computer`, `generation`, `grantedAt`, `expiresAt`), e `layer-show` lo mostra.
  - **Quando non vale.** Scaduto, già usato, dato per un altro computer o per un'altra generazione, il consenso non giustifica niente: l'allineamento è rifiutato con `publisher_changed`, la copia non cambia, e il testo dice perché il consenso presente non vale. Sono i casi L37, L38, L39 e L40 del capitolo 14.
  - **La rinuncia di chi era `publisher` non scade.** Su una copia che pubblicava, lo stesso comando toglie subito il diritto efficace di pubblicare (`not_publisher`, caso L33): questo effetto non ha durata e non torna indietro. A scadere è solo il consenso ad applicare le generazioni del nuovo.
- **Quale copia subentra.** Subentra *lo stato* più avanti, sul computer che l'operatore sceglie. Se il deposito c'è, il computer scelto si allinea al deposito e poi subentra. Se il deposito è perso insieme al `publisher`, l'operatore legge la generazione di ogni copia rimasta (`layer-show`), fa rinascere il deposito dalla più avanti (`layer-reseed`, capitolo 5), e il computer scelto si allinea e subentra. A parità di generazione le copie hanno la stessa impronta: una vale l'altra. Il programma non può sapere se esiste una copia più avanti che non vede: se l'operatore riparte da una copia indietro, la copia più avanti rifiuta il ramo nuovo (`layer_fork`) e i suoi ritiri non si perdono (capitolo 9).
- **Se il vecchio torna.** Dopo un passaggio dichiarato, anche se ripristinato da un backup, si allinea, riconosce il proprio passaggio e non è più `publisher`. Dopo un subentro, la sua pubblicazione sul deposito si ferma (`publish_behind`) e il suo allineamento è rifiutato (`publisher_changed`) finché il suo operatore non accetta il subentro con `layer-adopt <strato> <computer>`: allora smette di essere `publisher`, e ciò che aveva scritto senza pubblicarlo diventa una proposta (capitolo 4). Se continua a pubblicare in un'altra cartella, le copie che hanno accettato il subentro rifiutano le sue generazioni.
- Un computer ha uno di tre diritti su uno strato: `read`, `propose`, `publish`. Il diritto sta nella configurazione locale; `publish` è efficace solo se il computer è il `publisher` atteso dalla propria copia: ha creato lo strato, oppure ha applicato la generazione che lo nomina `successor`, oppure è subentrato con `layer-adopt --self`.
- **La copia di chi non pubblica è in sola lettura.** Le scritture dirette nel vault dello strato devono essere rifiutate (`layer_read_only`): si scrive nel quaderno e si propone (capitolo 7). Così un allineamento non è mai un conflitto.

## 3. Manifesto e generazione

La cartella dello strato è quella di oggi, più un file:

```text
<radice dello strato>/
  conoscenza/layer.json          manifesto, scritto solo dal publisher
  conoscenza/layer.sig           firma del manifesto, quando c'è (capitolo 11)
  conoscenza/layer-chain.json    catena delle generazioni, scritta solo dal publisher
  conoscenza/layer-handover-<n>.json, .sig
                                 manifesto e firma della generazione n, con cui un publisher ha nominato il successore
  conoscenza/arco/indice.json    indice di oggi, con le impronte BLAKE3 di ogni file
  conoscenza/arco/…              un file per nota, come oggi
  proposals/<nodo>/<id>/…        proposte: ogni computer scrive solo nella propria cartella (capitolo 7)
  outcomes/<nodo>/<id>.json      esiti delle proposte, scritti solo dal publisher
```

```json
{
  "layerFormat": 1,
  "layer": "hw-intel-b60",
  "project": "hw-intel-b60",
  "publisher": "pca",
  "identity": "unverified",
  "generation": 7,
  "index": "blake3:4ff785c5…",
  "chain": "blake3:9a01c3e7…",
  "publishedAt": "2026-12-23T13:00:00Z",
  "finding": { "conditions": ["card", "cards", "driver", "engine", "mode", "model", "os"],
               "names": ["model"] }
}
```

- **Perché lì.** Provato su 0.15.1 (caso O8): un file in più dentro `conoscenza/arco/` fa rifiutare la cartella; in `conoscenza/` o nella radice è ignorato, e un'esportazione lo conserva (O5). Vale anche per `layer-chain.json` e `layer-handover-7.json`, provati con questi nomi. Un campo in più nell'indice è ignorato da chi importa e cancellato dalla prossima esportazione (O5, O8): l'indice non può portare la generazione.
- `index` è l'impronta dei byte di `indice.json`. L'indice nomina ogni file con la sua impronta: il manifesto, e la sua firma, coprono quindi tutto lo strato. Un manifesto che non corrisponde all'indice deve essere rifiutato (`manifest_mismatch`).
- `generation` è un intero che cresce di uno a ogni pubblicazione. Lo assegna solo il `publisher`. **È l'unico numero d'ordine, e non ce n'è un secondo**: date e numeri di revisione dei vault non si confrontano fra computer. Ordina gli stati di una stessa discendenza. Due stati che non discendono l'uno dall'altro non hanno ordine: il numero più alto non vince (`layer_fork`, capitolo 4).
- **La catena.** `layer-chain.json` ha una voce per ogni generazione dello strato, dalla prima: numero, impronta dell'indice, `publisher`; in più `successor` nella generazione di un passaggio, e `takeover` (`transfer` o `adopt`) nella prima generazione di un nuovo `publisher`:

```json
{ "chainFormat": 1, "layer": "hw-intel-b60", "generations": [
  { "generation": 1, "index": "blake3:07c2…", "publisher": "pca" },
  { "generation": 7, "index": "blake3:4ff785c5…", "publisher": "pca", "successor": "pcc" },
  { "generation": 8, "index": "blake3:e19a…", "publisher": "pcc", "takeover": "transfer" } ] }
```

  (qui le generazioni da 2 a 6 sono omesse per brevità: nel file ci sono tutte.) L'ultima voce deve coincidere con il manifesto. `chain` nel manifesto è l'impronta dei byte del file: la firma del manifesto copre anche la catena. Una catena che non corrisponde è `manifest_mismatch`. Serve perché una copia salta generazioni: con la catena controlla che ciò che riceve **discenda** da ciò che ha. Pesa circa 150 byte per generazione; in questa versione non si accorcia. Sostituisce il campo `previousIndex` della prima stesura, che diceva solo il passo precedente e non aveva una regola.
- `successor` compare nel manifesto solo nella generazione di un passaggio. Il nuovo `publisher`, alla sua prima pubblicazione, copia nel deposito i byte di quel manifesto e della sua firma (`layer-handover-<n>.json`, `.sig`): servono a chi ha saltato quella generazione.
- `identity` è `unverified` finché non c'è un fornitore di chiavi: `publisher` è allora un nome dichiarato. Con la firma diventa `verified` e `publisher` è l'identificativo del nodo.
- `finding.conditions` dichiara i campi che sono condizioni di una scoperta in questo strato; `finding.names` quelli che contengono nomi propri (capitolo 6).
- Una cartella con manifesto deve dichiarare nell'indice un formato che le versioni senza strati non leggono (`arco-conoscenza/3`): un programma vecchio deve rifiutarla dicendolo, non importarla saltando i controlli. Oggi una cartella con un ritiro dichiara `arco-conoscenza/2`, e la 0.14.0 la rifiuta per intero (provato il 23/12 con una cartella scritta dalla 0.15.0): stesso meccanismo.
- Il manifesto si verifica sui byte ricevuti, senza riscriverlo. Per questo in un deposito git serve `conoscenza/** -text` (capitolo 10).

## 4. Iscrizione e allineamento

**Iscriversi** (`layer-subscribe <strato> <radice> --right read|propose|publish`) scrive nella configurazione locale: nome, radice, diritto, regola della firma, e dopo la prima importazione il `publisher` atteso e la base (generazione e impronta), con manifesto, firma e catena così come sono stati ricevuti. Crea la copia vuota e il legame con il quaderno. Lo cambia solo l'operatore locale. Disiscriversi toglie la voce: la copia resta e non si aggiorna più.

**Forma dei comandi (blocco G4).** La copia e il quaderno sono due vault **già dichiarati nella configurazione**, e il computer si dà un nome, finché non c'è un fornitore di chiavi:

```text
layer-init      <strato> <radice> --vault <copia> --notebook <quaderno> --computer <nome> [--conditions a,b] [--names c]
layer-subscribe <strato> <radice> --right read|propose|publish --vault <copia> --notebook <quaderno> --computer <nome>
layer-show      <strato>
```

- `layer-init` crea lo strato: il diritto è `publish`, il `publisher` atteso è `--computer`, la cartella non deve avere già un manifesto. La copia può avere già delle note; per `layer-subscribe` deve essere vuota.
- La copia ha `shared_zone`; il quaderno è un altro vault, senza `shared_zone`. Nomi di strato e di computer: lettere ASCII minuscole, cifre, `-`, `_`, `.`.
- **Lo stato è di questo computer**: `layers/<strato>.json` accanto alla cartella della copia, con `layer`, `root`, `right`, `computer`, `vault`, `notebook`, `publisher`, `base`, e `consent` quando c'è un consenso al subentro (capitolo 2). `root` è relativo alla cartella che contiene `layers/` (assoluto solo se sta su un altro disco). Non sta mai nella cartella dello strato né nel deposito: un comando che lo metterebbe lì, o che metterebbe lì la copia, è rifiutato. Nessuna esportazione né pubblicazione lo porta fuori.
- Rifiuti: `not_subscribed`, `already_subscribed` (lo strato è già qui, o la copia è di un altro strato), `layer_config` (richiesta o configurazione non adatta). Ogni rifiuto precede la prima scrittura dello stato.

**Allinearsi** (`layer-sync <strato>`) legge il manifesto e applica lo stato pubblicato. Deve valere, in quest'ordine:

| Che cosa trova | Esito |
|---|---|
| Manca il manifesto, o il formato non è conosciuto | Rifiuto: `manifest_missing`, `format_unsupported` |
| Nome dello strato diverso da quello dell'iscrizione | Rifiuto: `layer_mismatch` |
| `index` diverso dall'impronta di `indice.json`, o un file diverso dalla sua impronta | Rifiuto: `manifest_mismatch` |
| `chain` diverso dall'impronta di `layer-chain.json`, o ultima voce della catena diversa dal manifesto | Rifiuto: `manifest_mismatch` |
| Firma richiesta e assente, non valida, o di un computer diverso dal `publisher` scritto nel manifesto | Rifiuto: `signature_required`, `signature_invalid` |
| La copia non ha ancora una base | Applica e registra, con `first_sync: true` |
| Stessa generazione e stessa impronta della base | Niente da fare: `up_to_date`, senza scrivere. Una sola eccezione, del blocco G6: la copia tornata indietro (capitolo 5) |
| Generazione più bassa, che la catena della copia contiene con quell'impronta | Rifiuto: `layer_stale`, **con i due numeri** |
| Ogni altro stato che **non discende** dalla base: stessa generazione con un'altra impronta; generazione più alta la cui catena non contiene la base; generazione più bassa di un altro ramo | Rifiuto: `layer_fork`, con la generazione della base |
| Discende dalla base, ma dopo la base la catena cambia `publisher` senza giustificazione | Rifiuto: `publisher_changed`, con il computer e la generazione |
| Discende dalla base, e ogni cambio di `publisher` è giustificato | Applica, poi registra base, catena e `publisher` atteso |

- **Il numero più alto non basta: lo stato deve discendere dalla base.** Una copia applica solo ciò la cui catena contiene la sua base. Un ramo ripartito da una generazione vecchia non entra, qualunque numero abbia raggiunto, e una copia non mescola mai due rami.
- **Un cambio di `publisher` è giustificato** in due soli casi. *Passaggio*: la voce precedente nomina quel computer come `successor`, la voce nuova porta `takeover: "transfer"`, e nel deposito c'è il manifesto della generazione del passaggio (`layer-handover-<n>.json`), uguale alla voce della catena e, dove la firma è in uso, firmato dal vecchio `publisher`. *Subentro*: la voce nuova porta `takeover: "adopt"` e questa copia ha un consenso valido per quel computer e per la generazione di quella voce (`layer-adopt`, capitolo 2): non scaduto e non ancora usato. Dopo una voce con `successor`, la generazione successiva deve essere del successore: se pubblica ancora il vecchio, è `publisher_changed`.
- **Si applica lo stato, non la storia.** Una copia rimasta indietro di molte generazioni si allinea in un passo solo, senza recuperarle in ordine. Ripetere l'allineamento non cambia niente.
- **Lasciare lo stato che si ha per uno che non ne discende** (una generazione più bassa, o un altro ramo) è possibile solo con una scelta esplicita: `layer-sync --rollback <generazione>`. Il numero deve essere quello che il deposito porta, altrimenti l'esito resta il rifiuto. Verso un altro ramo il `publisher` del deposito deve essere quello atteso o uno adottato, altrimenti `publisher_changed`. Tornare a una generazione vecchia della propria discendenza non cambia il `publisher` atteso. Senza quella scelta una cartella vecchia o di un altro ramo non entra mai.
- **La scelta esplicita non perde i ritiri.** La ricevuta deve elencare i ritiri e le cancellazioni che la copia aveva e lo stato nuovo non ha (`lostRetirements`), e le note che non ci sono più (`droppedNotes`). Con il diritto `propose` o `publish` i ritiri persi devono essere scritti anche come proposta `retire` nella propria cartella (capitolo 7): il `publisher` li trova in revisione.
- **Scritture non pubblicate.** Se la copia è di un computer che era `publisher` e non lo è più, e contiene scritture mai pubblicate, l'allineamento deve prima scriverle come proposta nella propria cartella. Niente è scartato in silenzio.
- Ogni allineamento che scrive fa prima il backup e lascia la ricevuta, come oggi; la ricevuta deve portare in più strato, generazione di partenza e di arrivo.
- Un computer appena iscritto non ha una base: accetta ciò che trova e fissa come `publisher` atteso quello del manifesto, o il `successor` se il manifesto lo nomina. È il solo momento in cui una cartella vecchia può entrare senza scelta esplicita, e l'esito deve dirlo (`first_sync: true`).
- Lo stato del quaderno non viaggia e non è toccato dall'allineamento.
- Con la copia montata da un servizio acceso l'allineamento deve funzionare lo stesso: si chiede al servizio, anche da MCP. Oggi è rifiutato (capitolo 13).

**Forma del comando (blocco G5).** `layer-sync <strato> [--rollback <generazione>]` scrive su stdout **un oggetto JSON**, anche quando rifiuta:

```json
{ "layer": "hw", "outcome": "applied|up_to_date|refused", "code": null, "message": null,
  "fromGeneration": 1, "toGeneration": 4, "firstSync": false,
  "added": [{"key": "hw:nota/b", "title": "b"}], "changed": [], "retired": [], "restored": [],
  "lostRetirements": [], "droppedNotes": [], "receipt": {} }
```

Uscita 0 per `applied` e `up_to_date`, 1 per `refused`; un errore d'uso o di disco esce con 1 e scrive solo su stderr. `title` è `null` per le note senza titolo. La ricevuta (strato, generazioni, impronta, `--rollback`, backup, ritiri persi e note uscite) sta anche in `receipts/<copia>/<backup>.json`.

**Note uscite.** Una nota che la copia ha e la cartella non ha più viene ritirata nella copia, nella stessa applicazione: ricerca e letture non la mostrano più, la storia e il backup la conservano. Vale anche per una nota scritta a mano sulla copia. L'esportazione della copia non ne porta il ritiro né, se poi torna, il segno di ripristino, finché non è il `publisher` a ritirarla. Sul computer del `publisher`, senza `--rollback`, la nota resta: può essere una scrittura non ancora pubblicata.

**Mai uno strato vuoto.** La generazione vecchia passa in `.layer-replaced/conoscenza` prima che la nuova prenda il suo posto. Se `conoscenza/` in quel momento manca, `layer-sync`, `layer-subscribe` e `layer-check` leggono la vecchia da lì, intera; il `publish` seguente la rimette a posto. È un limite accettato: chi legge la cartella con altri strumenti usa il commit di git e non i file di lavoro, perché in quell'intervallo `conoscenza/` può mancare.

**Non ancora fatto in questo blocco:** la firma (capitolo 11); le proposte dei ritiri persi e delle scritture non pubblicate (restano elencati nella risposta; blocco G9 e successivi); il subentro `adopt`, sempre rifiutato (G20); l'allineamento con la copia montata da un servizio acceso, che oggi risponde `vault_busy` (G14).

## 5. Pubblicazione

`layer-publish <strato>` scrive nel deposito lo stato della copia del `publisher`, l'indice, la catena con una voce in più e il manifesto con la generazione successiva alla base.

- Solo il `publisher` pubblica: il computer con diritto `publish` che è il `publisher` atteso dalla propria copia (capitolo 2). Ogni altro computer deve ricevere `not_publisher` **prima che un byte sia scritto**: anche chi ha passato lo strato, e il successore che non ha ancora applicato la generazione del passaggio.
- **Si pubblica solo sopra la propria base.** Il deposito deve portare la stessa generazione e la stessa impronta della base di chi pubblica: quella che ha pubblicato per ultima oppure, se non ha ancora pubblicato (dopo un passaggio o un subentro), quella che ha applicato. La generazione nuova è la base più uno: **un nuovo `publisher` riparte dalla generazione da cui subentra, mai da una più vecchia.** Altrimenti il comando si ferma, dice le due coppie di numero e impronta e il rimedio:

| Il deposito | Esito | Rimedio |
|---|---|---|
| discende dalla base: qualcuno ha pubblicato dopo (ripristino da backup, subentro) | `publish_behind` | `layer-sync`, poi ripetere; se l'allineamento è rifiutato decide una persona |
| è una generazione da cui la base discende (deposito tornato vecchio) | `publish_behind` | `layer-reseed`, poi ripetere |
| non discende dalla base e non la precede | `layer_fork` | Decide una persona |
| non ha manifesto, e chi pubblica ha una base | `manifest_missing` | `layer-reseed`: un percorso sbagliato non deve creare un secondo deposito |

- **`layer-transfer <strato> <computer>`** è una pubblicazione, con le stesse condizioni, il cui manifesto e la cui voce di catena nominano il `successor`. Subito dopo chi l'ha fatta non è più `publisher`.
- **La prima pubblicazione di un nuovo `publisher`** porta nella voce di catena `takeover` (`transfer` o `adopt`). Dopo un passaggio copia nel deposito, byte per byte, manifesto e firma della generazione del passaggio.
- **`layer-reseed <strato>`** riporta nel deposito la generazione che la copia ha: manifesto, firma, catena, manifesti dei passaggi e contenuto, **con gli stessi byte ricevuti**. Non crea una generazione e non cambia `publisher`. Lo può fare ogni copia iscritta, perché scrive ciò che il `publisher` ha già pubblicato; è ammesso solo se il deposito non ha manifesto o porta una generazione da cui la copia discende. Deposito alla stessa generazione: `up_to_date`. Deposito più avanti: `layer_stale`. Altro ramo: `layer_fork`. Il contenuto riscritto deve dare la stessa impronta dell'indice, altrimenti `manifest_mismatch` e niente è scritto.
- I controlli sul contenuto sono già passati alla scrittura (capitolo 6). Se uno scatta lo stesso in pubblicazione, l'errore deve nominare la nota e il campo, e non lasciare file scritti a metà.
- La pubblicazione non tocca ciò che sta fuori da `conoscenza/`: proposte ed esiti restano.
- La risposta contiene l'**avviso** (capitolo 10), pronto per essere consegnato da chi trasporta.
- Tornare a uno stato precedente è una pubblicazione nuova, con una generazione più alta. La storia non si riscrive.

**Forma del comando (blocco G6).** `layer-publish <strato>` risponde con l'avviso `{"notice":"layer_published","layer","generation","index"}`; un rifiuto è un errore su stderr che comincia con il codice (diverso da `layer-sync`, che risponde con un oggetto JSON anche quando rifiuta).

- **Tutto o niente.** La nuova `conoscenza/` si prepara in `<radice>/.layer-publish/`; quella vecchia passa in `.layer-replaced/conoscenza` e la nuova ne prende il posto. Se il processo muore fra i due passaggi vale «Mai uno strato vuoto» (capitolo 4) e la pubblicazione seguente la rimette. La generazione in corso è annotata nello stato locale: se è uscita ma lo stato non è stato scritto, la pubblicazione seguente la riconosce come propria.
- **Differenza** da «scrittura intera o niente» (capitolo 15, G6), da decidere nella verifica del blocco: fra i due passaggi c'è un momento in cui il deposito non ha `conoscenza/`, né la generazione vecchia né la nuova. Chi legge è rifiutato senza scrivere e la vecchia resta in `.layer-replaced/`; ma se il `publisher` si ferma lì e non pubblica più, il deposito resta senza manifesto finché una copia iscritta non lo fa rinascere (`layer-reseed`, che ancora non c'è).
- **Copia tornata indietro.** Se la copia non ha più note o ritiri che il deposito porta (backup del vault ripristinato), `layer-publish` risponde `publish_behind` e `layer-sync` riapplica il deposito anche a generazione uguale: è l'eccezione alla riga `up_to_date` della tabella del capitolo 4, e un terzo uso di `publish_behind` oltre ai due della tabella qui sopra. Le versioni più vecchie di un documento ancora presente non sono riconosciute in questo modo.
- **Manifesto rimesso indietro.** Se nel deposito solo `layer.json` è tornato a una generazione precedente della stessa catena (rimesso a mano o dal commit di git), `layer-check` e `layer-sync` rispondono `manifest_mismatch` e il `publisher` riprende con `layer-publish`: vale quando la catena è identica a quella della sua base, l'indice è quello della sua base e il manifesto trovato è quello di una generazione di quella catena. La generazione nuova è l'ultima più uno; la storia non si riscrive. Ogni altro caso resta `manifest_mismatch`. `layer-stamp`, che non ha una base, resta rifiutato.
- **Non ancora fatto:** `layer-sync --notice`, la firma, `layer-reseed`. Un percorso assoluto che sta sotto la radice dello strato non è reso relativo: è rifiutato.

**Sola lettura della copia (blocco G7).** Chi non pubblica non scrive nel vault di uno strato iscritto: la scrittura è rifiutata con `layer_read_only: <vault> is the copy of the layer <strato> and this computer does not publish it, nothing was written; write in the notebook <quaderno>`. Vale per le chiamate che cambiano il contenuto dal servizio (CLI `call`, MCP e HTTP: le chiamate di scrittura, `corpus_purge`, `corpus_sequence_restore`, le azioni di `branch_control` diverse dalla lettura) e per i comandi `retire-knowledge`, `restore-retired`, `import-conoscenza` (anche quando il vault iscritto è quello `--operativo`), `derive`, `restore` e `sync`.

- Il segno di sola lettura sta **nei dati del vault**: vale con ogni nome, cartella e configurazione. Lo scrivono `layer-subscribe` e ogni `layer-sync` riuscito, anche quando risponde `up_to_date`; lo toglie solo il diventare `publisher`. Non c'è un comando per liberare una copia.
- Una copia iscritta prima del segno lo riceve alla prima apertura, quando la cartella corrisponde allo stato iscritto, o al primo `layer-sync`. Fino ad allora è riconosciuta dal nome del vault e dalla cartella (`directory`). Uno stato della 0.16.0 non ha la cartella: se la copia è aperta solo con un altro nome, e la configurazione non ha il vault dell'iscrizione, si scrive solo nel quaderno.
- Un backup preso **prima** dell'iscrizione non ha il segno: `restore-backup` lo dice nel campo `warning`; il vault ripristinato, con un altro nome, si scrive finché non ci passa un `layer-sync`.
- Export e import non portano il segno.
- Scrive solo il computer iscritto come `publisher` con diritto `publish`. `layer-sync` continua ad allineare la copia.
- Se un file di iscrizione non si legge, le scritture sono rifiutate (`layer_config`) finché non torna leggibile.
- Restano permesse le operazioni di gestione che non cambiano il contenuto: montaggio, backup, `set_project`, registrazione di uno scope, compattazione, indice di ricerca.
- Il rifiuto vale per questo programma: una versione precedente scrive ancora nella copia.

## 6. La scoperta

Una scoperta (`finding`) è **una misura in certe condizioni**, non una frase generale. È un documento con campi, perché i campi si cercano per valore.

| Parte | Campi |
|---|---|
| Condizioni | Quelle dichiarate in `finding.conditions` del manifesto, tutte presenti |
| Affermazione | `claim` (testo), `value`, `unit` |
| Prova | `command`, `log_digest`, `measured_at`, `machine` |
| Stato | `status`: `valid` o `retired` (capitolo 9) |

- **La chiave contiene tutte le condizioni e il computer che ha misurato**, in minuscolo: `finding/<condizioni in ordine>-by-<machine>`. Caratteri ammessi: lettere minuscole, cifre, punto, trattino. Due computer non scrivono mai la stessa chiave; due misure in condizioni diverse non finiscono mai sotto lo stesso nome.
- **I controlli avvengono alla scrittura**, sulla nota che si scrive e con il motivo: chiave fuori regola (`key_rule`), condizione dichiarata mancante o diversa da quella nella chiave (`key_rule`), testo vietato in chiave, titolo, campo o testo (`forbidden_text`, con il nome del campo), chiave già presente con sole maiuscole diverse (`key_rule`). Oggi scattano all'esportazione e fermano tutto lo strato (capitolo 13).
- **I nomi propri passano.** Un campo elencato in `finding.names` (il nome di un modello, di un driver, di un motore) non è sottoposto alla regola dell'entropia; resta sottoposto ai divieti per i segreti in forma nota e per i percorsi assoluti. Un segreto vero resta sempre bloccato.
- Senza la prova completa una scoperta può essere proposta, ma non entra in automatico (capitolo 7): `evidence_missing` è un motivo di revisione, non un rifiuto alla scrittura.
- Le condizioni si cercano per sovrapposizione: chi ha otto schede chiede «scheda B60» e trova anche le misure fatte con una.
- Quali siano le condizioni giuste per uno strato lo decide chi conosce il dominio: il contratto fissa il meccanismo, non l'elenco. **[APERTA Q4]**

**Forma (blocco G8).** `layer-init` accetta `--conditions a,b` e `--names c`, facoltativi: nomi di campo in minuscole, cifre, `_ - .`, senza vuoti né doppi; una lista sbagliata è `layer_config` e niente è scritto. Senza, lo strato non ha condizioni, come prima. Valgono per la prima generazione, che li scrive nel manifesto; le successive tengono quelli del manifesto. `layer-init` ripetuto è rifiutato (`already_subscribed`) e non sovrascrive. **Cambiarli in uno strato già pubblicato è una correzione: si fa con `layer-rules` (capitolo sotto).** Senza né condizioni né nomi nulla cambia rispetto a prima; senza condizioni non si controllano chiave e condizioni. I controlli valgono per i documenti con chiave `finding/…` scritti nella copia o nel quaderno di uno strato, con `corpus_import` e `corpus_transaction`. In `<condizioni in ordine>` i valori seguono l'ordine del manifesto, in minuscolo, uniti da `--`; un valore è fatto di parole di lettere, cifre e punti unite da un solo `-`, nessuna uguale a `by`: un altro valore (con spazi, `_`, `/`) è `key_rule`, non viene trasformato, così condizioni diverse non danno mai la stessa chiave. Maiuscole e minuscole sono lo stesso valore. Il quarto caso di L9 (due chiavi diverse solo per le maiuscole) vale per ogni documento nuovo della copia e del quaderno.

## 7. Proposta, approvazione, esito

**Proporre** (`layer-propose <strato> <chiave>…`) prende dal quaderno le note scelte e scrive `proposals/<nodo>/<id>/`: le sole note proposte, nel formato della cartella, più `proposal.json`:

```json
{ "proposalFormat": 1, "layer": "hw-intel-b60", "proposalId": "…", "proposer": "pcb",
  "basedOn": 7, "createdAt": "2026-12-23T14:00:00Z",
  "notes": [ { "key": "…", "action": "add", "blake3": "…" } ] }
```

**Forma del comando (blocco G9).** `layer-propose <strato> <chiave>…` chiede il diritto `propose` o `publish` e un primo `layer-sync`. La chiave è quella della cartella o quella del documento nel quaderno; il quaderno deve avere il progetto dello strato. `action`: `retire` se la nota è ritirata nel quaderno, `restore` se vi è stata ripristinata ed è ritirata nello strato, `change` se lo strato la ha viva e diversa, `add` altrimenti (anche su una chiave ritirata nello strato: l'esame risponde `key_retired`). Una nota uguale a quella dello strato è `layer_config`: niente da proporre. L'`id` viene da strato, proponente e note (chiave, azione, impronta): ripresentarle risponde `layer_already_proposed` e non scrive. I divieti di testo si controllano sulle sole note proposte.

**Chi può proporre** lo decide il `publisher` con un elenco locale (`layer-allow <nodo>`): senza firme, i nomi dichiarati che l'operatore ha scritto; con le firme, i nodi dello stesso proprietario oppure singoli nodi di un altro, ammessi uno per uno. La proposta di un nodo non ammesso deve essere ignorata e registrata (`proposer_not_allowed`), senza esito pubblicato. Le proposte di un altro proprietario vanno sempre in revisione, mai in automatico.

`action` è `add`, `change`, `retire` o `restore`. `basedOn` è la generazione che il proponente aveva davanti. L'`id` lo assegna una volta il proponente: ripresentare la stessa proposta non ne crea una seconda.

**Esaminare.** Il `publisher` legge le proposte nuove quando si allinea o con `layer-review <strato>`. Ogni nota prende una strada:

| Caso | Come si riconosce | Strada |
|---|---|---|
| Scoperta nuova con prova | `add`, chiave mai vista, regola della chiave rispettata, prova completa, `machine` uguale al proponente | **Automatica**: entra nella prossima generazione |
| Misura opposta o conferma, stesse condizioni, altro computer | È una chiave nuova (cambia `-by-<machine>`) | Automatica, come sopra: non tocca la nota che c'è |
| Scoperta senza prova completa | `evidence_missing` | Revisione |
| Correzione, anche della propria nota | `change` | Revisione |
| Ritiro o ripristino | `retire`, `restore` | Revisione |
| Chiave ritirata nello strato | `add` o `change` su una chiave con ritiro | Revisione, mai automatica (`key_retired`) |
| Proposta fondata su una generazione superata per quella chiave | `basedOn` più basso della generazione che ha cambiato la chiave | Revisione (`proposal_stale`) |

- «Automatica» significa senza il gesto di una persona; a scrivere è sempre il `publisher`. Se il suo computer è spento le proposte aspettano. **[APERTA Q1]**
- La revisione deve **mostrare il contenuto** di ogni nota (testo e campi, e per `change` il prima e il dopo) e permettere di accettarne una e respingerne un'altra nella stessa proposta. Oggi si vedono solo conteggi e si decide il ramo intero (capitolo 13).
- Una nota entrata in automatico non è «approvata»: lo diventa con il gesto di revisione, e la ricerca deve mostrare la differenza.

**Forma dei comandi (blocco G10).** `layer-allow <strato> <computer>` e `layer-review <strato>` sono di chi pubblica (`not_publisher` per gli altri). `layer-sync` di chi pubblica esamina allo stesso modo e mette l'esame nel campo `review`. Risposta: `accepted`, `waiting` (con il codice), `ignored` (`proposer_not_allowed`: restano anche in `layer-show`), `broken` (proposta che non corrisponde al suo `proposal.json`: non ferma le altre). Una proposta con esito non si riesamina. `waiting` è scritto in `outcomes/` all'esame; `accepted` solo alla pubblicazione, con la generazione. Automatica solo una scoperta `finding/…` con `action` `add`, chiave mai vista, chiave in regola, `command`, `log_digest`, `measured_at`, `machine` pieni e `machine` uguale al proponente; ogni altra nota nuova è `review`. **Non ancora:** `rejected`, `layer-status` e la revisione (G11); `proposal_stale`; altro proprietario e firme; `proposal_stale`.

**Cambiare le regole di uno strato pubblicato.** `layer-rules <strato> [--conditions a,b] [--names c] --by NOME [--confirm SEGNO]`, solo di chi pubblica (`not_publisher`). Una lista data sostituisce quella di prima, `-` la svuota, una non data resta. Senza `--confirm` la risposta mostra le regole prima e dopo (`before`, `after`), le scoperte che diventano fuori regola (`outOfRule`) e il segno (`confirm`): non cambia niente. Con `--confirm SEGNO` il cambio è preso e vale **dalla pubblicazione successiva**; fino ad allora si scrive con le regole di prima. Il segno è delle regole contro cui il cambio è stato mostrato: di due cambi preparati insieme uno entra e l'altro riceve `rules_changed`. Le note già scritte non si riscrivono. Il manifesto dice chi e quando (`findingChanged`), e le altre copie ricevono le regole col loro `layer-sync`. Se si toglie un campo da `names`, una nota con un nome che lì passava può fermare la pubblicazione (`forbidden_text`): è in `outOfRule`.

**Disdetta (E-500a).** `layer-unsubscribe <strato>` dice che cosa toglierebbe e non cambia niente: il vault della copia, le note che contiene, quante copie di riserva degli allineamenti; e che cosa resta: il quaderno (lì sta ciò che la macchina ha scritto) e la cartella dello strato. Con `--confirm SEGNO` lo fa: la copia esce da lettura, ricerca e campi e dal disco, con le copie di riserva e le ricevute dei `layer-sync` di quello strato, e il vault torna vuoto, pronto per una nuova iscrizione. Le copie di riserva fatte a mano con `vault_backup` restano. Gli altri strati e gli altri vault non cambiano. Se si ferma a metà, lo stesso comando finisce il lavoro; intanto `layer-sync` rifiuta. Ripetuto a lavoro finito risponde `not_subscribed` senza errore. Rifiuti: chi pubblica (`layer_publisher`), senza diritto di gestione, un altro processo che tiene il vault (`vault_busy`), lo stato cambiato da quando è stato mostrato (`layer_changed`). Chi tiene in memoria letture di quel vault le butta: il vault rinasce da zero.

**Che cosa è una scoperta.** Lo decide un solo punto del programma, sulla forma normale della chiave. Una scoperta è una chiave scritta esattamente `finding/<nome>`, senza spazi, `%`, `\`, `:`, `//` né lettere non ASCII. Una chiave che **somiglia** a una scoperta senza esserlo (`hw:finding/…`, `documento/finding/…`, `documento/hw:finding/…`, maiuscole, spazi, caratteri invisibili, percent, barre doppie, lettere o barre di altri alfabeti; per i caratteri che non si vedono la chiave si rilegge anche senza tutto ciò che non è ASCII) è rifiutata (`key_rule`) nel vault e nel quaderno di uno strato, alla pubblicazione e all'accettazione di una proposta. In un vault di uno strato i campi `approval`, `approved_by` e `approved_at` sono rifiutati a chi scrive **con qualunque chiave** (`approval_reserved`). La pubblicazione rifiuta quei campi su ciò che non è una scoperta, e alla prima generazione su tutto: un valore scritto prima che il vault entrasse nello strato non arriva a chi si abbona. Il rimedio è riscrivere la nota senza il campo, o ritirare quella con la chiave travestita.

**Approvazione.** Una scoperta `finding/…` ha il campo `approval`, che scrive solo il programma: un autore che lo mette nel documento è rifiutato (`approval_reserved`), e una proposta che lo porta aspetta con lo stesso codice. Valori: `automatic` (entrata senza una persona) e `approved` (con chi e quando; arriva con la revisione, G11). Una scoperta senza il campo si legge `automatic`, senza riscriverla. Nei vault di uno strato `corpus_document` e `corpus_search` (campo `approvals`) lo dicono; nella copia di uno strato altrui aggiungono `approval_declared_by`: è la dichiarazione di chi pubblica. Per `layer-propose` il solo campo non è una modifica. Correzioni e ritiri restano solo con approvazione. Limiti: `corpus_select` sul campo trova solo le note che lo hanno; `corpus_similar` e `corpus_knowledge_path` non lo dicono.

**Forma dei comandi (blocco G11).** `layer-review <strato>` aggiunge `pending`: ogni nota in attesa con `proposalId`, `proposer`, `key`, `code`, `action`, `note` (titolo, testo, campi) e `before` (la stessa chiave nell'ultima generazione, o nulla). Chi pubblica decide una nota alla volta, con un nome **dichiarato**: `--accept <proposta> <chiave> --by NOME`, `--reject <proposta> <chiave> --reason TESTO --by NOME`, `--approve <chiave> --by NOME` (scoperta già entrata). Si decide solo una nota in `waiting`, una volta (`layer_config` altrimenti). `rejected` è scritto subito in `outcomes/` con `reason` e `by`; `accepted` alla pubblicazione, con la generazione. Accettata o approvata, la scoperta ha `approval: approved`, `approved_by`, `approved_at`, riservati al programma come `approval`. `layer-status <strato>` dà le proposte di questo computer e per ogni nota l'esito, o `sent` se nessuno ha risposto. **Non ancora:** il proponente non toglie da solo la proposta dopo l'esito finale; `proposal_stale`; firme e altro proprietario.

**Esito a chi propone.** Per ogni proposta il `publisher` scrive `outcomes/<nodo>/<id>.json`, una voce per chiave:

| `outcome` | Che cosa dice |
|---|---|
| `accepted` | Entrata, con la generazione |
| `rejected` | Respinta, con il motivo scritto da chi ha esaminato e il suo nome **dichiarato** |
| `waiting` | In revisione, con il codice (`evidence_missing`, `key_retired`, `proposal_stale`, `review`) |

L'esito viaggia con la stessa cartella dello strato; `layer-status <strato>` lo mostra al proponente. Il proponente toglie la proposta dopo un esito finale. Un esito non è mai dedotto dall'assenza della nota.

## 8. Contraddizioni

- **Due computer, due verità.** Se A con una scheda misura «più veloce» e B con otto misura «più lento», sono due scoperte con due chiavi: restano tutte e due, ciascuna con le sue condizioni. Una ricerca sulle condizioni comuni le dà entrambe e deve dire che divergono (stesse condizioni dichiarate, `value` diverso, computer diversi).
- **Stesse condizioni, stesso computer, valore diverso** è una correzione (`change`): passa dalla revisione.
- **La generalizzazione è un atto a parte.** «Con la B60 conviene M» è una nota nuova dello strato comune, che cita le misure; passa dalla revisione del suo `publisher`.
- **Stessa chiave cambiata in due posti.** Nelle copie in sola lettura non può accadere. Può accadere sul `publisher` fra una sua modifica e una proposta `change`: è la revisione a scegliere, e la versione scartata resta nell'esito con il motivo.

## 9. Ritiro, ripristino e cancellazione con tre o più copie

Il caso da fermare, provato oggi (O6): A ritira una nota e pubblica; B si allinea; C, rimasta indietro, pubblica la sua cartella; la nota torna viva su B **e su A**, con esito riuscito.

- **Il ritiro è una voce dello stato, non un'assenza.** Vale per i documenti come per i nodi. La voce porta chiave, generazione del ritiro e motivo. La chiave resta presa.
- Una nota ritirata non compare nelle ricerche, salvo richiesta esplicita, e si può ripristinare.
- **Ritiro e ripristino li pubblica solo il `publisher`**, in una generazione nuova.
- **Che cosa è garantito.** Una copia che ha applicato un ritiro non rivede viva quella nota, se non in due modi: un ripristino pubblicato sulla sua discendenza, oppure una scelta esplicita del suo operatore (`layer-sync --rollback`), che lascia il ritiro perso nella ricevuta e in una proposta. Lo reggono quattro regole insieme: chi non è `publisher` non pubblica (capitolo 5); un nuovo `publisher` riparte dalla generazione da cui subentra, ritiri compresi (capitoli 2 e 5); una copia applica solo ciò che discende dalla sua base, qualunque numero porti (capitolo 4); una proposta che tocca una chiave ritirata va in revisione (capitolo 7).
- **Che cosa non è garantito.** Se tutti i computer che avevano applicato un ritiro sono persi, il ritiro è perso: lo strato riparte dalla generazione più alta rimasta. Se il deposito è perso e l'operatore fa subentrare una copia indietro mentre ne esiste una più avanti, lo strato pubblicato perde le generazioni di mezzo: la copia più avanti lo scopre al primo allineamento (`layer_fork`), resta com'è, e con la scelta esplicita rimette in proposta i suoi ritiri. Le copie ancora più indietro, che quel ritiro non l'avevano mai applicato, seguono il ramo nuovo: su di loro la nota non torna viva, non era mai stata ritirata.
- L'allineamento applica i ritiri anche a una copia che ha saltato molte generazioni, compresa quella in cui il ritiro è avvenuto.
- **Ritiro di una nota che la copia non ha mai avuto.** La copia non ha il contenuto, ma registra nel vault la chiave e la data del ritiro: la sua esportazione porta lo stesso ritiro del `publisher`, e un `layer-sync` senza novità risponde `up_to_date`. Il ripristino resta di chi ha il contenuto; quando la nota torna nello strato la copia la riceve e dimentica il ritiro.
- Una nota che non è più nell'indice non cancella niente: per togliere serve la voce di ritiro.
- **Cancellare** (`purge`) è un atto distinto, per ciò che non doveva essere pubblicato: la voce porta chiave e impronta, senza contenuto, e ogni copia che si allinea cancella il contenuto da ogni revisione. Non toglie niente dalla storia di un deposito git. **[APERTA Q3]**

**Tre copie, il `publisher` cambia.** A pubblica sette generazioni e ritira una nota nella quinta; B è alla 7; C è rimasta alla 3, dove la nota è viva. Il modello [`prova-strati/passaggio.py`](prova-strati/passaggio.py) applica le regole dei capitoli 2, 4 e 5 a queste situazioni e stampa ogni esito accanto a quello atteso (uscita 0 se coincidono). È un modello delle regole, non del programma, e non comprende firme e cancellazioni; i casi L25 e L29–L36 chiedono le stesse cose al programma.

| | Situazione | Che cosa succede | Caso |
|---|---|---|---|
| P1 | A è perso, il deposito c'è. Subentra C | C alla 3: `takeover_behind`. C si allinea alla 7, subentra, pubblica la 8. B: `publisher_changed` finché non dà `layer-adopt` per C, poi applica. La nota resta ritirata su tutte | L29 |
| P2 | A è perso con il deposito. L'operatore sbaglia e riparte da C | C fa rinascere il deposito dalla 3, subentra, arriva alla 8 con la nota viva. B, alla 7: `layer_fork`, la nota resta ritirata. Con `--rollback 8` B passa al ramo di C: il ritiro è nella ricevuta e in una proposta, C lo accetta, la nota è ritirata dalla 9 | L30 |
| P3 | A è perso con il deposito. Strada giusta | B, la più avanti, fa rinascere il deposito alla 7 con i byte di A; C si allinea, subentra, pubblica la 8 | L31 |
| P4 | Passaggio dichiarato da A a C | A pubblica la 8 che nomina C, e smette. C, dalla 3, applica la 8 e pubblica la 9: è la sua prima pubblicazione. B, dalla 7, applica la 9 senza comandi locali. Senza il manifesto del passaggio nel deposito: `publisher_changed` | L32 |
| P5 | Dopo P1 torna A, con la cartella del vecchio deposito | Sul deposito vero: `publish_behind`, poi `publisher_changed`. Sulla cartella vecchia A pubblica una sua 8: B la rifiuta (`layer_fork`; con `--rollback`, `publisher_changed`). A accetta il subentro: non pubblica più, lascia il suo ramo con la scelta esplicita, i suoi ritiri vanno in proposta | L33 |
| P6 | Dopo P4 torna A, da un backup della 5 | `publish_behind`; si allinea e riconosce il proprio passaggio; poi `not_publisher`. Se pubblica in una cartella nuova, B rifiuta il suo ramo (`layer_fork`) | L34 |
| P7 | Cartella vecchia, stesso `publisher` | `layer_stale` con i due numeri; `--rollback` con il numero giusto la applica e mette il ritiro perso nella ricevuta; un deposito rimasto indietro ferma la pubblicazione finché non è fatto rinascere | L35 |
| P8 | Dopo P1 torna A, alla 7, con una scrittura mai pubblicata | A accetta il subentro e si allinea: la scrittura diventa una proposta, la copia di A è in sola lettura | L36 |
| P9 | Cartelle alterate: un altro computer in catena senza giustificazione; catena diversa dal manifesto; il vecchio che pubblica dopo il passaggio | `publisher_changed`; `manifest_mismatch`; `publisher_changed`. La copia non cambia | L25 |

**Perché la prima stesura si contraddiceva.** Pubblicazione e allineamento erano scritti per un solo `publisher` che non cambia. «Pubblica sopra la propria ultima generazione» non dava una base a chi non aveva mai pubblicato. «Generazione più alta: applica» trattava come ordinati due rami che non lo sono. `previousIndex` non aveva una regola. Il cambio di `publisher` era una riga del capitolo 2 e un caso solo, mai seguiti copia per copia. La correzione sono la base, la catena e la discendenza; il controllo è il modello, da rilanciare a ogni modifica di questi capitoli.

## 10. Trasporto

arco-graph legge e scrive **una cartella sul disco**. Come ci arriva non lo riguarda.

| Via | Che cosa serve | Note |
|---|---|---|
| Cartella (disco condiviso, chiavetta) | Niente | Va copiata tutta la radice: una copia a cui manca un file nominato dall'indice è rifiutata (`manifest_mismatch`) |
| Deposito git | `conoscenza/** -text` in `.gitattributes` **dal primo commit**; chi lancia fa scarico e invio | Senza quella riga, su Windows l'importazione rifiuta i file perché git ne cambia i fine riga. Aggiunta dopo non ripara i cloni già fatti |
| Avviso | Un testo di poche righe consegnato da un sistema di posta qualsiasi | Fa solo anticipare l'allineamento |

- **Un solo scrittore per percorso.** `conoscenza/` e `outcomes/` li scrive il `publisher`; `proposals/<nodo>/` il suo computer. `layer-reseed` riscrive in `conoscenza/` byte che il `publisher` ha già pubblicato: non è un secondo autore. Due computer non scrivono mai lo stesso file: il trasporto non ha conflitti da risolvere. Il contratto non impone i permessi del deposito, ma li rende esprimibili per percorso.
- Una radice per strato. Un deposito può contenerne più d'una, in cartelle diverse.
- **L'avviso** è il testo che `layer-publish` restituisce:

```json
{ "notice": "layer_published", "layer": "hw-intel-b60", "generation": 7, "index": "blake3:4ff785c5…" }
```

  Chi lo riceve può passarlo a `layer-sync --notice`: se la generazione non è più alta di quella che ha, il comando non fa niente. L'avviso non porta contenuto e non è creduto: vale solo ciò che si trova nella radice. arco-graph non lo spedisce e non lo riceve.
- Senza avviso ci si allinea a intervallo: funziona, arriva più tardi.

## 11. Porta verso il fornitore di chiavi

arco-graph non genera né custodisce chiavi. Chiede firma e verifica a un fornitore configurato, con il contratto di processo `arco-key-provider/1` (una richiesta JSON su stdin, una risposta su stdout; il nome viene dal disegno delle chiavi di arco-vault, ancora in verifica). Non ne importa il codice; un fornitore finto basta per le prove.

| Che cosa si firma | Scopo (`purpose`) | Chi firma |
|---|---|---|
| I byte di `layer.json` | `arco-graph/layer-manifest/v1` | Il `publisher` |
| I byte di `proposal.json` | `arco-graph/proposal/v1` | Chi propone |
| I byte di un esito | `arco-graph/outcome/v1` | Il `publisher` |

- Si passa l'impronta SHA-256 dei byte ricevuti, mai un valore letto dentro il file, e sempre insieme allo scopo. Le note sono coperte perché il manifesto porta l'impronta dell'indice.
- **Il fornitore dice se la firma è autentica e di quale computer. arco-graph decide se quel computer ne ha il diritto**: che sia il `publisher` atteso, o un nodo ammesso a proporre.
- Il manifesto di un passaggio (`layer-handover-<n>.json`) si verifica allo stesso modo e con lo stesso scopo, e deve risultare firmato dal `publisher` che la catena dà per quella generazione. La catena è coperta perché il manifesto ne porta l'impronta. Un subentro non ha la firma del vecchio `publisher`: lo regge il comando locale di ogni copia.
- Regola della firma per iscrizione: `absent`, `optional`, `required`. Vista una firma valida per uno strato, quello strato passa a `required` e non torna indietro: togliere la firma non basta per passare.
- Un esito del fornitore diverso da `valid` è `signature_invalid`, con il motivo del fornitore nel registro locale. Con l'elenco dei revocati scaduto: avviso se chi ha firmato è dello stesso proprietario, rifiuto se è di un altro.
- Senza fornitore lo strato funziona e lo dichiara (`identity: "unverified"`, `signature: "absent"`). Con la regola `required`, un fornitore assente o in errore è un rifiuto (`key_provider_unavailable`), mai un ripiego.
- Fra computer dello stesso proprietario si può partire senza firme (deciso dal titolare il 23/12): la fiducia viene da chi può scrivere nel deposito. Con un'altra organizzazione chi si iscrive imposta `required` dal primo giorno: è una regola d'uso, non un controllo che il programma possa fare da solo.
- La firma dice «da questo computer». Su un computer dove lavorano più programmi con la stessa utenza, ciascuno di loro può pubblicare a nome di quel computer: il contratto non lo impedisce e non lo nasconde.

## 12. Codici d'errore

Ogni rifiuto ha un codice stabile, un testo, e non lascia scritture a metà.

| Codice | Quando |
|---|---|
| `not_subscribed` | Lo strato non è nella configurazione locale |
| `already_subscribed` | Lo strato è già iscritto qui, o il vault è la copia di un altro strato |
| `layer_config` | La richiesta o la configurazione locale non è adatta (nome, diritto, vault, cartella; `layer-adopt` senza `--generation`) |
| `manifest_missing`, `format_unsupported` | Manca `layer.json` (anche quando si pubblica o si subentra su una cartella senza manifesto avendo già una base), o `layerFormat` o il formato dell'indice non sono conosciuti |
| `layer_mismatch` | Il manifesto nomina un altro strato |
| `manifest_mismatch` | Impronta dell'indice, di un file o della catena diversa da quella dichiarata; ultima voce della catena diversa dal manifesto |
| `publisher_changed` | La catena cambia `publisher` senza passaggio dichiarato né `layer-adopt` locale, o dopo un passaggio pubblica ancora il vecchio; il testo porta computer e generazione, e dice se un consenso c'è ma è scaduto, già usato, o dato per un altro computer o un'altra generazione |
| `layer_stale` | Generazione più bassa della base, sulla stessa discendenza; il testo porta i due numeri |
| `layer_fork` | Lo stato offerto non discende dalla base e non la precede: stessa generazione con un'altra impronta, o un altro ramo |
| `layer_read_only` | Scrittura diretta nella copia di chi non pubblica |
| `not_publisher` | Pubblicazione da un computer che non è il `publisher` atteso dalla propria copia |
| `publish_behind` | Il deposito non è alla base di chi pubblica o subentra, ma è sulla stessa discendenza, oppure (blocco G6) la copia di chi pubblica non ha più note o ritiri che il deposito porta; il testo dice se allinearsi o far rinascere il deposito |
| `takeover_behind` | `layer-adopt --self` da una copia più indietro del deposito; il testo porta i due numeri |
| `rules_changed` | Le regole sono cambiate dopo che il cambio era stato mostrato: rifare `layer-rules` senza `--confirm` |
| `key_rule` | Chiave fuori regola, condizione mancante o diversa, chiave doppia per le maiuscole |
| `layer_publisher` | `layer-unsubscribe` lanciato da chi pubblica lo strato |
| `layer_changed` | La disdetta confermata non è più quella mostrata |
| `forbidden_text` | Testo vietato; il testo dell'errore nomina nota e campo, mai il contenuto |
| `evidence_missing`, `key_retired`, `proposal_stale` | Motivi di revisione di una proposta |
| `proposer_not_allowed` | Proposta di un nodo che il `publisher` non ha ammesso |
| `signature_required`, `signature_invalid`, `key_provider_unavailable` | Capitolo 11 |
| `vault_busy` | La copia è tenuta da un altro processo che non offre l'operazione |

`up_to_date` non è un errore.

## 13. Che cosa esiste e che cosa manca

Base: arco-graph 0.15.1 pubblicata (`main` 8688656). **«Provato O*n*»** significa eseguito il 23/12 con `python -I docs/prova-strati/oggi.py <arco-graphd> <cartella-nuova>` sull'eseguibile Windows del rilascio (sha256 `4071838c…6cf016b0`): un computer, cinque configurazioni che fanno da copie, una cartella come deposito, circa 45 secondi e 1 GB di disco (ogni importazione fa un backup). «S0» rimanda alla prova di graph-01 sulla 0.15.1 (ramo `graph-01/s0-99dc`, `docs/prova-s0-strato-condiviso.md`). «0.15.0» significa provato il 23/12 sulla 0.15.0 e non ripetuto sulla 0.15.1: fra le due versioni cambiano un solo file sorgente, `crates/arco-doc/src/knowledge_apply.rs`, e una prova.

| Tema | Che cosa esiste | Che cosa manca |
|---|---|---|
| Scambio | Esportazione e importazione di una cartella per chiave e impronta; prima importazione in un vault vuoto; ricerca per campo sulla nota arrivata (provato O1). Con `--operativo` lo scambio si ripete nei due versi (S0) | Nome dello strato, manifesto, iscrizione |
| Chi pubblica | Niente: **qualunque copia esporta sopra il deposito**, e la nota che un'altra copia aveva pubblicato sparisce dalla cartella (provato O5; S0, punto 4) | `publisher`, base, `not_publisher`, `publish_behind` |
| Ordine | Niente: una cartella più vecchia è applicata con esito riuscito e riporta indietro note e ritiri (provato O7; difetto E-a1a80128269b) | Generazione, catena, discendenza, `layer_stale`, `layer_fork` |
| Cambio di `publisher` | Niente | Passaggio, subentro, `layer-reseed`, ritiri persi nella ricevuta. Le regole sono controllate da un modello (`passaggio.py`), non da un programma; portata e durata del consenso (capitolo 2) non sono nel modello, che tiene il consenso senza limiti. **Non provato:** che l'esportazione della stessa generazione da due copie diverse dia gli stessi byte, come `layer-reseed` richiede |
| Ritiro di un nodo | `retire-knowledge` e `restore-retired`; il ritiro viaggia come voce con chiave, data e stato (provato O2) | Motivo e generazione nella voce |
| Ritiro di un documento | Niente: `unknown key` (provato O3; difetto E-a79e4b1d2a54). Il campo `stato: ritirata` viaggia e la ricerca lo esclude (provato O4), ma la nota resta leggibile | Ritiro e ripristino dei documenti |
| Tre o più copie | **Una copia rimasta indietro riporta in vita il nodo ritirato e la nota segnata ritirata, anche sulla copia che li aveva ritirati** (provato O6; nota di rilascio 0.15.1) | Tutto il capitolo 9 |
| File in più | Accanto all'indice: cartella rifiutata. In `conoscenza/` o nella radice: ignorato da chi importa e conservato da chi esporta, anche con i nomi della catena e del manifesto di un passaggio. Campo in più nell'indice: ignorato e poi perso (provato O5, O8) | Lettura del manifesto e della catena |
| Proposta | Un vault a parte esportato in una cartella a parte; importazione su ramo in attesa, che non tocca main; unione o scarto con motivo (provato O9; S0) | Scelta delle note dal quaderno, `proposal.json`, contenuto in revisione, scelta nota per nota, esito al proponente: il motivo resta nell'elenco dei rami di chi ha scartato (O9) |
| Unione automatica | Una chiave nuova entra con `merge` (O1) | Le strade del capitolo 7; la prova obbligatoria |
| Ricevuta e backup | Una ricevuta per importazione con modo, esito, backup e impronta dell'indice (provato O10) | Strato e generazione nella ricevuta |
| Controlli alla scrittura | Per i nodi, due chiavi diverse solo per le maiuscole sono rifiutate (0.15.0) | Per i documenti sono accettate e fermano l'esportazione dopo; una parola di 32 o più caratteri con maiuscole, minuscole e cifre (nomi veri di modelli) ferma l'esportazione di tutto lo strato senza nominare la nota (0.15.0; difetto E-72d69a2beb63) |
| Servizio acceso | Un vault si apre da un solo processo | Con la copia montata da `arco-graphd stdio` esportazione e importazione sono rifiutate, e fra i metodi MCP non ci sono (S0, punto 5; 0.15.0) |
| Git | Con `conoscenza/** -text` dal primo commit lo scambio passa nei due versi, deposito locale (0.15.0) | Senza, con `core.autocrlf=true`: «does not match its blake3» (0.15.0). Deposito remoto non provato |
| Firma | Niente nel codice di prodotto | Tutto il capitolo 11 |

**Che cosa questa prova non dice:** due computer veri, Linux, un deposito git remoto, vault grandi, due importazioni insieme. Le righe «0.15.0» valgono per quella versione.

## 14. Come si prova al 100 %

**Banco:** un computer, lo stesso eseguibile, **tre** radici separate A, B, C (configurazione, copia e quaderno propri), più D ed E per i casi che chiedono una copia nuova; una cartella come deposito e, per L20, un deposito git locale. Nessun altro prodotto. Si usano solo comandi pubblici e si controlla l'esito **su ogni copia**. «100 %» significa: ogni «deve» dei capitoli 2–11 ha almeno un caso, e tutti passano.

Comandi proposti, da realizzare: `layer-init`, `layer-show`, `layer-subscribe`, `layer-sync`, `layer-publish`, `layer-propose`, `layer-allow`, `layer-review`, `layer-status`, `layer-retire`, `layer-restore`, `layer-purge`, `layer-transfer`, `layer-adopt`, `layer-reseed`; gli stessi come metodi del servizio.

**Da L29 a L36 il banco parte sempre così:** A pubblica sette generazioni e ritira una nota nella quinta; B è alla 7; C si è fermata alla 3, dove la nota è viva. Sono le situazioni P1–P8 del capitolo 9; P9 è il caso L25.

Attrezzi di prova, fuori dal prodotto: un **fornitore di chiavi finto** che rispetta `arco-key-provider/1` (chiavi usa e getta, vive solo nelle prove).

| Caso | Che cosa si fa | Esito atteso | Capitoli |
|---|---|---|---|
| L1 | A crea lo strato e pubblica; B e C si iscrivono e si allineano; B cerca per condizione; D si allinea senza essersi iscritta | Generazione 1 su tutte, con `first_sync: true`; la ricerca trova la scoperta con i campi; D: `not_subscribed` | 2, 3, 4 |
| L2 | B scrive direttamente nella copia | `layer_read_only`, niente scritto | 2 |
| L3 | B e C lanciano `layer-publish` | `not_publisher`, deposito invariato byte per byte | 5 |
| L4 | C salta tre generazioni, poi si allinea due volte | Un passo solo, con strato e generazioni di partenza e di arrivo nella ricevuta; la seconda volta `up_to_date` senza scrivere | 4 |
| L5 | B, alla generazione 3, riceve la cartella della 1; poi con `--rollback 1` | `layer_stale` con «3» e «1», copia invariata; poi applicata, con traccia nella ricevuta | 4 |
| L6 | Stessa generazione con un'impronta diversa; manifesto con un altro nome; indice alterato; file alterato; file nominato dall'indice e assente; cartella senza manifesto | `layer_fork`; `layer_mismatch`; `manifest_mismatch` tre volte; `manifest_missing`. Copia invariata ogni volta | 3, 4 |
| L7 | Una versione senza strati importa una cartella con manifesto | Rifiuto che nomina il formato; niente applicato | 3 |
| L8 | A ripristina un backup vecchio e pubblica; poi si riallinea e pubblica | `publish_behind`; poi una generazione più alta dell'ultima | 5 |
| L9 | Scoperta con chiave maiuscola; con una condizione mancante; con una condizione diversa dal campo; documento con chiave doppia per le maiuscole | `key_rule` alla scrittura, su quella nota; le altre note si scrivono | 6 |
| L10 | Nomi veri di modelli, driver e motori in un campo `names`; lo stesso testo in un campo qualsiasi; un segreto in forma nota in un campo `names`; un percorso assoluto | Passa; `forbidden_text` con nota e campo; bloccato; bloccato | 6 |
| L11 | B propone una scoperta nuova con prova; A si allinea senza revisione; poi A la rivede | Entra nella generazione successiva; esito `accepted` con il numero; B la vede nello strato; la ricerca la mostra non approvata prima della revisione e approvata dopo | 7 |
| L12 | B propone senza `log_digest`; propone una correzione della propria nota; propone un ritiro | Tre `waiting` con il codice; lo strato non cambia | 7 |
| L13 | A esamina una proposta di due note: ne accetta una, ne respinge una con motivo | La revisione mostra testo e campi; due esiti distinti; B legge motivo e nome dichiarato | 7 |
| L14 | La stessa proposta ripresentata; una proposta con `machine` diverso dal proponente | Un solo esito; revisione, non automatica | 7 |
| L15 | A con una scheda e C con otto misurano il contrario nelle stesse condizioni dichiarate | Due note; la ricerca le dà entrambe e segnala la divergenza | 8 |
| L16 | **Tre copie.** A ritira una scoperta (documento) e pubblica; B si allinea; C, rimasta indietro, tenta di pubblicare, poi propone la stessa chiave | C: `not_publisher`; proposta in `waiting` con `key_retired`; la nota resta ritirata su A, B e, dopo l'allineamento, su C | 5, 7, 9 |
| L17 | Come L16, ma C riceve a mano la cartella vecchia dopo essersi allineata | `layer_stale`; la nota resta ritirata | 4, 9 |
| L18 | A ripristina la nota; B e C si allineano; ricerca con e senza i ritirati | Viva su tutte dalla generazione nuova; da ritirata compariva solo su richiesta | 9 |
| L19 | A cancella (`purge`) una nota; B si allinea; una generazione il cui indice non ha più una nota, senza voce di ritiro | Contenuto assente da ogni revisione su B; la nota assente dall'indice resta su B | 9 |
| L20 | Deposito git locale con e senza `.gitattributes`, `core.autocrlf` a `true` | Con: scambio nei due versi; senza: `manifest_mismatch` | 10 |
| L21 | B e C propongono nello stesso momento; A pubblica | Nessun file scritto da due computer; le proposte e gli esiti sopravvivono alla pubblicazione | 5, 10 |
| L22 | `layer-sync --notice` con generazione uguale, più alta, e con un avviso falso | Niente; allineamento; allineamento che trova `up_to_date` | 10 |
| L23 | Fornitore finto: manifesto firmato dal `publisher`; da un altro nodo; firma con altro scopo; un byte cambiato | Solo il primo passa: `signature_invalid` negli altri | 11 |
| L24 | Regola `optional`: firma valida, poi la stessa cartella senza firma; regola `required` con il fornitore fermo | La seconda è `signature_required`; `key_provider_unavailable`, nessun ripiego | 11 |
| L25 | Manifesto con un altro `publisher` e una catena senza `takeover`, o con un `takeover` che niente giustifica; `chain` diverso dall'impronta della catena; ultima voce della catena diversa dal manifesto; dopo una voce con `successor`, una generazione ancora del vecchio `publisher` | `publisher_changed`; `manifest_mismatch` due volte; `publisher_changed`. Copia invariata ogni volta | 3, 4 |
| L26 | Allineamento, proposta e pubblicazione con la copia montata da un servizio acceso, anche da MCP | Stessi esiti di L1, L11 | 4 |
| L27 | Un errore a metà di una pubblicazione e di un allineamento (processo ucciso) | Nessuna scrittura parziale: deposito e copia allo stato precedente | 5, 12 |
| L28 | Proposta da un nodo non ammesso; da un nodo ammesso di un altro proprietario, con prova completa; firma valida con l'elenco dei revocati scaduto, dello stesso e di un altro proprietario | Ignorata e registrata, nessun esito pubblicato; revisione, non automatica; avviso; rifiuto | 7, 11 |
| L29 | **`publisher` perso, deposito rimasto (P1).** C: `layer-adopt --self`; `layer-publish`; `layer-sync`; `layer-adopt --self`; `layer-publish`. B: `layer-sync`; `layer-adopt` per C; `layer-sync`. D si iscrive e si allinea | C: `takeover_behind` con «3» e «7»; `not_publisher`; applicata la 7; accettato; generazione 8 con `takeover: "adopt"` nella catena. B: `publisher_changed` con C e «8», copia invariata; poi applicata. Nota ritirata su B, C e D | 2, 4, 5, 9 |
| L30 | **Subentro da una copia indietro (P2).** Deposito perso. C: `layer-adopt --self` su una cartella vuota; `layer-reseed`; `layer-adopt --self`; pubblica fino alla 8. B: `layer-adopt` per C, `layer-sync`; poi `--rollback 8`. C esamina e pubblica; B si allinea | C: `manifest_missing`; deposito alla 3; accettato. B: `layer_fork`, copia invariata e nota ritirata; poi applicata, con `lostRetirements` e `droppedNotes` nella ricevuta e una proposta `retire` nella cartella di B. Dalla 9 la nota è ritirata su B e C | 2, 4, 9 |
| L31 | **Deposito perso, strada giusta (P3).** B: `layer-reseed`. C: `layer-sync`, `layer-adopt --self`, `layer-publish`, poi `layer-reseed`. B: `layer-adopt` per C, `layer-sync` | Deposito alla 7 con manifesto, firma e catena uguali byte per byte a quelli pubblicati da A; C alla 7, poi generazione 8; `up_to_date`; nota ritirata su B e C | 2, 5 |
| L32 | **Passaggio dichiarato (P4).** C, con diritto `publish`, pubblica prima del passaggio. A: `layer-transfer` a C; `layer-publish`; scrittura diretta. C dalla 3: `layer-sync`, `layer-publish`. B dalla 7: `layer-sync`. Una copia alla 7 riceve la stessa cartella senza `layer-handover-8.json` | `not_publisher`. Generazione 8 con `successor`; `not_publisher`; `layer_read_only`. C: applicata la 8, poi generazione 9 con `takeover: "transfer"` e il manifesto del passaggio nel deposito. B: applicata la 9 senza comandi locali. L'ultima: `publisher_changed` | 2, 3, 4, 5 |
| L33 | **Il vecchio torna dopo un subentro (P5).** Dopo L29, A alla 7: `layer-publish` e `layer-sync` sul deposito; `layer-publish` sulla cartella del vecchio deposito; B riceve quella cartella, anche con `--rollback 8`. C pubblica la 9. A: `layer-adopt` per C, `layer-publish`, `layer-sync`, `--rollback 9` | `publish_behind` che dice di allinearsi; `publisher_changed`; A pubblica una sua 8. B: `layer_fork`, poi `publisher_changed`; copia invariata. A: `not_publisher`; `layer_fork`; applicata, con i ritiri che aveva solo A nella ricevuta e in proposta | 2, 4, 5, 9 |
| L34 | **Il vecchio torna dopo un passaggio (P6).** Dopo L32, A è ripristinato da un backup della 5: `layer-publish`, `layer-sync`, `layer-publish`. Poi, dallo stesso backup, pubblica in una cartella nuova: `layer-publish`, `layer-reseed`, cinque pubblicazioni; B riceve quella cartella | `publish_behind`; applicata la 9; `not_publisher`. Nella cartella nuova: `manifest_missing`, poi il ramo di A arriva alla 10; B, alla 9: `layer_fork`, nota ancora ritirata | 2, 4, 5 |
| L35 | **Cartella e deposito vecchi (P7).** B alla 7 riceve la cartella della 3; `--rollback 2`; `--rollback 3`; poi si allinea al deposito vero. C alla 3: `layer-reseed` sul deposito alla 7. A pubblica su un deposito rimasto alla 3; `layer-reseed`; `layer-publish` | `layer_stale` con «7» e «3», due volte; applicata, con il ritiro in `lostRetirements`; di nuovo alla 7, nota ritirata. `layer_stale`, deposito invariato. `publish_behind` che dice di far rinascere il deposito; deposito alla 7; generazione 8 | 4, 5, 9 |
| L36 | **Scritture non pubblicate (P8).** Dopo L29, A alla 7 ha un ritiro scritto e mai pubblicato: `layer-adopt` per C, `layer-sync`; scrittura diretta. C esamina e pubblica; A e B si allineano | Applicata la 8; il ritiro è una proposta nella cartella di A; `layer_read_only`. Dalla 9 il ritiro è nello strato, su A, B e C | 2, 4 |
| L37 | **Consenso scaduto.** Come L29 fino alla generazione 8 di C; B è alla 7. B: `layer-adopt` per C con `--generation 8`; `layer-show`; passa la durata (in prova: `expiresAt` portato nel passato nello stato locale); `layer-sync`; di nuovo `layer-adopt`; `layer-sync`. D, alla 7, con `adopt_consent_hours` a 48: `layer-adopt` per C, `layer-show` | Il consenso è mostrato, con la scadenza a 24 ore dal comando; `publisher_changed` con C e «8», il testo dice che il consenso è scaduto, copia invariata; poi applicata la 8. Su D la scadenza è a 48 ore | 2, 4 |
| L38 | **Consenso già usato.** Dopo L29: `layer-show` su B. C passa lo strato a D (`layer-transfer`, generazione 9), D pubblica la 10, B si allinea. D è perso: C si allinea, `layer-adopt --self`, pubblica la 11. B: `layer-sync` | Dopo la 8 lo stato di B non ha più un consenso. Alla fine `publisher_changed` con C e «11», copia invariata: il consenso dato una volta per C non regge un secondo subentro | 2, 4 |
| L39 | **Consenso per un altro computer.** Come L37, ma B: `layer-adopt` per D con `--generation 8`; `layer-sync`; `layer-show` | `publisher_changed` con C e «8», copia invariata; il consenso per D è ancora nello stato, non usato | 2, 4 |
| L40 | **Consenso per un'altra generazione.** Come L37, ma B: `layer-adopt` per C con `--generation 9`; `layer-sync`. C pubblica la 9; B: `layer-sync`. Poi B: `layer-adopt` per C senza numero | `publisher_changed` con C e «8» tutte e due le volte, copia invariata: la catena cambia `publisher` alla 8, non alla 9. Senza numero: `layer_config`, e il consenso di prima resta com'era | 2, 4 |

Nei casi da L29 a L36, «`layer-adopt` per C» si legge con `--generation` e il numero della prima generazione pubblicata da C.

**Da ogni obbligo al suo caso.** Se si aggiunge un «deve», si aggiunge qui la riga.

| Capitolo | Obbligo | Casi |
|---|---|---|
| 2 | La copia di chi non pubblica rifiuta le scritture dirette | L2 |
| 2 | Il `publisher` cambia solo con passaggio dichiarato o comando locale | L25, L29, L32 |
| 2 | Subentra solo una copia alla generazione del deposito; se il deposito è perso rinasce dalla copia più avanti | L29, L30, L31 |
| 2 | Il consenso al subentro vale per un computer e una generazione, una volta sola, e scade (24 ore, parametro) | L37, L38, L39, L40 |
| 2 | Il vecchio `publisher` che torna non pubblica sopra il nuovo | L33, L34 |
| 3 | Manifesto che non corrisponde all'indice o ai file: rifiuto | L6 |
| 3 | Catena coerente con il manifesto e coperta dalla sua impronta | L25 |
| 3 | Una versione senza strati rifiuta la cartella dicendolo | L7 |
| 4 | Iscrizione, prima importazione dichiarata nell'esito, stato locale dell'ultima generazione | L1 |
| 4 | Cartella senza manifesto o di un altro strato: rifiuto | L6 |
| 4 | La ricevuta porta strato e generazioni | L4, L5 |
| 4 | Generazione più bassa rifiutata con i due numeri; ritorno solo esplicito e tracciato | L5, L17 |
| 4 | Stessa generazione con altra impronta: rifiuto | L6 |
| 4 | Si applica lo stato in un passo; ripetere non cambia niente | L4 |
| 4 | Si applica solo ciò che discende dalla base, qualunque numero porti | L30, L33, L34 |
| 4 | Un cambio di `publisher` entra solo se giustificato; dopo un passaggio pubblica il successore | L25, L29, L32 |
| 4 | Cambio di ramo solo esplicito, con i ritiri persi nella ricevuta e in proposta | L30, L33, L35 |
| 4 | Le scritture non pubblicate di chi era `publisher` diventano una proposta | L36 |
| 4 | Funziona con la copia montata da un servizio acceso | L26 |
| 5 | Solo il `publisher` pubblica, e nessun byte è scritto dagli altri | L3, L16 |
| 5 | Si pubblica solo sopra la propria base; un nuovo `publisher` riparte dalla generazione da cui subentra | L8, L29, L32, L35 |
| 5 | `layer-reseed` riscrive gli stessi byte, solo su una cartella vuota o da cui la copia discende | L31, L35 |
| 5 | La pubblicazione non tocca proposte ed esiti; niente scritture a metà | L21, L27 |
| 6 | Chiave e condizioni controllate alla scrittura, sulla sola nota | L9 |
| 6 | I nomi propri passano; i segreti restano bloccati; l'errore nomina nota e campo | L10 |
| 7 | Scoperta nuova con prova: automatica, con esito; approvata solo dopo la revisione, e la ricerca lo mostra | L11 |
| 7 | Senza prova, correzioni, ritiri: revisione | L12 |
| 7 | La revisione mostra il contenuto e decide nota per nota | L13 |
| 7 | Esito a chi propone per ogni chiave, con motivo; proposta ripetuta senza doppione | L13, L14 |
| 7 | Propone solo chi è ammesso; un altro proprietario sempre in revisione | L28 |
| 8 | Due misure opposte restano entrambe e la ricerca lo dice | L15 |
| 9 | Il ritiro vale per i documenti, viaggia, non ritorna | L16, L17 |
| 9 | Chi ha applicato un ritiro non rivede viva la nota senza ripristino o scelta esplicita, anche quando il `publisher` cambia | L29, L30, L33, L34 |
| 9 | Ripristino solo dal `publisher`; ritirata visibile solo su richiesta | L18 |
| 9 | Cancellazione distinta dal ritiro; una nota assente dall'indice non è cancellata | L19 |
| 10 | Un solo scrittore per percorso | L21 |
| 10 | L'avviso anticipa e non è creduto | L22 |
| 10 | Git con fine riga protetti | L20 |
| 11 | Firma per scopo sui byte ricevuti; il diritto lo decide arco-graph | L23 |
| 11 | La regola della firma non torna indietro; nessun ripiego | L24 |
| 11 | Elenco dei revocati scaduto: avviso o rifiuto secondo il proprietario | L28 |

**Che cosa questo banco non prova:** due computer veri e reti vere, Linux, un deposito git remoto con i suoi permessi, le chiavi vere, vault grandi. Sono prove successive e non si deducono da questa.

## 15. Blocchi di lavoro

Ogni blocco è pensato per stare in **60 minuti al massimo**, prova compresa. Il tetto è un vincolo di taglio, non una misura: se un blocco non ci sta, si divide.

| Blocco | Contenuto | Dopo | Prova |
|---|---|---|---|
| G1 | Ritiro e ripristino di un documento, come voce che viaggia (E-a79e4b1d2a54) | — | O3 e O4 cambiano; L18 in parte |
| G2 | Controlli alla scrittura: chiave, maiuscole, testo vietato con nota e campo (E-72d69a2beb63) | — | L9, L10 in parte |
| G3 | Manifesto `layer.json` e catena `layer-chain.json`: scrittura, lettura, impronte, formato dell'indice | — | L6, L7, L25 in parte |
| G4 | `layer-init`, `layer-subscribe`, `layer-show`: stato locale dell'iscrizione | G3 | L1 |
| G5 | `layer-sync`: tabella del capitolo 4, generazione, discendenza, ritorno esplicito (chiude E-a1a80128269b) | G4 | L4, L5, L17, L25 |
| G6 | `layer-publish`: `not_publisher`, base, `publish_behind`, avviso, scrittura intera o niente | G4 | L3, L8, L27 |
| G7 | Copia in sola lettura per chi non pubblica | G4 | L2 |
| G8 | Formato della scoperta: condizioni dal manifesto, prova, campi `names` | G2, G3 | L9, L10 |
| G9 | `layer-propose` e `proposal.json`: scelta delle note dal quaderno | G4, G8 | L11 in parte, L21 |
| G10 | Esame delle proposte: strade del capitolo 7, automatica; elenco di chi può proporre | G5, G9 | L11, L12, L14, L28 in parte |
| G11 | Revisione con contenuto, nota per nota; `outcomes`; `layer-status` | G10 | L13 |
| G12 | Ritiro con generazione e motivo; chiave ritirata nelle proposte; tre copie | G1, G5, G10 | L16, L18 |
| G13 | `purge` che viaggia | G12 | L19 |
| G14 | Le stesse operazioni dal servizio acceso e da MCP | G5, G6, G9 | L26 |
| G15 | Divergenza segnalata dalla ricerca | G8 | L15 |
| G16 | Porta `arco-key-provider/1`, fornitore finto, regola della firma | G3 | L23, L24, L28 |
| G17 | Passaggio dichiarato: `layer-transfer`, `successor`, manifesto del passaggio; con la firma dopo G16 | G5, G6 | L32, L34 |
| G18 | Banco completo L1–L36 su Windows, con git locale | tutti, G20 compreso | L1–L36 |
| G19 | Lo stesso banco su Linux, e fra due computer veri con un deposito remoto | G18 | L1–L36 |
| G20 | Subentro: `layer-adopt` nelle due forme, consenso con portata e durata, `layer-reseed`, ritiri persi e scritture non pubblicate in proposta | G5, G6, G9, G12 | L29, L30, L31, L33, L35, L36, L37, L38, L39, L40 |

G1 e G2 non dipendono dallo strato e sono difetti già aperti: possono partire subito. **G3–G6 chiudono il limite delle tre copie** finché il `publisher` resta lo stesso, e vengono prima di ogni uso fra più di due computer. **G17 e G20 lo chiudono quando il `publisher` cambia**: fino ad allora un `publisher` non si sostituisce, e se è perso lo strato si ricrea. G14 ha l'incognita maggiore: oggi il vault è di un solo processo e i comandi di scambio non passano dal servizio.

## 16. Scelte aperte del titolare

Nessuna è decisa da questo documento. Sono già decise, il 23/12: scoperte nuove con prova automatiche, correzioni e ritiri in revisione; partenza senza firme fra i computer del titolare; deposito privato dedicato. Non è una scelta aperta, ma il titolare può cambiarla: portata e durata del consenso di `layer-adopt` (capitolo 2), decise da coord-01 il 23/12 come scelta tecnica.

| | Domanda | Comportamento prudente nel frattempo |
|---|---|---|
| Q1 | Se il computer che pubblica è spento, le scoperte nuove aspettano, o le altre copie le leggono come «in attesa»? | Aspettano |
| Q2 | Quale computer è il `publisher` di ogni strato? Chi approva è deciso; il programma riconosce un computer | Nessuno strato fra più di due computer finché non è scritto. Un `publisher` si dismette con `layer-transfer`, non spegnendolo |
| Q3 | Una nota cancellata resta nella storia del deposito git: basta, o il deposito va rifatto? | Deposito privato; il segreto sfuggito si cambia |
| Q4 | Chi fissa le condizioni di uno strato hardware | Chi segue il dominio; il manifesto le dichiara |
