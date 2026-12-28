//! Services that recent Integration Servers refuse over HTTP.
//!
//! From the 12.1 fixes on, a server can ship a `restrictedServices.cnf`: some
//! sixty administration services (`wm.server.access:userList`,
//! `wm.server.services:serviceAdd`, ...) answer HTTP 401 `[ISS.0084.9018]` to
//! any direct call, administrator or not. Almost all of them have an
//! equivalent: `wm.server.ns:makeNode` for the service shells, the
//! Administrator API (`/admin/...`) for the rest.
//!
//! The rule followed by the callers: the old service first when it works (so
//! nothing changes on the servers that allow it), the other route when it is
//! refused. Where the old service never worked over JSON (typed lists, wrong
//! parameter names), the Administrator API comes first. The functions below
//! turn its answers into the shape the old services give, so that a tool
//! answers the same thing on every server.

use serde_json::{Map, Value, json};

/// `[ISS.0084.9018] Access to the {0} service is restricted. To execute the
/// service, add it to the allowed list.` (HTTP 401)
const RESTRICTED: &str = "ISS.0084.9018";

const HOW_TO_ALLOW: &str = "This server refuses that service over HTTP. An administrator can allow it: \
     add its full name (folder:service) to the comma-separated list `restrictedServices.allow` in \
     application.properties, or remove it from restrictedServices.cnf (Integration Server directory), then \
     restart the server.";

/// What to do about a refusal, in the words of the service called.
pub(crate) fn how_to_allow(service: &str) -> String {
    let service = service.replacen('/', ":", 1);
    HOW_TO_ALLOW.replace("its full name (folder:service)", &service)
}

pub(crate) fn is_restricted(err: &str) -> bool {
    err.contains(RESTRICTED)
}

/// The Administrator API is not there (older server): its own refusals are
/// JSON documents with an `[ISS.0030.xxxx]` message, an unknown URL is not.
pub(crate) fn no_admin_api(err: &str) -> bool {
    err.contains("HTTP 404") && !err.contains("[ISS.")
}

/// A name as one segment of an `/admin/...` path. An empty name would address
/// the whole collection, "." and ".." another path: both are refused.
pub(crate) fn segment(name: &str) -> Result<String, String> {
    match name.trim() {
        "" | "." | ".." => Err(format!("\"{name}\" is not a usable name")),
        n => Ok(urlencoding::encode(n).into_owned()),
    }
}

/// Answer of a service that says `success: false` with HTTP 200.
pub(crate) fn succeeded(v: Value) -> Result<Value, String> {
    let failed = match v.get("success") {
        Some(Value::Bool(b)) => !b,
        Some(Value::String(s)) => s.eq_ignore_ascii_case("false"),
        _ => false,
    };
    if failed {
        let why = v.get("message").and_then(Value::as_str).unwrap_or("");
        return Err(if why.is_empty() {
            "the server answered success: false".to_string()
        } else {
            why.to_string()
        });
    }
    Ok(v)
}

/// The names in a JSON list (or a single name), as text.
pub(crate) fn names(v: &Value) -> Result<Vec<String>, String> {
    match v {
        Value::Null => Ok(Vec::new()),
        Value::String(s) => Ok(vec![s.clone()]),
        Value::Array(a) => a
            .iter()
            .map(|x| {
                x.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| format!("a list of names is expected, not {x}"))
            })
            .collect(),
        other => Err(format!("a list of names is expected, not {other}")),
    }
}

/// Copy the value of the first key present in `settings` under the name the
/// server reads.
pub(crate) fn pick(settings: &Value, keys: &[&str]) -> Option<Value> {
    keys.iter()
        .find_map(|k| settings.get(*k).filter(|v| !v.is_null()))
        .cloned()
}

fn list<'a>(v: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    v.get(key).and_then(Value::as_array).into_iter().flatten()
}

/// Rename the keys of an object; the ones missing in the source are null.
fn renamed(src: &Value, keys: &[(&str, &str)]) -> Map<String, Value> {
    keys.iter()
        .map(|(from, to)| (to.to_string(), src[*from].clone()))
        .collect()
}

/// `GET /admin/user/?expand=true` in the shape of `userList`.
pub(crate) fn users(v: &Value) -> Value {
    let users: Vec<Value> = list(v, "users")
        .map(|u| {
            Value::Object(renamed(
                u,
                &[
                    ("username", "name"),
                    ("groups", "membership"),
                    ("enabled", "enabled"),
                ],
            ))
        })
        .collect();
    json!({ "users": users })
}

/// `GET /admin/group/?expand=true` in the shape of `groupList`.
pub(crate) fn groups(v: &Value) -> Value {
    let groups: Vec<Value> = list(v, "groups")
        .map(|g| {
            Value::Object(renamed(
                g,
                &[("groupName", "name"), ("users", "membership")],
            ))
        })
        .collect();
    json!({ "groups": groups })
}

