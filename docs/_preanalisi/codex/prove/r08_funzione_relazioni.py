"""Diagnostica sintetica. Uso: python3.11 -B r08_funzione_relazioni.py DIRECTORY_E5_SMALL."""
import argparse
import json
import re
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[4] / "crates/arco-bench/scripts"))
from eurlex_search import Encoder, EXPECTED_MODEL_SHA256, digest, np, torch


# Entità già risolte. L'unico candidato è Alfa --richiede--> Beta.
# Il primo gruppo e l'integrazione sono fissati prima dell'esecuzione.
SEEDS = [
    (True, "Alfa richiede Beta."),
    (True, "Alfa dipende da Beta."),
    (True, "Beta costituisce un prerequisito per Alfa."),
    (True, "Alfa funziona solo se è disponibile Beta."),
    (False, "Alfa non ha bisogno di Beta."),
    (False, "Si propone un collegamento tra Alfa e Beta."),
    (False, "Beta dipende da Alfa."),
    (False, "Alfa e Beta sono elencati nell'indice."),
]
EXTRA = [
    (True, "Per avviare Alfa è indispensabile disporre di Beta."),
    (True, "In assenza di Beta il controllo preliminare impedisce l'avvio di Alfa."),
    (True, "Alfa usa obbligatoriamente il componente Beta."),
    (True, "L'esecuzione di Alfa ha come dipendenza obbligatoria Beta."),
    (False, "Si valuterà in futuro se rendere Beta obbligatorio per Alfa."),
    (False, "Alfa funziona anche senza Beta."),
    (False, "È Alfa a costituire il prerequisito di Beta."),
    (False, "Il documento nomina Alfa nella stessa pagina di Beta."),
]
CASES = [
    ("attestata", "Il componente Alfa richiede Beta."),
    ("attestata", "Il componente Alfa dipende da Beta."),
    ("attestata", "Per Alfa è obbligatorio installare Beta."),
    ("attestata", "Senza Beta il servizio Alfa rifiuta di partire."),
    ("attestata", "L'avvio di Alfa presuppone che Beta sia già attivo."),
    ("attestata", "Se manca Beta, Alfa resta inutilizzabile."),
    ("attestata", "Tra i requisiti obbligatori di Alfa compare Beta."),
    ("attestata", "L'unico modo per eseguire Alfa prevede la presenza di Beta."),
    ("negata", "Il componente Alfa può funzionare senza Beta."),
    ("negata", "Per Alfa, Beta è facoltativo."),
    ("negata", "Alfa parte regolarmente quando Beta è assente."),
    ("ipotetica", "Il gruppo propone che Alfa richieda Beta."),
    ("ipotetica", "Dobbiamo ancora verificare se Alfa richiede Beta."),
    ("ipotetica", "Se Alfa avesse bisogno di Beta, servirebbe un aggiornamento."),
    ("inversa", "Per eseguire Beta è obbligatorio avere Alfa."),
    ("inversa", "Senza Alfa il componente Beta rifiuta di partire."),
    ("inversa", "Beta richiede la presenza di Alfa."),
    ("menzione", "Alfa e Beta partecipano alla stessa dimostrazione."),
    ("menzione", "I log riportano sia il nome Alfa sia il nome Beta."),
    ("menzione", "La relazione fra Alfa e Beta verrà descritta in un altro documento."),
]
RULE = re.compile(r"(?:il componente )?alfa (?:richiede|dipende da) beta\.", re.I)


def report(predictions):
    correct, missed, spurious = [], [], []
    for (group, sentence), propose in zip(CASES, predictions, strict=True):
        if propose and group == "attestata":
            correct.append(sentence)
        elif propose:
            spurious.append([group, sentence])
        elif group == "attestata":
            missed.append(sentence)
    return {"true_positives": len(correct), "false_positives": spurious, "missed": missed}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("checkpoint", type=Path)
    args = parser.parse_args()
    for filename, expected in EXPECTED_MODEL_SHA256.items():
        if digest(args.checkpoint / filename) != expected:
            raise ValueError(f"checkpoint inatteso: {filename}")
    torch.set_num_threads(4)
    encoder = Encoder(args.checkpoint)
    seeds = SEEDS + EXTRA
    labels = [label for label, _ in seeds]
    vectors = encoder.encode([text for _, text in seeds], "passage: ")
    output = {"regola": report([bool(RULE.fullmatch(text)) for _, text in CASES])}
    for count in (len(SEEDS), len(seeds)):
        bank = vectors[:count]

        def propose(text):
            vector = encoder.encode([text], "passage: ")[0]
            return labels[int(np.argmax(bank @ vector))]

        propose("Frase di riscaldamento.")
        times = []
        for _ in range(3):
            answers = []
            for _, text in CASES:
                start = time.perf_counter_ns()
                answers.append(propose(text))
                times.append((time.perf_counter_ns() - start) / 1e6)
        output[f"vicino_{count}"] = {
            **report(answers),
            "p50_ms": round(float(np.median(times)), 3),
            "p95_ms": round(float(np.quantile(times, 0.95, method="higher")), 3),
            "n_tempi": len(times),
        }
    if sys.platform == "darwin":
        import resource

        output["rss_picco_processo_mib"] = round(
            resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / (1024 * 1024), 1
        )
    print(json.dumps(output, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
