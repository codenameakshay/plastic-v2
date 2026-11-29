"""Apply a fresh parity report to the ledger in the nightly worktree."""

from collections import Counter
import json
from pathlib import Path
import sys

DECIDED = ("excluded", "deliberate")


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def write(path, value):
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n")


def apply(root, report, base, date):
    require(report.get("mode") == "full"
            and report["area_filter"] is None and report["id_filter"] is None,
            "Nightly needs an unfiltered full report")

    files = {path: json.loads(path.read_text())
             for path in sorted((root / "parity/obligations").glob("*.json"))}
    ledger = {row["id"]: row for rows in files.values() for row in rows}
    require(len(ledger) == sum(map(len, files.values())), "Duplicate ledger IDs")
    items = {item["id"]: item for item in report["items"]}
    require(ledger and len(report["items"]) == len(ledger) and items.keys() == ledger.keys(),
            "Report does not cover the current ledger")
    expected = {v["id"] for row in ledger.values() if row["status"] not in DECIDED
                for v in row["verifiers"]}
    receipts = report["verifiers"]
    require(receipts and receipts.keys() <= expected, "No verifier results or unexpected results")
    require(all(r["execution"] == "ran" and "carried_from" not in r
                and r["outcome"] in {"passed", "failed", "not-runnable", "inputs-changed"}
                for r in receipts.values()), "Nightly requires fresh attempts for all verifiers")

    results = {}
    demote = set()
    counts = Counter()
    for key, row in sorted(ledger.items()):
        item = items[key]
        claimed = row["status"]
        require({name: item[name] for name in row} == row, f"Ledger row changed: {key}")
        failed = {}
        if claimed not in DECIDED:
            for verifier in row["verifiers"]:
                verifier_id = verifier["id"]
                receipt = receipts.get(verifier_id)
                if receipt is None:
                    failed[verifier_id] = "missing"
                elif receipt["outcome"] != "passed":
                    failed[verifier_id] = (
                        "timed-out" if receipt.get("detail") == "Verifier timed out"
                        else receipt["outcome"]
                    )
        if claimed in DECIDED:
            result, status = claimed, claimed
        elif failed:
            result, status = "needs-reproof", "partial"
            if claimed == "verified":
                demote.add(key)
        elif not row["verifiers"]:
            result, status = "no-proof", "open"
            if claimed == "verified":
                demote.add(key)
        else:
            result, status = ("confirmed" if claimed != "open" else "open"), claimed
        require(item["effective_status"] == status and item.get("needs_reproof", False) == bool(failed),
                f"Inconsistent report for {key}")
        counts[status] += 1
        results[key] = {"result": result, "status": "partial" if key in demote else claimed}
        if failed:
            results[key]["verifiers"] = failed
    totals = {s: counts[s] for s in ("open", "partial", "verified", "excluded")}
    if counts["deliberate"]:
        totals["deliberate"] = counts["deliberate"]
    require(report["counts"] == totals,
            "Inconsistent report totals")

    for path, rows in files.items():
        if any(row["id"] in demote for row in rows):
            for row in rows:
                if row["id"] in demote:
                    row["status"] = "partial"
            write(path, rows)
    write(root / "parity/nightly-last.json", {
        "source": base,
        "date": date,
        "counts": dict(sorted(Counter(row["result"] for row in results.values()).items())),
        "demoted": sorted(demote),
        "rows": results,
    })
    print(f"{len(ledger)} rows, {len(receipts)} fresh attempts, {len(demote)} demotions")


if __name__ == "__main__":
    report_path, base, date = sys.argv[1:]
    apply(Path.cwd(), json.loads(Path(report_path).read_text()), base, date)
