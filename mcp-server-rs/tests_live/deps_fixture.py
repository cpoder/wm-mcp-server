"""Dependency fixture in the WmMcpDevTest sandbox: caller -> audit:hello, broken -> deps:missing,
order doc type used by orderSvc's signature + mapping (refactor target)."""
import sys, json, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import livecfg  # noqa: E402
from mcpdrv import Server
BIN = livecfg.BIN
PKG = "WmMcpDevTest"
SIG_STR = lambda name: {"node_type": "field", "field_name": name, "field_type": "string", "field_dim": "0", "nillable": "true"}
def rec(fields):
    return {"node_type": "record", "field_type": "record", "field_dim": "0", "nillable": "true",
            "javaclass": "com.wm.util.Values", "rec_fields": fields}
def svc(name, sig_in, sig_out, nodes):
    return {"node_nsName": name, "node_pkg": PKG, "node_type": "service", "svc_type": "flow", "svc_subtype": "default",
            "svc_sigtype": "java 3.5", "pipeline_option": 1, "svc_sig": {"sig_in": rec(sig_in), "sig_out": rec(sig_out)},
            "flow": {"type": "ROOT", "version": "3.0", "cleanup": "true", "nodes": nodes}}
callee = svc("wmmcpdevtest.deps:callee", [SIG_STR("name")], [SIG_STR("greeting")], [
    {"type": "MAP", "mode": "STANDALONE", "nodes": [{"type": "MAPCOPY", "from": "/name;1;0", "to": "/greeting;1;0"}]}])
caller = svc("wmmcpdevtest.deps:caller", [SIG_STR("who")], [SIG_STR("greeting")], [
    {"type": "INVOKE", "service": "wmmcpdevtest.deps:callee", "validate-in": "$none", "validate-out": "$none", "nodes": [
        {"type": "MAP", "mode": "INPUT", "nodes": [{"type": "MAPCOPY", "from": "/who;1;0", "to": "/name;1;0"}]},
        {"type": "MAP", "mode": "OUTPUT", "nodes": []}]}])
broken = svc("wmmcpdevtest.deps:broken", [], [], [
    {"type": "INVOKE", "service": "wmmcpdevtest.deps:missing", "validate-in": "$none", "validate-out": "$none", "nodes": []}])
order_doc = {"node_nsName": "wmmcpdevtest.deps:order", "node_pkg": PKG, "node_type": "record", "field_type": "record",
             "field_dim": "0", "nillable": "true", "javaclass": "com.wm.util.Values",
             "rec_fields": [SIG_STR("orderId"), SIG_STR("customer")]}
order_ref = {"node_type": "field", "field_name": "order", "field_type": "recref", "field_dim": "0", "nillable": "true",
             "rec_ref": "wmmcpdevtest.deps:order"}
order_svc = svc("wmmcpdevtest.deps:orderSvc", [order_ref], [SIG_STR("who")], [
    {"type": "MAP", "mode": "STANDALONE", "nodes": [
        {"type": "MAPCOPY", "from": "/order;4;0;wmmcpdevtest.deps:order/customer;1;0", "to": "/who;1;0"}]}])
calls_broken = svc("wmmcpdevtest.deps:callsBroken", [], [], [
    {"type": "INVOKE", "service": "wmmcpdevtest.deps:broken", "validate-in": "$none", "validate-out": "$none", "nodes": []}])
# %name% substitutions. An existing global variable is only READ: never create one on a shared server.
def existing_global_var():
    gv = livecfg.is_call("wm.server.globalvariables/listGlobalVariables").get("globalVariables") or []
    keys = sorted(g["key"] for g in gv if g.get("isSecure") != "true")
    return keys[0] if keys else None
EXISTING_GV = existing_global_var()
def mapset(field, text, pipeline, glob):
    return {"type": "MAPSET", "field": f"/{field};1;0", "overwrite": "true",
            "variables": "true" if pipeline else "false", "globalVariables": "true" if glob else "false",
            "d_enc": "XMLValues", "mapseti18n": "true",
            "data": f"<Values version=\"2.0\"><value name=\"xml\">{text}</value></Values>"}
vars_steps = [mapset("b", "%WMMCP_NO_SUCH_GV%", False, True), mapset("c", "%someId%/%order/item/id%", True, True)]
if EXISTING_GV:
    vars_steps.insert(0, mapset("a", f"%{EXISTING_GV}%", False, True))
vars_svc = svc("wmmcpdevtest.deps:vars", [], [], [{"type": "MAP", "mode": "STANDALONE", "nodes": vars_steps}])
vars_both = svc("wmmcpdevtest.deps:varsboth", [], [], [
    {"type": "MAP", "mode": "STANDALONE", "nodes": [mapset("f", "%WMMCP_NO_SUCH_GV%", True, True)]}])
if __name__ == "__main__":
    with Server(BIN) as s:
        if "--clean" in sys.argv:
            for n in ["wmmcpdevtest.deps:callsBroken", "wmmcpdevtest.deps:vars", "wmmcpdevtest.deps:varsboth",
                      "wmmcpdevtest.deps:varsrun",
                      "wmmcpdevtest.deps:orderSvc", "wmmcpdevtest.deps:caller", "wmmcpdevtest.deps:broken",
                      "wmmcpdevtest.deps:callee", "wmmcpdevtest.deps:calleeRenamed", "wmmcpdevtest.deps:order",
                      "wmmcpdevtest.deps:purchaseOrder", "wmmcpdevtest.deps.moved:callee", "wmmcpdevtest.deps.moved",
                      "wmmcpdevtest.deps"]:
                print("delete", n, s.call("node_delete", {"name": n})[0])
            sys.exit(0)
        print("folder", s.call("folder_create", {"package": PKG, "folder_path": "wmmcpdevtest.deps"})[0])
        for n in [order_doc, callee, caller, broken, order_svc, calls_broken, vars_svc, vars_both]:
            ok, b = s.call("put_node", {"node_data": json.dumps(n)})
            print("put", n["node_nsName"], ok, "" if ok else str(b)[:300])
