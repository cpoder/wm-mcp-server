use reqwest::StatusCode;
use serde_json::{Value, json};

impl super::ISClient {
    // ── Server Management ──────────────────────────────────────────────

    pub async fn is_running(&self) -> bool {
        match self
            .client
            .get(self.url("/invoke/wm.server.packages/packageList"))
            .send()
            .await
        {
            Ok(r) => r.status() == StatusCode::OK,
            Err(_) => false,
        }
    }

    pub async fn get_server_status(&self) -> Result<Value, String> {
        let r = self
            .client
            .get(self.url("/invoke/wm.server.admin/getServerStatus"))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        r.error_for_status_ref().map_err(|e| e.to_string())?;
        r.json().await.map_err(|e| e.to_string())
    }

    pub async fn shutdown(&self, bounce: bool) -> Result<Value, String> {
        let mut url = self.url("/invoke/wm.server.admin/shutdown");
        if bounce {
            url.push_str("?bounce=yes");
        }
        let r = self
            .client
            .get(&url)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        r.error_for_status_ref().map_err(|e| e.to_string())?;
        Ok(json!({"status": "shutdown initiated", "bounce": bounce}))
    }

    // ── Package Management ─────────────────────────────────────────────

    pub async fn package_list(&self) -> Result<Value, String> {
        let r = self
            .client
            .get(self.url("/invoke/wm.server.packages/packageList"))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        r.error_for_status_ref().map_err(|e| e.to_string())?;
        r.json().await.map_err(|e| e.to_string())
    }

    /// Create and activate a package, then read its state back. An existing
    /// package answers `status: "exists"` (IS: code -2) and is left as it is.
    pub async fn package_create(&self, package_name: &str) -> Result<Value, String> {
        let pkg = package_name.trim();
        let v = self
            .invoke_post("wm.server.packages:packageCreate", &json!({"package": pkg}))
            .await?;
        if package_code(&v) == Some(-2) {
            let state = self.package_entry(pkg).await?;
            let mut out = json!({"status": "exists", "package": pkg, "message": v.get("message")});
            if let Some(s) = state {
                out["state"] = package_state(&s);
            }
            return Ok(out);
        }
        if let Some(e) = package_failure(&v) {
            return Err(e);
        }
        let a = self
            .invoke_get(&format!("wm.server.packages/packageActivate?package={pkg}"))
            .await?;
        if let Some(e) = package_failure(&a) {
            return Err(format!("{pkg} created but not activated: {e}"));
        }
        let state = self
            .package_entry(pkg)
            .await?
            .ok_or_else(|| format!("IS answered OK but package {pkg} is not listed"))?;
        if state.get("enabled").and_then(Value::as_str) != Some("true") {
            return Err(format!(
                "package {pkg} was created but is not enabled: {}",
                package_state(&state)
            ));
        }
        Ok(json!({"status": "created", "package": pkg, "state": package_state(&state)}))
    }

    /// Reload a package and read its state back. A disabled package stays
    /// disabled (IS answers "reloaded" anyway).
    pub async fn package_reload(&self, package_name: &str) -> Result<Value, String> {
        let pkg = package_name.trim();
        let v = self
            .invoke_get(&format!("wm.server.packages/packageReload?package={pkg}"))
            .await?;
        if let Some(e) = package_failure(&v) {
            return Err(e);
        }
        let state = self
            .package_entry(pkg)
            .await?
            .ok_or_else(|| not_installed(pkg))?;
        let mut out = json!({"status": "reloaded", "package": pkg, "state": package_state(&state)});
        if state.get("enabled").and_then(Value::as_str) != Some("true") {
            out["note"] =
                json!("the package is disabled: a reload does not enable it (package_enable)");
        }
        if load_errors(&state) > 0 {
            out["warning"] = json!(format!(
                "{} node(s) failed to load: server_log tells why",
                load_errors(&state)
            ));
        }
        Ok(out)
    }

    pub async fn package_enable(&self, package_name: &str) -> Result<Value, String> {
        self.package_switch(package_name, true).await
    }

    pub async fn package_disable(&self, package_name: &str) -> Result<Value, String> {
        self.package_switch(package_name, false).await
    }

