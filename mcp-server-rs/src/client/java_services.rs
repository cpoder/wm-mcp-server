//! Java services: create / update the code and the signature, compile, read
//! back -- what Designer does, through the WmRoot services it calls.
//!
//! How IS 12.1 stores a Java service (verified on MSR 12.1, WmRoot `nsimpl`
//! and `NodeUtil` decompiled):
//!
//! - one Java CLASS per folder: `code/source/<folder path>.java`, one method
//!   per service; the folder's `node.idf` holds what the services share
//!   (`imports`, `shared` code, `extends`, `implements`);
//! - each service keeps its method body in `ns/<folder>/<svc>/java.frag`
//!   (base64) next to its `node.ndf` (signature, properties);
//! - `wm.server.ns:getSource {service}` answers `{method {name, body,
//!   encodeutf8}, class {imports[], shared, encodeutf8 ...}}` and
//!   `wm.server.ns:putSource {service, method, class, compile}` writes the
//!   fragment + node.idf, regenerates the folder's .java and runs javac on
//!   it; javac failures come back as HTTP 200 with `ok: "false"` and the
//!   compiler output in `msgs`, the previously loaded class still running;
//! - `serviceAdd serviceType=java` stores no `svc_subtype`, and the
//!   generator (`NodeUtil.composite`) then fails on EVERY compile of the
//!   folder with `NullPointerException ... "subStr" is null`: the node has
//!   to be written once with putNode (`svc_subtype: default`) first.

use serde_json::{Map, Value, json};

/// The class-level keys of getSource / putSource (ClassInfo).
const CLASS_KEYS: &[&str] = &["imports", "shared", "extends", "implements", "encodeutf8"];

/// What java_service_create writes. `None` keeps what is stored.
pub struct JavaServiceSpec<'a> {
    pub service: &'a str,
    pub package: &'a str,
    pub body: Option<&'a str>,
    pub imports: &'a [String],
    pub shared: Option<&'a str>,
    /// `svc_sig` in IS form ({sig_in, sig_out}).
    pub signature: Option<Value>,
    pub comment: Option<&'a str>,
    pub compile: bool,
}

/// Build an IS signature record (`sig_in` / `sig_out`) from a field list.
/// Each item is either a field already in IS form (it has `node_type`) or the
/// short form `{name, type: string|object|record|document, dim: 0|1|2,
/// fields: [...] (record), ref: "folder:docType" (document)}`.
pub(crate) fn signature_record(fields: &[Value]) -> Result<Value, String> {
    let mut out = Vec::with_capacity(fields.len());
    for f in fields {
        out.push(signature_field(f)?);
    }
    Ok(json!({
        "node_type": "record", "field_type": "record", "field_dim": "0", "nillable": "true",
        "javaclass": "com.wm.util.Values", "rec_fields": out,
    }))
}

fn signature_field(f: &Value) -> Result<Value, String> {
    if f.get("node_type").is_some() {
        return Ok(f.clone());
    }
    let name = f
        .get("name")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("signature field without a name: {f}"))?;
    let dim = match f.get("dim") {
        None | Some(Value::Null) => "0".to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::String(s)) => s.trim().to_string(),
        Some(other) => return Err(format!("field {name}: dim must be 0, 1 or 2, not {other}")),
    };
    if !matches!(dim.as_str(), "0" | "1" | "2") {
        return Err(format!(
            "field {name}: dim must be 0 (scalar), 1 (list) or 2 (table), not {dim}"
        ));
    }
    let ty = f
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("string")
        .trim()
        .to_ascii_lowercase();
    let mut field = match ty.as_str() {
        "string" => json!({"node_type": "field", "field_type": "string"}),
        "object" => json!({"node_type": "field", "field_type": "object"}),
        "record" if f.get("ref").is_none() => {
            let children: Vec<Value> = match f.get("fields") {
                None | Some(Value::Null) => Vec::new(),
                Some(Value::Array(a)) => a.clone(),
                Some(other) => {
                    return Err(format!("field {name}: fields must be a list, not {other}"));
                }
            };
            let rec = signature_record(&children)?;
            json!({"node_type": "record", "field_type": "record",
                   "javaclass": "com.wm.util.Values", "rec_fields": rec["rec_fields"]})
        }
        "document" | "recref" | "record" => {
            let r = f
                .get("ref")
                .and_then(Value::as_str)
                .filter(|s| s.contains(':'))
                .ok_or_else(|| {
                    format!("field {name}: a document reference needs ref = \"folder:docType\"")
                })?;
            json!({"node_type": "record", "field_type": "recref", "rec_ref": r})
        }
        other => {
            return Err(format!(
                "field {name}: type \"{other}\" unknown (string, object, record, document)"
            ));
        }
    };
    field["field_name"] = json!(name);
    field["field_dim"] = json!(dim);
    field["nillable"] = json!("true");
    Ok(field)
}

