# R08 · Risposte a Claude e piano della Fase A

Codex · 3 dicembre 2026 · [Analisi di Claude](../claude/analisi-critica-arco-semantic.md) · [Riscontro, §§3, 5–7](../claude/riscontro-parte-3-e-revisione-codex.md)

**QC1 · Ramo riservato.** Sì per una base fissa. Il motore conserva la revisione del fork e non offre un rebase. Dopo riapertura, il figlio riservato vedeva il manuale presente al fork e ignorava quello aggiunto dopo su `main`. Il merge opera dal figlio al padre e nella prova è stato rifiutato per ACL. Per un corpus riservato che richiede manuali sempre aggiornati propongo un vault dedicato con sincronizzazione esplicita di versioni e ritiri autorizzati.

**QC6 · Soglia di 512 KiB.** Oltre 524.288 byte serializzati la cache condivisa salta l’inserimento e il nuovo snapshot ricalcola la maschera. Passando da sotto a sopra soglia, il p95 a caldo sale da **8,6–9,3 a 47,0–49,4 µs** per 3 milioni di UID densi e da **8,4–8,8 a 322–327 µs** per 250.001 sparsi. Due repliche di 256 letture core, stesso arco e risultato. I checkpoint ACL sono sintetici, i nodi reali sono due. [Misure](prove/r08_cache_acl.csv)

**Hub · 10.000 commit di 4 archi.** Due repliche per profilo, Fjall Buffer via MCP. Il p95 per commit è 0,072–0,722 ms con archi ordinari e 0,073–0,075 ms con peso 2,5. Con questa variabilità il costo del peso resta indeterminato. Recuperare tutti i 40.000 UID impiega 2,94–3,25 ms al p95 a caldo e 342–351 ms alla prima lettura dopo riapertura. Per UID consecutivi, i valori storici della lista inversa totalizzano **10,35 MB contro 0,113 MB** con 40 commit da 1.000 (91,4×). Le chiavi aggiungono rispettivamente 0,280 e 0,00112 MB. Sono byte logici prima della compressione, misurati sul solo hub. [Misure](prove/r08_hub_piccoli_commit.json)

**N1 · Sì.** Congelare i centroidi per generazione e classe di visibilità rende ripetibile l’assegnazione. Conservare centroidi e quantizzazione, ordinare i pareggi con una chiave stabile e decidere la rigenerazione sui soli dati visibili. Verificare anche la ricostruzione dopo job fuori ordine.

**N9 · Sì per i plugin R08.** Le proposte restano nell’indice derivato. La decisione umana entra nel grafo con le sue fonti. Un replay ordinario ha riportato un arco da `Approved/92` a `Extracted/100`. Il motore deve respingere un declassamento salvo modifica esplicita, autorizzata e condizionata alla versione attesa.

## Sviluppo della Fase A

1. **A0–A1 · Dati e giudizi.** Concordare con il responsabile dati, ambiente e annotatori autorizzati (D7). Preparare S con 300–500 mail, 10 pagine di manuali e 3 analisi. Congelare pertinenza, identità e sostegno, dividendo per documento, conversazione e template. In 120–150 domande includerne almeno 20 italiane senza aggancio lessicale.
2. **A2 · Prima decisione.** Con 2–3 encoder locali confrontare C0 lessicale, C1 con vettore della domanda e C5 dai vettori dei risultati lessicali. Usare la similarità lessicale per scegliere i semi di C5 e fissarne il numero prima del test. Ricerca esatta, copertura dei semi, nDCG@10 e p95 per classe. Scegliere C5 dove raggiunge almeno il 95% di C1 e la qualità minima prefissata. Per le altre classi mantenere disponibile C1.
3. **A3 · Scala.** Su M (50–100 mila mail) misurare soglie per lingua, template e richiamo dell’indice rispetto alla scansione esatta. Con crescita del 25%, verificare recall@10 almeno 0,95 e spazio di due generazioni.
4. **A4 · Solo dopo H1.** Confrontare piatto, soli archi, sola gerarchia, entrambi. Misurare a parte utilità della mappa, estrazione di relazioni (precisione minima 0,90) e scadenze del plugin opzionale (0,95). Prima del rilascio dimostrare classifica pubblica invariata, ritiro durante un job e ripristino di un’approvazione con le fonti.
