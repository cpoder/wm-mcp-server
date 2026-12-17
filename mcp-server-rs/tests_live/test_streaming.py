#!/usr/bin/env python3
"""Live test of the v2.15 streaming trigger lifecycle, confined to the throwaway
package WmMcpDevTest, its own alias and the throwaway topic wmmcp.devtest.events
(nothing else on the broker or the server is touched).
Everything created here is deleted at the end, even after a failure."""
import base64
import json
import os
import subprocess
import sys
import time
import urllib.request

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import livecfg  # noqa: E402
from mcpdrv import Server  # noqa: E402

BIN = livecfg.BIN
PKG, FOLDER = "WmMcpDevTest", "wmmcpdevtest.streaming"
ALIAS, SPEC, TOPIC, LABEL = "WmMcpDevTest_devtest", "devtestEvents", "wmmcp.devtest.events", "devtest"
TRIGGER = FOLDER + ":devtestTrigger"
HANDLER = FOLDER + ":handleEvent"
GENERATED = "wmmcpdevtest.streaming.devtestTrigger_:devtest_target"
MARK = "WMMCP_DEVTEST_HANDLER"
KAFKA = livecfg.KAFKA_TOPICS
if not KAFKA or not livecfg.KAFKA_BOOTSTRAP:
    print("SKIP test_streaming: set WM_TEST_KAFKA_TOPICS and WM_TEST_KAFKA_BOOTSTRAP (see livecfg.py)")
    sys.exit(0)
AUTH = livecfg.AUTH
failures = []


def check(label, cond, detail=""):
    print(("PASS " if cond else "FAIL ") + label + ("" if cond else f"  -> {str(detail)[:1500]}"))
    if not cond:
        failures.append(label)


def report(name):
    req = urllib.request.Request(livecfg.IS_URL + "/invoke/wm.server.streaming/getTriggerReport",
                                 data=json.dumps({"triggerName": name}).encode(), method="POST",
                                 headers={"Authorization": AUTH, "Accept": "application/json",
                                          "Content-Type": "application/json"})
    d = json.load(urllib.request.urlopen(req, timeout=30))
    if isinstance(d.get("triggerData"), dict):
        return d["triggerData"].get("trigger")
    for t in d.get("triggerDataList") or []:
        if t.get("node_nsName") == name:
            return t["trigger"]
    return None


def consumed(name):
    t = report(name) or {}
    cons = t.get("triggerConsumers") or []
    return (sum(c.get("consumerTotalEvents", 0) for c in cons),
            sum(c.get("consumerErrorEvents", 0) for c in cons))


def handler_node():
    concat = {"type": "INVOKE", "service": "pub.string:concat", "validate-in": "$none", "validate-out": "$none",
              "nodes": [
                  {"type": "MAP", "mode": "INPUT", "nodes": [
                      {"type": "MAPSET", "field": "/inString1;1;0", "overwrite": "true", "d_enc": "XMLValues",
                       "mapseti18n": "true",
                       "data": f"<Values version=\"2.0\"><value name=\"xml\">{MARK} value=</value></Values>"},
                      {"type": "MAPCOPY", "from": f"/{LABEL};2;0/value;1;0", "to": "/inString2;1;0"}]},
                  {"type": "MAP", "mode": "OUTPUT", "nodes": [
                      {"type": "MAPCOPY", "from": "/value;1;0", "to": "/message;1;0"}]}]}
    log = {"type": "INVOKE", "service": "pub.flow:debugLog", "validate-in": "$none", "validate-out": "$none",
           "nodes": [{"type": "MAP", "mode": "INPUT", "nodes": []}, {"type": "MAP", "mode": "OUTPUT", "nodes": []}]}
    return {"node_nsName": HANDLER, "node_pkg": PKG, "node_type": "service", "svc_type": "flow",
            "svc_subtype": "default", "svc_sigtype": "java 3.5", "pipeline_option": 1,
            "svc_sig": {"sig_in": {"node_type": "record", "field_type": "record", "field_dim": "0", "nillable": "true",
                                   "javaclass": "com.wm.util.Values", "rec_fields": []},
                        "sig_out": {"node_type": "record", "field_type": "record", "field_dim": "0", "nillable": "true",
                                    "javaclass": "com.wm.util.Values", "rec_fields": []}},
            "flow": {"type": "ROOT", "version": "3.0", "cleanup": "true", "nodes": [concat, log]}}


