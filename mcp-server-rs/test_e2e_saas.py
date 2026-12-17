#!/usr/bin/env python3
"""End-to-end suite for the saas_* tools (IBM webMethods Hybrid Integration).

Runs target/release/wm-mcp-server over stdio against a live tenant with its API
key only (and, with --write, a live Integration Server).

Default: read-only checks (status, projects, flows, runtimes, Git accounts,
runtime configuration, management tools, guard rails). Nothing is created.

--write: exercises the management tools on throwaway objects of the test
project (variable, reference data, vault item, alert rule, blank workflow,
temporary project), then the IS -> SaaS migration: a flow built from FSL on the
IS (package McpSaasE2E) is migrated as a Develop-Anywhere flow and read back as
FSL. Such flows cannot be deleted through the API key, so each run leaves one
behind in the project (named e2e_<timestamp>); the IS package is removed.

Environment: WM_SAAS_URL, WM_SAAS_API_KEY or WM_SAAS_API_KEY_FILE (default
~/.wm-mcp/saas.env when it exists; the file may also carry WM_SAAS_URL=...),
WM_E2E_SAAS_PROJECT (test project, must exist and belong to you),
WM_E2E_SAAS_USER (email of a tenant user, recipient of the throwaway alert
rule), WM_IS_URL / WM_IS_USER / WM_IS_PASSWORD.

Usage: python3 test_e2e_saas.py [--write]
"""
import itertools, json, os, subprocess, sys, time

BIN = os.environ.get("WM_MCP_BIN", os.path.join(os.path.dirname(os.path.abspath(__file__)), "target/release/wm-mcp-server"))
WRITE = "--write" in sys.argv
PROJECT = os.environ.get("WM_E2E_SAAS_PROJECT", "MCP_TEST")
ENV = dict(os.environ, WM_SAAS_TIMEOUT=os.environ.get("WM_SAAS_TIMEOUT", "180"))
# Conventional credential files (see README): used when the variables are not set.
_key_file = os.path.expanduser("~/.wm-mcp/saas.env")
if not ENV.get("WM_SAAS_API_KEY_FILE") and not ENV.get("WM_SAAS_API_KEY") and os.path.exists(_key_file):
    ENV["WM_SAAS_API_KEY_FILE"] = _key_file


class Mcp:
    def __init__(self):
        self.p = subprocess.Popen([BIN], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=open(os.devnull, "w"), env=ENV, text=True, bufsize=1)
        self.ids = itertools.count(1)
        self.req("initialize", {"protocolVersion": "2024-11-05", "capabilities": {},
                                "clientInfo": {"name": "e2e-saas", "version": "0.1"}})
        self.p.stdin.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized", "params": {}}) + "\n")
        self.p.stdin.flush()

    def req(self, method, params):
        i = next(self.ids)
        self.p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": i, "method": method, "params": params}) + "\n")
        self.p.stdin.flush()
        while True:
            line = self.p.stdout.readline()
            if not line:
                raise RuntimeError("server closed stdout")
            try:
                msg = json.loads(line)
            except json.JSONDecodeError:
                continue
            if msg.get("id") == i:
                if "error" in msg:
                    raise RuntimeError(json.dumps(msg["error"]))
                return msg["result"]

    def call(self, tool, args=None):
        """(is_error, parsed JSON or text)"""
        r = self.req("tools/call", {"name": tool, "arguments": args or {}})
        out = "\n".join(c.get("text", "") for c in r.get("content", []) if c.get("type") == "text")
        try:
            val = json.loads(out)
        except json.JSONDecodeError:
            val = out
        return bool(r.get("isError")), val


PASS = FAIL = 0


def check(name, cond, detail=""):
    global PASS, FAIL
    if cond:
        PASS += 1
        print(f"  ok   {name}")
    else:
        FAIL += 1
        print(f"  FAIL {name} {str(detail)[:400]}")


def ok(m, tool, args=None):
    err, v = m.call(tool, args)
    if err:
        raise RuntimeError(f"{tool}: {v}")
    return v


