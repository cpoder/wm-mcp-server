#!/usr/bin/env python3
"""Live test of java_service_create / java_service_get and Java creation through put_node,
confined to the folder wmmcpdevtest.javatest of the throwaway package WmMcpDevTest
(see livecfg.py for the server settings). The folder is deleted at the end."""
import json
import os
import sys
import urllib.error

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import livecfg  # noqa: E402
from mcpdrv import Server  # noqa: E402

BIN = livecfg.BIN
PKG, ROOT, F = "WmMcpDevTest", "wmmcpdevtest", "wmmcpdevtest.javatest"
GREET, UUID, RAW, BARE = F + ":greet", F + ":uuid", F + ":fromPutNode", F + ":bareShell"
FAILS = []


def check(label, cond, detail=None):
    print(("PASS " if cond else "FAIL ") + label + ("" if cond else f"  -> {str(detail)[:800]}"))
    if not cond:
        FAILS.append(label)


def invoke(svc, body):
    try:
        return livecfg.is_call(svc.replace(":", "/"), body)
    except Exception as e:  # HTTPError: keep the IS message
        return {"_error": getattr(e, "read", lambda: str(e).encode())()[:400].decode(errors="replace")}


def lock(n):
    return livecfg.is_call("wm.server.ns/getNodeLockStatus", {"node_nsName": n}).get("LOCK_STATUS")


def ndf(n):
    import base64, io, zipfile, re
    d = livecfg.is_call("wm.server.ns/exportNode", {"nodename": n})
    xml = zipfile.ZipFile(io.BytesIO(base64.b64decode(d["zipdata"]))).read("node.ndf").decode()
    m = re.search(r'<value name="svc_subtype">([^<]*)<', xml)
    return m.group(1) if m else None


GREET_BODY = """IDataCursor c = pipeline.getCursor();
String n = IDataUtil.getString(c, "name");
IDataUtil.put(c, "greeting", "Hello, " + (n == null ? "nobody" : n));
c.destroy();"""

def bare_shell(name):
    """A Java service as serviceAdd leaves it, without svc_subtype nor code; makeNode gives the same one
    on the servers that restrict serviceAdd."""
    folder, service = name.split(":")
    try:
        livecfg.is_call("wm.server.services/serviceAdd", {"package": PKG, "interface": folder, "service": service,
                                                          "serviceType": "java"})
    except urllib.error.HTTPError:
        livecfg.is_call("wm.server.ns/makeNode", {"node_type": "service", "svc_type": "java",
                                                  "node_nsName": name, "node_pkg": PKG})


