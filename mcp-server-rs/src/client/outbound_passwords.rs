use super::restricted::{is_restricted, succeeded};
use serde_json::{Value, json};

/// `result: "false"` with HTTP 200, the way these services say no.
fn accepted(v: &Value) -> bool {
    !v.get("result")
        .and_then(Value::as_str)
        .is_some_and(|r| r.eq_ignore_ascii_case("false"))
}

impl super::ISClient {
    /// No HTTP call can store an outbound password: the value must be a
    /// `WmSecureString` object (`[ISS.0085.9206]`), which JSON cannot carry.
    /// Only a service running on the server can build one.
    pub async fn outbound_password_store(
        &self,
        handle: &str,
        _password: &str,
    ) -> Result<Value, String> {
        Err(format!(
            "an outbound password cannot be stored over HTTP: the server wants a WmSecureString object, not text. \
             Create a flow service (put_node) that calls pub.security.util:createSecureString, then \
             pub.security.outboundPasswords:setPassword with key = \"{handle}\", and invoke it. On a server that \
             restricts administration services, pub.security.outboundPasswords:setPassword must be allowed first \
             (restrictedServices.allow)."
        ))
    }

    /// The internal store first (passwords IS keeps for itself), then the
    /// public one, where `pub.security.outboundPasswords:setPassword` writes.
    pub async fn outbound_password_retrieve(&self, handle: &str) -> Result<Value, String> {
        match self
            .invoke_post(
                "wm.server.outboundPasswords:retrievePassword",
                &json!({"handle": handle}),
            )
            .await
        {
            Ok(v) if v.get("password").is_some_and(|p| !p.is_null()) => return Ok(v),
            Err(e) if !is_restricted(&e) => return Err(e),
            _ => {}
        }
        let v = self
            .invoke_post(
                "pub.security.outboundPasswords:getPassword",
                &json!({"key": handle}),
            )
            .await?;
        if !accepted(&v) {
            return Err(v["message"]
                .as_str()
                .unwrap_or("no password under that handle")
                .to_string());
        }
        Ok(json!({"handle": handle, "password": v["password"]}))
    }

    pub async fn outbound_password_remove(&self, handle: &str) -> Result<Value, String> {
        let internal = self
            .invoke_post(
                "wm.server.outboundPasswords:removePassword",
                &json!({"handle": handle}),
            )
            .await;
        match internal {
            Ok(v) if accepted(&v) => return succeeded(v),
            Err(e) if !is_restricted(&e) => return Err(e),
            _ => {}
        }
        let v = self
            .invoke_post(
                "pub.security.outboundPasswords:removePassword",
                &json!({"key": handle}),
            )
            .await?;
        if !accepted(&v) {
            return Err(v["message"]
                .as_str()
                .unwrap_or("no password under that handle")
                .to_string());
        }
        Ok(v)
    }
}