/// `GET /admin/account/locking` in the shape of `getAccountLockingSettings`.
pub(crate) fn account_locking(v: &Value) -> Value {
    json!({
        "isEnabled": v["lockingEnabled"],
        "maximumLoginAttempts": v["maxLoginAttempts"]["loginCount"],
        "timeInterval": v["maxLoginAttempts"]["timeDuration"]["duration"],
        "timeIntervalUnit": v["maxLoginAttempts"]["timeDuration"]["timeUnit"],
        "blockDuration": v["lockoutDuration"]["duration"],
        "blockDurationUnit": v["lockoutDuration"]["timeUnit"],
        "appliesToUsers": v["policyApplicability"],
    })
}

/// `GET /admin/jwt/issuer/` in the shape of `listIssuers`.
pub(crate) fn jwt_issuers(v: &Value) -> Value {
    json!({ "trustedIssuers": list(v, "issuers").collect::<Vec<_>>() })
}

/// `GET /admin/remoteserver/?expand=true` in the shape of `serverList`.
pub(crate) fn remote_servers(v: &Value) -> Value {
    let servers: Map<String, Value> = list(v, "remoteServers")
        .filter_map(|s| {
            let alias = s.get("alias").and_then(Value::as_str)?;
            let mut o = s.as_object()?.clone();
            o.remove("pass");
            if let Some(ssl) = s.get("ssl").and_then(Value::as_bool) {
                o.insert("ssl".into(), json!(if ssl { "yes" } else { "no" }));
            }
            Some((alias.to_string(), Value::Object(o)))
        })
        .collect();
    json!({ "servers": servers })
}

/// One client of `GET /admin/oauth/client` in the shape of
/// `listClientRegistrations`.
pub(crate) fn oauth_client(c: &Value) -> Value {
    let mut o = renamed(
        c,
        &[
            ("client_id", "client_id"),
            ("name", "name"),
            ("version", "version"),
            ("type", "type"),
            ("tokenLifetime", "token_lifetime"),
            ("tokenRefreshCount", "token_refresh_limit"),
            ("requirePKCE", "require_pkce"),
            ("redirect_uris", "redirect_uris"),
            ("scopes", "scopes"),
            ("description", "notes"),
            ("enabled", "enabled"),
            ("authorizationCodeGrant", "authorization_code_allowed"),
            ("implicitGrant", "implicit_allowed"),
            ("resourceOwnerPasswordGrant", "owner_credentials_allowed"),
            ("clientCredentialsGrant", "client_credentials_allowed"),
        ],
    );
    // The old service gives every scalar as text.
    for v in o.values_mut() {
        if v.is_boolean() || v.is_number() {
            *v = json!(v.to_string());
        }
    }
    Value::Object(o)
}

