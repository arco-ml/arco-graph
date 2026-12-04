"""Reproduce the file-import and replay measurements on the two full public PDF manuals."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import tempfile
from time import perf_counter_ns

from review_service import configuration, require


MANUALS = {
    "gis-introduction": {
        "url": "https://docs.qgis.org/3.40/pdf/en/QGIS-3.40-GentleGISIntroduction-en.pdf",
        "sha256": "14bdb8c959927807fcd567290901b9e84211b69b89780e96a269f0ab39567054",
    },
    "pgfplotstable": {
        "url": "https://mirrors.ctan.org/graphics/pgf/contrib/pgfplots/doc/pgfplotstable.pdf",
        "sha256": "649728e80382b8e6b50d7ba9b51038bf4e63c82300540f4e6f08609ced6cf2d3",
    },
}


def measure(binary, config, key, path):
    with tempfile.TemporaryFile() as output:
        start = perf_counter_ns()
        proc = subprocess.Popen([binary, "cli", config, "writer", "import", "v", "0", key,
                                 path, "public", "0"], stdout=output)
        if hasattr(os, "wait4"):
            _, status, usage = os.wait4(proc.pid, 0)
            proc.returncode = os.waitstatus_to_exitcode(status)
            peak = usage.ru_maxrss / (1024 ** 2 if sys.platform == "darwin" else 1024)
        else:
            proc.wait()
            peak = None
        ms = (perf_counter_ns() - start) / 1e6
        require(proc.returncode == 0, f"CLI exit code {proc.returncode} for {key}")
        output.seek(0)
        return {"elapsed_ms": round(ms, 3), "cli_peak_rss_mib": peak, "receipt": json.load(output)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("directory", type=Path, help="directory with the two hash-verified PDFs")
    args = parser.parse_args()
    files = {}
    for key, source in MANUALS.items():
        path = args.directory / f"{key}.pdf"
        require(hashlib.sha256(path.read_bytes()).hexdigest() == source["sha256"], key)
        files[key] = {**source, "bytes": path.stat().st_size}
    trials = []
    for _ in range(3):
        trial = {}
        with tempfile.TemporaryDirectory(prefix="arco-manual-pdfs-") as directory:
            config = configuration(directory)
            for stage in ("initial", "identical"):
                trial[stage] = {}
                for key in MANUALS:
                    sample = measure(args.binary, config, key, args.directory / f"{key}.pdf")
                    receipt = sample["receipt"]
                    require(receipt["written"] == (stage == "initial"), f"{key} {stage}")
                    if stage == "identical":
                        require(receipt == {**trial["initial"][key]["receipt"], "written": False},
                                f"unchanged graph identity and claims for {key}")
                    trial[stage][key] = sample
        trials.append(trial)
    print(json.dumps({"files": files, "platform": platform.platform(), "durability": "buffer",
                      "binary_sha256": hashlib.sha256(args.binary.read_bytes()).hexdigest(),
                      "trials": trials}, indent=2))


if __name__ == "__main__":
    main()