m = Mcp()
print("== discovery")
tools = [t["name"] for t in m.req("tools/list", {})["tools"]]
saas_tools = [t for t in tools if t.startswith("saas_")]
if not saas_tools:
    print("  FAIL no saas_* tool: the server has no SaaS tenant configured.\n"
          "       Set WM_SAAS_URL and WM_SAAS_API_KEY_FILE (or WM_SAAS_API_KEY), or put\n"
          "       WM_SAAS_API_KEY=... and WM_SAAS_URL=... lines in ~/.wm-mcp/saas.env (mode 600),\n"
          "       which this script uses by default; see README 'Optional: a webMethods SaaS tenant'.")
    sys.exit(2)
check("saas_* tools listed", len(saas_tools) >= 115, len(saas_tools))
resources = [r["uri"] for r in m.req("resources/list", {})["resources"]]
check("wm://docs/saas-reference exposed", "wm://docs/saas-reference" in resources)

print("== read-only")
st = ok(m, "saas_status")
check("saas_status connected", st.get("status") == "connected", st)
projects = ok(m, "saas_project_list")
names = [p["name"] for p in projects.get("projects", [])]
check("saas_project_list returns projects", len(names) > 0, projects)
check(f"test project {PROJECT} exists", PROJECT in names)
proj = ok(m, "saas_project_get", {"project": PROJECT})
check("saas_project_get has a uid", str(proj.get("uid", "")).startswith("fl"), proj)
flows = ok(m, "saas_flow_list", {"project": PROJECT})
check("saas_flow_list answers kinds", all(f["kind"] in ("flow_service", "deploy_anywhere", "other") for f in flows["flows"]), flows)
runtimes = ok(m, "saas_runtime_list")
check("saas_runtime_list lists the Cloud Designtime", any(r.get("actualName") == "CloudDesigntime" for r in runtimes), runtimes)
git = ok(m, "saas_git_account_list")
check("saas_git_account_list is a list", isinstance(git, list), git)
gv = ok(m, "saas_runtime_config_list", {"runtime": "default", "asset_type": "globalvariable"})
check("saas_runtime_config_list globalvariable is a list", isinstance(gv, list), gv)
raw = ok(m, "saas_api_call", {"method": "GET", "path": "/apis/v1/rest/projects"})
check("saas_api_call GET projects", "output" in raw, raw)
err, v = m.call("saas_api_call", {"method": "GET", "path": "https://evil.example/x"})
check("saas_api_call refuses absolute URLs", err, v)
err, v = m.call("saas_project_get", {"project": "no_such_project_e2e_42"})
check("unknown project is a readable error", err and "error" in v, v)

print("== v2.14 management tools (read-only)")
wfs = ok(m, "saas_workflow_list", {"project": PROJECT})
check("saas_workflow_list is a list", isinstance(wfs, list), wfs)
wh = ok(m, "saas_webhook_list", {"project": PROJECT})
check("saas_webhook_list has objects/count", "objects" in wh and "count" in wh, wh)
tr = ok(m, "saas_trigger_list", {"project": PROJECT})
check("saas_trigger_list answers an empty list without error", "objects" in tr, tr)
acc = ok(m, "saas_account_list", {"project": PROJECT})
check("saas_account_list has accounts/configs", "accounts" in acc and "configs" in acc, acc)
check("saas_package_list is a list", isinstance(ok(m, "saas_package_list", {"project": PROJECT}), list))
check("saas_schedule_list is a list", isinstance(ok(m, "saas_schedule_list", {"project": PROJECT}), list))
check("saas_certificate_list is a list", isinstance(ok(m, "saas_certificate_list", {"project": PROJECT}), list))
prov = ok(m, "saas_certificate_list", {"project": PROJECT, "providers": True})
check("certificate providers listed", "keyProviderList" in prov, prov)
rules = ok(m, "saas_alert_rule_list", {"rule_type": "workflow"})
check("saas_alert_rule_list is a list", isinstance(rules, list), rules)
cfg = ok(m, "saas_project_config_export", {"project": PROJECT})
check("saas_project_config_export has configurations", "configurations" in cfg and "globals" in cfg, cfg)
lis = ok(m, "saas_listener_list", {"project": PROJECT})
check("saas_listener_list flattens listeners", isinstance(lis.get("listeners"), list), lis)
stores = ok(m, "saas_runtime_store_list")
check("saas_runtime_store_list is a list", isinstance(stores, list), stores)
end = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
start = time.strftime("%Y-%m-%dT00:00:00Z", time.gmtime(time.time() - 7 * 86400))
summ = ok(m, "saas_monitor_summary", {"start_date": start, "end_date": end, "limit": 1})
check("saas_monitor_summary has summary/graph", "summary" in summ and "graph" in summ, summ)
check("vault list is a list", isinstance(ok(m, "saas_vault_list"), list))
err, v = m.call("saas_alert_rule_list", {"rule_type": "api"})
check("alert rule type is validated", err, v)
err, v = m.call("saas_flow_delete", {"project": PROJECT, "flow": "no_such_flow_e2e_42"})
check("deleting an unknown flow is a readable error", err and "error" in v, v)
check("saas_rest_api_list is a list", isinstance(ok(m, "saas_rest_api_list", {"project": PROJECT}), list))
check("saas_project_deployment_list is a list", isinstance(ok(m, "saas_project_deployment_list", {"project": PROJECT}), list))
me = ok(m, "saas_user_me")
check("saas_user_me knows the key's user", "@" in str(me.get("email", "")), me)
err, v = m.call("saas_client_application_list")
check("pre-wired public routes explain a missing backend", (not err) or "SAAS_API_GAP.md" in str(v), v)

