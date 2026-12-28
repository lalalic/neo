#!/usr/bin/env python3
"""Offline evidence notebook; local writes only. See references/operations.md."""
import argparse
import datetime as dt
import json
import hashlib
import os
from pathlib import Path
import re
import sqlite3
import stat
import sys

from ops_report import MONEY_KEYS, COST_KEYS as COSTS, GATE_KEYS as FLAGS, METRIC_KEYS as METRICS, report

IDENT = re.compile(r"^[a-z0-9][a-z0-9._-]{0,62}$")
COUNTRY = re.compile(r"^[A-Z]{2}$")
KINDS = ("research", "readiness", "economics", "metrics", "experiment")
POLICIES = {"observed", "blocked", "unknown"}
MAX_ROWS = 1000


def expect(ok, msg):
    if not ok:
        raise ValueError(msg)


def textval(v, limit=600):
    return isinstance(v, str) and v.strip() != "" and len(v) <= limit and not any(ord(c) < 32 for c in v)


def num(v):
    return type(v) is int and 0 <= v <= 10**10


def iso(day):
    return isinstance(day, str) and dt.date.fromisoformat(day).isoformat() == day


def validate(r):
    required = {"kind", "day", "market", "channel", "key", "source", "data"}
    expect(isinstance(r, dict) and set(r) == required, "unknown or missing record fields")
    k, d = r["kind"], r["data"]
    expect(k in KINDS and isinstance(d, dict), "invalid kind or data")
    expect(all(isinstance(r[p], str) and IDENT.fullmatch(r[p]) for p in ("channel", "key")), "use slug channel and key")
    expect(isinstance(r["market"], str) and COUNTRY.fullmatch(r["market"]), "market must be two-letter uppercase country code")
    expect(iso(r["day"]), "use ISO reporting date YYYY-MM-DD")
    expect(textval(r["source"], 1500), "supply a source URL or private evidence reference (not credentials)")
    if k == "research":
        expect(set(d) == {"classification", "observation", "next_test"} and
               d["classification"] in ("public_offer", "customer_feedback", "official_policy", "supplier_quote", "hypothesis") and
               textval(d["observation"]) and textval(d["next_test"]), "research needs classification, observation, next_test")
    elif k == "readiness":
        expect(r["key"] in FLAGS and set(d) == {"status", "next_step"} and
               d["status"] in POLICIES and textval(d["next_step"]), "invalid readiness gate/status or missing next step")
    elif k == "metrics":
        expect({"status", "counts"} <= set(d) <= {"status", "counts", "money"} and d["status"] in ("seller_observed", "unavailable")
               and isinstance(d["counts"], dict) and set(d["counts"]) <= set(METRICS), "invalid seller metrics")
        counts = list(d["counts"].values())
        expect(all(v is None or num(v) for v in counts), "counts must be non-negative integers or null")
        money = d.get("money", {})
        expect(isinstance(money, dict), "invalid daily money object")
        if "money" in d:
            expect("currency" in money and isinstance(money["currency"], str) and re.fullmatch("[A-Z]{3}", money["currency"])
                   and set(money) <= set(MONEY_KEYS) | {"currency"} and
                   all(v is None or num(v) for k, v in money.items() if k != "currency"),
                   "daily money needs currency and non-negative minor units")
            counts += [v for k, v in money.items() if k != "currency"]
        expect((d["status"] == "seller_observed") == any(v is not None for v in counts),
               "seller_observed needs a real count; unavailable cannot contain numbers")
    elif k == "economics":
        expect(set(d) == {"currency", "net_selling_price", "costs", "basis"} and
               isinstance(d["currency"], str) and re.fullmatch("[A-Z]{3}", d["currency"])
               and d["basis"] in ("observed", "scenario") and
               (d["net_selling_price"] is None or num(d["net_selling_price"])) and
               isinstance(d["costs"], dict) and set(d["costs"]) <= set(COSTS) and
               all(v is None or num(v) for v in d["costs"].values()), "invalid unit economics; use integer minor units")
    else:
        expect(set(d) == {"decision", "reason", "next_step", "evidence"} and
               d["decision"] in ("test", "hold", "revise", "stop") and
               textval(d["reason"]) and textval(d["next_step"]) and
               isinstance(d["evidence"], list) and 1 <= len(d["evidence"]) <= 15 and
               all(textval(e, 1500) for e in d["evidence"]), "experiment needs a decision, reason, next step and evidence refs")
    return (r["kind"], r["day"], r["market"], r["channel"], r["key"])


