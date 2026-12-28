#!/usr/bin/env python3
"""Live test of v2.15 audit / put_node preserve / node_data_file / config vars,
confined to the throwaway package WmMcpDevTest (see livecfg.py for the server settings)."""
import base64
import io
import json
import os
import sys
import urllib.parse
import urllib.request
import zipfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import livecfg  # noqa: E402
from mcpdrv import Server  # noqa: E402

BIN = livecfg.BIN
SCRATCH = __import__("tempfile").gettempdir()
PKG, ROOT, FOLDER = "WmMcpDevTest", "wmmcpdevtest", "wmmcpdevtest.audit"
SVC, SVC2, DOC = FOLDER + ":hello", FOLDER + ":hello2", FOLDER + ":greetingDoc"
AUTH = livecfg.AUTH
failures = []


def check(label, cond, detail=""):
    print(("PASS " if cond else "FAIL ") + label + ("" if cond else f"  -> {detail}"))
    if not cond:
        failures.append(label)


def raw_ndf(name):
    """node.ndf via exportNode, decoded independently of the server code."""
    url = livecfg.IS_URL + "/invoke/wm.server.ns/exportNode?" + urllib.parse.urlencode({"nodename": name})
    req = urllib.request.Request(url, headers={"Authorization": AUTH, "Accept": "application/json"})
    d = json.load(urllib.request.urlopen(req, timeout=30))
    xml = zipfile.ZipFile(io.BytesIO(base64.b64decode(d["zipdata"]))).read("node.ndf").decode()
    return xml


def ndf_value(xml, key):
    import re
    m = re.search(r'<value name="%s">([^<]*)</value>' % re.escape(key), xml)
    return m.group(1) if m else None


def ndf_methods(xml):
    import re
    m = re.search(r'<array name="allowedHTTPMethods"[^>]*>(.*?)</array>', xml, re.S)
    return re.findall(r"<value>([^<]*)</value>", m.group(1)) if m else None


def ndf_audit(xml):
    import re
    m = re.search(r'<record name="auditsettings"[^>]*>(.*?)</record>', xml, re.S)
    pairs = re.findall(r'<value name="([^"]+)">([^<]*)</value>', m.group(1)) if m else []
    return ndf_value(xml, "auditoption"), pairs


def flow_service(name, extra=None):
    d = {
        "node_nsName": name, "node_pkg": PKG, "node_type": "service", "svc_type": "flow",
        "svc_subtype": "default", "svc_sigtype": "java 3.5", "pipeline_option": 1,
        "svc_sig": {
            "sig_in": {"node_type": "record", "field_type": "record", "field_dim": "0", "nillable": "true",
                       "javaclass": "com.wm.util.Values",
                       "rec_fields": [{"node_type": "field", "field_name": "name", "field_type": "string",
                                       "field_dim": "0", "nillable": "true"}]},
            "sig_out": {"node_type": "record", "field_type": "record", "field_dim": "0", "nillable": "true",
                        "javaclass": "com.wm.util.Values",
                        "rec_fields": [{"node_type": "field", "field_name": "greeting", "field_type": "string",
                                        "field_dim": "0", "nillable": "true"}]}},
        "flow": {"type": "ROOT", "version": "3.0", "cleanup": "true", "nodes": [
            {"type": "INVOKE", "service": "pub.string:concat", "validate-in": "$none", "validate-out": "$none",
             "nodes": [
                 {"type": "MAP", "mode": "INPUT", "nodes": [
                     {"type": "MAPSET", "field": "/inString1;1;0", "overwrite": "true", "d_enc": "XMLValues",
                      "mapseti18n": "true", "data": "<Values version=\"2.0\"><value name=\"xml\">Hello, </value></Values>"},
                     {"type": "MAPCOPY", "from": "/name;1;0", "to": "/inString2;1;0"}]},
                 {"type": "MAP", "mode": "OUTPUT", "nodes": [
                     {"type": "MAPCOPY", "from": "/value;1;0", "to": "/greeting;1;0"},
                     {"type": "MAPDELETE", "field": "/value;1;0"}]}]}]},
    }
    d.update(extra or {})
    return d


