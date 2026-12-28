use super::restricted::{self, is_restricted, pick, segment};
use serde_json::{Value, json};

impl super::ISClient {
    pub async fn jwt_issuer_list(&self) -> Result<Value, String> {
        match self.invoke_get("wm.server.jwt:listIssuers").await {
            Err(e) if is_restricted(&e) => {
                let v = self.admin_get("/admin/jwt/issuer/").await?;
                Ok(restricted::jwt_issuers(&v))
            }
            r => r,
        }
    }

    /// `addIssuer` reads alias, issuer, jwksUrl and description. issuerName
    /// and jwksUri, the names this tool used to announce, are accepted.
    pub async fn jwt_issuer_add(&self, settings: &Value) -> Result<Value, String> {
        let mut settings = settings.clone();
        for (key, other) in [("issuer", "issuerName"), ("jwksUrl", "jwksUri")] {
            if let Some(v) = pick(&settings, &[key, other]) {
                settings[key] = v;
            }
        }
        self.invoke_post("wm.server.jwt:addIssuer", &settings).await
    }

    pub async fn jwt_issuer_get(&self, name: &str) -> Result<Value, String> {
        self.invoke_post("wm.server.jwt:getIssuer", &json!({"issuer": name}))
            .await
    }

    pub async fn jwt_issuer_delete(&self, name: &str) -> Result<Value, String> {
        match self
            .invoke_post("wm.server.jwt:removeIssuer", &json!({"issuer": name}))
            .await
        {
            Err(e) if is_restricted(&e) => {
                self.admin_delete(&format!("/admin/jwt/issuer/{}", segment(name)?))
                    .await?;
                Ok(json!({"status": "deleted", "issuer": name}))
            }
            r => r,
        }
    }

    pub async fn jwt_settings_get(&self) -> Result<Value, String> {
        self.invoke_get("wm.server.jwt:getGlobalSettings").await
    }

    pub async fn jwt_settings_update(&self, settings: &Value) -> Result<Value, String> {
        self.invoke_post("wm.server.jwt:updateGlobalSettings", settings)
            .await
    }
}