print("== FSL and signatures (read-only)")
flows = ok(m, "saas_flow_list", {"project": PROJECT})
flow_items = flows.get("flows", flows) if isinstance(flows, dict) else flows
da = next((f["name"] for f in flow_items if isinstance(f, dict) and f.get("kind") == "deploy_anywhere"), None)
fs = next((f["name"] for f in flow_items if isinstance(f, dict) and f.get("kind") == "flow_service"), None)
FSL_SAMPLE = None
if da:
    got = ok(m, "saas_flow_fsl_get", {"project": PROJECT, "flow": da})
    FSL_SAMPLE = got.get("fsl")
    check("saas_flow_fsl_get reads a deploy-anywhere flow back", isinstance(FSL_SAMPLE, str) and "service " in FSL_SAMPLE, got)
    sig = ok(m, "saas_flow_signature", {"project": PROJECT, "flow": da})
    check("saas_flow_signature (deploy-anywhere)", "sig_in" in json.dumps(sig.get("signature")), sig)
if fs:
    sig = ok(m, "saas_flow_signature", {"project": PROJECT, "flow": fs})
    check("saas_flow_signature (classic flow service)", sig.get("kind") == "flow_service" and "sig_in" in json.dumps(sig), sig)
if FSL_SAMPLE:
    v = ok(m, "saas_fsl_validate", {"fsl": FSL_SAMPLE})
    check("saas_fsl_validate accepts the tenant's own FSL", v.get("status") == "SUCCESS", v)
    v = ok(m, "saas_fsl_validate", {"fsl": FSL_SAMPLE.replace("output {", "output {{", 1)})
    check("saas_fsl_validate locates an error (line, column)", v.get("status") == "FAILED"
          and all("line" in e and "column" in e for e in v.get("errors", [])) and v.get("errors"), v)