with Server(BIN) as s:
    names = {t["name"] for t in s.tools()}
    for t in ["service_audit_get", "service_audit_set", "streaming_trigger_create", "streaming_trigger_update",
              "streaming_trigger_delete", "streaming_send_events", "config_variables_get"]:
        check(f"tool {t} advertised", t in names)

    ok, b = s.call("package_create", {"package_name": PKG})
    print("package_create:", ok, str(b)[:200])
    for f in [ROOT, FOLDER]:
        ok, b = s.call("folder_create", {"package": PKG, "folder_path": f})
        check(f"folder {f}", ok or "exist" in str(b).lower(), b)
    for n in [SVC, SVC2, DOC]:
        s.call("node_delete", {"name": n})

    # 1. new service with non-default properties
    props = {"stateless": "no", "retry_max": "2", "retry_interval": "1000", "allowedHTTPMethods": ["GET", "POST"]}
    ok, b = s.call("put_node", {"node_data": json.dumps(flow_service(SVC, props))})
    check("put_node create hello", ok and b.get("status") == "created", b)
    applied = (b.get("runtime_properties") or {}).get("applied", []) if isinstance(b, dict) else []
    print("   runtime_properties:", b.get("runtime_properties") if isinstance(b, dict) else b)
    check("runtime properties applied on create", sorted(applied) == sorted(props), applied)
    ok, b = s.call("service_invoke", {"service_path": SVC, "inputs": json.dumps({"name": "World"})})
    check("invoke hello", ok and b.get("greeting") == "Hello, World", b)
    x = raw_ndf(SVC)
    print("   stored after create:", ndf_value(x, "stateless"), ndf_value(x, "retry_max"), ndf_methods(x), ndf_audit(x))
    base_methods = ndf_methods(x)
    check("create stored stateless=no", ndf_value(x, "stateless") == "no", ndf_value(x, "stateless"))
    check("create stored retry 2 / 1000", (ndf_value(x, "retry_max"), ndf_value(x, "retry_interval")) == ("2", "1000"),
          (ndf_value(x, "retry_max"), ndf_value(x, "retry_interval")))
    check("create stored methods GET,POST", sorted(base_methods or []) == ["GET", "POST"], base_methods)

    # 2. audit get / set
    ok, b = s.call("service_audit_get", {"services": [SVC]})
    check("audit_get before", ok and b["services"][0]["enable"] == "never" and b["service_logger"]["level"] == "perSvc", b)
    ok, b = s.call("service_audit_set", {"services": [SVC], "dry_run": True})
    check("audit_set dry_run", ok and b["services"][0]["status"] == "would_update", b)
    x = raw_ndf(SVC)
    check("dry_run wrote nothing", ndf_audit(x)[0] == "0", ndf_audit(x))
    ok, b = s.call("service_audit_set", {"services": [SVC]})
    r = b["services"][0] if isinstance(b, dict) and b.get("services") else b
    print("   audit_set report:", json.dumps(r)[:900])
    check("audit_set updated", ok and r.get("status") == "updated", r)
    check("audit_set no drift", "drift" not in r, r.get("drift"))
    check("audit_set flow verified", (r.get("flow_verification") or {}).get("status") == "ok", r.get("flow_verification"))
    x = raw_ndf(SVC)
    opt, pairs = ndf_audit(x)
    check("stored auditoption 1", opt == "1", opt)
    check("stored auditsettings all on, cursor order",
          pairs == [("document_data", "0"), ("startExecution", "true"), ("stopExecution", "true"), ("onError", "true")], pairs)
    check("stateless kept (no)", ndf_value(x, "stateless") == "no", ndf_value(x, "stateless"))
    check("retry_max kept (2)", ndf_value(x, "retry_max") == "2", ndf_value(x, "retry_max"))
    check("allowedHTTPMethods kept", ndf_methods(x) == base_methods, (ndf_methods(x), base_methods))
    ok, b = s.call("service_invoke", {"service_path": SVC, "inputs": json.dumps({"name": "again"})})
    check("invoke after audit_set", ok and b.get("greeting") == "Hello, again", b)
    ok, b = s.call("service_audit_get", {"services": [SVC]})
    check("audit_get e2e_traced", ok and b["services"][0]["e2e_traced"] is True and b["e2e_traced"] == 1, b)

    # 3. redeploy without properties: preserved
    ok, b = s.call("put_node", {"node_data": json.dumps(flow_service(SVC))})
    check("redeploy ok", ok, b)
    kept = b.get("preserved_properties", []) if isinstance(b, dict) else []
    print("   preserved_properties:", kept)
    check("redeploy preserved auditoption+auditsettings", "auditoption" in kept and "auditsettings" in kept, kept)
    x = raw_ndf(SVC)
    check("audit survives redeploy", ndf_audit(x)[0] == "1", ndf_audit(x))
    check("stateless survives redeploy", ndf_value(x, "stateless") == "no", ndf_value(x, "stateless"))
    check("methods survive redeploy", ndf_methods(x) == base_methods, ndf_methods(x))

    # 4. preserve_properties=false shows the raw IS behaviour
    ok, b = s.call("put_node", {"node_data": json.dumps(flow_service(SVC)), "preserve_properties": False})
    check("redeploy preserve=false ok", ok and "preserved_properties" not in b, b)
    x = raw_ndf(SVC)
    print("   raw IS reset ->", ndf_audit(x), "stateless", ndf_value(x, "stateless"), "retry", ndf_value(x, "retry_max"),
          "methods", ndf_methods(x))
    check("raw putNode resets auditoption to 0 (documented IS behaviour)", ndf_audit(x)[0] == "0", ndf_audit(x))
    check("raw putNode ignores stateless (documented IS behaviour)", ndf_value(x, "stateless") == "no", ndf_value(x, "stateless"))

    # 4b. changing a runtime property on an existing service
    ok, b = s.call("put_node", {"node_data": json.dumps(flow_service(SVC, {"stateless": "yes", "allowedHTTPMethods": ["GET"]}))})
    x = raw_ndf(SVC)
    check("update applies stateless=yes + methods", ok and ndf_value(x, "stateless") == "yes" and ndf_methods(x) == ["GET"],
          (b, ndf_value(x, "stateless"), ndf_methods(x)))
    ok, b = s.call("node_get", {"name": SVC})
    sp = (b.get("stored_properties") or {}) if isinstance(b, dict) else {}
    print("   node_get stored_properties:", json.dumps(sp)[:300])
    check("node_get reads the runtime properties back", ok and sp.get("stateless") == "yes"
          and sp.get("allowedHTTPMethods") == ["GET"] and sp.get("retry_max") == "2", sp)
    check("node_get audit agrees with the raw node.ndf", (sp.get("audit") or {}).get("auditoption") == ndf_audit(x)[0],
          (sp.get("audit"), ndf_audit(x)))
    check("update keeps retry", ndf_value(x, "retry_max") == "2", ndf_value(x, "retry_max"))
    ok, b = s.call("put_node", {"node_data": json.dumps(flow_service(SVC, {"stateless": "yes"}))})
    check("unchanged runtime property -> no serviceInfoSet", ok and "runtime_properties" not in b, b)
    ok, b = s.call("put_node", {"node_data": json.dumps(flow_service(SVC, {"retry_max": "two"}))})
    check("unreadable runtime property refused before writing", not ok and "nothing written" in str(b), b)
    partial = {k: v for k, v in flow_service(SVC, {"stateless": "no"}).items() if k != "flow"}
    ok, b = s.call("put_node", {"node_data": json.dumps(partial)})
    print("   partial refusal:", str(b)[:300])
    check("partial flow service refused (logic would be erased)", not ok and "ERASE" in str(b) and "1 top-level" in str(b), b)
    ok, b = s.call("node_get", {"name": SVC})
    steps = (((b.get("node") or {}).get("flow") or {}).get("nodes") or []) if isinstance(b, dict) else []
    check("logic intact after refused partial node", ok and len(steps) == 1 and steps[0].get("type") == "INVOKE",
          str(b)[:300])
    ok, b = s.call("service_invoke", {"service_path": SVC, "inputs": json.dumps({"name": "x"})})
    check("allowedHTTPMethods=[GET] is enforced (POST refused)", not ok and "9113" in str(b), b)

    # 5. folder mode, then idempotence
    ok, b = s.call("service_audit_set", {"package": PKG, "folder": FOLDER})
    check("audit_set folder mode updated", ok and b["summary"].get("updated") == 1, b.get("summary") if isinstance(b, dict) else b)
    ok, b = s.call("service_audit_set", {"package": PKG, "folder": FOLDER})
    check("audit_set idempotent", ok and b["summary"].get("unchanged") == 1, b.get("summary") if isinstance(b, dict) else b)
    ok, b = s.call("service_audit_set", {"services": [SVC], "enable": "top_level", "log_on": "error_success",
                                         "include_pipeline": "on_error"})
    x = raw_ndf(SVC)
    check("top_level -> auditoption 2", ok and ndf_audit(x)[0] == "2", ndf_audit(x))
    ok, b = s.call("service_audit_get", {"services": [SVC]})
    check("top_level is not e2e_traced", ok and b["services"][0]["e2e_traced"] is False and b["services"][0]["log_on"] == "error_success", b)
    ok, b = s.call("service_audit_set", {"services": [SVC], "enable": "sometimes"})
    check("bad enable refused", not ok, b)
    ok, b = s.call("service_audit_get", {})
    check("no selection refused", not ok, b)

    # 6. node_data_file with an array (doc type first, then a service)
    doc = {"node_nsName": DOC, "node_pkg": PKG, "node_type": "record", "field_type": "record", "field_dim": "0",
           "nillable": "true", "rec_fields": [{"node_type": "field", "field_name": "text", "field_type": "string",
                                               "field_dim": "0", "nillable": "true"}]}
    path = os.path.join(SCRATCH, "nodes_batch.json")
    with open(path, "w") as fh:
        json.dump([doc, flow_service(SVC2)], fh)
    ok, b = s.call("put_node", {"node_data_file": path})
    check("node_data_file array", ok and b.get("count") == 2, b)
    ok, b = s.call("service_invoke", {"service_path": SVC2, "inputs": json.dumps({"name": "file"})})
    check("invoke hello2", ok and b.get("greeting") == "Hello, file", b)
    ok, b = s.call("put_node", {"node_data_file": path + ".missing"})
    check("missing file is an error", not ok, b)
    ok, b = s.call("put_node", {})
    check("no node_data at all is an error", not ok, b)

    # 7. config variables
    ok, b = s.call("config_variables_get", {"filter": "streamingAlias"})
    check("config template filtered", ok and isinstance(b, str) and "streamingAlias" in b, str(b)[:300])
    print("   ", str(b)[:400].replace("\n", "\n    "))
    ok, b = s.call("config_variables_get", {"kind": "applied", "filter": "password"})
    check("applied template has no clear password", ok and "il_demo" not in str(b), str(b)[:300])
    ok, b = s.call("config_variables_get", {"kind": "variables"})
    if ok and not b.get("variables"):
        print("SKIP variables masked: this server has no configuration variable")
    else:
        check("variables masked", ok and b.get("masked", 0) >= 2 and "il_demo" not in json.dumps(b), b)
    print("    variables:", json.dumps(b)[:400])

    # 8. node_get accepts node_name
    ok, b = s.call("node_get", {"node_name": SVC2})
    check("node_get node_name alias", ok and isinstance(b, dict) and b.get("node") is not None, str(b)[:200])

print("\n%d failure(s)" % len(failures), failures)
sys.exit(1 if failures else 0)
