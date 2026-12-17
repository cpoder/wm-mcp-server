//! Configuration variables (MSR / containers): the keys an Integration Server
//! accepts in the file named by `SAG_IS_CONFIG_PROPERTIES`
//! (`application.properties`), read from `wm.server.configurationvariables`.
//!
//! - `getTemplate` (text/plain): every configurable key with its current value
//!   -- the only reliable reference for key spelling (`artConnection.<pkg>.
//!   <folder.path>.<conn>.connectionSettings.user`, `streamingAlias.<pkg>.
//!   wm_default..eda..alias\:<alias>.host`, `globalvariable.<name>.value`...).
//!   IS masks the passwords it knows (`***...`).
//! - `getAppliedTemplate` (text/plain): what was loaded from the file.
//! - `getVariablesMap` (JSON): the environment variables the file references,
//!   RESOLVED -- secrets in clear. Values of secret-looking names are masked
//!   here before anything reaches the conversation.

use serde_json::{Map, Value};

/// Key or variable names whose value must never be shown.
pub(crate) fn looks_secret(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [
        "password",
        "passwd",
        "pwd",
        "secret",
        "token",
        "apikey",
        "api_key",
        "api-key",
        "privatekey",
        "private_key",
        "credential",
        "passphrase",
    ]
    .iter()
    .any(|s| n.contains(s))
}

/// A value that is safe to show although its key looks secret: a reference
/// (`$env{X}`, `$secret{X}`), something IS already masked, a boolean flag
/// (`globalvariable.X_PASSWORD.isSecure=true`), or nothing.
fn is_reference_or_masked(v: &str) -> bool {
    let t = v.trim();
    t.is_empty()
        || t.starts_with("$env{")
        || t.starts_with("$secret{")
        || t.starts_with("***")
        || t.eq_ignore_ascii_case("true")
        || t.eq_ignore_ascii_case("false")
}

/// Filter (case-insensitive substring) and mask a properties text. Returns the
/// kept text, the number of key lines kept and the number of values masked.
pub(crate) fn mask_properties(text: &str, filter: Option<&str>) -> (String, usize, usize) {
    let filter = filter
        .map(|f| f.trim().to_ascii_lowercase())
        .filter(|f| !f.is_empty());
    let mut out = Vec::new();
    let (mut kept, mut masked) = (0usize, 0usize);
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('#') || trimmed.is_empty() {
            if filter.is_none() {
                out.push(line.to_string());
            }
            continue;
        }
        if let Some(f) = &filter
            && !line.to_ascii_lowercase().contains(f.as_str())
        {
            continue;
        }
        kept += 1;
        match line.split_once('=') {
            Some((k, v)) if looks_secret(k) && !is_reference_or_masked(v) => {
                masked += 1;
                out.push(format!("{k}=***masked***"));
            }
            _ => out.push(line.to_string()),
        }
    }
    (out.join("\n"), kept, masked)
}

/// Mask the values of secret-looking variables in a `getVariablesMap` answer.
pub(crate) fn mask_variables(map: &Value, filter: Option<&str>) -> (Value, usize) {
    let filter = filter
        .map(|f| f.trim().to_ascii_lowercase())
        .filter(|f| !f.is_empty());
    let mut out = Map::new();
    let mut masked = 0usize;
    for (k, v) in map.as_object().into_iter().flatten() {
        if let Some(f) = &filter
            && !k.to_ascii_lowercase().contains(f.as_str())
        {
            continue;
        }
        if looks_secret(k) {
            masked += 1;
            out.insert(k.clone(), Value::String("***masked***".into()));
        } else {
            out.insert(k.clone(), v.clone());
        }
    }
    (Value::Object(out), masked)
}

impl super::ISClient {
    /// A text/plain configuration-variables answer (getTemplate,
    /// getAppliedTemplate).
    pub(crate) async fn config_variables_text(&self, service: &str) -> Result<String, String> {
        let r = self
            .client
            .get(self.url(&format!("/invoke/{service}")))
            .header(reqwest::header::ACCEPT, "text/plain")
            .send()
            .await
            .map_err(|e| e.to_string())?;
        super::read_checked(r).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const TEMPLATE: &str = "#Sample Generated Template\n\
artConnection.P.p.conn.c.connectionSettings.user=il\n\
artConnection.P.p.conn.c.connectionSettings.password=il_demo\n\
artConnection.P.p.conn.d.connectionSettings.password=$env{DB_PASSWORD}\n\
keystore.DEFAULT_IS_KEYSTORE.ksPassword=***************\n\
globalvariable.MMP_PASSWORD.isSecure=true\n\
streamingAlias.P.wm_default..eda..alias\\:k.host=kafka:19092\n";

    #[test]
    fn clear_secrets_are_masked_references_are_kept() {
        let (text, kept, masked) = mask_properties(TEMPLATE, None);
        assert_eq!((kept, masked), (6, 1));
        assert!(text.contains("connectionSettings.password=***masked***"));
        assert!(!text.contains("il_demo"));
        assert!(text.contains("password=$env{DB_PASSWORD}"));
        assert!(text.contains("ksPassword=***************"));
        assert!(
            text.contains("isSecure=true"),
            "a flag named like a secret is not a secret value"
        );
        assert!(text.starts_with("#Sample"));
    }

    #[test]
    fn filter_keeps_matching_keys_only() {
        let (text, kept, _) = mask_properties(TEMPLATE, Some("STREAMINGalias"));
        assert_eq!(kept, 1);
        assert!(text.starts_with("streamingAlias.P."));
    }

    #[test]
    fn variables_map_values_are_masked_by_name() {
        let map = json!({"PDS_DB_PASSWORD": "il_demo", "KAFKA_BOOTSTRAP_SERVERS": "kafka:19092",
                         "MMP_API_KEY": "k", "MMP_USER": "Administrator"});
        let (v, masked) = mask_variables(&map, None);
        assert_eq!(masked, 2);
        assert_eq!(v["PDS_DB_PASSWORD"], "***masked***");
        assert_eq!(v["MMP_API_KEY"], "***masked***");
        assert_eq!(v["KAFKA_BOOTSTRAP_SERVERS"], "kafka:19092");
        let (v, _) = mask_variables(&map, Some("kafka"));
        assert_eq!(v.as_object().unwrap().len(), 1);
    }
}
