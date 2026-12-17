#!/usr/bin/env python3
"""Live test of scheduler_task_add / scheduler_task_update: interval in seconds, runAsUser default,
read-back and first-run check. Schedules only a service of the throwaway package WmMcpDevTest and
cancels every task it created (see livecfg.py for the server settings)."""
import json
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import livecfg  # noqa: E402
from mcpdrv import Server  # noqa: E402

PKG, F = "WmMcpDevTest", "wmmcpdevtest.sched"
SVC = F + ":tick"
FAILS, OIDS = [], []


def check(label, cond, detail=None):
    print(("PASS " if cond else "FAIL ") + label + ("" if cond else f"  -> {str(detail)[:800]}"))
    if not cond:
        FAILS.append(label)


def soon(seconds):
    t = time.localtime(time.time() + seconds)
    return time.strftime("%Y/%m/%d", t), time.strftime("%H:%M:%S", t)


def task(**kw):
    d, t = soon(kw.pop("in_s", 5))
    base = {"service": SVC, "description": "wm-mcp-server live test (throwaway)", "type": "repeat",
            "target": "$any", "startDate": d, "startTime": t}
    base.update(kw)
    return json.dumps(base)


with Server(livecfg.BIN) as s:
    s.call("package_create", {"package_name": PKG})
    s.call("folder_create", {"package": PKG, "folder_path": "wmmcpdevtest"})
    s.call("folder_create", {"package": PKG, "folder_path": F})
    ok, b = s.call("put_node", {"node_data": json.dumps({
        "node_nsName": SVC, "node_pkg": PKG, "node_type": "service", "svc_type": "flow", "svc_subtype": "default",
        "svc_sigtype": "java 3.5", "flow": {"type": "ROOT", "nodes": []}})})
    check("service to schedule", ok, b)
    try:
        ok, b = s.call("scheduler_task_add", {"settings": task(interval="5")})
        if isinstance(b, dict) and b.get("oid"):
            OIDS.append(b["oid"])
        t = b.get("task", {}) if isinstance(b, dict) else {}
        check("add: interval 5 s stored as 5000 ms", ok and str(t.get("interval")) == "5000", b)
        check("add: runAsUser defaulted (noted)", ok and any("runAsUser defaulted" in n for n in b.get("notes", [])), b)
        check("add: first run awaited and ok", ok and b.get("first_run") == "ok", b)
        oid = b.get("oid") if isinstance(b, dict) else None

        ok, b = s.call("scheduler_task_add", {"settings": task(interval_ms="7000", runAsUser=livecfg.IS_USER,
                                                                 doNotOverlap=True, in_s=600)})
        if isinstance(b, dict) and b.get("oid"):
            OIDS.append(b["oid"])
        t = b.get("task", {}) if isinstance(b, dict) else {}
        check("add: interval_ms 7000 -> 7000 ms, doNotOverlap", ok and str(t.get("interval")) == "7000"
              and str(t.get("doNotOverlap")).lower() == "true", b)
        check("add: first run far away -> not awaited", ok and "not yet due" in str(b.get("first_run")), b)
        delay = (int(t.get("nextRun", 0)) / 1000 - time.time()) if t else 0
        check("add: startDate/startTime honoured (first run in ~10 min)", 580 < delay < 620, delay)

        d = time.localtime(time.time() + 1200)
        ok, b = s.call("scheduler_task_add", {"settings": json.dumps({
            "service": SVC, "description": "wm-mcp-server live test (throwaway)", "type": "repeat", "target": "$any",
            "interval": "60", "start-date": time.strftime("%m/%d/%Y", d), "start-time": time.strftime("%H:%M", d)})})
        if isinstance(b, dict) and b.get("oid"):
            OIDS.append(b["oid"])
        t = b.get("task", {}) if isinstance(b, dict) else {}
        delay = (int(t.get("nextRun", 0)) / 1000 - time.time()) if t else 0
        check("add: MM/dd/yyyy + HH:mm accepted (first run in ~20 min)", ok and 1130 < delay < 1220, (delay, b))
        ok, b = s.call("scheduler_task_add", {"settings": task(interval="5", startDate="tomorrow")})
        check("unreadable date refused", not ok and "yyyy/MM/dd" in json.dumps(b), b)

        ok, b = s.call("scheduler_task_add", {"settings": task(interval="2.5")})
        check("fractional interval refused", not ok, b)
        ok, b = s.call("scheduler_task_add", {"settings": task(interval="5", interval_ms="5000")})
        check("interval + interval_ms refused", not ok, b)
        ok, b = s.call("scheduler_task_add", {"settings": task(interval="5", runAsUser="noSuchUserWmMcp", in_s=600)})
        if isinstance(b, dict) and b.get("oid"):
            OIDS.append(b["oid"])
        check("unknown runAsUser refused by IS", not ok, b)

        if oid:
            ok, b = s.call("scheduler_task_update", {"oid": oid, "settings": json.dumps(
                {"service": SVC, "description": "wm-mcp-server live test (throwaway)", "type": "repeat",
                 "target": "$any", "interval": "9", "runAsUser": livecfg.IS_USER,
                 "startDate": soon(600)[0], "startTime": soon(600)[1]})})
            t = b.get("task", {}) if isinstance(b, dict) else {}
            check("update: interval 9 s stored as 9000 ms", ok and str(t.get("interval")) == "9000", b)
    finally:
        for o in OIDS:
            s.call("scheduler_task_cancel", {"oid": o})
        ok, lst = s.call("scheduler_task_list", {})
        left = [o for o in OIDS if o in json.dumps(lst)]
        check("cleanup: tasks cancelled", not left, left)
        s.call("node_delete", {"name": F, "package": PKG})

print(f"{len(FAILS)} failure(s) {FAILS}")
sys.exit(1 if FAILS else 0)
