"""Live test of the ns_dep_* tools on the WmMcpDevTest sandbox (fixture from deps_fixture.py)."""
import sys, json, os, subprocess
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import livecfg  # noqa: E402
from mcpdrv import Server
BIN = livecfg.BIN
FAILS = []
def check(label, cond, detail=None):
    print(("PASS " if cond else "FAIL ") + label + ("" if cond else f"  -> {str(detail)[:600]}"))
    if not cond:
        FAILS.append(label)

subprocess.run([sys.executable, "deps_fixture.py", BIN, "--clean"], capture_output=True)
out = subprocess.run([sys.executable, "deps_fixture.py", BIN], capture_output=True, text=True).stdout
check("fixture created", out.count(" True") >= 6, out)

D = "wmmcpdevtest.deps"
sys.argv = [sys.argv[0]]
from deps_fixture import EXISTING_GV  # noqa: E402 (module guarded below)
with Server(BIN) as s:
    ok, b = s.call("ns_dep_get_dependents", {"node_name": f"{D}:callee"})
    ext = [e["name"] for e in b.get("external_dependents", [])] if ok else b
    check("dependents of callee = caller, not safe to delete", ok and ext == [f"{D}:caller"] and b["safe_to_delete"] is False, b)
    if ok:
        print("   entry:", json.dumps(b["dependents"][f"{D}:callee"][0]))
    ok, b = s.call("ns_dep_get_dependents", {"node_name": f"{D}:caller"})
    check("caller has no dependents -> safe", ok and b["safe_to_delete"] is True and b["dependents"] == {}, b)
    ok, b = s.call("ns_dep_get_dependents", {"node_name": D})
    check("folder: inner dependents ignored, safe", ok and b["kind"] == "folder" and b["nodes_checked"] >= 5
          and b["safe_to_delete"] is True and f"{D}:callee" in b["dependents"], b)
    ok, b = s.call("ns_dep_get_dependents", {"node_name": f"{D}:nope"})
    check("missing node is an error", not ok and "does not exist" in str(b), b)

    ok, b = s.call("ns_dep_get_references", {"node_name": f"{D}:caller"})
    check("caller references callee", ok and [r["name"] for r in b["references"]] == [f"{D}:callee"], b)
    ok, b = s.call("ns_dep_get_references", {"node_name": f"{D}:orderSvc"})
    refs = {r["name"]: r for r in b.get("references", [])} if ok else {}
    check("orderSvc references the order document type with paths",
          ok and refs.get(f"{D}:order", {}).get("type") == "document type" and refs[f"{D}:order"].get("paths"), b)
    ok, b = s.call("ns_dep_get_references", {"node_name": f"{D}:broken"})
    check("broken: unresolved reference flagged", ok and b.get("unresolved") == [f"{D}:missing"], b)

    ok, b = s.call("ns_dep_get_unresolved", {"package_name": "WmMcpDevTest"})
    probs = {(e["in"], e["missing"]): e for e in b.get("unresolved", [])} if ok else {}
    check("package scan: each problem once, in the node holding it", ok and sorted(probs) == sorted(
          [(f"{D}:broken", f"{D}:missing"), (f"{D}:vars", "globalVar_WMMCP_NO_SUCH_GV")])
          and b["clean"] is False and "errors" not in b and b["nodes_checked"] >= 8, b)
    e = probs.get((f"{D}:broken", f"{D}:missing"), {})
    check("missing service: kind node, with paths and the caller reaching it", e.get("kind") == "node"
          and e.get("reached_from") == [f"{D}:callsBroken"] and e.get("paths") and "outside_scope" not in e, e)
    e = probs.get((f"{D}:vars", "globalVar_WMMCP_NO_SUCH_GV"), {})
    check("undefined global variable in a global-only MAPSET is a problem", e.get("kind") == "global_variable"
          and "ISC.0049.9031" in e.get("detail", ""), e)
    check("defined global variable is not a problem", EXISTING_GV is None
          or b.get("global_variables_defined", {}).get(EXISTING_GV) == [f"{D}:vars"], b.get("global_variables_defined"))
    check("pipeline variables (MAPSET substituting both) are not problems", b.get("pipeline_variables") == {
          "someId": [f"{D}:vars"], "order/item/id": [f"{D}:vars"], "WMMCP_NO_SUCH_GV": [f"{D}:varsboth"]},
          b.get("pipeline_variables"))
    ok, b = s.call("ns_dep_get_unresolved", {"package_name": "WmMcpDevTest", "summary": True})
    check("summary: counts per missing name", ok and b.get("unresolved") == {f"{D}:missing": 1,
          "globalVar_WMMCP_NO_SUCH_GV": 1} and b.get("pipeline_variables") == {"WMMCP_NO_SUCH_GV": 1,
          "order/item/id": 1, "someId": 1} and b["unresolved_count"] == 2, b)
    ok, b = s.call("ns_dep_get_unresolved", {"node_name": f"{D}:callsBroken"})
    e = (b.get("unresolved") or [{}])[0] if ok else {}
    check("a problem inside a callee is flagged outside_scope", ok and e.get("in") == f"{D}:broken"
          and e.get("outside_scope") is True and e.get("reached_from") == [f"{D}:callsBroken"], b)
    ok, b = s.call("ns_dep_get_references", {"node_name": f"{D}:vars"})
    refs = {r["name"]: r for r in b.get("references", [])} if ok else {}
    check("references: only the undefined global-only variable stays unresolved", ok
          and b.get("unresolved") == ["globalVar_WMMCP_NO_SUCH_GV"]
          and refs.get("globalVar_order/item/id", {}).get("type", "").startswith("global variable"), b)
    ok, b = s.call("service_invoke", {"service_path": f"{D}:vars",
                                       "inputs": json.dumps({"someId": "1", "order": {"item": {"id": "2"}}})})
    check("run time: the undefined global variable fails the step (ISC.0049.9031)", not ok
          and "ISC.0049.9031" in str(b) and "WMMCP_NO_SUCH_GV" in str(b), b)
    ok, b = s.call("service_invoke", {"service_path": f"{D}:varsboth", "inputs": json.dumps({"WMMCP_NO_SUCH_GV": "p"})})
    check("run time: with pipeline substitution too, the pipeline value is used", ok and b.get("f") == "p", b)
    ok, b = s.call("ns_dep_get_unresolved", {"node_name": f"{D}:caller"})
    check("clean node -> clean (IS NPE understood)", ok and b["clean"] is True and "errors" not in b, b)
    ok, b = s.call("ns_dep_get_unresolved", {"node_name": "wmmcpdevtest.audit"})
    check("clean folder -> clean", ok and b["clean"] is True and b["nodes_checked"] >= 2, b)
    ok, b = s.call("ns_dep_get_unresolved", {"package_name": "NoSuchPkgXyz"})
    check("unknown package is an error", not ok and "NoSuchPkgXyz" in str(b), b)

    ok, b = s.call("ns_dep_search", {"search_string": "DEPS:CALL"})
    check("search is a case-insensitive substring", ok and sorted(r["name"] for r in b["results"])
          == [f"{D}:callee", f"{D}:caller", f"{D}:callsBroken"], b)
    ok, b = s.call("ns_dep_search", {"search_string": "wmmcpdevtest", "node_type": "document_type"})
    names = sorted(r["name"] for r in b.get("results", [])) if ok else b
    check("search by type", ok and names == ["wmmcpdevtest.audit:greetingDoc", f"{D}:order"], names)
    ok, b = s.call("ns_dep_search", {"search_string": "", "package_name": "WmMcpDevTest", "limit": 3})
    check("search by package with limit", ok and b["returned"] == 3 and b["count"] >= 7 and b["truncated"] is True
          and all(r["package"] == "WmMcpDevTest" for r in b["results"]), b)
    ok, b = s.call("ns_dep_search", {"search_string": "x", "node_type": "trigger"})
    check("unknown node_type refused", not ok and "unknown node_type" in str(b), b)

    ok, b = s.call("ns_dep_refactor_preview", {"old_name": f"{D}:callee", "new_name": f"{D}.moved:callee"})
    check("preview: can rename, caller to update, folder to create", ok and b["can_rename"] is True
          and [d["name"] for d in b["dependents_to_update"]] == [f"{D}:caller"] and b["folders_to_create"] == [f"{D}.moved"], b)
    for new, why in [(f"{D}:caller", "already exists"), ("WmMcpDevTest.deps:callee", "top-level folder"),
                     (f"{D}:callee", "give target_package")]:
        ok, b = s.call("ns_dep_refactor_preview", {"old_name": f"{D}:callee", "new_name": new})
        check(f"preview refuses {new} ({why})", ok and b["can_rename"] is False and why in json.dumps(b["problems"]), b)
    ok, b = s.call("ns_dep_refactor_preview", {"old_name": D, "new_name": "wmmcpdevtest.other:x"})
    check("preview refuses a folder", ok and b["can_rename"] is False and "folder" in json.dumps(b["problems"]), b)
    ok, b = s.call("ns_dep_refactor", {"old_name": f"{D}:callee", "new_name": "WmMcpDevTest.deps:callee"})
    ok2, b2 = s.call("node_get", {"name": f"{D}:callee"})
    check("refactor refused before writing (package-name prefix)", not ok and "nothing renamed" in str(b)
          and ok2 and b2.get("node"), (b, b2))

    ok, b = s.call("ns_dep_refactor", {"old_name": f"{D}:callee", "new_name": f"{D}.moved:callee"})
    print("   refactor:", json.dumps(b)[:400])
    check("refactor service: renamed and verified", ok and b["status"] == "renamed"
          and b["verification"].get("references_updated") == 1 and b["folders_created"] == [f"{D}.moved"], b)
    ok, b = s.call("node_get", {"name": f"{D}:caller"})
    check("caller now invokes the new name", ok and b["node"]["flow"]["nodes"][0]["service"] == f"{D}.moved:callee", b)
    ok, b = s.call("service_invoke", {"service_path": f"{D}:caller", "inputs": json.dumps({"who": "moved"})})
    check("caller still runs", ok and b.get("greeting") == "moved", b)

    ok, b = s.call("ns_dep_refactor", {"old_name": f"{D}:order", "new_name": f"{D}:purchaseOrder"})
    check("refactor document type: renamed and verified", ok and b["status"] == "renamed"
          and b["verification"].get("references_updated") == 1, b)
    ok, b = s.call("node_get", {"name": f"{D}:orderSvc"})
    node = b.get("node", {}) if ok else {}
    sig = json.dumps(node.get("svc_sig", {}))
    flow = json.dumps(node.get("flow", {}))
    check("orderSvc signature and map path follow the rename", f"{D}:purchaseOrder" in sig and f"{D}:purchaseOrder" in flow
          and f"{D}:order\"" not in sig, (sig[:300], flow[:300]))
    ok, b = s.call("service_invoke", {"service_path": f"{D}:orderSvc",
                                       "inputs": json.dumps({"order": {"orderId": "1", "customer": "acme"}})})
    check("orderSvc still runs", ok and b.get("who") == "acme", b)

    ok, b = s.call("node_delete", {"name": f"{D}.moved:callee"})
    ok, b = s.call("ns_dep_get_unresolved", {"node_name": f"{D}:caller"})
    check("after deleting the callee, caller has an unresolved reference", ok and b["clean"] is False
          and b["unresolved"][0]["missing"] == f"{D}.moved:callee" and b["unresolved"][0]["in"] == f"{D}:caller", b)

    ok, b = s.call("node_delete", {"name": f"{D}.moved"})
    check("delete an empty folder (package inferred from its parent)", ok and b.get("kind") == "folder"
          and b.get("package") == "WmMcpDevTest", b)
    ok, b = s.call("node_delete", {"name": D})
    check("delete a folder with its nodes", ok and b.get("kind") == "folder", b)
    ok, b = s.call("node_get", {"name": f"{D}:orderSvc"})
    check("its nodes are gone", ok and not b.get("node"), b)
    ok, b = s.call("node_delete", {"name": D})
    check("deleting a missing node is an error", not ok and "does not exist" in str(b), b)

subprocess.run([sys.executable, "deps_fixture.py", BIN, "--clean"], capture_output=True)
print(f"{len(FAILS)} failure(s) {FAILS}")

sys.exit(1 if FAILS else 0)