if WRITE:
    print("== v2.14 management tools (write, on the test project)")
    stamp = str(int(time.time()))
    var = "mcp_e2e_var_" + stamp
    ok(m, "saas_project_variable_set", {"project": PROJECT, "key": var, "value": "v1"})
    one = ok(m, "saas_project_variable_list", {"project": PROJECT, "name": var})
    check("project variable created and read back", one.get("value") == "v1", one)
    ok(m, "saas_project_variable_set", {"project": PROJECT, "key": var, "value": "v2", "update": True})
    one = ok(m, "saas_project_variable_list", {"project": PROJECT, "name": var})
    check("project variable updated", one.get("value") == "v2", one)
    ok(m, "saas_project_variable_delete", {"project": PROJECT, "name": var})
    csv_path = f"/tmp/wm-mcp-e2e-{stamp}.csv"
    with open(csv_path, "w") as f:
        f.write("code,label\nFR,France\nDE,Germany\n")
    ref = "mcp_e2e_ref_" + stamp
    ok(m, "saas_refdata_set", {"project": PROJECT, "name": ref, "file": csv_path, "description": "e2e"})
    got = ok(m, "saas_refdata_list", {"project": PROJECT, "name": ref})
    check("reference data uploaded and parsed", got.get("columnNames") == ["code", "label"] and len(got.get("dataRecords", [])) == 2, got)
    ok(m, "saas_refdata_delete", {"project": PROJECT, "name": ref})
    os.remove(csv_path)
    vault = "mcp_e2e_vault_" + stamp
    ok(m, "saas_vault_set", {"key": vault, "value": "v1"})
    ok(m, "saas_vault_set", {"key": vault, "value": "v2", "update": True})
    item = ok(m, "saas_vault_list", {"name": vault})
    check("vault item created and updated", item.get("value") == "v2", item)
    ok(m, "saas_vault_delete", {"name": vault})
    recipient = os.environ.get("WM_E2E_SAAS_USER")  # the tenant refuses a rule without a recipient
    if recipient:
        rule = "mcp_e2e_rule_" + stamp
        rule_json = json.dumps({"name": rule, "description": "e2e", "users": [recipient], "events": {"failed": True, "success": False},
                                "integrations": [{"name": "greetFS", "type": "FlowService", "project": PROJECT}]})
        ok(m, "saas_alert_rule_set", {"rule_type": "flow", "rule": rule_json})
        r = ok(m, "saas_alert_rule_list", {"rule_type": "flow", "name": rule})
        check("alert rule created (inactive by default)", r.get("name") == rule and r.get("enabled") is False, r)
        ok(m, "saas_alert_rule_set_enabled", {"rule_type": "flow", "name": rule, "enabled": True})
        r = ok(m, "saas_alert_rule_list", {"rule_type": "flow", "name": rule})
        check("alert rule activated", r.get("enabled") is True, r)
        ok(m, "saas_alert_rule_delete", {"rule_type": "flow", "name": rule})
    else:
        print("  skip alert rule lifecycle: set WM_E2E_SAAS_USER (email of a tenant user) to run it")
    wf = ok(m, "saas_workflow_create", {"project": PROJECT, "name": "mcp_e2e_wf_" + stamp, "description": "e2e"})
    uid = wf.get("uid", "")
    check("blank workflow created", uid.startswith("fl"), wf)
    st = ok(m, "saas_workflow_set_enabled", {"project": PROJECT, "workflow": uid, "enabled": False})
    check("workflow deactivated", st.get("active") is False, st)
    rs = ok(m, "saas_workflow_retry_settings", {"project": PROJECT, "workflow": uid, "enable": True, "retry_interval": 2, "max_attempts": 2})
    check("workflow retry settings updated", "message" in rs, rs)
    ok(m, "saas_workflow_delete", {"project": PROJECT, "workflow": uid})
    tmp_project = os.environ.get("WM_E2E_SAAS_TMP_PREFIX", PROJECT + "_E2E_") + stamp
    created = ok(m, "saas_project_create", {"name": tmp_project, "description": "e2e", "visibility": "private"})
    check("project created private", created.get("visibility") == "private", created)
    deleted = ok(m, "saas_project_delete", {"project": tmp_project, "force": True})
    check("project deleted with force", "message" in deleted, deleted)

    print("== deploy-anywhere flow from FSL (write, on the test project)")
    if FSL_SAMPLE:
        name = "fsl_e2e_" + stamp
        try:
            v = ok(m, "saas_flow_create_from_fsl", {"project": PROJECT, "flow_name": name, "fsl": FSL_SAMPLE,
                                                    "commit_message": "wm-mcp-server e2e (throwaway)"})
            check("saas_flow_create_from_fsl creates and lists it", v.get("verification", {}).get("status") == "ok", v)
            check("... and reads it back as FSL", v.get("fsl_readback", {}).get("status") == "ok"
                  and name in str(v.get("fsl_readback", {}).get("fsl")), v.get("fsl_readback"))
            err, bad = m.call("saas_flow_create_from_fsl", {"project": PROJECT, "flow_name": name + "x",
                                                             "fsl": FSL_SAMPLE.replace("output {", "output {{", 1)})
            check("invalid FSL refused before anything is created", err and "validation" in json.dumps(bad), bad)
        finally:
            err, d = m.call("saas_flow_delete", {"project": PROJECT, "flow": name})
            check("saas_flow_delete deletes the deploy-anywhere flow", not err and d.get("status") == "deleted", d)
    else:
        print("  skip: no deploy-anywhere flow in the project to take FSL from")

    print("== IS -> SaaS migration (deploy-anywhere flow, API key)")
    try:
        is_err, is_v = m.call("package_list")  # is_status answers a text even when the IS is down
    except RuntimeError as e:  # transport error = IS unreachable
        is_err, is_v = True, str(e)
    if is_err or not isinstance(is_v, (list, dict)):
        print(f"  skip migration: the Integration Server is unreachable ({str(is_v)[:120]})")
        print(f"\n{PASS} passed, {FAIL} failed (migration skipped)")
        sys.exit(1 if FAIL else 0)
    fsl = """interface mcpsaase2e.flows

service greet (
    input {
        String name;
    }
    output {
        String greeting;
        String nameLength;
    }
)
{
    IF (%name% == $null || %name% == "") {
        MAP {
            mapTarget {
                String greeting;
                String nameLength;
            }
            set greeting = "Hello, stranger!";
            set nameLength = "0";
        }
    }
    ELSE {
        INVOKE pub.string:concat {
            input {
                mapSource {
                    String name;
                }
                mapTarget {
                    String inString1;
                    String inString2;
                }
                set inString1 = "Hello, ";
                copy name -> inString2;
            }
            output {
                mapSource {
                    String `value`;
                }
                mapTarget {
                    String greeting;
                }
                copy `value` -> greeting;
            }
        }
        INVOKE pub.string:length {
            input {
                mapSource {
                    String name;
                }
                mapTarget {
                    String inString;
                }
                copy name -> inString;
            }
            output {
                mapSource {
                    String `value`;
                }
                mapTarget {
                    String nameLength;
                }
                copy `value` -> nameLength;
            }
        }
    }
}
"""
    ok(m, "package_create", {"package_name": "McpSaasE2E"})
    ok(m, "folder_create", {"package": "McpSaasE2E", "folder_path": "mcpsaase2e"})
    ok(m, "folder_create", {"package": "McpSaasE2E", "folder_path": "mcpsaase2e.flows"})
    dep = ok(m, "fsl_deploy", {"fsl_string": fsl, "package_name": "McpSaasE2E", "ifc_name": "mcpsaase2e.flows", "flow_name": "greet"})
    check("FSL flow deployed on the IS", dep.get("status") == "SUCCESS", dep.get("message"))
    flow = f"e2e_{int(time.time())}"
    try:
        err, v = m.call("saas_flow_migrate_from_is", {"service": "mcpsaase2e.flows:greet", "project": PROJECT,
                                                     "kind": "flow_service", "flow_name": flow})
        check("flow_service kind is refused (no API-key route)", err and "API-key" in str(v), v)
        mig = ok(m, "saas_flow_migrate_from_is", {"service": "mcpsaase2e.flows:greet", "project": PROJECT,
                                                  "kind": "deploy_anywhere", "flow_name": flow})
        check("migration listed as deploy_anywhere", mig["verification"].get("status") == "ok", mig)
        check("IF chain converted", any(f.startswith("IF chain") for f in mig["fixes"]), mig["fixes"])
        check("%$null% repaired", any("$null" in f for f in mig["fixes"]), mig["fixes"])
        fslv = ok(m, "saas_flow_fsl_get", {"project": PROJECT, "flow": flow})
        check("FSL read-back names the service", f"service {flow}" in str(fslv.get("fsl", "")), fslv)
        run = ok(m, "saas_flow_execute", {"project": PROJECT, "flow": flow, "input": json.dumps({"name": "Alice"})})
        check("deploy-anywhere flow executed with the API key", run.get("greeting") == "Hello, Alice" and run.get("nameLength") == "5", run)
        cmp_ = ok(m, "saas_flow_compare_with_is", {"service": "mcpsaase2e.flows:greet", "project": PROJECT, "flow": flow,
                                                   "inputs": json.dumps([{"name": "Alice"}, {"name": ""}, {}])})
        check("IS and SaaS identical on 3 inputs (deploy-anywhere)", cmp_["summary"]["identical"] == 3, cmp_["summary"])
        err, v = m.call("saas_flow_delete", {"project": PROJECT, "flow": flow})
        check("deploy-anywhere delete is refused with the gap explanation", err and "405" in str(v), v)
        print(f"  note: {flow} stays in {PROJECT} (no API-key route deletes a Develop-Anywhere flow)")
    finally:
        m.call("package_delete", {"package_name": "McpSaasE2E"})

print(f"\n{PASS} passed, {FAIL} failed")
sys.exit(1 if FAIL else 0)