def opened(case, write):
    expect(IDENT.fullmatch(case) and case not in (".", ".."), "invalid case slug")
    root = Path.home().resolve() / ".neo" / "private" / "commerce-ops"
    path = root / (case + ".sqlite3")
    expect(root == root.resolve() and not path.is_symlink(), "refuse symlinked storage")
    if write:
        root.mkdir(mode=0o700, parents=True, exist_ok=True)
    if root.exists():
        s = root.stat()
        expect(s.st_uid == os.getuid() and stat.S_IMODE(s.st_mode) & 0o077 == 0, "ledger directory must be owner-only")
    if path.exists():
        s = path.lstat()
        expect(stat.S_ISREG(s.st_mode) and s.st_nlink == 1 and s.st_uid == os.getuid() and
               stat.S_IMODE(s.st_mode) & 0o077 == 0, "ledger file must be private and singly linked")
    if not write and not path.is_file():
        return None
    con = sqlite3.connect(path.as_uri() + ("?mode=rwc" if write else "?mode=ro"), uri=True, timeout=10)
    if write:
        con.execute("CREATE TABLE IF NOT EXISTS facts(kind TEXT,day TEXT,market TEXT,channel TEXT,key TEXT,record TEXT NOT NULL,PRIMARY KEY(kind,day,market,channel,key))")
        con.execute("CREATE INDEX IF NOT EXISTS day_lookup ON facts(day,kind)")
        con.execute("CREATE TABLE IF NOT EXISTS corrections(corrected_at TEXT, original TEXT NOT NULL, replacement TEXT NOT NULL)")
    return con


def digest(data):
    return hashlib.sha256(data.encode("utf-8")).hexdigest()


def put(case, batch, replaces=None):
    expect(type(batch) is list and 0 < len(batch) <= MAX_ROWS, "provide an array of 1..1000 records")
    checked = [(validate(r), json.dumps(r, ensure_ascii=False, sort_keys=True)) for r in batch]
    expect(not replaces or (len(batch) == 1 and re.fullmatch("[0-9a-f]{64}", replaces)), "correction requires one record and its previous digest")
    changes = 0
    corrections = 0
    digests = []
    con = opened(case, True)
    try:
        with con:
            con.execute("BEGIN IMMEDIATE")
            for key, data in checked:
                prev = con.execute("SELECT record FROM facts WHERE (kind,day,market,channel,key)=(?,?,?,?,?)", key).fetchone()
                digests.append(digest(data))
                if prev:
                    if prev[0] == data:
                        continue
                    prior = digest(prev[0])
                    expect(replaces == prior, "conflicting snapshot for " + "/".join(key) +
                           "; previous sha256=" + prior + "; no records applied")
                    con.execute("INSERT INTO corrections VALUES(CURRENT_TIMESTAMP,?,?)", (prev[0], data))
                    con.execute("UPDATE facts SET record=? WHERE (kind,day,market,channel,key)=(?,?,?,?,?)", (data, *key))
                    corrections += 1
                    changes += 1
                    continue
                expect(not replaces, "cannot correct a record that does not exist")
                con.execute("INSERT INTO facts VALUES(?,?,?,?,?,?)", (*key, data))
                changes += 1
    finally:
        con.close()
    return {"inserted": changes - corrections, "corrected": corrections, "unchanged": len(batch) - changes, "sha256": digests, "external_writes": False}


def reject_duplicates(pairs):
    out = {}
    for k, v in pairs:
        expect(k not in out, "duplicate JSON key: " + str(k))
        out[k] = v
    return out


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--case", required=True, help="private operation slug; no customer/identity information")
    subs = p.add_subparsers(dest="command", required=True)
    wp = subs.add_parser("record", help="atomically ingest a JSON array via stdin; exact retries are no-ops")
    wp.add_argument("--replaces", help="explicit single-row correction with previous content SHA256; preserves original")
    rp = subs.add_parser("report", help="read-only seven-day report; no writes, requests or actions")
    rp.add_argument("--as-of", required=True, help="final report date in the store's reporting calendar")
    rp.add_argument("--json", action="store_true")
    args = p.parse_args()
    os.umask(0o077)
    try:
        if args.command == "record":
            payload = sys.stdin.buffer.read(2_000_001)
            expect(len(payload) <= 2_000_000, "input exceeds 2MB")
            out = put(args.case, json.loads(payload, object_pairs_hook=reject_duplicates), args.replaces)
        else:
            expect(iso(args.as_of), "use YYYY-MM-DD")
            con = opened(args.case, False)
            try:
                start = (dt.date.fromisoformat(args.as_of) - dt.timedelta(days=13)).isoformat()
                # Keep the current version per research/gate/SKU, plus the two comparison weeks and historical channel identities.
                rows = [] if not con else [json.loads(x[0]) for x in con.execute("""
                    WITH ranked AS (
                      SELECT record, day, ROW_NUMBER() OVER
                        (PARTITION BY kind,market,channel,key ORDER BY day DESC) AS rn
                      FROM facts WHERE kind!='metrics' AND day<=?
                    ), earlier AS (
                      SELECT record,day,ROW_NUMBER() OVER
                        (PARTITION BY market,channel ORDER BY day DESC,key) AS rn
                      FROM facts WHERE kind='metrics' AND day<?
                    ), relevant AS (
                      SELECT record,day FROM ranked WHERE rn=1 UNION ALL
                      SELECT record,day FROM earlier WHERE rn=1 UNION ALL
                      SELECT record,day FROM facts WHERE kind='metrics' AND day BETWEEN ? AND ?
                    ) SELECT record FROM relevant ORDER BY day
                """, (args.as_of, start, start, args.as_of))]
            finally:
                if con:
                    con.close()
            out = report(rows, args.as_of, args.json)
        print(out if isinstance(out, str) else json.dumps(out, ensure_ascii=False, indent=2))
    except (OSError, ValueError, TypeError, sqlite3.Error, RecursionError) as e:
        p.exit(2, f"commerce-ops: {e}\n")


if __name__ == "__main__":
    main()
