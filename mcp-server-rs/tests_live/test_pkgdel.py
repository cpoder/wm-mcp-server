"""Live test of package_delete / node_delete on folders a package deletion leaves in memory (WmMcpDevTest sandbox)."""
import sys, json, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import livecfg  # noqa: E402
from mcpdrv import Server
BIN = livecfg.BIN
PKG = "WmMcpDevTest"
FAILS = []
def check(label, cond, detail=None):
    print(("PASS " if cond else "FAIL ") + label + ("" if cond else f"  -> {str(detail)[:600]}"))
    if not cond:
        FAILS.append(label)
rec = lambda: {"node_type": "record", "field_type": "record", "field_dim": "0", "nillable": "true",
               "javaclass": "com.wm.util.Values", "rec_fields": []}
svc = {"node_nsName": "wmmcpdevtest.pd:x", "node_pkg": PKG, "node_type": "service", "svc_type": "flow",
       "svc_subtype": "default", "svc_sigtype": "java 3.5", "svc_sig": {"sig_in": rec(), "sig_out": rec()},
       "flow": {"type": "ROOT", "version": "3.0", "cleanup": "true", "nodes": []}}
with Server(BIN) as s:
    # Unknown package: IS answers HTTP 200 with a negative code (or an empty answer, or an NPE).
    for t in ["package_enable", "package_disable", "package_reload", "package_info", "package_settings",
              "package_compile", "package_dependencies", "package_delete"]:
        ok, b = s.call(t, {"package_name": "NoSuchPkgXyz"})
        check(f"{t} on an unknown package is an error", not ok and ("Unknown package" in str(b)
              or "not installed" in str(b)), b)
    ok, b = s.call("package_create", {"package_name": PKG})
    check("sandbox package created (or already there), enabled", ok and b.get("status") in ("created", "exists"), b)
    if b.get("status") == "exists" and b.get("state", {}).get("enabled") != "true":
        s.call("package_enable", {"package_name": PKG})
    ok, b = s.call("package_create", {"package_name": PKG})
    check("creating it again answers exists, untouched", ok and b.get("status") == "exists"
          and b.get("state", {}).get("enabled") == "true", b)
    ok, b = s.call("package_disable", {"package_name": PKG})
    check("disable verified", ok and b.get("status") == "disabled" and b["state"]["enabled"] == "false", b)
    ok, b = s.call("package_reload", {"package_name": PKG})
    check("reload of a disabled package says it stays disabled", ok and b.get("status") == "reloaded"
          and b["state"]["enabled"] == "false" and "package_enable" in b.get("note", ""), b)
    ok, b = s.call("package_enable", {"package_name": PKG})
    check("enable verified", ok and b.get("status") == "enabled" and b["state"]["enabled"] == "true", b)
    ok, b = s.call("package_reload", {"package_name": PKG})
    check("reload of an enabled package", ok and b["state"]["enabled"] == "true" and "note" not in b, b)
    ok, b = s.call("package_info", {"package_name": PKG})
    check("package_info of an installed package", ok and b.get("name", b.get("package")) is not None, b)
    for f in ["wmmcpdevtest", "wmmcpdevtest.pd"]:
        ok, b = s.call("folder_create", {"package": PKG, "folder_path": f})
        check(f"folder {f} created (a lingering folder is reused)", ok and b.get("status") in ("created", "exists"), b)
    ok, b = s.call("put_node", {"node_data": json.dumps(svc)})
    check("service written", ok, b)
    ok, b = s.call("package_delete", {"package_name": PKG})
    print("   package_delete:", json.dumps(b)[:700])
    check("package deleted and verified", ok and b.get("status") == "deleted" and "packages" not in b
          and "deleteable" not in b, b)
    # Older builds keep the package's top-level folder in the namespace, owned by no package; recent ones drop it.
    lingers = isinstance(b, dict) and "lingering_folders" in b
    if lingers:
        check("lingering top-level folder reported with the explanation", b["lingering_folders"] == ["wmmcpdevtest"]
              and "owned by no package" in b.get("note", ""), b)
    ok, b = s.call("package_list", {})
    check("package no longer listed", ok and PKG not in json.dumps(b), "still listed")
    ok, b = s.call("node_get", {"name": "wmmcpdevtest.pd:x"})
    check("its service is gone", ok and not b.get("node"), b)
    ok, b = s.call("node_delete", {"name": "wmmcpdevtest.pd"})
    check("node_delete on that folder explains instead of guessing", not ok
          and ("owned by no package" if lingers else "does not exist") in str(b), b)
    ok, b = s.call("package_delete", {"package_name": "NoSuchPkgXyz"})
    check("unknown package is an error (IS answers HTTP 200, code -3)", not ok and "Unknown package" in str(b), b)
    ok, b = s.call("package_delete", {"package_name": PKG})
    check("deleting it twice is an error", not ok and "Unknown package" in str(b), b)
print(f"{len(FAILS)} failure(s) {FAILS}")

sys.exit(1 if FAILS else 0)
