"""Measure serial R01 operations, including sampled resident memory on macOS/Linux."""
import argparse
import ctypes
import hashlib
import json
import math
import os
from pathlib import Path
import selectors
import subprocess
import sys


def rss_reader(pid):
    if sys.platform == "darwin":
        lib = ctypes.CDLL("/usr/lib/libproc.dylib", use_errno=True)
        # PROC_PIDTASKINFO has six uint64_t fields followed by twelve int32_t.
        # The second uint64_t is pti_resident_size, in bytes.
        task = (ctypes.c_uint64 * 12)()

        def macos_rss():
            got = lib.proc_pidinfo(pid, 4, 0, task, ctypes.sizeof(task))
            if got != ctypes.sizeof(task):
                raise OSError(ctypes.get_errno(), "proc_pidinfo failed")
            return task[1]

        return macos_rss
    if sys.platform.startswith("linux"):
        path = Path(f"/proc/{pid}/statm")
        page_size = os.sysconf("SC_PAGE_SIZE")
        return lambda: int(path.read_text().split()[1]) * page_size
    raise RuntimeError("RSS sampling is implemented on macOS and Linux")


def percentile(values, fraction):
    return sorted(values)[math.ceil(len(values) * fraction) - 1]


def collect(args):
    mode = "--graph-revision-branches" if args.branches else "--graph-revisions"
    command = [str(args.binary.resolve()), mode, str(args.nodes),
               str(args.edges), str(args.trials)]
    rows = []
    verified = 0
    with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          text=True) as proc, selectors.DefaultSelector() as selector:
        try:
            rss = rss_reader(proc.pid)
            selector.register(proc.stdout, selectors.EVENT_READ)

            def resume():
                proc.stdin.write("go\n")
                proc.stdin.flush()

            for line in proc.stdout:
                fields = line.split()
                if fields[0] == "verified":
                    verified += 1
                    if int(fields[1]) != verified:
                        raise ValueError(f"unexpected worker round {line}")
                    print(f"verified {verified}/{args.trials}", file=sys.stderr, flush=True)
                    continue
                event, trial, operation, delta = fields
                if event != "start":
                    raise ValueError(f"unexpected worker event {line}")
                start = rss()
                peak = start
                samples = 1
                resume()
                while not selector.select(timeout=0.005):
                    peak = max(peak, rss())
                    samples += 1
                end = rss()
                end_event, ns = proc.stdout.readline().split()
                if end_event != "end":
                    raise ValueError(f"missing end event for {operation}")
                rows.append(dict(trial=int(trial), operation=operation, size=int(delta),
                                 latency_ms=int(ns) / 1e6, rss_start_bytes=start,
                                 rss_peak_bytes=max(peak, end), rss_end_bytes=end,
                                 rss_samples=samples + 1))
                resume()
        finally:
            proc.stdin.close()
            if sys.exc_info()[0]:
                proc.terminate()
        if proc.wait() != 0:
            raise RuntimeError("revision worker failed")
    expected_per_round = 4 if args.branches else 5
    if len(rows) != expected_per_round * args.trials or verified != args.trials:
        raise RuntimeError("incomplete revision run")
    groups = []
    for op, size in sorted({(r["operation"], r["size"]) for r in rows}):
        samples = [r for r in rows if (r["operation"], r["size"]) == (op, size)]
        if len(samples) != args.trials:
            raise RuntimeError(f"incomplete {op} {size} group")
        latencies = [r["latency_ms"] for r in samples]
        peaks = [r["rss_peak_bytes"] for r in samples]
        increases = [r["rss_peak_bytes"] - r["rss_start_bytes"] for r in samples]
        groups.append(dict(operation=op, size=size, n=len(samples),
                           p50_ms=percentile(latencies, 0.50), p95_ms=percentile(latencies, 0.95),
                           p99_ms=percentile(latencies, 0.99), max_rss_bytes=max(peaks),
                           p95_rss_growth_bytes=percentile(increases, 0.95)))
    return dict(binary_sha256=hashlib.sha256(args.binary.read_bytes()).hexdigest(),
                nodes=args.nodes, edges=args.edges, seed="0xa4c00001", mode="Buffer",
                readers=0, writers=1, trials=args.trials, rss_poll_target_ms=5,
                platform=sys.platform, verified_rounds=verified, groups=groups, samples=rows)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--branches", action="store_true",
                        help="cross-branch diff and deletion at fixed degrees")
    parser.add_argument("--nodes", type=int, default=1_000_000)
    parser.add_argument("--edges", type=int, default=5_000_000)
    parser.add_argument("--trials", type=int, default=64)
    print(json.dumps(collect(parser.parse_args()), indent=2))
