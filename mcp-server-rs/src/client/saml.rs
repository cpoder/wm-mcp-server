use super::restricted::{is_restricted, no_admin_api, pick, segment};
use serde_json::{Value, json};

impl super::ISClient {
    pub async fn saml_issuer_list(&self) -> Result<Value, String> {
        self.invoke_get("wm.server.saml:listIssuers").await
    }

    /// The Administrator API checks the truststore and certificate aliases;
    /// `wm.server.saml:addIssuer` stores anything. The API refuses the issuer
    /// names it does not like, URLs included (`[ISS.0030.9996]`), which are
    /// the usual SAML entity IDs: those go through the old service.
    pub async fn saml_issuer_add(&self, settings: &Value) -> Result<Value, String> {
        let text = |keys: &[&str]| {
            pick(settings, keys)
                .and_then(|v| v.as_str().map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty())
                .ok_or_else(|| format!("{} is required", keys[0]))
        };
        let issuer = text(&["issuer", "IssuerName"])?;
        let store = text(&["truststoreAlias", "TruststoreAlias"])?;
        let certificate = text(&["certificateAlias", "CertAlias"])?;
        let skew = pick(settings, &["clockSkew", "ClockSkew"]);

        let mut body =
            json!({"issuer": issuer, "truststoreAlias": store, "certificateAlias": certificate});
        if let Some(s) = &skew {
            // A number for the API, text for the old service.
            body["clockSkew"] = match s.as_str().map(str::parse::<i64>) {
                Some(Ok(n)) => json!(n),
                _ => s.clone(),
            };
        }
        let refused = match self.admin_post("/admin/saml/", &body).await {
            Ok(_) => {
                return Ok(json!({"status": "created", "issuer": issuer}));
            }
            Err(e) if no_admin_api(&e) || e.contains("ISS.0030.9996") => e,
            Err(e) => return Err(e),
        };

        let mut old =
            json!({"IssuerName": issuer, "TruststoreAlias": store, "CertAlias": certificate});
        if let Some(s) = &skew {
            old["ClockSkew"] = json!(s.as_str().map_or_else(|| s.to_string(), str::to_string));
        }
        let said = match self.invoke_post("wm.server.saml:addIssuer", &old).await {
            Err(e) if is_restricted(&e) => {
                return Err(format!(
                    "the Administrator API refused the issuer ({refused}) and the older service is not allowed ({e})"
                ));
            }
            r => r?,
        };
        // HTTP 200 whatever happened: only the list tells.
        if !self.saml_issuer_known(&issuer).await? {
            return Err(format!(
                "the server did not add {issuer}: {}",
                said["message"].as_str().unwrap_or("no reason given")
            ));
        }
        Ok(json!({"status": "created", "issuer": issuer}))
    }

    async fn saml_issuer_known(&self, issuer: &str) -> Result<bool, String> {
        let v = self.saml_issuer_list().await?;
        Ok(v.get("issuers").and_then(|i| i.get(issuer)).is_some())
    }

    /// `wm.server.saml:deleteIssuer` says "Deleted" for any name, known or
    /// not: Administrator API first, the old service without it.
    pub async fn saml_issuer_delete(&self, issuer: &str) -> Result<Value, String> {
        let path = format!("/admin/saml/{}", segment(issuer)?);
        match self.admin_delete(&path).await {
            Err(e) if no_admin_api(&e) => {
                if !self.saml_issuer_known(issuer).await? {
                    return Err(format!("SAML issuer {issuer} does not exist"));
                }
                self.invoke_post(
                    "wm.server.saml:deleteIssuer",
                    &json!({"IssuerName": issuer}),
                )
                .await?;
            }
            r => {
                r?;
            }
        }
        Ok(json!({"status": "deleted", "issuer": issuer}))
    }
}
