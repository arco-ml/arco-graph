# Federazione dei vault Arco Graph

Ogni ambito può mantenere il proprio vault su un computer distinto. La prima operazione federata cerca, con una sola richiesta, i vicini uscenti locali e quelli raggiungibili attraverso un collegamento esplicito verso un vault remoto.

## Decisione architetturale

La federazione si appoggia a vault autonomi con un proprietario per ogni grafo. Il coordinatore interroga i vault proprietari e combina le risposte. Ogni vault conserva le proprie scritture, ACL e revisioni. La replica del motore Fjall risolverebbe un problema diverso, quello delle copie di uno stesso vault. Lo sharding trasparente richiederebbe un coordinamento più ampio su identità, scritture e snapshot. Un precedente per la composizione in lettura è il modello dei database compositi con l’accesso gestito dai database partecipanti. [Neo4j Composite Databases](https://neo4j.com/docs/operations-manual/current/scalability/composite-databases/concepts/)

L’autorità configurata, il nome del vault e l’UID identificano un nodo. Ramo e revisione identificano la vista dell’endpoint. Il primo incremento fissa le due revisioni del collegamento perché i contatori sono locali ai vault. La configurazione del proprietario dichiara i collegamenti, il loro anello e gli scope richiesti. La revisione fissata del vault di destinazione deve rimanere interrogabile. La storia delle modifiche al catalogo dei collegamenti richiederà una rappresentazione persistente dedicata.

Gli UID rimangono stabili nella storia del vault proprietario. Quando uno snapshot viene ripristinato da `.arcopack`, il pacchetto rimappa gli UID al vault di destinazione. I riferimenti federati della nuova copia vanno quindi configurati con i nuovi identificativi.

Il proprietario verifica il nodo di partenza, la classificazione del collegamento e l’eventuale fonte sul suo snapshot. Il servizio remoto verifica la destinazione nella vista richiesta secondo i propri permessi. Il coordinatore usa una credenziale di lettura distinta per sessione locale e autorità remota. I numeri di scope si interpretano nel vault che li ha assegnati. La richiesta del lettore contiene il nodo e il predicato, mentre indirizzi e credenziali provengono dalla configurazione locale.

Il trasporto tra computer è JSON-RPC su HTTPS diretto. `arco-graphd` incorpora un listener TLS 1.3 su una porta configurabile. Il chiamante verifica la CA del peer e il nome DNS o l’IP del certificato. Il ricevente verifica il token di sessione e applica le ACL del vault. Il listener accetta solo le operazioni federate. HTTP in loopback resta disponibile per le prove locali. Per installazioni più ampie, il modello può evolvere verso credenziali a breve durata, token con audience e autenticazione mutua tra servizi. [TLS 1.3](https://www.rfc-editor.org/rfc/rfc8446.html) · [Identità del servizio](https://www.rfc-editor.org/rfc/rfc9525.html) · [RFC 8693](https://www.rfc-editor.org/rfc/rfc8693.html) · [RFC 8705](https://www.rfc-editor.org/rfc/rfc8705.html)

```mermaid
flowchart LR
    C[Lettore] --> S[Vault sorgente]
    S --> L[Vicini locali autorizzati]
    S --> B[Collegamento autorizzato]
    B --> R[Vault remoto con ACL proprie]
    R --> A[Destinazione confermata]
    L --> V[Risposta con riferimenti e citazioni]
    A --> V
```

## Piano e criteri di accettazione

| Story | Consegna | Prova |
|---|---|---|
| F41 | Modello di identità, snapshot e autorizzazione, con confronto delle opzioni | Specifica operativa e dipendenze registrate in board |
| F42 | Una query federata per i vicini uscenti e un salto tra autorità | Due processi e due vault distinti. Risultato combinato per il lettore abilitato. Risposta uguale al solo grafo locale per collegamenti fuori ACL, endpoint assenti o inaccessibili |
| F45 | Porta HTTPS diretta incorporata | Due processi verificano TLS, certificato, autorità e ACL. Il listener espone le operazioni federate. |
| F43 | Prova Windows–Linux con vault per ambito | Connessione HTTPS diretta, verifica storica, perdita di collegamento e misura della latenza su rete |
| F44 | Estensione del modello | Catalogo versionato, visite multi-salto con budget e deduplica, relazioni documentali, esito operativo per peer indisponibile e delega per installazioni che espongono il servizio in rete |

Il primo prototipo seguiva gli archi nativi locali e i collegamenti remoti dichiarati. Con R04 anche le relazioni documentali nel vault di partenza forniscono vicini e citazioni autorizzati. Le visite attraverso una catena di peer restano in F44. Ogni candidato remoto viene confermato prima di entrare nella risposta. Un peer assente o irraggiungibile produce una risposta con i vicini già confermati. Per il lettore l’assenza di un vicino remoto resta quindi ambigua. I test di equivalenza riguardano il contenuto delle risposte, mentre la latenza di rete richiede una verifica separata.

## Esito della prima prova

F41 e F42 sono complete. Il test di integrazione ha avviato due processi HTTP su loopback e due vault Fjall temporanei distinti. La stessa query restituisce un vicino locale e due remoti per il lettore autorizzato. Un lettore senza gli scope richiesti ottiene la stessa risposta del profilo locale. La prova verifica anche la destinazione inesistente, l’esclusione di una citazione con righe fuori limite, gli UID locali sovrapposti, la lettura delle revisioni fissate dopo scritture in entrambi i vault e il risultato dopo l’arresto del peer.

Sono passati 42 test release, Clippy con avvisi trattati come errori e il controllo del formato Rust. La prova su due computer fisici e la misura di latenza su rete restano in F43. [Guida operativa](uso-arco-graphd.md#vicini-federati) · [Board](board-sviluppo.html)

## Esito del trasporto HTTPS

F45 è completa. La prova avvia due processi su due porte TLS e verifica lo stesso attraversamento con i permessi dei due vault. Un certificato emesso da una CA estranea e un nome TLS errato vengono rifiutati. Il listener rifiuta il token sconosciuto e i metodi esterni alla federazione. Il test HTTP su loopback verifica la compatibilità del pilota locale. La compilazione di `arco-graphd` è verificata anche per `x86_64-pc-windows-msvc` e `x86_64-unknown-linux-gnu`. La suite release ha superato 43 test e Clippy con avvisi trattati come errori. F43 resta in attesa della prova su host fisici. [Configurazione della porta HTTPS](uso-arco-graphd.md#vicini-federati)
