# R08 Fase A · Recupero su AI Act e GDPR

Il banco contiene 689 passaggi in inglese e 32 domande in italiano. Ogni domanda cerca una risposta tra tutti i 212 articoli dei due regolamenti. Le 16 domande della classe `ordinaria` usano il linguaggio comune. Le 16 della classe `termine` contengono un termine tecnico inglese. I file inclusi bastano per eseguire il confronto. [Passaggi](passages.json) · [Domande e giudizi](questions.json) · [Protocollo congelato](protocol.json)

## Come sono stati preparati i dati

Le fonti sono i testi inglesi pubblicati sulla Gazzetta ufficiale dell’Unione europea e distribuiti da CELLAR, CELEX 32024R1689 e 32016R0679. Ogni articolo numerato viene diviso in finestre di massimo 144 parole con passo 120 e sovrapposizione di 24. Il titolo dell’articolo precede il testo in ciascuna finestra. Gli intervalli negli ID sono inclusivi, partono da 1 e contano le parole del corpo. La trascrizione conserva gli esponenti numerici, come `10^25`. [AI Act, testo originale](https://publications.europa.eu/resource/cellar/dc8116a1-3fe6-11ef-865a-01aa75ed71a1.0006.03/DOC_1) · [GDPR, testo originale](https://publications.europa.eu/resource/cellar/3e485e15-11bd-11e6-ba9a-01aa75ed71a1.0006.03/DOC_1) · [Preparazione](prepare.py)

Le 32 domande conservano ID, testo, classe e articolo atteso del precedente campione `eurlex-holdout-it.json`, SHA-256 `0166dffbbde6ef06e653afeb7ab0337c8e3b823b4ce89ac0bd34a1d9c6a9560e`. Prima di eseguire le classifiche, per ciascuna domanda sono state giudicate le finestre dell’articolo atteso. Il grado 2 indica una risposta centrale e il grado 1 un sostegno parziale sostanziale. Sono accreditate anche finestre sovrapposte che contengono una prova. La nota spiega il giudizio. Le finestre degli altri articoli restano prive di giudizio e il valutatore assegna loro zero anche quando potrebbero contenere una risposta pertinente.

Questo corpus misura il recupero bilingue di passaggi normativi. Il piano della Fase A prevede inoltre il corpus S con 300–500 mail, 10 pagine di manuali, 3 analisi e 120–150 domande, di cui almeno 20 italiane senza aggancio lessicale. Quel corpus serve a verificare la generalizzazione a lessico, formati e richieste di lavoro diversi. [Piano della Fase A](../../../../docs/_preanalisi/codex/risposta-finale-e-piano-fase-a.md)

## Replica dalla radice del clone

Eseguire i blocchi nella stessa shell POSIX. Servono Rust 1.90 o successivo e Python 3.11. I comandi creano un ambiente e una directory di risultati temporanei. Gli encoder girano sulla CPU con quattro thread PyTorch. La prima preparazione scarica i pesi pubblici dei due modelli.

```sh
set -eu
fixture=crates/arco-bench/fixtures/r08-recupero-eurlex
scripts=crates/arco-bench/scripts
work=$(mktemp -d)
python3.11 -m venv "$work/venv"
. "$work/venv/bin/activate"
python -m pip install 'numpy==2.2.6' 'torch==2.9.1' 'sentence-transformers==5.1.2' \
    'transformers==4.57.3' 'huggingface_hub==0.36.0' 'safetensors==0.7.0' 'tokenizers==0.22.1'
export OMP_NUM_THREADS=4 VECLIB_MAXIMUM_THREADS=1 OPENBLAS_NUM_THREADS=1 TOKENIZERS_PARALLELISM=false
```

Per riprodurre gli encoder usare `intfloat/multilingual-e5-small` alla revisione `614241f622f53c4eeff9890bdc4f31cfecc418b3` e `intfloat/multilingual-e5-base` alla revisione `d128750597153bb5987e10b1c3493a34e5a4502a`. Per ciascuno servono i cinque file elencati nel protocollo, con verifica SHA-256. [E5 small](https://huggingface.co/intfloat/multilingual-e5-small/tree/614241f622f53c4eeff9890bdc4f31cfecc418b3) · [E5 base](https://huggingface.co/intfloat/multilingual-e5-base/tree/d128750597153bb5987e10b1c3493a34e5a4502a)

```sh
python - "$fixture" "$work" <<'PY'
import hashlib
import json
import sys
from pathlib import Path
from huggingface_hub import hf_hub_download

fixture, work = map(Path, sys.argv[1:])
protocol = json.loads((fixture / "protocol.json").read_text())

def verify(path, expected):
    with path.open("rb") as stream:
        actual = hashlib.file_digest(stream, "sha256").hexdigest()
    if actual != expected:
        raise SystemExit(f"SHA-256 inatteso per {path}: {actual}")

for name in ("passages", "questions"):
    source = (fixture / f"{name}.json").read_text(encoding="utf-8").encode("utf-8")
    if hashlib.sha256(source).hexdigest() != protocol[f"{name}_sha256"]:
        raise SystemExit(f"SHA-256 inatteso per {name}.json")
for label, model in protocol["models"].items():
    for name, digest in model["files_sha256"].items():
        local = hf_hub_download(model["model"], name, revision=model["revision"],
                                local_dir=work / "models" / label)
        verify(Path(local), digest)
PY
export HF_HUB_OFFLINE=1
```

C0 importa un documento per passaggio in un vault Fjall temporaneo, lo riapre e usa la similarità lessicale nativa sulla vista pubblica. Il file dei risultati fornisce i semi a entrambe le esecuzioni C5. Il secondo file separa importazione, riapertura con caricamento dell’indice e tempo di ogni domanda a caldo.

```sh
cargo run --locked --release -p arco-bench -- --r08-c0 \
    "$fixture/passages.json" "$fixture/questions.json" --k 50 \
    --timings "$work/c0-times.json" > "$work/c0.json"
```

C1 confronta il vettore della domanda con tutti i vettori dei passaggi usando il coseno. C5 usa la media dei vettori normalizzati dei primi tre semi C0 disponibili. Una domanda priva di semi produce una classifica vuota in C5. I prefissi includono lo spazio finale. Per ogni modello il confronto primario è C5 rispetto a C1, separatamente per classe. Viene calcolato anche il confronto descrittivo di C0 con C1.

```sh
for size in small base; do
    out="$work/$size"
    python "$scripts/r08_vectors.py" embed "$fixture/passages.json" "$fixture/questions.json" \
        --model "$work/models/$size" --query-prompt 'query: ' --passage-prompt 'passage: ' --out "$out"
    python "$scripts/r08_vectors.py" search "$out" --k 50 > "$out/c1.json"
    python "$scripts/r08_vectors.py" expand "$out" --seeds "$work/c0.json" \
        --seed-count 3 --k 50 > "$out/c5.json"
    for candidate in c5 c0; do
        run="$out/c5.json"
        if [ "$candidate" = c0 ]; then run="$work/c0.json"; fi
        python "$scripts/r08_evaluate.py" "$fixture/questions.json" \
            --candidate "$run" --reference "$out/c1.json" --k 10 --recall-k 50 \
            --min-quality 0.50 --threshold 0.95 --resamples 10000 --seed 20261204 \
            > "$out/$candidate-vs-c1.json"
    done
    python "$scripts/r08_query_timing.py" "$out" "$fixture/questions.json" \
        "$work/c0.json" "$work/c0-times.json" --c1 "$out/c1.json" --c5 "$out/c5.json" \
        > "$out/query-times.json"
done
printf 'Risultati in %s\n' "$work"
```

La decisione per classe richiede nDCG@10 medio di C5 almeno 0,50 e limite inferiore dell’intervallo al 95% del rapporto C5/C1 almeno 0,95. Il bootstrap appaia le osservazioni per domanda. Il rapporto include anche hit@10 e recall@50. Nei tempi a caldo C1 include codifica e classifica di una domanda. Per C5 si somma a ogni espansione la singola osservazione C0 della stessa domanda. Lo script alterna l’ordine dei due sistemi, ripete quattro volte, riporta p50 e p95 e verifica i primi 50 risultati rispetto alle classifiche congelate.

## Rigenerare i passaggi dalle fonti

Questo controllo facoltativo ricostruisce i passaggi nella directory di lavoro e confronta i byte con la fixture. `prepare.py` verifica gli hash dei due XHTML prima di estrarre gli articoli.

```sh
curl -fL 'https://publications.europa.eu/resource/cellar/dc8116a1-3fe6-11ef-865a-01aa75ed71a1.0006.03/DOC_1' -o "$work/ai-act-en.xhtml"
curl -fL 'https://publications.europa.eu/resource/cellar/3e485e15-11bd-11e6-ba9a-01aa75ed71a1.0006.03/DOC_1' -o "$work/gdpr-en.xhtml"
python "$fixture/prepare.py" "$work" "$work/passages-rebuilt.json"
cmp "$work/passages-rebuilt.json" "$fixture/passages.json"
```
