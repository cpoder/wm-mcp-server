"""Live test: writes give back the locks they take; node_unlock releases the caller's locks.
Only touches wmmcpdevtest.* (the admin account may be shared: never release other people's locks)."""
import sys, json, os, subprocess
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import livecfg  # noqa: E402
from mcpdrv import Server
BIN = livecfg.BIN
FAILS = []
def check(label, cond, detail=None):
    print(("PASS " if cond else "FAIL ") + label + ("" if cond else f"  -> {str(detail)[:500]}"))
    if not cond:
        FAILS.append(label)
def raw(svc, body):
    return livecfg.is_call(svc, body)
def status(n):
    return raw("wm.server.ns/getNodeLockStatus", {"node_nsName": n}).get("LOCK_STATUS")

subprocess.run([sys.executable, "deps_fixture.py", BIN, "--clean"], capture_output=True)
D = "wmmcpdevtest.locks"
with Server(BIN) as s:
    ok, b = s.call("node_unlock", {"folder": "wmmcpdevtest", "dry_run": True})
    check("dry run lists my sandbox locks only", ok and b["dry_run"] is True
          and all(n.startswith("wmmcpdevtest") for n in b["would_release"]), b)
    print("   would release:", len(b.get("would_release", [])))
    ok, b = s.call("node_unlock", {"folder": "wmmcpdevtest"})
    check("release the sandbox locks", ok and b.get("still_locked_by_you") == [], b)
    check("root folder unlocked", status("wmmcpdevtest") == 2, status("wmmcpdevtest"))

    ok, b = s.call("folder_create", {"package": "WmMcpDevTest", "folder_path": D})
    check("folder_create gives back its lock", ok and b.get("lock") == "released" and status(D) == 2, (b, status(D)))

    svc = {"node_nsName": f"{D}:svc", "node_pkg": "WmMcpDevTest", "node_type": "service", "svc_type": "flow",
           "svc_subtype": "default", "svc_sigtype": "java 3.5",
           "svc_sig": {"sig_in": {"node_type": "record", "field_type": "record", "field_dim": "0", "nillable": "true",
                                  "javaclass": "com.wm.util.Values", "rec_fields": []},
                       "sig_out": {"node_type": "record", "field_type": "record", "field_dim": "0", "nillable": "true",
                                   "javaclass": "com.wm.util.Values", "rec_fields": []}},
           "flow": {"type": "ROOT", "version": "3.0", "cleanup": "true", "nodes": []}}
    ok, b = s.call("put_node", {"node_data": json.dumps(svc)})
    check("put_node (create) gives back its lock", ok and b.get("lock") == "released" and status(f"{D}:svc") == 2,
          (b, status(f"{D}:svc")))
    ok, b = s.call("put_node", {"node_data": json.dumps(svc)})
    check("put_node (update) gives back its lock", ok and b.get("lock") == "released" and status(f"{D}:svc") == 2,
          (b, status(f"{D}:svc")))

    r = raw("wm.server.ns/lockNode", {"node_nsName": f"{D}:svc"})
    check("manual lock taken", status(f"{D}:svc") == 3, r)
    ok, b = s.call("put_node", {"node_data": json.dumps(svc)})
    check("a lock you held before is kept", ok and str(b.get("lock", "")).startswith("kept") and status(f"{D}:svc") == 3,
          (b, status(f"{D}:svc")))
    ok, b = s.call("node_unlock", {"names": [f"{D}:svc", f"{D}"]})
    check("node_unlock by name", ok and b["released"] == [f"{D}:svc"] and b.get("not_locked_by_you", {}).get(D) == "not locked"
          and status(f"{D}:svc") == 2, b)

    ok, b = s.call("ns_dep_refactor", {"old_name": f"{D}:svc", "new_name": f"{D}:svc2"})
    check("ns_dep_refactor leaves the renamed node unlocked", ok and b.get("lock") in (None, "released")
          and "lock_warning" not in b and status(f"{D}:svc2") == 2, (b, status(f"{D}:svc2")))

    ok, b = s.call("node_unlock", {"names": ["wmmcpdevtest.notthere:doesNotMatter"], "dry_run": True})
    check("unknown node reported, nothing released", ok and b["would_release"] == [] and "not_locked_by_you" in b, b)
    ok, b = s.call("node_unlock", {})
    check("no target refused", not ok, b)

    ok, b = s.call("node_delete", {"name": D})
    check("cleanup", ok, b)
print(f"{len(FAILS)} failure(s) {FAILS}")

sys.exit(1 if FAILS else 0)
