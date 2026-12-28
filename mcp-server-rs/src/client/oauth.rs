use super::restricted::{self, is_restricted, segment};
use serde_json::{Value, json};

impl super::ISClient {
    pub async fn oauth_settings_get(&self) -> Result<Value, String> {
        self.invoke_get("wm.server.oauth:getOAuthSettings").await
    }

    pub async fn oauth_settings_update(&self, settings: &Value) -> Result<Value, String> {
        self.invoke_post("wm.server.oauth:setOAuthSettings", settings)
            .await
    }

    /// The registered clients, without their secrets: IS shows a secret once,
    /// in the answer to the registration.
    pub async fn oauth_client_list(&self) -> Result<Value, String> {
        let mut v = match self
            .invoke_get("wm.server.oauth:listClientRegistrations")
            .await
        {
            Err(e) if is_restricted(&e) => return self.oauth_client_list_admin().await,
            r => r?,
        };
        if let Some(clients) = v.get_mut("clients").and_then(Value::as_array_mut) {
            for c in clients.iter_mut().filter_map(Value::as_object_mut) {
                c.remove("client_secret");
                c.remove("registration_access_token");
            }
        }
        Ok(v)
    }

    /// The same list through the Administrator API, one client at a time: the
    /// API answers HTTP 500 (NumberFormatException) for a client whose version
    /// is not a whole number, "1.0" for instance, and `expand=true` then
    /// gives nothing at all.
    async fn oauth_client_list_admin(&self) -> Result<Value, String> {
        let v = self.admin_get("/admin/oauth/client").await?;
        let mut clients = Vec::new();
        for c in v
            .get("clients")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            // {"name": "x", "url": "/admin/oauth/clientregistration/<client_id>/"}
            let id = c["url"]
                .as_str()
                .unwrap_or_default()
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or_default();
            clients.push(
                match self
                    .admin_get(&format!("/admin/oauth/client/{}", segment(id)?))
                    .await
                {
                    Ok(full) => restricted::oauth_client(&full),
                    Err(e) => json!({"client_id": id, "name": c["name"], "details_unavailable": e}),
                },
            );
        }
        Ok(json!({ "clients": clients }))
    }

    /// An empty JSON list reaches `registerClient` as an untyped array and
    /// makes it fail (ClassCastException): same as not given.
    pub async fn oauth_client_register(&self, settings: &Value) -> Result<Value, String> {
        let mut settings = settings.clone();
        if let Some(o) = settings.as_object_mut() {
            o.retain(|_, v| !v.as_array().is_some_and(Vec::is_empty));
        }
        self.invoke_post("wm.server.oauth:registerClient", &settings)
            .await
    }

    pub async fn oauth_client_delete(&self, client_id: &str) -> Result<Value, String> {
        // removeClientRegistration answers HTTP 200 for an unknown client.
        let known = self.oauth_client_list().await?;
        if !known["clients"]
            .as_array()
            .is_some_and(|a| a.iter().any(|c| c["client_id"] == client_id))
        {
            return Err(format!(
                "OAuth client {client_id} does not exist (see oauth_client_list)"
            ));
        }
        self.invoke_post(
            "wm.server.oauth:removeClientRegistration",
            &json!({"client_id": client_id}),
        )
        .await
    }

    pub async fn oauth_scope_list(&self) -> Result<Value, String> {
        self.invoke_get("wm.server.oauth:listScopes").await
    }

    pub async fn oauth_scope_add(&self, settings: &Value) -> Result<Value, String> {
        self.invoke_post("wm.server.oauth:putScope", settings).await
    }

    pub async fn oauth_scope_remove(&self, name: &str) -> Result<Value, String> {
        self.invoke_post("wm.server.oauth:removeScope", &json!({"name": name}))
            .await
    }

    pub async fn oauth_token_list(&self) -> Result<Value, String> {
        self.invoke_get("wm.server.oauth:listAccessTokens").await
    }
}
