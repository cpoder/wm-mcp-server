//! Complete stored node properties (`node.ndf`) and per-service audit settings.
//!
//! `wm.server.ns:getNode` serializes a node through `getAsData()`, a reduced
//! view: for a flow service it carries the signature, the flow tree and the
//! audit settings, but NOT stateless, caching, prefetch, cache_ttl,
//! retry_max/retry_interval, allowedHTTPMethods, svcInvkURLAlias, the circuit
//! breaker or the concurrency limits.
//!
//! What putNode does to an EXISTING service (IS 12.1, decompiled
//! `nsimpl._putNode` -> `svc.setValues(in)` -> `NSService.setValues`; put_node
//! always writes an existing node, since it creates the shell first):
//! - It RESETS, when absent: `auditoption` (0 = Never) and `auditsettings`
//!   (`NSService.init()` installs fresh defaults: start/stop off), plus
//!   `node_comment`, `is_public`, the validator options, `icontext_policy`,
//!   `pipeline_option`, the audit fields. A redeployed flow loses its audit
//!   configuration: that is the silent reset put_node now prevents by merging
//!   the stored node (only keys the caller did not send).
//! - It IGNORES, present or not: `stateless`, `caching`, `cache_ttl`,
//!   `prefetch`, `prefetch_level`, `retry_max`, `retry_interval`,
//!   `allowedHTTPMethods`, `check_internal_acls` (`NSService.setValues` never
//!   reads them; only `BaseService.setNodeValues`, used when a node is loaded
//!   from disk, does). Those runtime properties are written by
//!   `wm.server.services:serviceInfoSet` -- see [`RUNTIME_PROPS`].
//!
//! `wm.server.ns:exportNode` returns the node directory as a zip whose
//! `node.ndf` is `getNodeValues()`: the complete property set, in IS order.
//!
//! Audit semantics (verified by decompiling IS 12.1 `ServiceAuditLogger` and
//! `com.wm.lang.ns.AuditSettings`):
//! - `auditoption`: "0" Never, "1" Always, "2" When top-level service only
//!   (call stack depth 1). The Designer label order (Never / top-level /
//!   Always) does not match the numbers.
//! - `auditsettings`: `document_data` ("0" never, "1" on error, "2" always:
//!   include the pipeline), `startExecution`, `stopExecution`, `onError`.
//!   `AuditSettings.setFromData` reads them with a forward-only cursor
//!   (`IDataCursor.next(key)`), so they must be sent in exactly that order,
//!   as strings (a JSON number or boolean is a ClassCastException).
//! - The "Service Logger" level overrides all of this: `brief`/`verbose`
//!   audit every service, `perSvc` (default) applies each service's settings.

use serde_json::{Map, Value, json};
use std::io::Read;

/// Keys put_node never copies from the stored node: the node identity, and the
/// definition the caller owns (the flow tree). `svc_sig` / `svc_spec` are
/// handled as a pair in [`merge_missing_properties`].
const NOT_PRESERVED: &[&str] = &[
    "node_nsName",
    "node_pkg",
    "node_type",
    "svc_sig",
    "svc_spec",
    "flow",
    "UID",
    "LOCK_STATUS",
];

