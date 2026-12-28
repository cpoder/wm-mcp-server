use super::restricted::{self, is_restricted};
use serde_json::{Value, json};

/// `addConfiguredServer` and `editConfiguredServer` answer HTTP 200 with the
/// reason of a failure in `message` (`Directory url contain invalid
/// charactors. [ISS.0148.9001] url cannot be null.`) and give back their
/// input, password included.
fn configured(mut v: Value) -> Result<Value, String> {
    let message = v.get("message").and_then(Value::as_str).unwrap_or("");
    if message.contains("[ISS.") {
        return Err(message.to_string());
    }
    if let Some(o) = v.as_object_mut() {
        o.remove("cred");
    }
    Ok(v)
}

fn has_url(settings: &Value) -> Result<(), String> {
    match settings.get("url").and_then(Value::as_str) {
        Some(u) if !u.trim().is_empty() => Ok(()),
        _ => Err(
            "url is required (ldap://host:port or ldaps://host:port). The server reads: url, prin, cred, \
             timeout, poolmin, poolmax, useaf, dnprefix, dnsuffix, uidprop, userrootdn, useremail, group, \
             mattr, gidprop, grouprootdn"
                .to_string(),
        ),
    }
}

/// Position in `ConfiguredServers` of a server given by its URL, its uuid or
/// its position. Without the list, only a position will do.
fn position(settings: &Value, server: &str) -> Option<usize> {
    let Some(servers) = settings.get("ConfiguredServers").and_then(Value::as_array) else {
        return server.parse().ok();
    };
    servers
        .iter()
        .position(|s| s["url"] == server || s["uuid"] == server)
        .or_else(|| server.parse().ok().filter(|i| *i < servers.len()))
}

impl super::ISClient {
    pub async fn ldap_settings_get(&self) -> Result<Value, String> {
        match self.invoke_get("wm.server.ldap:getSettings").await {
            Err(e) if is_restricted(&e) => {
                let settings = self.admin_get("/admin/ldap/").await?;
                // [ISS.0030.0392]: the API lists the directories only when
                // LDAP is the provider in use.
                let (directories, note) = match self.admin_get("/admin/ldap/dir/?expand=true").await
                {
                    Ok(d) => (d, None),
                    Err(e) => (Value::Null, Some(e)),
                };
                let mut out = restricted::ldap_settings(&settings, &directories);
                if let Some(n) = note {
                    out["ConfiguredServers"] = Value::Null;
                    out["note"] = json!(format!("LDAP servers not listed: {n}"));
                }
                Ok(out)
            }
            r => r,
        }
    }

    pub async fn ldap_server_add(&self, settings: &Value) -> Result<Value, String> {
        has_url(settings)?;
        configured(
            self.invoke_post("wm.server.ldap:addConfiguredServer", settings)
                .await?,
        )
    }

    pub async fn ldap_server_edit(&self, settings: &Value) -> Result<Value, String> {
        has_url(settings)?;
        if settings.get("index").is_none_or(Value::is_null) {
            return Err(
                "index is required: position of the server in ConfiguredServers (ldap_settings_get), from 0"
                    .to_string(),
            );
        }
        configured(
            self.invoke_post("wm.server.ldap:editConfiguredServer", settings)
                .await?,
        )
    }

    /// `deleteConfiguredServer` only reads `index`, and answers HTTP 200
    /// without doing anything when it is missing.
    pub async fn ldap_server_delete(&self, server_name: &str) -> Result<Value, String> {
        let settings = self.ldap_settings_get().await?;
        let index = position(&settings, server_name).ok_or_else(|| {
            format!(
                "no LDAP server \"{server_name}\" (give its url or its position in ConfiguredServers, from 0); configured: {}",
                match settings.get("ConfiguredServers").and_then(Value::as_array) {
                    Some(a) => a
                        .iter()
                        .filter_map(|s| s["url"].as_str())
                        .collect::<Vec<_>>()
                        .join(", "),
                    None => settings["note"].as_str().unwrap_or("unknown").to_string(),
                }
            )
        })?;
        let url = settings["ConfiguredServers"][index]["url"].clone();
        self.invoke_post(
            "wm.server.ldap:deleteConfiguredServer",
            &json!({"index": index.to_string()}),
        )
        .await?;
        Ok(json!({"status": "deleted", "index": index, "url": url}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_in_the_message_is_an_error_and_the_password_stays_out() {
        let refused = json!({"cred":"x","message":"Directory url contain invalid charactors. [ISS.0148.9001] url cannot be null."});
        assert!(
            configured(refused)
                .unwrap_err()
                .contains("url cannot be null")
        );
        let ok = configured(
            json!({"url":"ldap://h:389","cred":"x","message":"LDAP Directory successfully configured."}),
        )
        .unwrap();
        assert!(ok.get("cred").is_none());
        assert!(
            has_url(&json!({"host": "h"}))
                .unwrap_err()
                .contains("useaf")
        );
        assert!(has_url(&json!({"url": "ldap://h:389"})).is_ok());
    }

    #[test]
    fn a_server_is_found_by_url_uuid_or_position() {
        let s = json!({"ConfiguredServers":[{"url":"ldap://a:389","uuid":"u-1"},{"url":"ldap://b:389","uuid":"u-2"}]});
        assert_eq!(position(&s, "ldap://b:389"), Some(1));
        assert_eq!(position(&s, "u-1"), Some(0));
        assert_eq!(position(&s, "1"), Some(1));
        assert_eq!(position(&s, "2"), None);
        assert_eq!(position(&s, "zz"), None);
        let unknown = json!({"ConfiguredServers": null});
        assert_eq!(position(&unknown, "0"), Some(0));
        assert_eq!(position(&unknown, "ldap://a:389"), None);
    }
}
