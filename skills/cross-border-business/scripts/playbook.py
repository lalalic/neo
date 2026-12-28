#!/usr/bin/env python3
"""Read-only playbook tracker: which step a route is on, what blocks it, what is left.

A playbook (playbooks/*.json) is a dependency graph of steps. A private progress file maps
step id -> {"state": "done|doing|blocked", "evidence": "...", "blocker": "..."}.
The planner never acts; it only reports.
"""
import argparse
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1] / "playbooks"
STATES = ("done", "doing", "blocked")
OWNERS = ("agent", "user", "external")


def load(name):
    path = ROOT / f"{name}.json"
    if not path.is_file():
        raise ValueError(f"unknown playbook: {name}")
    return validate(json.loads(path.read_text(encoding="utf-8")))


def validate(pb):
    ids = [s["id"] for s in pb["steps"]]
    if len(ids) != len(set(ids)):
        raise ValueError("duplicate step ids")
    seen = set()
    for s in pb["steps"]:
        if s["owner"] not in OWNERS:
            raise ValueError(f"{s['id']}: bad owner")
        for n in s["needs"]:
            if n not in ids:
                raise ValueError(f"{s['id']}: unknown dependency {n}")
        seen.add(s["id"])
    order(pb)  # raises on a cycle
    return pb


def order(pb):
    steps = {s["id"]: s for s in pb["steps"]}
    out, temp, perm = [], set(), set()

    def visit(i):
        if i in perm:
            return
        if i in temp:
            raise ValueError(f"dependency cycle at {i}")
        temp.add(i)
        for n in steps[i]["needs"]:
            visit(n)
        temp.discard(i)
        perm.add(i)
        out.append(i)
    for s in pb["steps"]:
        visit(s["id"])
    return out


def status(pb, progress):
    if not isinstance(progress, dict) or any(k not in {s["id"] for s in pb["steps"]} for k in progress):
        raise ValueError("progress has unknown step ids")
    for k, v in progress.items():
        if not isinstance(v, dict) or v.get("state") not in STATES:
            raise ValueError(f"{k}: state must be one of {', '.join(STATES)}")
        if v["state"] == "done" and not str(v.get("evidence", "")).strip():
            raise ValueError(f"{k}: done needs evidence")
    steps = {s["id"]: s for s in pb["steps"]}
    state = {i: progress.get(i, {}).get("state", "todo") for i in steps}
    rows = []
    for i in order(pb):
        s = steps[i]
        waiting = [n for n in s["needs"] if state[n] != "done"]
        st = state[i]
        if st == "todo":
            st = "waiting" if waiting else "ready"
        rows.append({"id": i, "title": s["title"], "owner": s["owner"], "state": st,
                     "waiting_on": waiting, "blocker": progress.get(i, {}).get("blocker", ""),
                     "user_gates": s.get("user_gates", []) if st != "done" else []})
    open_rows = [r for r in rows if r["state"] != "done"]
    return {
        "playbook": pb["id"],
        "done": len(rows) - len(open_rows),
        "total": len(rows),
        "blocked": [r for r in rows if r["state"] == "blocked"],
        "doing": [r["id"] for r in rows if r["state"] == "doing"],
        "ready_for_agent": [r["id"] for r in rows if r["state"] == "ready" and r["owner"] == "agent"],
        "ready_for_user": [r["id"] for r in rows if r["state"] == "ready" and r["owner"] == "user"],
        "user_gates_left": sorted({g for r in open_rows for g in r["user_gates"]}),
        "steps": rows,
        "external_action_performed": False,
    }


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("command", choices=["list", "show", "status"])
    p.add_argument("playbook", nargs="?")
    p.add_argument("progress", nargs="?", help="private progress JSON (status only)")
    a = p.parse_args()
    try:
        if a.command == "list":
            out = [json.loads(f.read_text(encoding="utf-8"))["id"] for f in sorted(ROOT.glob("*.json"))]
        elif not a.playbook:
            p.error("playbook name required")
        elif a.command == "show":
            out = load(a.playbook)
        else:
            prog = json.loads(Path(a.progress).read_text(encoding="utf-8")) if a.progress else {}
            out = status(load(a.playbook), prog)
    except (OSError, ValueError, KeyError) as ex:
        p.error(str(ex))
    print(json.dumps(out, indent=2, ensure_ascii=False))


if __name__ == "__main__":
    main()