/// Service properties putNode never applies (see the module doc), with the
/// `wm.server.services:serviceInfoSet` input that writes each one and how its
/// node.ndf value is spelled.
pub(crate) const RUNTIME_PROPS: &[(&str, &str, PropKind)] = &[
    ("stateless", "stateless", PropKind::YesNo),
    ("caching", "cacheOn", PropKind::YesNo),
    ("cache_ttl", "cacheExpire", PropKind::Int),
    ("prefetch", "prefetchOn", PropKind::YesNo),
    ("prefetch_level", "prefetchLevel", PropKind::Int),
    ("retry_max", "retryMax", PropKind::Int),
    ("retry_interval", "retryInterval", PropKind::Int),
    (
        "check_internal_acls",
        "check_internal_acls",
        PropKind::YesNo,
    ),
    (
        "allowedHTTPMethods",
        "allowedHTTPMethods",
        PropKind::Methods,
    ),
    ("svcInvkURLAlias", "svcInvkURLAlias", PropKind::Text),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum PropKind {
    /// node.ndf "yes"/"no"; serviceInfoSet "true"/"false".
    YesNo,
    Int,
    /// A set of HTTP verbs (order and case do not matter).
    Methods,
    Text,
}

impl PropKind {
    /// Canonical form used to compare a requested and a stored value; None
    /// when the value cannot be read as this kind.
    fn canonical(self, v: &Value) -> Option<Value> {
        let text = || match v {
            Value::String(s) => Some(s.trim().to_string()),
            Value::Number(n) => Some(n.to_string()),
            Value::Bool(b) => Some(b.to_string()),
            _ => None,
        };
        match self {
            PropKind::YesNo => match text()?.to_ascii_lowercase().as_str() {
                "yes" | "true" | "1" => Some(Value::Bool(true)),
                "no" | "false" | "0" => Some(Value::Bool(false)),
                _ => None,
            },
            PropKind::Int => text()?.parse::<i64>().ok().map(|n| json!(n)),
            PropKind::Methods => {
                let mut m: Vec<String> = match v {
                    Value::Array(a) => a
                        .iter()
                        .map(|x| x.as_str().map(|s| s.trim().to_ascii_uppercase()))
                        .collect::<Option<Vec<_>>>()?,
                    Value::String(s) => s
                        .split(',')
                        .map(|x| x.trim().to_ascii_uppercase())
                        .filter(|x| !x.is_empty())
                        .collect(),
                    _ => return None,
                };
                m.sort();
                m.dedup();
                Some(json!(m))
            }
            PropKind::Text => text().map(Value::String),
        }
    }

    /// The value as serviceInfoSet expects it.
    fn service_info_value(self, canonical: &Value) -> Value {
        match (self, canonical) {
            (PropKind::YesNo, Value::Bool(b)) => json!(b.to_string()),
            (PropKind::Int, Value::Number(n)) => json!(n.to_string()),
            _ => canonical.clone(),
        }
    }
}

/// The stored runtime properties and audit of a service (node.ndf from
/// exportNode), in node.ndf spelling -- what getNode does not show.
pub(crate) fn stored_properties_view(ndf: &Value) -> Value {
    let mut out = Map::new();
    for (key, _, kind) in RUNTIME_PROPS {
        let v = match ndf.get(*key).filter(|v| !v.is_null()) {
            Some(v) => v.clone(),
            None if *kind == PropKind::Methods => json!("all (unset)"),
            None => continue,
        };
        out.insert((*key).to_string(), v);
    }
    out.insert("audit".into(), describe_audit(ndf));
    if let Some(c) = ndf.get("node_comment").filter(|v| !v.is_null()) {
        out.insert("node_comment".into(), c.clone());
    }
    Value::Object(out)
}

/// Every HTTP verb a service accepts when allowedHTTPMethods is unset.
const ALL_HTTP_METHODS: &[&str] = &[
    "DELETE", "GET", "HEAD", "OPTIONS", "PATCH", "POST", "PUT", "TRACE",
];

/// The runtime properties of `requested` (a put_node payload) whose value
/// differs from `stored` (node.ndf), as (ndf key, canonical requested value).
/// A value of the wrong kind is reported in the error list instead.
pub(crate) fn runtime_property_changes(
    requested: &Value,
    stored: &Value,
) -> (Vec<(&'static str, Value)>, Vec<String>) {
    let mut changes = Vec::new();
    let mut errors = Vec::new();
    for (key, _, kind) in RUNTIME_PROPS {
        let Some(v) = requested.get(*key).filter(|v| !v.is_null()) else {
            continue;
        };
        let Some(want) = kind.canonical(v) else {
            errors.push(format!("{key}: unreadable value {v}"));
            continue;
        };
        if stored_runtime_value(stored, key, *kind) != Some(want.clone()) {
            changes.push((*key, want));
        }
    }
    (changes, errors)
}

/// Canonical stored value of a runtime property (an absent allowedHTTPMethods
/// means every verb).
fn stored_runtime_value(stored: &Value, key: &str, kind: PropKind) -> Option<Value> {
    match stored.get(key).filter(|v| !v.is_null()) {
        Some(v) => kind.canonical(v),
        None if kind == PropKind::Methods => PropKind::Methods.canonical(&json!(ALL_HTTP_METHODS)),
        None => None,
    }
}

/// serviceInfoSet input that applies `changes` and restates everything that
/// service resets when absent (cacheOn, prefetchOn, allowedHTTPMethods,
/// svcInvkURLAlias, universalName, icontext_policy, xml_format, audit_level),
/// from the stored node.
pub(crate) fn service_info_set_input(
    service: &str,
    stored: &Value,
    changes: &[(&'static str, Value)],
) -> Value {
    let mut input = Map::new();
    input.insert("service".into(), json!(service));
    for (key, info_key, kind) in RUNTIME_PROPS {
        let value = changes
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
            .or_else(|| stored_runtime_value(stored, key, *kind));
        if let Some(v) = value {
            input.insert((*info_key).into(), kind.service_info_value(&v));
        }
    }
    for (ndf_key, info_key) in [
        ("icontext_policy", "icontext_policy"),
        ("xml_format", "xml_format"),
        ("audit_level", "audit_level"),
        ("svc_universal_name", "universalName"),
    ] {
        if let Some(v) = stored.get(ndf_key).filter(|v| !v.is_null()) {
            input.insert(info_key.into(), v.clone());
        }
    }
    Value::Object(input)
}

/// Copy into `payload` every stored property the caller did not send, and
/// return the copied keys. Runtime properties ([`RUNTIME_PROPS`]) are not
/// copied: putNode ignores them, so IS keeps them anyway. The caller's keys always win. The signature is a
/// pair: a payload with `svc_sig` or `svc_spec` keeps its own; a payload with
/// neither keeps the stored one (setNodeValues would install an empty
/// signature). Null stored values are skipped: they carry nothing.
pub(crate) fn merge_missing_properties(payload: &mut Value, stored: &Value) -> Vec<String> {
    let (Some(p), Some(s)) = (payload.as_object_mut(), stored.as_object()) else {
        return Vec::new();
    };
    let mut kept = Vec::new();
    if !p.contains_key("svc_sig") && !p.contains_key("svc_spec") {
        for k in ["svc_spec", "svc_sig"] {
            if let Some(v) = s.get(k).filter(|v| !v.is_null()) {
                p.insert(k.to_string(), v.clone());
                kept.push(k.to_string());
            }
        }
    }
    for (k, v) in s {
        if NOT_PRESERVED.contains(&k.as_str())
            || RUNTIME_PROPS.iter().any(|(r, _, _)| r == k)
            || p.contains_key(k)
            || v.is_null()
        {
            continue;
        }
        p.insert(k.clone(), v.clone());
        kept.push(k.clone());
    }
    kept
}

/// Decode the `zipdata` of `wm.server.ns:exportNode` (base64 zip of the node
/// directory) and return its `node.ndf` as JSON.
pub(crate) fn ndf_from_export_zip(zip_b64: &str) -> Result<Value, String> {
    use base64::{Engine, prelude::BASE64_STANDARD};
    let compact: String = zip_b64.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = BASE64_STANDARD
        .decode(compact)
        .map_err(|e| format!("exportNode zipdata is not base64: {e}"))?;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|e| format!("exportNode zipdata is not a zip: {e}"))?;
    let mut file = archive
        .by_name("node.ndf")
        .map_err(|e| format!("no node.ndf in the exported node: {e}"))?;
    let mut xml = String::new();
    file.read_to_string(&mut xml)
        .map_err(|e| format!("cannot read node.ndf: {e}"))?;
    super::idata_xml::idata_xml_to_json(&xml)
}

// ── Audit settings ──────────────────────────────────────────────────────

/// Requested audit configuration of a service, in IS terms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AuditTarget {
    /// "0" never, "1" always, "2" top-level only.
    pub option: &'static str,
    pub start: bool,
    pub stop: bool,
    pub error: bool,
    /// "0" never, "1" on error, "2" always.
    pub document: &'static str,
}

impl AuditTarget {
    /// Build from the tool's vocabulary. Defaults: always, log on error +
    /// success + start, pipeline never -- the configuration the IBM E2E
    /// Monitoring agent needs before it emits a span for a service.
    pub(crate) fn from_params(
        enable: Option<&str>,
        log_on: Option<&str>,
        include_pipeline: Option<&str>,
    ) -> Result<Self, String> {
        let option = match enable
            .unwrap_or("always")
            .trim()
            .to_ascii_lowercase()
            .replace(['-', ' '], "_")
            .as_str()
        {
            "never" | "0" | "off" => "0",
            "always" | "1" | "on" => "1",
            "top_level" | "toplevel" | "2" | "when_top_level_service_only" => "2",
            other => {
                return Err(format!(
                    "enable must be \"never\", \"always\" or \"top_level\" (got \"{other}\")"
                ));
            }
        };
        let (start, stop, error) = match log_on
            .unwrap_or("error_success_start")
            .trim()
            .to_ascii_lowercase()
            .replace(['-', ' ', ','], "_")
            .as_str()
        {
            "error" | "error_only" => (false, false, true),
            "error_success" | "error_and_success" => (false, true, true),
            "error_success_start" | "error_success_and_start" | "all" => (true, true, true),
            other => {
                return Err(format!(
                    "log_on must be \"error\", \"error_success\" or \"error_success_start\" (got \"{other}\")"
                ));
            }
        };
        let document = match include_pipeline
            .unwrap_or("never")
            .trim()
            .to_ascii_lowercase()
            .replace(['-', ' '], "_")
            .as_str()
        {
            "never" | "0" => "0",
            "on_error" | "on_errors_only" | "onerror" | "1" => "1",
            "always" | "2" => "2",
            other => {
                return Err(format!(
                    "include_pipeline must be \"never\", \"on_error\" or \"always\" (got \"{other}\")"
                ));
            }
        };
        Ok(Self {
            option,
            start,
            stop,
            error,
            document,
        })
    }

    /// `auditsettings` in the order `AuditSettings.setFromData` reads it.
    pub(crate) fn settings_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("document_data".into(), json!(self.document));
        m.insert("startExecution".into(), json!(self.start.to_string()));
        m.insert("stopExecution".into(), json!(self.stop.to_string()));
        m.insert("onError".into(), json!(self.error.to_string()));
        Value::Object(m)
    }

    /// Whether the stored properties already carry this configuration.
    pub(crate) fn matches(&self, stored: &Value) -> bool {
        let s = StoredAudit::read(stored);
        s.option == self.option
            && s.start == self.start
            && s.stop == self.stop
            && s.error == self.error
            && s.document == self.document
    }
}

/// Audit configuration as stored on a node (node.ndf or getNode values).
#[derive(Debug, Clone, PartialEq, Eq)]
struct StoredAudit {
    option: String,
    start: bool,
    stop: bool,
    error: bool,
    document: String,
}

fn as_text(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

impl StoredAudit {
    fn read(node: &Value) -> Self {
        let settings = node.get("auditsettings");
        let flag = |key: &str, default: bool| {
            as_text(settings.and_then(|s| s.get(key)))
                .map(|t| t.eq_ignore_ascii_case("true"))
                .unwrap_or(default)
        };
        Self {
            option: as_text(node.get("auditoption")).unwrap_or_else(|| "0".into()),
            start: flag("startExecution", false),
            stop: flag("stopExecution", false),
            // AuditSettings defaults errorAudit to true.
            error: flag("onError", true),
            document: as_text(settings.and_then(|s| s.get("document_data")))
                .unwrap_or_else(|| "0".into()),
        }
    }
}

/// Human-readable audit configuration of a node, in the tool vocabulary,
/// plus `e2e_traced`: auditoption Always with start, success and error
/// logging -- the condition the IBM E2E Monitoring agent (12.1,
/// CustomTracingConditionCheck) checks before it emits a span for a service.
pub(crate) fn describe_audit(node: &Value) -> Value {
    let s = StoredAudit::read(node);
    let enable = match s.option.as_str() {
        "0" => "never",
        "1" => "always",
        "2" => "top_level",
        _ => "unknown",
    };
    let log_on = match (s.start, s.stop, s.error) {
        (false, false, true) => "error",
        (false, true, true) => "error_success",
        (true, true, true) => "error_success_start",
        (false, false, false) => "nothing",
        _ => "custom",
    };
    let include_pipeline = match s.document.as_str() {
        "0" => "never",
        "1" => "on_error",
        "2" => "always",
        _ => "unknown",
    };
    json!({
        "enable": enable,
        "log_on": log_on,
        "include_pipeline": include_pipeline,
        "auditoption": s.option,
        "auditsettings": {
            "document_data": s.document,
            "startExecution": s.start.to_string(),
            "stopExecution": s.stop.to_string(),
            "onError": s.error.to_string(),
        },
        "e2e_traced": s.option == "1" && s.start && s.stop && s.error,
    })
}

/// Keys whose value differs between two stored property sets (added,
/// removed or changed), ignoring the keys in `ignore` and `node_hints`, where
/// recent servers note who wrote the node last and when.
pub(crate) fn property_drift(before: &Value, after: &Value, ignore: &[&str]) -> Vec<String> {
    let empty = Map::new();
    let b = before.as_object().unwrap_or(&empty);
    let a = after.as_object().unwrap_or(&empty);
    let mut keys: Vec<&String> = b.keys().chain(a.keys()).collect();
    keys.sort();
    keys.dedup();
    keys.into_iter()
        .filter(|k| *k != "node_hints" && !ignore.contains(&k.as_str()))
        .filter(|k| {
            let bv = b.get(*k).filter(|v| !v.is_null());
            let av = a.get(*k).filter(|v| !v.is_null());
            bv != av
        })
        .cloned()
        .collect()
}

// ── Client calls ───────────────────────────────────────────────────────

impl super::ISClient {
    /// Apply the runtime properties of a put_node payload that putNode
    /// ignored (stateless, caching, retry, allowedHTTPMethods...), through
    /// `wm.server.services:serviceInfoSet`, then read the node back. None when
    /// the payload asks for nothing that differs from what is stored.
    pub(crate) async fn apply_runtime_properties(
        &self,
        name: &str,
        requested: &Value,
    ) -> Result<Option<Value>, String> {
        if !RUNTIME_PROPS
            .iter()
            .any(|(k, _, _)| requested.get(*k).is_some())
        {
            return Ok(None);
        }
        let before = self.node_export_ndf(name).await?;
        let (changes, errors) = runtime_property_changes(requested, &before);
        if !errors.is_empty() {
            return Err(errors.join("; "));
        }
        if changes.is_empty() {
            return Ok(None);
        }
        let input = service_info_set_input(name, &before, &changes);
        let answer = self
            .invoke_post("wm.server.services:serviceInfoSet", &input)
            .await?;
        let after = self.node_export_ndf(name).await?;
        let (left, _) = runtime_property_changes(requested, &after);
        let changed: Vec<&str> = changes.iter().map(|(k, _)| *k).collect();
        if !left.is_empty() {
            let keys: Vec<&str> = left.iter().map(|(k, _)| *k).collect();
            return Err(format!(
                "serviceInfoSet did not store {} (answer: {}); the flow itself was written",
                keys.join(", "),
                answer
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("none")
            ));
        }
        // serviceInfoSet always attaches a (disabled) concurrency-limit record
        // to a service that had none: expected, not worth reporting.
        let mut ignore: Vec<&str> = RUNTIME_PROPS.iter().map(|(k, _, _)| *k).collect();
        if before.get("concurrentrequestlimitsettings").is_none() {
            ignore.push("concurrentrequestlimitsettings");
        }
        let drift = property_drift(&before, &after, &ignore);
        let mut report = json!({
            "applied": changed,
            "via": "wm.server.services:serviceInfoSet (putNode ignores these properties)",
        });
        if !drift.is_empty() {
            report["other_changes"] = json!(drift);
        }
        Ok(Some(report))
    }

    /// The node's complete stored properties: `node.ndf` out of
    /// `wm.server.ns:exportNode` (getNode leaves most service properties out).
    pub(crate) async fn node_export_ndf(&self, name: &str) -> Result<Value, String> {
        let r = self
            .client
            .get(self.url("/invoke/wm.server.ns/exportNode"))
            .query(&[("nodename", name)])
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let text = super::read_checked(r).await?;
        let v: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        let zip = v
            .get("zipdata")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("exportNode returned no zipdata for {name}"))?;
        ndf_from_export_zip(zip)
    }

    /// Service names (`folder:name`) under a package or one of its folders,
    /// recursively, with their svc_type. `folder` empty = whole package.
    pub(crate) async fn services_under(
        &self,
        package: &str,
        folder: &str,
    ) -> Result<Vec<(String, String)>, String> {
        let mut out = Vec::new();
        let mut pending = vec![folder.to_string()];
        let mut seen = std::collections::HashSet::new();
        while let Some(f) = pending.pop() {
            if !seen.insert(f.clone()) {
                continue;
            }
            let listing = self.node_list(package, &f).await?;
            for n in listing
                .get("nodeList")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let Some(name) = n.get("node_nsName").and_then(Value::as_str) else {
                    continue;
                };
                // Folders of other packages show up when they share a parent.
                if n.get("node_pkg")
                    .and_then(Value::as_str)
                    .is_some_and(|p| p != package)
                {
                    continue;
                }
                let node_type = n
                    .get("node_type")
                    .and_then(|t| t.get("type_name").or(Some(t)))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                match node_type {
                    "interface" => pending.push(name.to_string()),
                    "service" => out.push((
                        name.to_string(),
                        n.get("svc_type")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    )),
                    _ => {}
                }
            }
        }
        out.sort();
        Ok(out)
    }

    /// Audit configuration of one service, read from its stored properties.
    pub(crate) async fn service_audit_read(&self, name: &str) -> Value {
        match self.node_export_ndf(name).await {
            Ok(stored) => {
                let mut v = describe_audit(&stored);
                v["service"] = json!(name);
                v["svc_type"] = stored.get("svc_type").cloned().unwrap_or(Value::Null);
                v
            }
            Err(e) => json!({"service": name, "error": e}),
        }
    }

    /// Set the audit configuration of one flow service. putNode is the only
    /// write path for auditoption/auditsettings (serviceInfoSet only touches
    /// the legacy audit_level) and it replaces the whole node, so the node is
    /// rebuilt from its stored properties + its flow tree, written, then read
    /// back: the audit values must have been kept and no other property may
    /// have moved (`drift`). Errors are reported in the returned object.
    pub(crate) async fn service_audit_apply(
        &self,
        name: &str,
        target: &AuditTarget,
        dry_run: bool,
    ) -> Value {
        let stored = match self.node_export_ndf(name).await {
            Ok(v) => v,
            Err(e) => return json!({"service": name, "status": "failed", "error": e}),
        };
        let before = describe_audit(&stored);
        let svc_type = stored
            .get("svc_type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if svc_type != "flow" {
            return json!({
                "service": name,
                "status": "skipped",
                "reason": format!(
                    "svc_type \"{svc_type}\": only flow services are rewritten (the write \
                     goes through putNode, which replaces the whole node)"
                ),
                "audit": before,
            });
        }
        if target.matches(&stored) {
            return json!({"service": name, "status": "unchanged", "audit": before});
        }
        if dry_run {
            return json!({
                "service": name,
                "status": "would_update",
                "before": before,
                "after": describe_audit(&json!({
                    "auditoption": target.option,
                    "auditsettings": target.settings_json(),
                })),
            });
        }
        let current = match self.node_get_xml(name).await {
            Ok(v) => v,
            Err(e) => return json!({"service": name, "status": "failed", "error": e}),
        };
        let node = current.get("node").cloned().unwrap_or(Value::Null);
        let flow = node.get("flow").cloned().unwrap_or(Value::Null);
        if !flow.get("nodes").is_some_and(Value::is_array) && flow.get("nodes").is_some() {
            return json!({
                "service": name,
                "status": "failed",
                "error": "getNode did not return the flow tree (flow.nodes is not an array); \
                          refusing to rewrite the service",
            });
        }
        let pkg = node
            .get("node_pkg")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if pkg.is_empty() || flow.is_null() {
            return json!({
                "service": name,
                "status": "failed",
                "error": "getNode returned no package or no flow for this service",
            });
        }
        let mut payload = Map::new();
        payload.insert("node_nsName".into(), json!(name));
        payload.insert("node_pkg".into(), json!(pkg));
        payload.insert("node_type".into(), json!("service"));
        for k in ["svc_type", "svc_subtype", "svc_sigtype"] {
            if let Some(v) = stored.get(k) {
                payload.insert(k.into(), v.clone());
            }
        }
        payload.insert("flow".into(), flow);
        payload.insert("auditoption".into(), json!(target.option));
        payload.insert("auditsettings".into(), target.settings_json());
        let payload = Value::Object(payload);
        let written = match self.put_node(&payload, true, true).await {
            Ok(v) => v,
            Err(e) => return json!({"service": name, "status": "failed", "error": e}),
        };
        let after_props = match self.node_export_ndf(name).await {
            Ok(v) => v,
            Err(e) => {
                return json!({
                    "service": name,
                    "status": "failed",
                    "error": format!("written, but the node could not be read back: {e}"),
                });
            }
        };
        let after = describe_audit(&after_props);
        if !target.matches(&after_props) {
            return json!({
                "service": name,
                "status": "failed",
                "error": "putNode answered OK but the stored audit settings differ from the request",
                "before": before,
                "after": after,
            });
        }
        let drift = property_drift(&stored, &after_props, &["auditoption", "auditsettings"]);
        let mut report = json!({
            "service": name,
            "status": "updated",
            "before": before,
            "after": after,
            "flow_verification": written.get("verification").cloned().unwrap_or(Value::Null),
        });
        if !drift.is_empty() {
            report["drift"] = json!(drift);
            report["warning"] = json!(
                "other stored properties changed during the rewrite; compare them with node_get / \
                 service_settings and fix them if needed"
            );
        }
        report
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_changes_compare_canonical_values() {
        let stored = json!({"stateless": "yes", "caching": "no", "retry_max": "0",
                            "allowedHTTPMethods": ["GET", "POST"]});
        let requested = json!({"stateless": "no", "caching": false, "retry_max": 0,
                               "allowedHTTPMethods": ["post", "get"], "flow": {}});
        let (changes, errors) = runtime_property_changes(&requested, &stored);
        assert!(errors.is_empty());
        assert_eq!(changes, vec![("stateless", json!(false))]);
        // absent allowedHTTPMethods = every verb
        let (changes, _) =
            runtime_property_changes(&json!({"allowedHTTPMethods": ["GET"]}), &json!({}));
        assert_eq!(changes, vec![("allowedHTTPMethods", json!(["GET"]))]);
        let (_, errors) = runtime_property_changes(&json!({"retry_max": "two"}), &json!({}));
        assert_eq!(errors.len(), 1);
    }

    #[test]
    fn service_info_input_restates_what_it_would_reset() {
        let stored = json!({"stateless": "yes", "caching": "yes", "cache_ttl": "30",
                            "prefetch": "no", "icontext_policy": "$null",
                            "svcInvkURLAlias": "hello", "audit_level": "off",
                            "svc_universal_name": {"svc_namespace": "urn:x", "svc_local_name": "h"}});
        let input = service_info_set_input("a.b:c", &stored, &[("stateless", json!(false))]);
        assert_eq!(input["service"], "a.b:c");
        assert_eq!(input["stateless"], "false");
        assert_eq!(
            input["cacheOn"], "true",
            "absent cacheOn would disable the cache"
        );
        assert_eq!(input["cacheExpire"], "30");
        assert_eq!(input["prefetchOn"], "false");
        assert_eq!(input["svcInvkURLAlias"], "hello");
        assert_eq!(input["icontext_policy"], "$null");
        assert_eq!(input["universalName"]["svc_local_name"], "h");
        assert_eq!(
            input["allowedHTTPMethods"],
            json!(ALL_HTTP_METHODS),
            "absent allowedHTTPMethods would reset to every verb anyway"
        );
    }

    #[test]
    fn stored_view_shows_runtime_properties_and_audit() {
        let ndf = json!({"stateless": "no", "retry_max": "2", "auditoption": "1",
                         "auditsettings": {"document_data": "0", "startExecution": "true",
                                           "stopExecution": "true", "onError": "true"}});
        let v = stored_properties_view(&ndf);
        assert_eq!(v["stateless"], "no");
        assert_eq!(v["retry_max"], "2");
        assert_eq!(v["allowedHTTPMethods"], "all (unset)");
        assert_eq!(v["audit"]["e2e_traced"], true);
        assert!(v.get("caching").is_none());
    }

    #[test]
    fn merge_skips_runtime_properties() {
        let mut payload = json!({"node_nsName": "a:b", "flow": {}});
        let stored = json!({"stateless": "no", "auditoption": "1", "retry_max": "2"});
        let kept = merge_missing_properties(&mut payload, &stored);
        assert_eq!(kept, vec!["auditoption"]);
        assert!(payload.get("stateless").is_none());
    }

    #[test]
    fn caller_keys_win_and_stored_properties_fill_the_gaps() {
        let mut payload = json!({
            "node_nsName": "a.b:c", "node_pkg": "P", "node_type": "service",
            "svc_type": "flow", "svc_sig": {"sig_in": {}}, "stateless": "no",
            "flow": {"type": "ROOT", "nodes": []}
        });
        let stored = json!({
            "svc_type": "flow", "svc_sig": {"old": true}, "svc_spec": null,
            "stateless": "yes", "caching": "yes", "cache_ttl": "30",
            "auditoption": "1",
            "auditsettings": {"document_data": "0", "startExecution": "true",
                              "stopExecution": "true", "onError": "true"},
            "auditfields_input": null, "node_nsName": "x:y"
        });
        let kept = merge_missing_properties(&mut payload, &stored);
        // caching / cache_ttl are runtime properties: putNode ignores them, IS
        // keeps the stored values without any help.
        assert_eq!(kept, vec!["auditoption", "auditsettings"]);
        assert_eq!(payload["stateless"], "no", "the caller's value wins");
        assert_eq!(
            payload["svc_sig"],
            json!({"sig_in": {}}),
            "the caller's signature wins"
        );
        assert_eq!(payload["node_nsName"], "a.b:c");
        assert!(
            payload.get("auditfields_input").is_none(),
            "nulls are not copied"
        );
        // Insertion order: the stored audit settings keep IS's cursor order.
        let keys: Vec<&String> = payload["auditsettings"]
            .as_object()
            .unwrap()
            .keys()
            .collect();
        assert_eq!(
            keys,
            [
                "document_data",
                "startExecution",
                "stopExecution",
                "onError"
            ]
        );
    }

    #[test]
    fn stored_signature_is_kept_only_when_the_payload_has_none() {
        let mut payload = json!({"node_nsName": "a:b", "flow": {}});
        let stored = json!({"svc_sig": {"sig_in": {"x": 1}}, "svc_spec": "a:spec"});
        let kept = merge_missing_properties(&mut payload, &stored);
        assert!(kept.contains(&"svc_sig".to_string()) && kept.contains(&"svc_spec".to_string()));
        let mut payload = json!({"svc_sig": {"mine": true}});
        merge_missing_properties(&mut payload, &stored);
        assert!(
            payload.get("svc_spec").is_none(),
            "a stored spec would override the new svc_sig"
        );
    }

    #[test]
    fn audit_target_maps_the_designer_vocabulary_to_is_values() {
        let t = AuditTarget::from_params(None, None, None).unwrap();
        assert_eq!(
            (t.option, t.start, t.stop, t.error, t.document),
            ("1", true, true, true, "0")
        );
        let t =
            AuditTarget::from_params(Some("top-level"), Some("error"), Some("on_error")).unwrap();
        assert_eq!(
            (t.option, t.start, t.stop, t.error, t.document),
            ("2", false, false, true, "1")
        );
        let t =
            AuditTarget::from_params(Some("never"), Some("error_success"), Some("always")).unwrap();
        assert_eq!(
            (t.option, t.start, t.stop, t.document),
            ("0", false, true, "2")
        );
        assert!(AuditTarget::from_params(Some("sometimes"), None, None).is_err());
        assert!(AuditTarget::from_params(None, Some("start"), None).is_err());
    }

    #[test]
    fn audit_settings_are_strings_in_cursor_order() {
        let t = AuditTarget::from_params(None, None, None).unwrap();
        let s = t.settings_json();
        let keys: Vec<&String> = s.as_object().unwrap().keys().collect();
        assert_eq!(
            keys,
            [
                "document_data",
                "startExecution",
                "stopExecution",
                "onError"
            ]
        );
        assert!(s.as_object().unwrap().values().all(Value::is_string));
        assert_eq!(
            serde_json::to_string(&s).unwrap(),
            r#"{"document_data":"0","startExecution":"true","stopExecution":"true","onError":"true"}"#
        );
    }

    #[test]
    fn describe_audit_reads_stored_values_and_flags_e2e() {
        let stored = json!({"auditoption": "1", "auditsettings": {
            "document_data": "0", "startExecution": "true", "stopExecution": "true", "onError": "true"}});
        let d = describe_audit(&stored);
        assert_eq!(d["enable"], "always");
        assert_eq!(d["log_on"], "error_success_start");
        assert_eq!(d["e2e_traced"], true);
        // "2" is top-level only: nested services are not audited, no span.
        let stored = json!({"auditoption": "2", "auditsettings": {
            "document_data": "0", "startExecution": "true", "stopExecution": "true", "onError": "true"}});
        let d = describe_audit(&stored);
        assert_eq!(d["enable"], "top_level");
        assert_eq!(d["e2e_traced"], false);
        // Missing settings: IS defaults (never, error only).
        let d = describe_audit(&json!({}));
        assert_eq!(d["enable"], "never");
        assert_eq!(d["log_on"], "error");
        assert!(
            !AuditTarget::from_params(None, None, None)
                .unwrap()
                .matches(&stored)
        );
    }

    #[test]
    fn drift_lists_changed_added_and_removed_keys() {
        let before = json!({"stateless": "yes", "caching": "no", "auditoption": "0", "a": null,
            "node_hints": {"lastModifiedDate": "2026-12-28T02:15:00Z"}});
        let after = json!({"stateless": "no", "auditoption": "1", "retry_max": "0",
            "node_hints": {"lastModifiedDate": "2026-12-28T02:16:00Z"}});
        let d = property_drift(&before, &after, &["auditoption"]);
        assert_eq!(d, vec!["caching", "retry_max", "stateless"]);
    }

    #[test]
    fn export_zip_round_trip() {
        use base64::{Engine, prelude::BASE64_STANDARD};
        use std::io::Write;
        let ndf = r#"<?xml version="1.0" encoding="UTF-8"?>
<Values version="2.0">
  <value name="svc_type">flow</value>
  <value name="stateless">yes</value>
  <value name="auditoption">1</value>
  <record name="auditsettings" javaclass="com.wm.util.Values">
    <value name="document_data">0</value>
    <value name="startExecution">true</value>
    <value name="stopExecution">true</value>
    <value name="onError">true</value>
  </record>
  <array name="allowedHTTPMethods" type="value" depth="1">
    <value>GET</value>
    <value>POST</value>
  </array>
</Values>
"#;
        let mut buf = Vec::new();
        {
            let mut w = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            let opts = zip::write::SimpleFileOptions::default();
            w.start_file("flow.xml", opts).unwrap();
            w.write_all(b"<FLOW/>").unwrap();
            w.start_file("node.ndf", opts).unwrap();
            w.write_all(ndf.as_bytes()).unwrap();
            w.finish().unwrap();
        }
        let b64 = BASE64_STANDARD.encode(&buf);
        // IS may wrap base64; whitespace must not matter.
        let wrapped: String = b64
            .as_bytes()
            .chunks(76)
            .map(|c| std::str::from_utf8(c).unwrap())
            .collect::<Vec<_>>()
            .join("\r\n");
        let v = ndf_from_export_zip(&wrapped).unwrap();
        assert_eq!(v["stateless"], "yes");
        assert_eq!(v["allowedHTTPMethods"], json!(["GET", "POST"]));
        assert_eq!(describe_audit(&v)["e2e_traced"], true);
        let keys: Vec<&String> = v.as_object().unwrap().keys().collect();
        assert_eq!(keys[0], "svc_type", "IS order is preserved");
        assert!(ndf_from_export_zip("not base64!").is_err());
    }
}
