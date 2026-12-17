use serde_json::{Value, json};

impl super::ISClient {
    // ── Namespace / Node Management ────────────────────────────────────

    pub async fn node_list(&self, package: &str, interface: &str) -> Result<Value, String> {
        let mut params = vec![("package", package)];
        if !interface.is_empty() {
            params.push(("interface", interface));
        }
        let r = self
            .client
            .get(self.url("/invoke/wm.server.ns/getNodeList"))
            .query(&params)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let text = super::read_checked(r).await?;
        serde_json::from_str(&text).map_err(|e| e.to_string())
    }

    /// Full node definition. Answered as XML and decoded, because the JSON
    /// encoder IS uses for `/invoke` flattens a flow's step tree into the
    /// string `"[INVOKE]"`; the XML encoder keeps the nested `nodes`. Falls
    /// back to the JSON answer if the XML cannot be decoded, so a node is
    /// never unreadable because of the decoder.
    pub async fn node_get(&self, name: &str) -> Result<Value, String> {
        match self.node_get_xml(name).await {
            Ok(v) => Ok(v),
            Err(xml_err) => {
                let mut v = self.node_get_json(name).await?;
                if let Some(o) = v.as_object_mut() {
                    o.insert(
                        "warning".into(),
                        json!(format!(
                            "XML decode failed ({xml_err}); JSON fallback flattens flow.nodes into a string"
                        )),
                    );
                }
                Ok(v)
            }
        }
    }

    /// `getNode` decoded from `IDataXMLCoder` XML (complete flow tree).
    pub(crate) async fn node_get_xml(&self, name: &str) -> Result<Value, String> {
        self.invoke_get_xml("wm.server.ns/getNode", &[("name", name)])
            .await
    }

    /// `getNode` as IS's JSON (cheap existence check: `node` is null when
    /// the node does not exist; flow steps are NOT usable in this form).
    pub(crate) async fn node_get_json(&self, name: &str) -> Result<Value, String> {
        let r = self
            .client
            .get(self.url("/invoke/wm.server.ns/getNode"))
            .query(&[("name", name)])
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let text = super::read_checked(r).await?;
        serde_json::from_str(&text).map_err(|e| e.to_string())
    }

    /// `true` when a node of that name is currently loaded.
    pub(crate) async fn node_exists(&self, name: &str) -> Result<bool, String> {
        let v = self.node_get_json(name).await?;
        Ok(v.get("node").is_some_and(|n| !n.is_null()))
    }

    /// Delete a node and check it is gone. IS needs `node_pkg` for a folder
    /// ([ISC.0081.9009] No package specified otherwise): taken from
    /// `package`, else inferred from the nodes under (or above) the folder.
    pub async fn node_delete(&self, name: &str, package: Option<&str>) -> Result<Value, String> {
        let node = self.node_get_json(name).await?;
        let Some(kind) = node.get("node").filter(|n| !n.is_null()).map(|n| {
            n.get("node_type")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_string()
        }) else {
            return Err(format!("{name} does not exist"));
        };
        let package = match (package, kind == "interface") {
            (Some(p), _) => Some(p.to_string()),
            (None, true) => Some(self.ns_folder_package(name).await?),
            (None, false) => None,
        };
        let mut payload = json!({"node_nsName": name});
        if let Some(p) = &package {
            payload["node_pkg"] = json!(p);
        }
        let r = self
            .client
            .post(self.url("/invoke/wm.server.ns/deleteNode"))
            .json(&payload)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        super::read_checked(r).await?;
        let after = self.node_get_json(name).await?;
        if after.get("node").is_some_and(|n| !n.is_null()) {
            if kind != "interface" {
                return Err(format!("IS answered OK but {name} still exists"));
            }
            let why = match self.ns_nodes_under(name).await {
                Ok(left) if left.is_empty() => {
                    format!(
                        "no node is left under it: {}",
                        super::namespace_deps::LINGERING_FOLDER
                    )
                }
                Ok(left) => format!(
                    "other packages still have nodes under it ({} node(s), e.g. {})",
                    left.len(),
                    left[0]
                ),
                Err(e) => format!("could not list what is under it: {e}"),
            };
            return Err(format!(
                "IS answered OK but folder {name} still exists: {why}"
            ));
        }
        let mut out = json!({"status": "deleted", "node": name, "kind": if kind == "interface" { "folder" } else { kind.as_str() }});
        if let Some(p) = package {
            out["package"] = json!(p);
        }
        Ok(out)
    }

    /// Create one folder level. Idempotent: an existing folder answers
    /// `status: "exists"` instead of `[ISS.0085.9082] folder node ... exists
    /// in package`, so a provisioning script can be re-run.
    pub async fn folder_create(&self, package: &str, folder_path: &str) -> Result<Value, String> {
        match self.make_node("interface", package, folder_path).await {
            Ok(_) => {
                // A new folder is locked for its creator (lockingMode=full).
                let lock = self.release_lock_taken(folder_path, None).await;
                let mut out =
                    json!({"status": "created", "folder": folder_path, "package": package});
                if let Some(o) = out.as_object_mut() {
                    o.extend(lock);
                }
                Ok(out)
            }
            Err(e) if super::services::is_already_exists(&e) => {
                Ok(json!({"status": "exists", "folder": folder_path, "package": package}))
            }
            Err(e) => Err(e),
        }
    }
}