/// The compiler diagnostics of a putSource answer, without javac's notes
/// about annotation processing (always printed on IS 12.1).
pub(crate) fn javac_diagnostics(msgs: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_note = false;
    for line in msgs.lines() {
        if line.starts_with("Note:") {
            in_note = true;
            continue;
        }
        if in_note && line.starts_with("  ") {
            continue;
        }
        in_note = false;
        if !line.trim().is_empty() {
            out.push(line.trim_end().to_string());
        }
    }
    out
}

/// The class record to send: what is stored, plus the requested imports
/// (merged: other services of the folder may need the stored ones) and the
/// shared code when given.
pub(crate) fn merged_class(stored: &Value, imports: &[String], shared: Option<&str>) -> Value {
    let mut class = Map::new();
    if let Some(o) = stored.as_object() {
        for k in CLASS_KEYS {
            if let Some(v) = o.get(*k).filter(|v| !v.is_null()) {
                class.insert((*k).to_string(), v.clone());
            }
        }
    }
    let mut all: Vec<String> = match class.get("imports") {
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        Some(Value::String(s)) if !s.is_empty() => vec![s.clone()],
        _ => Vec::new(),
    };
    for i in imports {
        let i = i
            .trim()
            .trim_start_matches("import ")
            .trim_end_matches(';')
            .trim();
        if !i.is_empty() && !all.iter().any(|x| x == i) {
            all.push(i.to_string());
        }
    }
    if !all.is_empty() {
        class.insert("imports".into(), json!(all));
    }
    if let Some(s) = shared {
        class.insert("shared".into(), json!(s));
    }
    class.entry("shared").or_insert(json!(""));
    class.insert("encodeutf8".into(), json!("true"));
    Value::Object(class)
}

fn split_service(name: &str) -> Result<(&str, &str), String> {
    match name.rsplit_once(':') {
        Some((f, s)) if !f.is_empty() && !s.is_empty() => Ok((f, s)),
        _ => Err(format!(
            "service must be \"folder.sub:name\", got \"{name}\""
        )),
    }
}

impl super::ISClient {
    /// `wm.server.ns:getSource`.
    async fn java_source(&self, service: &str) -> Result<Value, String> {
        let r = self
            .client
            .post(self.url("/invoke/wm.server.ns/getSource"))
            .json(&json!({"service": service}))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let text = super::read_checked(r).await?;
        serde_json::from_str(&text).map_err(|e| format!("getSource answer is not JSON: {e}"))
    }

