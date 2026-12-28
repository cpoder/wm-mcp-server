#!/usr/bin/env python3
"""Live test of service creation and of the users / groups / ACL / JWT / SAML / OAuth / remote server
tools, on servers that allow the wm.server.* administration services over HTTP and on the recent ones
that restrict them ([ISS.0084.9018]). Every effect is read back straight from the server, because many
of those services answer HTTP 200 when they changed nothing.

Creates only entries named zzmcp* and the throwaway package WmMcpDevTest, and deletes them. The account
locking settings are changed for a moment and put back. See livecfg.py for the server settings."""
import json
import os
import sys
import urllib.error
import urllib.parse
import urllib.request

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import livecfg  # noqa: E402
from mcpdrv import Server  # noqa: E402

PKG, F = "WmMcpDevTest", "wmmcpdevtest.sec"
U, G, ACL = "zzmcpuser", "zzmcpgroup", "zzmcpacl"
ISSUER = "https://zzmcp.example.test/realms/a"
SECRET = "Zz-mcp-essai-1"
FAILS = []


def check(label, cond, detail=None):
    print(("PASS " if cond else "FAIL ") + label + ("" if cond else f"  -> {str(detail)[:600]}"))
    if not cond:
        FAILS.append(label)


def http(method, path, body=None):
    """(status, body) of a raw call to the server, never through the MCP server."""
    req = urllib.request.Request(livecfg.IS_URL + path, method=method,
                                 data=None if body is None else json.dumps(body).encode(),
                                 headers={"Authorization": livecfg.AUTH, "Accept": "application/json",
                                          "Content-Type": "application/json"})
    try:
        with urllib.request.urlopen(req, timeout=30) as r:
            text, status = r.read().decode(), r.status
    except urllib.error.HTTPError as e:
        text, status = e.read().decode(), e.code
    try:
        return status, json.loads(text)
    except ValueError:
        return status, text


def user(name):
    """The account, or {} when it does not exist."""
    st, b = http("GET", "/admin/user/" + urllib.parse.quote(name, safe=""))
    return b if st == 200 else {}


def members(group):
    st, b = http("GET", "/admin/group/" + urllib.parse.quote(group, safe=""))
    return sorted(b.get("users") or []) if st == 200 else None


def acl(name):
    for a in livecfg.is_call("wm.server.access/aclList").get("aclgroups") or []:
        if a.get("name") == name:
            return a
    return None


def has(b, *words):
    t = json.dumps(b)
    return all(w in t for w in words)


def by_name(items, key, value):
    return next((i for i in items or [] if isinstance(i, dict) and i.get(key) == value), None)


RESTRICTED = http("GET", "/invoke/wm.server.access/userList")[0] == 401
HINT = "restrictedServices.allow"
print("server restricts the administration services over HTTP:", RESTRICTED)


def wipe():
    for path in (f"/admin/user/{U}", f"/admin/group/{G}", f"/admin/acl/{ACL}", "/admin/saml/zzmcpidp",
                 "/admin/jwt/issuer/" + urllib.parse.quote(ISSUER, safe=""), "/admin/remoteserver/zzmcprem",
                 "/admin/saml/" + urllib.parse.quote(ISSUER, safe="")):
        http("DELETE", path)