def cleanup(s, strict):
    """Remove everything this test creates; strict=True checks each step."""
    ok, b = s.call("streaming_trigger_delete", {"trigger_name": TRIGGER})
    print("   delete trigger:", ok, json.dumps(b)[:300])
    if strict:
        check("trigger deleted", ok and isinstance(b, dict) and b.get("status") == "deleted", b)
        check("trigger gone from report", report(TRIGGER) is None)
    left = b.get("generated_services_left", []) if isinstance(b, dict) else []
    for n in left + [GENERATED, HANDLER, "wmmcpdevtest.streaming.devtestTrigger_"]:
        ok2, b2 = s.call("node_delete", {"name": n})
        print("   node_delete", n, ok2, str(b2)[:150])
    ok, b = s.call("streaming_event_source_delete", {"alias_name": ALIAS, "reference_id": SPEC})
    print("   event spec delete:", ok, str(b)[:200])
    if strict:
        check("event spec deleted", ok, b)
    ok, b = s.call("streaming_connection_disable", {"name": ALIAS})
    print("   alias disable:", ok, str(b)[:200])
    ok, b = s.call("streaming_connection_delete", {"name": ALIAS})
    print("   alias delete:", ok, str(b)[:200])
    if strict:
        check("alias deleted", ok, b)


s = Server(BIN)
s.call("package_create", {"package_name": PKG})  # standalone runs: the sandbox may not exist yet
s.call("folder_create", {"package": PKG, "folder_path": FOLDER.split(".")[0]})
print("--- pre-clean")
cleanup(s, False)
subprocess.run(KAFKA + ["--create", "--if-not-exists", "--topic", TOPIC, "--partitions", "1",
                        "--replication-factor", "1"], check=True, capture_output=True)