/// `GET /admin/ldap/` and `/admin/ldap/dir/?expand=true` in the shape of
/// `getSettings`, whose field names are the ones `ldap_server_edit` takes.
pub(crate) fn ldap_settings(settings: &Value, directories: &Value) -> Value {
    let servers: Vec<Value> = list(directories, "directories")
        .map(|d| {
            Value::Object(renamed(
                d,
                &[
                    ("url", "url"),
                    ("principal", "prin"),
                    ("timeout", "timeout"),
                    ("poolMin", "poolmin"),
                    ("poolMax", "poolmax"),
                    ("useAffix", "useaf"),
                    ("dnPrefix", "dnprefix"),
                    ("dnSuffix", "dnsuffix"),
                    ("userID", "uidprop"),
                    ("userRootDN", "userrootdn"),
                    ("userEmail", "useremail"),
                    ("group", "group"),
                    ("memberAttribute", "mattr"),
                    ("groupID", "gidprop"),
                    ("groupRootDN", "grouprootdn"),
                ],
            ))
        })
        .collect();
    json!({
        "provider": settings["provider"],
        "CacheSize": settings["cacheSize"],
        "CacheExpire": settings["cacheExpire"],
        "ConfiguredServers": servers,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every document below is an answer of a 12.1 server, shortened.

    #[test]
    fn a_restricted_service_is_told_from_a_missing_api() {
        let restricted = "HTTP 401 Unauthorized: [ISS.0084.9018] Access to the userList service is restricted. \
                          To execute the service, add it to the allowed list.";
        assert!(is_restricted(restricted));
        assert!(!is_restricted(
            "HTTP 401 Unauthorized: [ISS.0084.9004] Access Denied"
        ));
        assert!(!no_admin_api(restricted));
        assert!(!no_admin_api(
            "HTTP 404 Not Found: [ISS.0030.0442] User zz not found."
        ));
        assert!(no_admin_api(
            "HTTP 404 Not Found: <html><head><title>Error</title></head></html>"
        ));
        assert!(no_admin_api("HTTP 404 Not Found"));
    }

    #[test]
    fn the_refusal_names_the_service_to_allow() {
        for service in ["wm.server.admin:killSession", "wm.server.admin/killSession"] {
            let said = how_to_allow(service);
            assert!(said.contains("add wm.server.admin:killSession to the comma-separated list"));
        }
    }

    #[test]
    fn names_become_one_path_segment() {
        assert_eq!(segment("zz").unwrap(), "zz");
        assert_eq!(
            segment("https://idp.example.test/a").unwrap(),
            "https%3A%2F%2Fidp.example.test%2Fa"
        );
        assert_eq!(segment("a?action=enable").unwrap(), "a%3Faction%3Denable");
        for bad in ["", "  ", ".", ".."] {
            assert!(segment(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn success_false_is_an_error() {
        let e = succeeded(json!({"success": false, "message": "No such user: zz", "users": []}));
        assert_eq!(e.unwrap_err(), "No such user: zz");
        assert!(succeeded(json!({"success": "false"})).is_err());
        assert!(succeeded(json!({"success": true, "message": "x"})).is_ok());
        assert!(succeeded(json!({"message": "no status at all"})).is_ok());
    }

    #[test]
    fn a_list_of_names_is_checked() {
        assert_eq!(names(&json!(["a", "b"])).unwrap(), ["a", "b"]);
        assert_eq!(names(&json!("a")).unwrap(), ["a"]);
        assert!(names(&json!(null)).unwrap().is_empty());
        assert!(names(&json!([1])).is_err());
        assert!(names(&json!({"a": 1})).is_err());
    }

    #[test]
    fn users_and_groups_keep_the_old_shape() {
        let u = users(
            &json!({"users":[{"username":"zz","groups":["Everybody"],"enabled":false,"password":"******","allowDigestAuth":false}]}),
        );
        assert_eq!(
            u,
            json!({"users":[{"name":"zz","membership":["Everybody"],"enabled":false}]})
        );
        let g = groups(&json!({"groups":[{"groupName":"g","users":["zz"]}]}));
        assert_eq!(g, json!({"groups":[{"name":"g","membership":["zz"]}]}));
        assert_eq!(users(&json!({"status": "ok"})), json!({"users": []}));
    }

    #[test]
    fn account_locking_keeps_the_old_shape() {
        let on = json!({"lockingEnabled":true,"maxLoginAttempts":{"loginCount":3,"timeDuration":{"duration":5,"timeUnit":"Minutes"}},"lockoutDuration":{"duration":1,"timeUnit":"Minutes"},"policyApplicability":"allUsers"});
        assert_eq!(
            account_locking(&on),
            json!({"isEnabled":true,"maximumLoginAttempts":3,"timeInterval":5,"timeIntervalUnit":"Minutes","blockDuration":1,"blockDurationUnit":"Minutes","appliesToUsers":"allUsers"})
        );
        let off = json!({"lockingEnabled":false,"maxLoginAttempts":{"loginCount":null,"timeDuration":{"duration":null,"timeUnit":null}},"lockoutDuration":{"duration":null,"timeUnit":null},"policyApplicability":"allUsersExceptPredefinedUsers"});
        assert_eq!(account_locking(&off)["maximumLoginAttempts"], Value::Null);
        assert_eq!(account_locking(&off)["isEnabled"], json!(false));
    }

    #[test]
    fn remote_servers_keep_the_old_shape_and_no_password() {
        let v = remote_servers(
            &json!({"remoteServers":[{"alias":"r","host":"h","port":5555,"user":"u","ssl":false,"acl":null,"keepalive":5,"timeout":1.0,"pass":"******"}]}),
        );
        let r = &v["servers"]["r"];
        assert_eq!(r["ssl"], "no");
        assert_eq!(r["port"], 5555);
        assert!(r.get("pass").is_none());
    }

    #[test]
    fn oauth_clients_keep_the_old_shape_and_no_secret() {
        let c = oauth_client(
            &json!({"authorizationCodeGrant":false,"clientCredentialsGrant":true,"client_id":"482a","client_secret":"*******","description":null,"enabled":false,"implicitGrant":false,"name":"zz","redirect_uris":[],"requirePKCE":"-1","resourceOwnerPasswordGrant":false,"scopes":[],"tokenLifetime":3600,"tokenRefreshCount":0,"type":"confidential","version":2}),
        );
        assert_eq!(c["client_id"], "482a");
        assert_eq!(c["version"], "2");
        assert_eq!(c["token_lifetime"], "3600");
        assert_eq!(c["client_credentials_allowed"], "true");
        assert_eq!(c["redirect_uris"], json!([]));
        assert!(c.get("client_secret").is_none());
    }

    #[test]
    fn ldap_settings_use_the_names_the_edit_service_reads() {
        let v = ldap_settings(
            &json!({"provider":"LDAP","cdsRunning":false,"cacheSize":10,"cacheExpire":60}),
            &json!({"directories":[{"index":1,"priority":1,"url":"ldap://h:389","principal":"cn=a","timeout":5,"useAffix":true,"dnPrefix":"cn=","memberAttribute":"member"}]}),
        );
        assert_eq!(v["CacheSize"], 10);
        let s = &v["ConfiguredServers"][0];
        assert_eq!(s["prin"], "cn=a");
        assert_eq!(s["mattr"], "member");
        assert_eq!(
            ldap_settings(&json!({"provider":"local"}), &Value::Null)["ConfiguredServers"],
            json!([])
        );
    }
}
