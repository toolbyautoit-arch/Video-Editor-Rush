"""Alternate two release builds of cut_monitor.rs and verify every result."""
import argparse
import csv
import io
import json
from pathlib import Path
import statistics
import subprocess


def run(executable, source, mode, trial, cuts):
    result = subprocess.run(
        [executable, source, mode, "1", *map(str, cuts)], capture_output=True, text=True, timeout=310
    )
    if result.returncode:
        raise RuntimeError(result.stderr)
    rows = list(csv.DictReader(io.StringIO(result.stdout)))
    if len(rows) != 9 or any(r["same_as_expected"] == "false" for r in rows):
        raise ValueError(f"Incomplete or invalid trial {trial} for {executable}")
    for row in rows:
        row["trial"] = trial
    return rows


def compare(args, mode):
    fields = ["action", "target", "playhead", "width", "height", "checksum", "clip_count"]
    rows = []
    for trial in range(1, args.trials + 1):
        versions = [("before", args.before), ("after", args.after)]
        if trial % 2 == 0:
            versions.reverse()
        pair = {}
        for version, exe in versions:
            print(mode, trial, version, flush=True)
            pair[version] = run(exe.resolve(), args.source.resolve(), mode, trial, args.cuts)
            rows.extend(dict(version=version, **r) for r in pair[version])
        for old, new in zip(pair["before"], pair["after"], strict=True):
            for key in fields:
                if old[key] != new[key]:
                    raise ValueError(f"{mode} mismatch in {key}: {old} vs {new}")
    with (args.output / f"{mode}.csv").open("x", newline="", encoding="utf-8") as f:
        writer = csv.DictWriter(f, rows[0].keys())
        writer.writeheader()
        writer.writerows(rows)
    samples = {}
    for r in rows:
        action = "split" if r["action"].startswith("split_") else r["action"]
        version = samples.setdefault(r["version"], {})
        version.setdefault(action, []).append(float(r["delivery_ms"]))
    return {
        v: {k: statistics.median(values) for k, values in actions.items()}
        for v, actions in samples.items()
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ["before", "after", "source", "output"]:
        parser.add_argument(name, type=Path)
    parser.add_argument("--trials", type=int, default=3)
    parser.add_argument("--cuts", type=int, nargs=2, metavar=("LEFT", "RIGHT"), default=[])
    args = parser.parse_args()
    if args.trials < 1:
        parser.error("--trials must be positive")
    args.output.mkdir(parents=True, exist_ok=False)
    data = {mode: compare(args, mode) for mode in ("neutral", "grayscale")}
    report = json.dumps(data, indent=2)
    (args.output / "median-ms.json").write_text(report, encoding="utf-8")
    print(report)