with Server(BIN) as s:
    def clean():
        s.call("node_delete", {"name": F, "package": PKG})
    s.call("package_create", {"package_name": PKG})
    s.call("folder_create", {"package": PKG, "folder_path": ROOT})
    clean()
    ok, b = s.call("folder_create", {"package": PKG, "folder_path": F})
    check("folder", ok, b)
    try:
        # 1. create with body + short-form signature
        ok, b = s.call("java_service_create", {"service": GREET, "package": PKG, "body": GREET_BODY,
                                               "inputs": [{"name": "name"}], "outputs": [{"name": "greeting"}],
                                               "comment": "test greeting"})
        check("create: ok, created, compiled, verified", ok and b.get("status") == "created" and b.get("compiled")
              and b.get("verification", {}).get("status") == "ok", b)
        check("create: invoke works", invoke(GREET, {"name": "World"}).get("greeting") == "Hello, World")
        check("create: svc_subtype stored", ndf(GREET) == "default")
        ok, n = s.call("node_get", {"name": GREET})
        names = json.dumps(n)
        check("create: signature stored", ok and '"name"' in names and '"greeting"' in names, n)
        check("create: locks given back", lock(GREET) == 2 and lock(F) == 2, (lock(GREET), lock(F), b.get("locks")))

        # 2. read back
        ok, g = s.call("java_service_get", {"service": GREET})
        check("get: body + signature", ok and "Hello, " in (g.get("body") or "") and g.get("signature")
              and "warning" not in g, g)

        # 3. sibling with imports + shared code
        ok, b = s.call("java_service_create", {
            "service": UUID, "package": PKG, "imports": ["java.util.UUID"],
            "shared": 'static String prefix() { return "id-"; }',
            "body": 'IDataCursor c = pipeline.getCursor();\nIDataUtil.put(c, "id", prefix() + UUID.randomUUID());\nc.destroy();',
            "outputs": [{"name": "id"}]})
        check("imports/shared: ok", ok and b.get("verification", {}).get("status") == "ok", b)
        check("imports/shared: invoke", str(invoke(UUID, {}).get("id", "")).startswith("id-"))
        check("imports/shared: sibling still runs", invoke(GREET, {"name": "A"}).get("greeting") == "Hello, A")
        ok, g = s.call("java_service_get", {"service": GREET})
        check("get: folder-wide imports and shared visible", ok and "java.util.UUID" in g.get("imports", [])
              and "prefix()" in (g.get("shared") or ""), g)

        # 4. body only: signature and imports kept
        ok, b = s.call("java_service_create", {"service": GREET, "package": PKG,
                                               "body": GREET_BODY.replace("Hello, ", "Hi, ")})
        check("update body: ok, signature untouched", ok and "signature" not in b, b)
        check("update body: new behaviour", invoke(GREET, {"name": "B"}).get("greeting") == "Hi, B")
        ok, n2 = s.call("node_get", {"name": GREET})
        check("update body: signature kept", ok and '"greeting"' in json.dumps(n2))
        check("update body: comment kept", ok and "test greeting" in json.dumps(n2), n2)
        check("update body: imports kept", invoke(UUID, {}).get("id", "").startswith("id-"))

        # 5. compile error: isError + diagnostics + rollback
        ok, b = s.call("java_service_create", {"service": GREET, "package": PKG, "body": "int x = ;"})
        diag = json.dumps(b)
        check("compile error: isError with javac diagnostics", not ok and "error:" in diag
              and "illegal start of expression" in diag and "Annotation processing" not in diag, b)
        check("compile error: rollback reported", not ok and "put back" in str(b.get("rollback", "")), b)
        check("compile error: old class still runs", invoke(GREET, {"name": "C"}).get("greeting") == "Hi, C")
        ok, g = s.call("java_service_get", {"service": GREET})
        check("compile error: stored body is the previous one", ok and "Hi, " in (g.get("body") or ""), g)
        ok, b = s.call("java_service_create", {"service": UUID, "package": PKG})
        check("compile error: folder still compiles afterwards", ok, b)
        check("compile error: locks given back", lock(GREET) == 2 and lock(F) == 2, (lock(GREET), lock(F)))

        # 6. put_node creates a Java service and defaults svc_subtype
        node = {"node_nsName": RAW, "node_pkg": PKG, "node_type": "service", "svc_type": "java",
                "svc_sig": {"sig_in": {"node_type": "record", "field_type": "record", "field_dim": "0",
                                       "javaclass": "com.wm.util.Values", "rec_fields": []},
                            "sig_out": {"node_type": "record", "field_type": "record", "field_dim": "0",
                                        "javaclass": "com.wm.util.Values", "rec_fields": [
                                            {"node_type": "field", "field_name": "v", "field_type": "string",
                                             "field_dim": "0"}]}}}
        ok, b = s.call("put_node", {"node_data": json.dumps(node)})
        check("put_node java: created with note", ok and b.get("status") == "created" and "java_service_create"
              in b.get("note", ""), b)
        check("put_node java: svc_subtype defaulted", ndf(RAW) == "default", ndf(RAW))
        ok, b = s.call("java_service_create", {"service": RAW, "package": PKG,
                                               "body": 'IDataUtil.put(pipeline.getCursor(), "v", "raw");'})
        check("put_node java: code added and compiled", ok, b)
        check("put_node java: invoke", invoke(RAW, {}).get("v") == "raw")

        # 7. siblings that break the folder: explained, then repaired by java_service_create
        #    a) serviceAdd only (no code): [ISS.0026.9106] No method ... when IS reloads the class
        bare_shell(BARE)
        ok, b = s.call("java_service_create", {"service": GREET, "package": PKG, "body": GREET_BODY})
        # (a shell made by makeNode has an empty source: the server then stops on the missing svc_subtype)
        check("no-code sibling: error names it", not ok and BARE in json.dumps(b)
              and ("without code" in json.dumps(b) or "svc_subtype" in json.dumps(b)), b)
        ok, g = s.call("java_service_get", {"service": BARE})
        check("no-code sibling: get warns", ok and "svc_subtype" in str(g.get("warning", "")), g)
        ok, b = s.call("java_service_create", {"service": BARE, "package": PKG})
        check("no-code sibling: rewrite repairs it", ok and "svc_subtype was missing" in str(b.get("signature")), b)
        #    b) serviceAdd + raw putSource (the manual workaround): source without svc_subtype -> NPE "subStr"
        NOSUB = F + ":noSubtype"
        bare_shell(NOSUB)
        # (send the stored class record: a partial one would wipe the folder's imports / shared code)
        stored_class = livecfg.is_call("wm.server.ns/getSource", {"service": UUID})["class"]
        try:
            livecfg.is_call("wm.server.ns/putSource", {"service": NOSUB, "compile": "false",
                            "method": {"name": "noSubtype", "body": "", "encodeutf8": "true"},
                            "class": stored_class})
        except Exception:
            pass  # expected: the NPE, after the fragment is written
        for n in (F, GREET, UUID, RAW, BARE, NOSUB):  # give back what the raw call locked
            if lock(n) == 3:
                livecfg.is_call("wm.server.ns/unLockNode", {"node_nsName": n})
        ok, b = s.call("java_service_create", {"service": GREET, "package": PKG, "body": GREET_BODY})
        check("subtype-less sibling: error names it", not ok and NOSUB in json.dumps(b)
              and "svc_subtype" in json.dumps(b), b)
        ok, b = s.call("java_service_create", {"service": NOSUB, "package": PKG})
        check("subtype-less sibling: rewrite repairs it", ok and "svc_subtype was missing" in str(b.get("signature")), b)
        ok, b = s.call("java_service_create", {"service": GREET, "package": PKG, "body": GREET_BODY})
        check("folder compiles again", ok and invoke(GREET, {"name": "D"}).get("greeting") == "Hello, D", b)
        check("repaired siblings run", "_error" not in invoke(BARE, {}) and "_error" not in invoke(NOSUB, {}))

        # 8. refusals
        ok, b = s.call("java_service_create", {"service": F + ":nope", "package": PKG, "body": "",
                                               "inputs": [{"name": "x", "type": "int"}]})
        ok2, n = s.call("node_get", {"name": F + ":nope"})
        check("bad field type refused, nothing created", not ok and "int" in json.dumps(b)
              and (n.get("node") is None if isinstance(n, dict) else True), (b, n))
        ok, b = s.call("put_node", {"node_data": json.dumps({
            "node_nsName": F + ":aFlow", "node_pkg": PKG, "node_type": "service", "svc_type": "flow",
            "svc_subtype": "default", "svc_sigtype": "java 3.5", "flow": {"type": "ROOT", "nodes": []}})})
        ok, b = s.call("java_service_create", {"service": F + ":aFlow", "package": PKG, "body": ""})
        check("flow service refused", not ok and "not a Java service" in json.dumps(b), b)
        ok, b = s.call("java_service_create", {"service": "noColon", "package": PKG, "body": ""})
        check("malformed name refused", not ok, b)
        check("no lock left in the folder", all(lock(n) == 2 for n in (F, GREET, UUID, RAW, BARE)),
              [(n, lock(n)) for n in (F, GREET, UUID, RAW, BARE)])
    finally:
        clean()
        ok, n = s.call("node_get", {"name": GREET})
        check("cleanup: folder deleted", isinstance(n, dict) and n.get("node") is None, n)

print(f"{len(FAILS)} failure(s) {FAILS}")
sys.exit(1 if FAILS else 0)