    /// packageEnable / packageDisable, then check the state IS reports.
    async fn package_switch(&self, package_name: &str, enable: bool) -> Result<Value, String> {
        let pkg = package_name.trim();
        let service = if enable {
            "packageEnable"
        } else {
            "packageDisable"
        };
        let v = self
            .invoke_get(&format!("wm.server.packages/{service}?package={pkg}"))
            .await?;
        if let Some(e) = package_failure(&v) {
            return Err(e);
        }
        let state = self
            .package_entry(pkg)
            .await?
            .ok_or_else(|| not_installed(pkg))?;
        let enabled = state.get("enabled").and_then(Value::as_str) == Some("true");
        if enabled != enable {
            return Err(format!(
                "IS answered \"{}\" but package {pkg} is {}: {}",
                v.get("message").and_then(Value::as_str).unwrap_or("OK"),
                if enabled { "enabled" } else { "disabled" },
                package_state(&state)
            ));
        }
        let mut out = json!({
            "status": if enable { "enabled" } else { "disabled" },
            "package": pkg,
            "message": v.get("message"),
            "state": package_state(&state),
        });
        if enable && load_errors(&state) > 0 {
            out["warning"] = json!(format!(
                "{} node(s) failed to load: server_log tells why",
                load_errors(&state)
            ));
        }
        Ok(out)
    }

    /// The packageList entry of one package; None = not installed.
    pub(crate) async fn package_entry(&self, package_name: &str) -> Result<Option<Value>, String> {
        let list = self.package_list().await?;
        Ok(list
            .get("packages")
            .and_then(Value::as_array)
            .and_then(|a| {
                a.iter()
                    .find(|p| p.get("name").and_then(Value::as_str) == Some(package_name))
            })
            .cloned())
    }

    /// Error unless the package is installed (case-sensitive name), for the
    /// services that answer an empty result or a NullPointerException for an
    /// unknown package.
    pub(crate) async fn require_package(&self, package_name: &str) -> Result<(), String> {
        match self.package_entry(package_name.trim()).await? {
            Some(_) => Ok(()),
            None => Err(not_installed(package_name.trim())),
        }
    }
}

/// `code` of a wm.server.packages answer, when there is one.
pub(crate) fn package_code(v: &Value) -> Option<i64> {
    let c = v.get("code")?;
    c.as_i64().or_else(|| c.as_str()?.trim().parse().ok())
}

/// wm.server.packages services answer HTTP 200 when they fail, with a
/// negative `code` (-2 already exists, -3 unknown package, -4 unknown
/// package on reload) and a `message`.
pub(crate) fn package_failure(v: &Value) -> Option<String> {
    let code = package_code(v).filter(|c| *c < 0)?;
    Some(format!(
        "{} (code {code})",
        v.get("message")
            .and_then(Value::as_str)
            .unwrap_or("package operation failed")
    ))
}

fn not_installed(pkg: &str) -> String {
    format!("package {pkg} is not installed (names are case-sensitive: package_list)")
}

fn load_errors(state: &Value) -> i64 {
    state
        .get("loaderr")
        .and_then(|v| v.as_i64().or_else(|| v.as_str()?.trim().parse().ok()))
        .unwrap_or(0)
}

/// The useful part of a packageList entry.
fn package_state(entry: &Value) -> Value {
    let mut m = serde_json::Map::new();
    for k in ["enabled", "loadok", "loaderr", "loadwarning"] {
        if let Some(v) = entry.get(k) {
            m.insert(k.into(), v.clone());
        }
    }
    Value::Object(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_answers_with_negative_codes_are_failures() {
        let unknown = json!({"package": "X", "message": "Unknown package X", "code": "-3"});
        assert_eq!(
            package_failure(&unknown).as_deref(),
            Some("Unknown package X (code -3)")
        );
        assert_eq!(package_code(&json!({"code": "-2"})), Some(-2));
        assert!(package_failure(&json!({"message": "X package enabled."})).is_none());
        assert!(package_failure(&json!({"message": "X package reloaded.", "code": "1"})).is_none());
        assert_eq!(load_errors(&json!({"loaderr": "2"})), 2);
        assert_eq!(
            package_state(&json!({"name": "X", "enabled": "true", "loadok": "3", "pkgType": "1"})),
            json!({"enabled": "true", "loadok": "3"})
        );
    }
}