    /// `wm.server.ns:putSource`; the answer carries ok / msgs / log.
    async fn java_put_source(
        &self,
        service: &str,
        method: &Value,
        class: &Value,
        compile: bool,
    ) -> Result<Value, String> {
        let r = self
            .client
            .post(self.url("/invoke/wm.server.ns/putSource"))
            .timeout(std::time::Duration::from_secs(300))
            .json(&json!({
                "service": service, "method": method, "class": class,
                "compile": if compile { "true" } else { "false" },
            }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let text = super::read_checked(r).await?;
        serde_json::from_str(&text).map_err(|e| format!("putSource answer is not JSON: {e}"))
    }

    /// The stored node of a service, refusing anything but a Java service.
    async fn java_node(&self, service: &str) -> Result<Option<Value>, String> {
        let node = self
            .node_get_json(service)
            .await?
            .get("node")
            .cloned()
            .unwrap_or(Value::Null);
        if node.is_null() {
            return Ok(None);
        }
        let t = node.get("svc_type").and_then(Value::as_str).unwrap_or("");
        if node.get("node_type").and_then(Value::as_str) != Some("service") || t != "java" {
            return Err(format!(
                "{service} exists and is not a Java service (node_type {}, svc_type {t})",
                node.get("node_type").and_then(Value::as_str).unwrap_or("?")
            ));
        }
        Ok(Some(node))
    }

    /// Code, folder-wide class parts and signature of a Java service.
    pub async fn java_service_get(&self, service: &str) -> Result<Value, String> {
        let (folder, _) = split_service(service)?;
        let node = self
            .java_node(service)
            .await?
            .ok_or_else(|| format!("{service} does not exist"))?;
        let src = self.java_source(service).await?;
        let class = src.get("class").cloned().unwrap_or(json!({}));
        let mut out = json!({
            "service": service,
            "package": node.get("node_pkg"),
            "body": src.pointer("/method/body"),
            "imports": class.get("imports").cloned().unwrap_or(json!([])),
            "shared": class.get("shared"),
            "class_note": format!(
                "imports and shared code belong to the folder {folder} (one Java class per folder): \
                 every Java service in it sees them"
            ),
            "signature": node.get("svc_sig"),
        });
        for k in ["extends", "implements"] {
            if let Some(v) = class.get(k).filter(|v| !v.is_null()) {
                out[k] = v.clone();
            }
        }
        if let Ok(ndf) = self.node_export_ndf(service).await
            && ndf.get("svc_subtype").is_none_or(Value::is_null)
        {
            out["warning"] = json!(
                "no svc_subtype stored: every compile of this folder fails (NPE \"subStr\") \
                     until the service is rewritten -- java_service_create with its signature fixes it"
            );
        }
        Ok(out)
    }

    /// Create or update a Java service and compile its folder.
    ///
    /// 1. A new service is created by put_node (serviceAdd java + putNode
    ///    with `svc_subtype`, which the compiler needs); an existing one is
    ///    rewritten through put_node only when the signature or comment
    ///    changes, or when its node.ndf lacks `svc_subtype`.
    /// 2. putSource with the body and the folder's class record (stored
    ///    imports kept, requested ones added; shared code replaced only when
    ///    given), compile = true.
    /// 3. A compile failure (HTTP 200, ok=false) is an error carrying the
    ///    javac diagnostics; the previous source is put back without
    ///    compiling, so the folder's .java stays compilable and the running
    ///    class is unchanged.
    /// 4. The locks taken on the service and its folder are given back.
    pub async fn java_service_write(&self, spec: JavaServiceSpec<'_>) -> Result<Value, String> {
        let service = spec.service.trim();
        let (folder, method_name) = split_service(service)?;
        let existing = self.java_node(service).await?;
        let created = existing.is_none();
        let folder_lock = self.node_lock_status(folder).await.ok();
        let svc_lock = if created {
            None
        } else {
            self.node_lock_status(service).await.ok()
        };
        // Compiling rewrites the folder's whole class: a direct putSource
        // leaves every Java service of the folder locked (lockingMode=full).
        // Remember the siblings' state to give back only what this call took.
        let mut siblings: Vec<(String, Option<i64>)> = Vec::new();
        for (name, ty) in self
            .services_under(spec.package, folder)
            .await
            .unwrap_or_default()
        {
            if ty == "java"
                && name != service
                && name.rsplit_once(':').map(|(f, _)| f) == Some(folder)
            {
                let st = self.node_lock_status(&name).await.ok();
                siblings.push((name, st));
            }
        }

        let outcome: Result<Value, String> = async {
            let mut result = json!({
                "status": if created { "created" } else { "updated" },
                "service": service,
                "package": spec.package,
            });

            // 1. node (signature, subtype, comment)
            let missing_subtype = match &existing {
                None => false,
                Some(_) => self
                    .node_export_ndf(service)
                    .await
                    .map(|n| n.get("svc_subtype").is_none_or(Value::is_null))
                    .unwrap_or(false),
            };
            if created || spec.signature.is_some() || spec.comment.is_some() || missing_subtype {
                let sig = match (&spec.signature, &existing) {
                    (Some(s), _) => s.clone(),
                    (None, Some(node)) => node.get("svc_sig").cloned().unwrap_or(Value::Null),
                    (None, None) => Value::Null,
                };
                let sig = if sig.is_null() {
                    json!({"sig_in": signature_record(&[])?, "sig_out": signature_record(&[])?})
                } else {
                    sig
                };
                let mut node = json!({
                    "node_nsName": service, "node_pkg": spec.package, "node_type": "service",
                    "svc_type": "java", "svc_subtype": "default", "svc_sigtype": "java 3.5",
                    "svc_sig": sig,
                });
                if let Some(c) = spec.comment {
                    node["node_comment"] = json!(c);
                }
                let written = self.put_node(&node, false, true).await?;
                if let Some(p) = written.get("preserved_properties") {
                    result["preserved_properties"] = p.clone();
                }
                result["signature"] = json!(if spec.signature.is_some() {
                    "written"
                } else if missing_subtype {
                    "rewritten (svc_subtype was missing)"
                } else {
                    "empty"
                });
            }

            // 2. code
            let stored = self.java_source(service).await?;
            let stored_class = stored.get("class").cloned().unwrap_or(json!({}));
            let stored_body = stored
                .pointer("/method/body")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let body = spec.body.map(str::to_string).unwrap_or_else(|| stored_body.clone());
            let method = json!({"name": method_name, "body": body, "encodeutf8": "true"});
            let class = merged_class(&stored_class, spec.imports, spec.shared);
            let put = self.java_put_source(service, &method, &class, spec.compile).await?;
            let ok = put.get("ok").and_then(Value::as_str) == Some("true")
                || put.get("ok") == Some(&Value::Bool(true));
            let diagnostics =
                javac_diagnostics(put.get("msgs").and_then(Value::as_str).unwrap_or(""));
            if spec.compile && !ok {
                let back = json!({"name": method_name, "body": stored_body, "encodeutf8": "true"});
                let rollback = match self
                    .java_put_source(service, &back, &merged_class(&stored_class, &[], None), false)
                    .await
                {
                    Ok(_) => "the previous source was put back (not recompiled): the running class is unchanged".to_string(),
                    Err(e) => format!("putting the previous source back FAILED ({e}): the folder's .java holds the broken code"),
                };
                return Err(serde_json::to_string_pretty(&json!({
                    "error": format!("{service}: javac failed, nothing new is running"),
                    "javac": diagnostics,
                    "rollback": rollback,
                    "hint": "line numbers refer to the folder's whole class (one class per folder); \
                             an error outside this method means another Java service of the folder \
                             does not compile",
                }))
                .unwrap_or_default());
            }
            result["compiled"] = json!(spec.compile);
            if !diagnostics.is_empty() {
                result["javac"] = json!(diagnostics);
            }
            if !spec.compile {
                result["note"] = json!(
                    "source saved, NOT compiled: the service keeps running its previous class \
                     (or is not operational if new) until the folder is compiled"
                );
            }

            // read back
            let after = self.java_source(service).await?;
            let stored_now = after.pointer("/method/body").and_then(Value::as_str).unwrap_or("");
            result["verification"] = json!({
                "status": if stored_now.trim() == body.trim() { "ok" } else { "mismatch" },
                "imports": after.pointer("/class/imports").cloned().unwrap_or(json!([])),
            });
            if stored_now.trim() != body.trim() {
                return Err(format!(
                    "{service}: putSource answered ok but the stored body differs from what was sent"
                ));
            }
            Ok(result)
        }
        .await;

        let outcome = match outcome {
            Ok(r) => Ok(r),
            Err(e) => Err(self.explain_subtype_npe(e, spec.package, folder).await),
        };
        let svc_lock_out = self.release_lock_taken(service, svc_lock).await;
        let folder_lock_out = self.release_lock_taken(folder, folder_lock).await;
        let mut locks = Map::new();
        for (who, m) in [(service, svc_lock_out), (folder, folder_lock_out)] {
            if let Some(v) = m.get("lock").or_else(|| m.get("lock_warning")) {
                locks.insert(who.to_string(), v.clone());
            }
        }
        for (name, before) in siblings {
            let m = self.release_lock_taken(&name, before).await;
            // Only report siblings this call actually locked.
            if let Some(v) = m
                .get("lock_warning")
                .or_else(|| m.get("lock").filter(|v| *v == "released"))
            {
                locks.insert(name, v.clone());
            }
        }
        match outcome {
            Ok(mut r) => {
                r["locks"] = Value::Object(locks);
                Ok(r)
            }
            Err(e) => Err(e),
        }
    }

    /// Name the sibling that breaks the folder's compile: `[ISS.0026.9106]`
    /// (a service without code) or the NPE `"subStr" is null` (a service
    /// with a source but no svc_subtype: serviceAdd + putSource).
    async fn explain_subtype_npe(&self, e: String, package: &str, folder: &str) -> String {
        // [ISS.0026.9106] No method <m> in class <folder>: after javac, IS
        // reloads the class and validates every Java service of the folder;
        // one created by serviceAdd and never given code has no method.
        if let Some(rest) = e.split("[ISS.0026.9106] No method ").nth(1) {
            let m = rest.split_whitespace().next().unwrap_or("?");
            return format!(
                "{folder}:{m} is a Java service without code (serviceAdd, never given a source): \
                 IS compiled the folder's class but refuses to load it while {folder}:{m} has no \
                 method. Run java_service_create on {folder}:{m} (with its body, or none for an \
                 empty one), then retry. IS said: {e}"
            );
        }
        if !e.contains("subStr") {
            return e;
        }
        let mut culprits = Vec::new();
        if let Ok(list) = self.services_under(package, folder).await {
            for (name, ty) in list {
                if ty != "java" || name.rsplit_once(':').map(|(f, _)| f) != Some(folder) {
                    continue;
                }
                if let Ok(ndf) = self.node_export_ndf(&name).await
                    && ndf.get("svc_subtype").is_none_or(Value::is_null)
                {
                    culprits.push(name);
                }
            }
        }
        format!(
            "the folder {folder} cannot be compiled: a Java service in it has no svc_subtype \
             (created by serviceAdd and never written with putNode): {}. Run java_service_create \
             on each of them (it rewrites the node), then retry. IS said: {e}",
            if culprits.is_empty() {
                "none found in this package".to_string()
            } else {
                culprits.join(", ")
            }
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_signature_fields_become_is_records() {
        let rec = signature_record(&[
            json!({"name": "name"}),
            json!({"name": "items", "type": "string", "dim": 1}),
            json!({"name": "payload", "type": "object"}),
            json!({"name": "order", "type": "record", "fields": [{"name": "id"}]}),
            json!({"name": "lines", "type": "document", "dim": "1", "ref": "a.docs:line"}),
            json!({"node_type": "field", "field_name": "raw", "field_type": "string", "field_dim": "0"}),
        ])
        .unwrap();
        assert_eq!(rec["javaclass"], "com.wm.util.Values");
        let f = rec["rec_fields"].as_array().unwrap();
        assert_eq!(f[0]["field_type"], "string");
        assert_eq!(f[0]["field_dim"], "0");
        assert_eq!(f[1]["field_dim"], "1");
        assert_eq!(f[2]["field_type"], "object");
        assert_eq!(f[3]["node_type"], "record");
        assert_eq!(f[3]["rec_fields"][0]["field_name"], "id");
        assert_eq!(f[4]["field_type"], "recref");
        assert_eq!(f[4]["rec_ref"], "a.docs:line");
        assert_eq!(f[5]["field_name"], "raw");
        assert!(signature_record(&[json!({"name": "x", "type": "int"})]).is_err());
        assert!(signature_record(&[json!({"name": "x", "dim": 3})]).is_err());
        assert!(signature_record(&[json!({"name": "x", "type": "document"})]).is_err());
    }

    #[test]
    fn javac_notes_are_dropped() {
        let msgs = "Note: Annotation processing is enabled because one or more processors were found\n  on the class path.\n  Use -proc:none to disable annotation processing.\n/x/java.java:53: error: illegal start of expression\n\t\tint x = ;\n\t\t        ^\n1 error\n";
        let d = javac_diagnostics(msgs);
        assert_eq!(d[0], "/x/java.java:53: error: illegal start of expression");
        assert_eq!(d.last().unwrap(), "1 error");
        assert_eq!(d.len(), 4);
    }

    #[test]
    fn class_imports_are_merged_and_shared_kept() {
        let stored = json!({"imports": ["java.util.UUID"], "shared": "static int n;", "encodeutf8": "false"});
        let c = merged_class(
            &stored,
            &["import java.util.List;".into(), "java.util.UUID".into()],
            None,
        );
        assert_eq!(c["imports"], json!(["java.util.UUID", "java.util.List"]));
        assert_eq!(c["shared"], "static int n;");
        assert_eq!(c["encodeutf8"], "true");
        let c = merged_class(&json!({"shared": null}), &[], Some("static int m;"));
        assert_eq!(c["shared"], "static int m;");
        assert!(c.get("imports").is_none());
    }
}
