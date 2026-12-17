use serde_json::{Value, json};

impl super::ISClient {
    // ── Package Management Extended ────────────────────────────

    /// Delete a package, check it is gone, and say which of its top-level
    /// folders IS keeps: empty ones it leaves in memory (owned by no package
    /// any more, not on disk) and ones other packages still use.
    pub async fn package_delete(&self, package_name: &str) -> Result<Value, String> {
        let pkg = package_name.trim();
        let top_folders: Vec<String> = self
            .node_list(pkg, "")
            .await
            .ok()
            .and_then(|v| v.get("nodeList").and_then(Value::as_array).cloned())
            .unwrap_or_default()
            .iter()
            .filter(|n| {
                n.pointer("/node_type/type_name").and_then(Value::as_str) == Some("interface")
            })
            .filter_map(|n| {
                n.get("node_nsName")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .collect();
        let mut v = self
            .invoke_get(&format!("wm.server.packages/packageDelete?package={pkg}"))
            .await?;
        // packageDelete answers HTTP 200 for a failure too ("-3" = Unknown package).
        if let Some(e) = super::packages::package_failure(&v) {
            return Err(e);
        }
        // The answer carries package lists: check them, then drop them.
        let listed = |key: &str| {
            v.get(key).and_then(Value::as_array).is_some_and(|a| {
                a.iter().any(|p| {
                    p.as_str().or_else(|| p.get("name").and_then(Value::as_str)) == Some(pkg)
                })
            })
        };
        let still_listed = listed("packages") || listed("deleteable");
        if let Some(o) = v.as_object_mut() {
            o.remove("packages");
            o.remove("deleteable");
        }
        if still_listed {
            return Err(format!(
                "IS answered {} but package {pkg} is still listed",
                v.get("message").and_then(Value::as_str).unwrap_or("OK")
            ));
        }
        let mut lingering = Vec::new();
        let mut shared = Vec::new();
        for f in &top_folders {
            if !self.node_exists(f).await.unwrap_or(false) {
                continue;
            }
            match self.ns_nodes_under(f).await {
                Ok(left) if left.is_empty() => lingering.push(f.clone()),
                Ok(_) => shared.push(f.clone()),
                Err(_) => {}
            }
        }
        v["status"] = json!("deleted");
        if !lingering.is_empty() {
            v["lingering_folders"] = json!(lingering);
            v["note"] = json!(format!(
                "node_get still finds these folders (and their subfolders): each is {}",
                super::namespace_deps::LINGERING_FOLDER
            ));
        }
        if !shared.is_empty() {
            v["folders_kept_for_other_packages"] = json!(shared);
        }
        Ok(v)
    }

    pub async fn package_info(&self, package_name: &str) -> Result<Value, String> {
        let v = self
            .invoke_get(&format!(
                "wm.server.packages/packageInfo?package={package_name}"
            ))
            .await?;
        match super::packages::package_failure(&v) {
            Some(e) => Err(e),
            None => Ok(v),
        }
    }

    pub async fn package_dependencies(&self, package_name: &str) -> Result<Value, String> {
        // Unknown package: NullPointerException in getDependenciesList.
        self.require_package(package_name).await?;
        self.invoke_get(&format!(
            "wm.server.packages/getDependenciesList?package={package_name}"
        ))
        .await
    }

    pub async fn package_jar_list(&self, package_name: &str) -> Result<Value, String> {
        self.invoke_get(&format!(
            "wm.server.packages/jarList?package={package_name}"
        ))
        .await
    }

    // ── Document Type Generation ───────────────────────────────

    pub async fn doctype_gen_from_json(
        &self,
        json_string: &str,
        package_name: &str,
        ifc_name: &str,
        record_name: &str,
    ) -> Result<Value, String> {
        self.invoke_post(
            "wm.server.record:generateFromJSONString",
            &json!({
                "jsonString": json_string,
                "packageName": package_name,
                "ifcName": ifc_name,
                "recordName": record_name,
            }),
        )
        .await
    }

    pub async fn doctype_gen_from_json_schema(
        &self,
        json_schema: &str,
        package_name: &str,
        ifc_name: &str,
        record_name: &str,
    ) -> Result<Value, String> {
        self.invoke_post(
            "wm.server.record:generateFromJSONSchema",
            &json!({
                "jsonSchema": json_schema,
                "packageName": package_name,
                "ifcName": ifc_name,
                "recordName": record_name,
            }),
        )
        .await
    }

    pub async fn doctype_gen_from_xsd(
        &self,
        xsd_source: &str,
        package_name: &str,
        ifc_name: &str,
        record_name: &str,
    ) -> Result<Value, String> {
        self.invoke_post(
            "wm.server.record:generateFromXSDSource",
            &json!({
                "xsdSource": xsd_source,
                "packageName": package_name,
                "ifcName": ifc_name,
                "recordName": record_name,
            }),
        )
        .await
    }

    pub async fn doctype_gen_from_xml(
        &self,
        xml_string: &str,
        package_name: &str,
        ifc_name: &str,
        record_name: &str,
    ) -> Result<Value, String> {
        self.invoke_post(
            "wm.server.record:generateFromXMLString",
            &json!({
                "xmlString": xml_string,
                "packageName": package_name,
                "ifcName": ifc_name,
                "recordName": record_name,
            }),
        )
        .await
    }

    // ── URL Aliases ────────────────────────────────────────────

    pub async fn url_alias_list(&self) -> Result<Value, String> {
        self.invoke_get("wm.server.httpUrlAlias:listAlias").await
    }

    pub async fn url_alias_add(&self, settings: &Value) -> Result<Value, String> {
        self.invoke_post("wm.server.httpUrlAlias:addAlias", settings)
            .await
    }

    pub async fn url_alias_get(&self, alias: &str) -> Result<Value, String> {
        self.invoke_post("wm.server.httpUrlAlias:getAlias", &json!({"alias": alias}))
            .await
    }

    pub async fn url_alias_delete(&self, alias: &str) -> Result<Value, String> {
        self.invoke_post(
            "wm.server.httpUrlAlias:deleteAlias",
            &json!({"alias": alias}),
        )
        .await
    }

    // ── SAP Document Type Generation ───────────────────────────

    pub async fn sap_idoc_doctype_create(&self, settings: &Value) -> Result<Value, String> {
        self.invoke_post("wm.sap.Dev:createIDocDocumentType", settings)
            .await
    }

    pub async fn sap_rfc_doctype_create(&self, settings: &Value) -> Result<Value, String> {
        self.invoke_post("wm.sap.Dev:createRFCDocumentType", settings)
            .await
    }

    // ── Package Management Extended (Tier 1 gaps) ────────────────

    pub async fn package_settings(&self, package_name: &str) -> Result<Value, String> {
        // Unknown package: an empty answer, not an error.
        self.require_package(package_name).await?;
        self.invoke_get(&format!(
            "wm.server.packages/packageSettings?package={package_name}"
        ))
        .await
    }

    pub async fn package_compile(&self, package_name: &str) -> Result<Value, String> {
        // Unknown package: an empty answer, not an error.
        self.require_package(package_name).await?;
        self.invoke_post(
            "wm.server.packages:compilePackage",
            &json!({"package": package_name}),
        )
        .await
    }

    pub async fn package_add_depend(
        &self,
        package_name: &str,
        dependency: &str,
        version: &str,
    ) -> Result<Value, String> {
        self.invoke_post(
            "wm.server.packages:addDepend",
            &json!({"package": package_name, "dependency": dependency, "version": version}),
        )
        .await
    }

    pub async fn package_del_depend(
        &self,
        package_name: &str,
        dependency: &str,
    ) -> Result<Value, String> {
        self.invoke_post(
            "wm.server.packages:delDepend",
            &json!({"package": package_name, "dependency": dependency}),
        )
        .await
    }

    pub async fn package_add_startup_service(
        &self,
        package_name: &str,
        service: &str,
    ) -> Result<Value, String> {
        self.invoke_post(
            "wm.server.packages:packageAddStartupService",
            &json!({"package": package_name, "service": service}),
        )
        .await
    }

    pub async fn package_remove_startup_service(
        &self,
        package_name: &str,
        service: &str,
    ) -> Result<Value, String> {
        self.invoke_post(
            "wm.server.packages:packageRemoveStartupService",
            &json!({"package": package_name, "service": service}),
        )
        .await
    }

    #[allow(dead_code)]
    pub async fn package_jar_upload(
        &self,
        package_name: &str,
        jar_path: &str,
    ) -> Result<Value, String> {
        self.invoke_post(
            "wm.server.packages:jarUpload",
            &json!({"package": package_name, "jarPath": jar_path}),
        )
        .await
    }

    pub async fn package_jar_delete(
        &self,
        package_name: &str,
        jar_name: &str,
    ) -> Result<Value, String> {
        self.invoke_post(
            "wm.server.packages:jarDelete",
            &json!({"package": package_name, "jar": jar_name}),
        )
        .await
    }

    pub async fn url_alias_update(&self, settings: &Value) -> Result<Value, String> {
        self.invoke_post("wm.server.httpUrlAlias:updateAlias", settings)
            .await
    }

    pub async fn doctype_gen_from_dtd(
        &self,
        dtd_string: &str,
        package_name: &str,
        ifc_name: &str,
        record_name: &str,
    ) -> Result<Value, String> {
        self.invoke_post(
            "wm.server.record:generateFromDTDString",
            &json!({
                "dtdString": dtd_string,
                "packageName": package_name,
                "ifcName": ifc_name,
                "recordName": record_name,
            }),
        )
        .await
    }
}