print("topic", TOPIC, "ready")
try:
    ok, b = s.call("folder_create", {"package": PKG, "folder_path": FOLDER})
    check("folder", ok or "exist" in str(b).lower(), b)
    ok, b = s.call("streaming_connection_create", {
        "base_name": "devtest", "name": ALIAS, "description": "wm-mcp-server dev test (throwaway)",
        "provider_type": "Kafka", "package": PKG, "host": livecfg.KAFKA_BOOTSTRAP, "client_id": "wmmcp-devtest"})
    check("alias created", ok, b)
    ok, b = s.call("streaming_connection_enable", {"name": ALIAS})
    check("alias enabled", ok, b)
    ok, b = s.call("streaming_event_source_create", {
        "create_alias_name": ALIAS, "create_reference_id": SPEC, "topic_name": TOPIC,
        "key_type": "STRING", "value_type": "STRING"})
    check("event spec created", ok, b)
    ok, b = s.call("put_node", {"node_data": json.dumps(handler_node())})
    check("handler deployed", ok, b)
    ok, b = s.call("streaming_trigger_create", {
        "trigger_name": TRIGGER, "package": PKG, "alias_name": ALIAS, "event_spec": "noSuchSpec"})
    check("unknown event spec refused before writing", not ok and "not found" in str(b) and report(TRIGGER) is None, b)

    ok, b = s.call("streaming_trigger_create", {
        "trigger_name": TRIGGER, "package": PKG, "alias_name": ALIAS, "event_spec": SPEC, "label": LABEL,
        "handler_service": HANDLER, "max_consumers": 1})
    print("   create:", json.dumps(b)[:1500])
    check("trigger created", ok and b.get("status") == "created", b)
    check("generated service named", isinstance(b, dict) and b.get("generated_service") == GENERATED, b)
    check("trigger enabled", isinstance(b, dict) and b.get("state") == "ENABLED", b)
    check("no warnings", isinstance(b, dict) and not b.get("warnings"), b.get("warnings") if isinstance(b, dict) else b)
    hv = ((b.get("handler") or {}).get("put_node") or {}).get("verification", {}) if isinstance(b, dict) else {}
    check("generated service wired (verified)", hv.get("status") == "ok", hv)
    def _lock(n):
        return livecfg.is_call("wm.server.ns/getNodeLockStatus", {"node_nsName": n}).get("LOCK_STATUS")
    gen_folder = GENERATED.split(":")[0]
    print("   locks_released:", b.get("locks_released") if isinstance(b, dict) else None,
          "| lock_warnings:", b.get("lock_warnings") if isinstance(b, dict) else None)
    check("generated service and folder left unlocked", _lock(GENERATED) == 2 and _lock(gen_folder) == 2
          and _lock(TRIGGER) == 2, (_lock(GENERATED), _lock(gen_folder), _lock(TRIGGER)))
    t = report(TRIGGER) or {}
    print("   aliasName in report:", t.get("aliasName"), "| clientId:", t.get("clientIdValue"),
          "| uniqueId after create:", t.get("uniqueId"))

    ok, b = s.call("node_get", {"name": GENERATED})
    sig = json.dumps((b.get("node") or {}).get("svc_sig") if isinstance(b, dict) else b)[:700]
    print("   generated sig:", sig)

    ok, b = s.call("streaming_send_events", {"alias_name": "OtherAlias", "event_spec": SPEC, "events": "[\"x\"]"})
    check("send with a foreign alias refused", not ok and "belongs to alias" in str(b), b)
    ok, b = s.call("streaming_send_events", {"alias_name": ALIAS, "event_spec": SPEC,
                                             "events": json.dumps([{"key": "k1", "value": "hello-1"},
                                                                   {"key": "k2", "value": "hello-2"}, "bare-3"])})
    print("   send:", json.dumps(b)[:400])
    check("events sent", ok and isinstance(b, dict) and b.get("count") == 3, b)
    total = errors = 0
    for _ in range(30):
        total, errors = consumed(TRIGGER)
        if total >= 3:
            break
        time.sleep(1)
    check("3 events consumed", total >= 3, (total, errors))
    check("no consumer error", errors == 0, (total, errors))
    ok, b = s.call("server_log", {"num_lines": "400"})
    lines = [ln for ln in (b.get("lines", []) if isinstance(b, dict) else []) if MARK in ln]
    print("   handler log lines:", lines[-3:])
    check("handler invoked with the event value", any("hello-1" in ln for ln in lines), lines[-5:])

    ok, b = s.call("streaming_trigger_update", {"trigger_name": TRIGGER, "max_consumers": 2})
    print("   update:", json.dumps(b)[:500])
    check("update maxConsumers 2", ok and b.get("maxConsumers") == "2", b)
    t = report(TRIGGER) or {}
    uid = t.get("uniqueId")
    print("   uniqueId after update:", uid)
    check("source/target kept after update",
          [x.get("label") for x in t.get("source", [])] == [LABEL]
          and (t.get("target") or {}).get("parameters", {}).get("serviceName") == GENERATED,
          (t.get("source"), t.get("target")))
    ok, b = s.call("streaming_trigger_update", {"trigger_name": TRIGGER, "max_consumers": 1})
    t = report(TRIGGER) or {}
    check("second update keeps uniqueId", ok and t.get("uniqueId") == uid and t.get("maxConsumers") == "1",
          (b, t.get("uniqueId"), uid))
    # the node.ndf written by updateTrigger must load again
    ok, b = s.call("package_reload", {"package_name": PKG})
    check("reload WmMcpDevTest", ok, b)
    t = {}
    for _ in range(20):
        t = report(TRIGGER) or {}
        if t:
            break
        time.sleep(1)
    check("trigger survives reload with its update",
          t.get("maxConsumers") == "1" and t.get("uniqueId") == uid
          and (t.get("target") or {}).get("parameters", {}).get("serviceName") == GENERATED
          and t.get("aliasName") == ALIAS,
          {k: t.get(k) for k in ("maxConsumers", "uniqueId", "target", "aliasName")})
    print("   after reload: state", (t.get("triggerRuntimeData") or {}).get("state"))
    ok, b = s.call("streaming_trigger_update", {"trigger_name": TRIGGER, "resource_monitor_service": HANDLER})
    t = report(TRIGGER) or {}
    check("update resourceMonitorSvc", ok and t.get("resourceMonitorSvc") == HANDLER
          and t.get("uniqueId") == uid, (b, t.get("resourceMonitorSvc")))
    ok, b = s.call("streaming_trigger_update", {"trigger_name": TRIGGER, "resource_monitor_service": ""})
    t = report(TRIGGER) or {}
    check("clear resourceMonitorSvc", ok and not t.get("resourceMonitorSvc"), (b, t.get("resourceMonitorSvc")))
    ok, b = s.call("streaming_trigger_update", {"trigger_name": TRIGGER, "package": PKG, "enabled": False})
    check("update disable", ok and b.get("state") == "DISABLED", b)
    ok, b = s.call("streaming_trigger_update", {"trigger_name": TRIGGER, "package": PKG, "enabled": True})
    check("update enable", ok and b.get("state") == "ENABLED", b)
    ok, b = s.call("streaming_trigger_suspend", {"name": TRIGGER})
    print("   suspend:", b)
    check("suspend verified", ok and isinstance(b, dict) and b.get("status") == "suspended", b)
    ok, b = s.call("streaming_trigger_enable", {"name": TRIGGER})
    check("re-enable after suspend", ok, b)

    ok, b = s.call("streaming_send_events", {"alias_name": ALIAS, "event_spec": SPEC, "events": "[]"})
    check("empty events refused", not ok, b)
    ok, b = s.call("streaming_trigger_create", {"trigger_name": "noColon", "package": PKG, "alias_name": ALIAS,
                                                "event_spec": SPEC})
    check("trigger name without ':' refused", not ok, b)
finally:
    print("--- cleanup")
    cleanup(s, True)
    s.close()
    r = subprocess.run(KAFKA + ["--delete", "--if-exists", "--topic", TOPIC], capture_output=True, text=True)
    print("   topic delete:", r.returncode, (r.stdout + r.stderr).strip()[:200])

print("\n%d failure(s)" % len(failures), failures)
sys.exit(1 if failures else 0)
