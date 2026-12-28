#!/usr/bin/env python3
"""Keeps the iPhone status of every inventory row, and says what is left.

  status.py                          totals per area, and rows without a status
  status.py set <state> <proof> <id or pattern>...    record a result
  status.py list <state> [area]      rows in one state

States: works, in-code (the whole path was read from the phone's control to the Mac's handler, but not yet seen working), partial, missing, mac-only (iOS or the hardware makes it impossible), same-as (a duplicate of another row).
A row counts as "works" only with a proof: a test name, a script, or a screen seen in the app against a real Mac.
Patterns use * and ? as in a shell. status.tsv holds: id, state, proof.
"""
import collections, csv, fnmatch, pathlib, sys

HERE = pathlib.Path(__file__).parent
FILE = HERE / "status.tsv"
STATES = ["works", "in-code", "partial", "missing", "mac-only", "same-as"]


def rows():
    for path in sorted(HERE.glob("*.tsv")):
        if path != FILE:
            with open(path, newline="") as file:
                yield from csv.DictReader(file, delimiter="\t", quoting=csv.QUOTE_NONE)


def load():
    if not FILE.exists():
        return {}
    with open(FILE, newline="") as file:
        return {row[0]: row[1:] for row in csv.reader(file, delimiter="\t", quoting=csv.QUOTE_NONE) if len(row) == 3}


def main(args):
    known, status = {row["id"]: row for row in rows()}, load()
    if args[:1] == ["set"]:
        state, proof, patterns = args[1], args[2], args[3:]
        if state not in STATES:
            sys.exit(f"state must be one of {', '.join(STATES)}")
        if not proof.strip() or "\t" in proof or "\n" in proof:
            sys.exit("give the proof, or what is missing, on one line")
        for pattern in patterns:
            found = fnmatch.filter(known, pattern)
            if not found:
                sys.exit(f"no row matches {pattern}")
            status.update({row: [state, proof] for row in found})
        FILE.write_text("".join(f"{row}\t{value[0]}\t{value[1]}\n" for row, value in sorted(status.items())))
        return
    if args[:1] == ["list"]:
        for row, info in known.items():
            state, note = status.get(row, ["none", ""])
            if state == args[1] and (len(args) < 3 or row.startswith(args[2] + ".")):
                print(f"{row}\t{info['feature']}\t{note}")
        return
    totals = collections.defaultdict(collections.Counter)
    for row in known:
        totals[row.split(".")[0]][status.get(row, ["none"])[0]] += 1
    columns = STATES + ["none"]
    print(f"{'area':18}" + "".join(f"{name:>10}" for name in columns))
    for area, counts in totals.items():
        print(f"{area:18}" + "".join(f"{counts[name]:>10}" for name in columns))
    everything = sum(totals.values(), collections.Counter())
    print(f"{'all':18}" + "".join(f"{everything[name]:>10}" for name in columns))
    for row in status.keys() - known.keys():
        print(f"status.tsv names a row that no longer exists: {row}")


main(sys.argv[1:])
