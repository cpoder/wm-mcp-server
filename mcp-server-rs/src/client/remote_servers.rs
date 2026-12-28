use super::restricted::{self, is_restricted};
use serde_json::{Value, json};

impl super::ISClient {
    pub async fn remote_server_list(&self) -> Result<Value, String> {
        match self.invoke_get("wm.server.remote:serverList").await {
            Err(e) if is_restricted(&e) => {
                let v = self.admin_get("/admin/remoteserver/?expand=true").await?;
                Ok(restricted::remote_servers(&v))
            }
            r => r,
        }
    }

    pub async fn remote_server_add(&self, settings: &Value) -> Result<Value, String> {
        let mut v = self
            .invoke_post("wm.server.remote:addServer", settings)
            .await?;
        // The service gives back its input, password included.
        if let Some(o) = v.as_object_mut() {
            o.remove("pass");
        }
        Ok(v)
    }

    pub async fn remote_server_delete(&self, alias: &str) -> Result<Value, String> {
        self.invoke_post("wm.server.remote:deleteServer", &json!({"alias": alias}))
            .await
    }

    pub async fn remote_server_test(&self, alias: &str) -> Result<Value, String> {
        self.invoke_post("wm.server.remote:testAlias", &json!({"alias": alias}))
            .await
    }
}