wipe()
with Server(livecfg.BIN) as s:
    # ── Creating services ───────────────────────────────────────────
    s.call("package_create", {"package_name": PKG})
    s.call("folder_create", {"package": PKG, "folder_path": "wmmcpdevtest"})
    s.call("folder_create", {"package": PKG, "folder_path": F})
    text = {"node_type": "field", "field_type": "string", "field_dim": "0", "nillable": "true"}
    rec = {"node_type": "record", "field_type": "record", "field_dim": "0", "nillable": "true"}
    node = {"node_nsName": F + ":echo", "node_pkg": PKG, "node_type": "service", "svc_type": "flow",
            "svc_subtype": "default", "svc_sigtype": "java 3.5",
            "svc_sig": {"sig_in": {**rec, "rec_fields": [{**text, "field_name": "a"}]},
                        "sig_out": {**rec, "rec_fields": [{**text, "field_name": "b"}]}},
            "flow": {"type": "ROOT", "version": "3.0", "cleanup": "true", "nodes": [
                {"type": "MAP", "mode": "STANDALONE",
                 "nodes": [{"type": "MAPCOPY", "from": "/a;1;0", "to": "/b;1;0"}]}]}}
    ok, b = s.call("put_node", {"node_data": json.dumps(node)})
    check("put_node creates a flow service", ok, b)
    st, r = http("POST", f"/invoke/{F}/echo", {"a": "bonjour"})
    check("the new flow runs", st == 200 and r.get("b") == "bonjour", (st, r))
    ok, b = s.call("flow_service_create", {"package": PKG, "service_path": F + ":shell"})
    check("flow_service_create", ok, b)
    ok, b = s.call("flow_service_create", {"package": PKG, "service_path": F + ".missing.deep:shell"})
    check("flow_service_create creates the missing folders", ok, b)
    st, r = http("POST", f"/invoke/{F}.missing.deep/shell", {})
    check("... and the service answers", st == 200, (st, r))
    ok, b = s.call("flow_service_create", {"package": PKG, "service_path": F + ":echo"})
    st, r = http("POST", f"/invoke/{F}/echo", {"a": "encore"})
    check("flow_service_create on an existing flow keeps its logic", st == 200 and r.get("b") == "encore", (b, st, r))
    ok, b = s.call("java_service_create", {"package": PKG, "service": F + ":jecho", "outputs": [{"name": "b"}], "body":
                   'IDataCursor c = pipeline.getCursor(); IDataUtil.put(c, "b", "java"); c.destroy();'})
    st, r = http("POST", f"/invoke/{F}/jecho", {})
    check("java_service_create creates and runs", ok and st == 200 and r.get("b") == "java", (b, st, r))

    # ── Users and groups ────────────────────────────────────────────
    ok, b = s.call("user_list", {})
    adm = by_name(b.get("users") if isinstance(b, dict) else None, "name", livecfg.IS_USER)
    check("user_list: name + membership", ok and adm and "Administrators" in (adm.get("membership") or []), b)
    ok, b = s.call("user_add", {"username": U, "password": SECRET})
    check("user_add", ok and user(U).get("username") == U, b)
    check("user_add does not repeat the password", not has(b, SECRET), b)
    ok, b = s.call("user_add", {"username": U, "password": SECRET})
    check("user_add on an existing user is an error", not ok and has(b, "exist"), b)
    ok, b = s.call("user_set_disabled", {"username": U, "disabled": True})
    check("user_set_disabled really disables", ok and user(U).get("enabled") is False, (b, user(U)))
    ok, b = s.call("user_disabled_list", {})
    check("user_disabled_list shows it", ok and U in (b.get("disabled") or []), b)
    ok, b = s.call("user_set_disabled", {"username": U, "disabled": False})
    check("user_set_disabled enables again", ok and user(U).get("enabled") is True, (b, user(U)))
    ok, b = s.call("user_set_disabled", {"username": "zzmcpnobody", "disabled": True})
    check("user_set_disabled on an unknown user is an error", not ok, b)

    ok, b = s.call("group_add", {"groupname": G})
    check("group_add", ok and members(G) == [], (b, members(G)))
    ok, b = s.call("group_change", {"groupname": G, "membership": json.dumps([U])})
    check("group_change really sets the members", ok and members(G) == [U], (b, members(G)))
    ok, b = s.call("group_list", {})
    g = by_name(b.get("groups") if isinstance(b, dict) else None, "name", G)
    check("group_list: name + membership", ok and g and g.get("membership") == [U], g or b)
    ok, b = s.call("group_change", {"groupname": G, "membership": json.dumps(["zzmcpnobody"])})
    check("group_change with an unknown user is an error", not ok and members(G) == [U], (b, members(G)))
    ok, b = s.call("group_change", {"groupname": G, "membership": "[]"})
    check("group_change empties the group", ok and members(G) == [], (b, members(G)))
    ok, b = s.call("group_change", {"groupname": G, "membership": "null"})
    check("group_change without a list is an error", not ok, b)
    before = members("Developers")
    if before is not None:  # predefined: the server refuses to replace it, only to change it
        ok, b = s.call("group_change", {"groupname": "Developers", "membership": json.dumps(before + [U])})
        check("group_change on a predefined group", ok and members("Developers") == sorted(before + [U]), (b, members("Developers")))
        if before:
            s.call("group_change", {"groupname": "Developers", "membership": json.dumps(before)})
            check("... and put back", members("Developers") == before, members("Developers"))
    ok, b = s.call("group_change", {"groupname": "zzmcpnogroup", "membership": json.dumps([U])})
    check("group_change on an unknown group is an error", not ok, b)

    # ── ACLs ────────────────────────────────────────────────────────
    ok, b = s.call("acl_add", {"settings": json.dumps({"aclName": ACL, "allowList": [G], "denyList": ["Anonymous"]})})
    a = acl(ACL)
    check("acl_add sets allow and deny", ok and a and G in json.dumps(a.get("allow")) and "Anonymous" in json.dumps(a.get("deny")), (b, a))
    ok, b = s.call("acl_assign", {"node_name": F + ":echo", "acl_name": ACL})
    check("acl_assign with the new ACL", ok and has(b, "assigned"), b)
    s.call("acl_assign", {"node_name": F + ":echo", "acl_name": "Default"})
    ok, b = s.call("acl_delete", {"acl_name": ACL})
    check("acl_delete", ok and acl(ACL) is None, (b, acl(ACL)))
    ok, b = s.call("acl_delete", {"acl_name": ACL})
    check("acl_delete on an unknown ACL is an error", not ok, b)

    ok, b = s.call("group_delete", {"groupname": G})
    check("group_delete", ok and members(G) is None, (b, members(G)))
    ok, b = s.call("group_delete", {"groupname": G})
    check("group_delete on an unknown group is an error", not ok, b)

    # ── Account locking ─────────────────────────────────────────────
    ok, before = s.call("account_locking_get", {})
    check("account_locking_get", ok and "isEnabled" in before and "maximumLoginAttempts" in before, before)
    ok, b = s.call("account_locking_update", {"settings": json.dumps({
        "isEnabled": "true", "maximumLoginAttempts": "7", "timeInterval": "5", "timeIntervalUnit": "Minutes",
        "blockDuration": "1", "blockDurationUnit": "Minutes", "appliesToUsers": "allUsersExceptPredefinedUsers"})})
    ok2, now = s.call("account_locking_get", {})
    check("account_locking_update read back", ok and ok2 and now.get("isEnabled") is True
          and now.get("maximumLoginAttempts") == 7 and now.get("blockDurationUnit") == "Minutes", (b, now))
    if isinstance(before, dict) and before.get("isEnabled") is True:
        s.call("account_locking_update", {"settings": json.dumps({k: str(v) for k, v in before.items() if v is not None})})
    else:
        s.call("account_locking_reset", {})
    ok, now = s.call("account_locking_get", {})
    check("account locking settings put back", now == before, (before, now))
    ok, b = s.call("account_locked_list", {})
    check("account_locked_list: " + ("says how to allow it" if RESTRICTED else "answers"),
          (not ok and has(b, HINT)) if RESTRICTED else (ok and "lockedAccounts" in b), b)
    ok, b = s.call("account_unlock", {"username": U})
    check("account_unlock reaches the server with the right name", not has(b, "cannot be null"), b)

    ok, b = s.call("user_delete", {"username": U})
    check("user_delete", ok and user(U) == {}, (b, user(U)))
    ok, b = s.call("user_delete", {"username": U})
    check("user_delete on an unknown user is an error", not ok, b)

    # ── JWT ─────────────────────────────────────────────────────────
    ok, b = s.call("jwt_issuer_add", {"settings": json.dumps({
        "alias": "zzmcpjwt", "issuer": ISSUER, "jwksUrl": "https://zzmcp.example.test/jwks", "description": "live test"})})
    check("jwt_issuer_add", ok, b)
    ok, b = s.call("jwt_issuer_list", {})
    i = by_name(b.get("trustedIssuers") if isinstance(b, dict) else None, "issuer", ISSUER)
    check("jwt_issuer_list", ok and i and i.get("alias") == "zzmcpjwt" and i.get("jwksUrl", "").endswith("/jwks"), b)
    ok, b = s.call("jwt_issuer_get", {"issuer_name": ISSUER})
    check("jwt_issuer_get", ok and has(b, "zzmcpjwt"), b)
    ok, b = s.call("jwt_issuer_delete", {"issuer_name": ISSUER})
    check("jwt_issuer_delete", ok and not has(http("GET", "/admin/jwt/issuer/")[1], ISSUER), b)
    ok, b = s.call("jwt_issuer_delete", {"issuer_name": ISSUER})
    check("jwt_issuer_delete on an unknown issuer is an error", not ok, b)

    # ── SAML ────────────────────────────────────────────────────────
    store = "DEFAULT_IS_TRUSTSTORE"
    st, r = http("GET", "/admin/truststore/" + store)
    certs = (r.get("certficateAliases") or r.get("certificateAliases") or []) if isinstance(r, dict) else []
    if certs:
        ok, b = s.call("saml_issuer_add", {"settings": json.dumps({
            "issuer": "zzmcpidp", "truststoreAlias": store, "certificateAlias": certs[0]})})
        check("saml_issuer_add", ok and has(http("GET", "/admin/saml")[1], "zzmcpidp"), b)
        ok, b = s.call("saml_issuer_list", {})
        check("saml_issuer_list", ok and has(b, "zzmcpidp"), b)
        ok, b = s.call("saml_issuer_add", {"settings": json.dumps({
            "issuer": "zzmcpidp2", "truststoreAlias": "zzmcpnostore", "certificateAlias": "x"})})
        check("saml_issuer_add with an unknown truststore is an error", not ok, b)
        http("DELETE", "/admin/saml/zzmcpidp2")
        ok, b = s.call("saml_issuer_delete", {"issuer": "zzmcpidp"})
        check("saml_issuer_delete", ok and not has(http("GET", "/admin/saml")[1], "zzmcpidp"), b)
        ok, b = s.call("saml_issuer_delete", {"issuer": "zzmcpidp"})
        check("saml_issuer_delete on an unknown issuer is an error", not ok, b)
        # An entity ID is usually a URL: the Administrator API refuses it, only the older service takes it.
        ok, b = s.call("saml_issuer_add", {"settings": json.dumps({
            "issuer": ISSUER, "truststoreAlias": store, "certificateAlias": certs[0], "clockSkew": 5})})
        if RESTRICTED:
            check("saml_issuer_add with a URL says why and how to allow it", not ok and has(b, "ISS.0030.9996", HINT), b)
        else:
            ok2, b2 = s.call("saml_issuer_list", {})
            check("saml_issuer_add with a URL", ok and has(b2, ISSUER) and b2["issuers"][ISSUER].get("ClockSkew") == 5, (b, b2))
            ok, b = s.call("saml_issuer_delete", {"issuer": ISSUER})
            check("... and deleted", ok and not has(http("GET", "/admin/saml")[1], "zzmcp"), b)
    else:
        print("SKIP SAML: no certificate in " + store)

    # ── OAuth ───────────────────────────────────────────────────────
    ok, b = s.call("oauth_client_register", {"settings": json.dumps({
        "name": "zzmcpclient", "version": "1.0", "type": "confidential", "authorization_code_allowed": "true",
        "redirect_uris": ["https://zzmcp.example.test/cb"], "scopes": []})})
    cid = b.get("client_id") if isinstance(b, dict) else None
    check("oauth_client_register with an empty list", ok and cid, b)
    secret = b.get("client_secret") if isinstance(b, dict) else None
    ok, b = s.call("oauth_client_list", {})
    c = by_name(b.get("clients") if isinstance(b, dict) else None, "client_id", cid)
    check("oauth_client_list", ok and c and c.get("name") == "zzmcpclient", b)
    check("oauth_client_list does not show the secrets", not (secret and has(b, secret)), "secret in the answer")
    ok, b = s.call("oauth_client_delete", {"client_id": cid or "?"})
    ok2, b2 = s.call("oauth_client_list", {})
    check("oauth_client_delete", ok and ok2 and not has(b2, "zzmcpclient"), (b, b2))
    ok, b = s.call("oauth_client_delete", {"client_id": "zzmcpabsent"})
    check("oauth_client_delete on an unknown client is an error", not ok, b)

    # ── Remote servers, LDAP ────────────────────────────────────────
    ok, b = s.call("remote_server_add", {"settings": json.dumps({
        "alias": "zzmcprem", "host": "localhost", "port": "5555", "user": "zzmcp", "pass": SECRET, "ssl": "no"})})
    check("remote_server_add", ok, b)
    check("remote_server_add does not repeat the password", not has(b, SECRET), b)
    ok, b = s.call("remote_server_list", {})
    r = (b.get("servers") or {}).get("zzmcprem") if isinstance(b, dict) else None
    check("remote_server_list", ok and r and r.get("host") == "localhost" and r.get("port") == 5555
          and r.get("ssl") == "no", b)
    ok, b = s.call("remote_server_delete", {"alias": "zzmcprem"})
    ok2, b2 = s.call("remote_server_list", {})
    check("remote_server_delete", ok and ok2 and not has(b2, "zzmcprem"), (b, b2))
    ok, b = s.call("ldap_settings_get", {})
    check("ldap_settings_get", ok, b)

    # ── What has no other route ─────────────────────────────────────
    sid = livecfg.is_call("wm.server.query/getSessionList")["sessions"][0]["ssnid"]
    ok, b = s.call("server_session_kill", {"session_id": sid})
    check("server_session_kill: " + ("says how to allow it" if RESTRICTED else "answers"),
          (not ok and has(b, HINT, "add wm.server.admin:killSession to")) if RESTRICTED else ok, b)
    ok, b = s.call("outbound_password_store", {"handle": "zzmcp", "password": SECRET})
    check("outbound_password_store explains what to do instead", not ok and has(b, "createSecureString"), b)
    check("... without repeating the password", not has(b, SECRET), b)
    if RESTRICTED:
        ok, b = s.call("service_invoke", {"service_path": "wm.server.access:userList"})
        check("service_invoke of a restricted service says how to allow it", not ok and has(b, HINT), b)

    s.call("node_delete", {"name": F, "package": PKG})
wipe()
print(f"{len(FAILS)} failure(s) {FAILS}")
sys.exit(1 if FAILS else 0)
