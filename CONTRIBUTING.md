# Contribuire

Questo progetto è distribuito con la [licenza Apache 2.0](LICENSE). Copyright 2026 Etzel Lava.

Inviando un contributo (commit, pull request o patch) accetti che sia distribuito con la stessa licenza, come prevede la sezione 5 della licenza Apache 2.0. Dichiari anche di averne il diritto. Il contributo non dà diritto a compensi.

## Dipendenze esterne e sonde

Per una funzione standard partiamo da una libreria mantenuta. Valutiamo licenza, compatibilità con le piattaforme supportate e costo degli aggiornamenti. Arco definisce e verifica il comportamento che promette al lettore, compresi visibilità, revisioni e citazioni. Una dipendenza usata per un esperimento può restare nel banco finché una misura ne giustifica l’integrazione nel prodotto.

Quando emerge un limite, mettiamo una sonda nel punto in cui Arco chiama la libreria e misuriamo separatamente le fasi che possono spiegare il problema. Nel Gate 0 distinguere l’attesa del coordinatore dal commit Fjall ci ha permesso di intervenire sul percorso di scrittura di Arco. Nel recupero semantico, contare quanti dei primi tre semi fossero pertinenti ha spiegato perché l’espansione veloce perdeva risposte. [Misure del coordinatore](docs/risultati-coordinatore-scritture.md) · [Misure del recupero](docs/risultati-r08-recupero-eurlex.md)

Per scegliere fra configurare la libreria, cambiare il modo in cui Arco la usa o scrivere una parte specializzata, confrontiamo le alternative sullo stesso carico e con gli stessi test di correttezza. Il guadagno osservato, o la garanzia che manca, deve giustificare il codice che il progetto dovrà mantenere.
