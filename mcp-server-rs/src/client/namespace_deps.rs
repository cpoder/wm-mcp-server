//! Namespace dependency tools (`wm.server.ns.dependency:*`). Inputs and
//! answers verified on IS 11.1 / 12.1 by decompiling WmRoot
//! (`wm.server.ns.dependency`, `NSFilter`) and probing a sandbox package:
//!
//! - getDependents / getReferences / getUnresolvedReferences take
//!   `nodes: [{node, packageName?}]` (NOT `nsName`: without `nodes` they die
//!   with a NullPointerException) and answer `results{<node>: tree}`,
//!   `successfulNodes`, `failedNodes`, `errors`. A node that does not exist
//!   is skipped silently; a node nobody uses gets no `results` entry.
//! - getUnresolved(References) throws a NullPointerException
//!   (`ReferenceData.hasReferences()`) for a node whose references all
//!   resolve: that error means "nothing unresolved".
//! - search takes `filter: {package, nsname, type}` (regexes: `nsname` is
//!   searched inside the name, `package` must match the whole package name).
//!   WmRoot nodes come back whatever the filter, so results are filtered
//!   again here.
//! - changeNSName(oldName, newName, targetpkg?, updateReferences) renames or
//!   moves a node through wm.server.ns:moveNode and rewrites every reference
//!   to it (INVOKE targets, signature rec_refs, typed map paths). It CREATES
//!   missing target folders, refuses an existing target ([ISS.0085.9202]),
//!   dies with a NullPointerException on a folder (no package), and answers
//!   `STATUS: "false"` without changing anything when a dependent is locked
//!   by another user or by the system.
//! - Every `%name%` of a MAPSET with global variable substitution
//!   (`globalVariables: "true"`) comes back as a reference `globalVar_<name>`
//!   (type `interface`, no path), ALWAYS with status `unresolved`, even when
//!   the global variable exists. `<name>` may be a pipeline path
//!   (`globalVar_events/domain/id`). At run time (IS 12.1): with pipeline
//!   substitution on as well, the pipeline value wins over a global variable
//!   of the same name; a name found in neither fails the step with
//!   `[ISC.0049.9031] Global Variable <name> does not exist`, which is also
//!   what a missing global variable does in a global-only MAPSET.

use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// The package whose nodes IS's dependency search returns whatever the filter.
const UNFILTERED_PACKAGE: &str = "WmRoot";
const MAX_DEPTH: usize = 64;
/// How IS names a `%name%` global variable substitution in dependency trees.
pub(crate) const GLOBAL_VAR_PREFIX: &str = "globalVar_";
/// What a folder left behind by a package deletion is (verified on IS 12.1).
pub(crate) const LINGERING_FOLDER: &str = "a folder owned by no package any more (IS keeps a deleted package's folders in memory, empty, until it restarts; nothing is on disk). It is harmless and folder_create in a package reuses it; deleteNode cannot remove it as it is, but once folder_create has given it a package again, node_delete with that package removes it (unless an orphan subfolder is left under it)";
/// Callers listed per unresolved reference before the list is cut.
const MAX_REACHED_FROM: usize = 25;

/// node_type accepted by ns_dep_search -> NSFilter `type`.
pub(crate) fn search_type(t: &str) -> Result<&'static str, String> {
    match t.trim().to_ascii_lowercase().as_str() {
        "service" | "services" => Ok("service"),
        "flow" | "flow_service" | "service_flow" => Ok("service_flow"),
        "java" | "java_service" | "service_java" => Ok("service_java"),
        "record" | "document" | "document_type" | "doctype" | "doc_type" => Ok("record"),
        "specification" | "spec" => Ok("specification"),
        other => Err(format!(
            "unknown node_type '{other}': use service, flow, java, document_type or specification"
        )),
    }
}

/// A regex matching `text` literally (punctuation escaped).
pub(crate) fn literal_pattern(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for ch in text.chars() {
        if ch.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

/// A regex matching `text` literally and case-insensitively without relying
/// on `(?i)` (IS compiles these with its own regex engine): letters become
/// `[aA]` classes.
pub(crate) fn literal_ci_pattern(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 4);
    for ch in text.chars() {
        if ch.is_ascii_alphabetic() {
            out.push('[');
            out.push(ch.to_ascii_lowercase());
            out.push(ch.to_ascii_uppercase());
            out.push(']');
        } else {
            if ch.is_ascii_punctuation() {
                out.push('\\');
            }
            out.push(ch);
        }
    }
    out
}

/// "Pkg/folder:name" -> (Some("Pkg"), "folder:name"): the dependency
/// services prefix node names with their package.
pub(crate) fn split_package(full: &str) -> (Option<&str>, &str) {
    // `globalVar_events/domain/id` is a variable path, not "Package/node".
    if full.starts_with(GLOBAL_VAR_PREFIX) {
        return (None, full);
    }
    match full.split_once('/') {
        Some((pkg, rest))
            if !pkg.is_empty() && !pkg.contains(['.', ':']) && !rest.contains('/') =>
        {
            (Some(pkg), rest)
        }
        _ => (None, full),
    }
}

/// `globalVar_X` -> `X`.
pub(crate) fn global_var_name(reference: &str) -> Option<&str> {
    reference
        .strip_prefix(GLOBAL_VAR_PREFIX)
        .filter(|n| !n.is_empty())
}

/// How a `%name%` is substituted by the MAPSETs of one flow.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct VarUse {
    /// In a MAPSET that substitutes global variables only.
    pub global_only: bool,
    /// In a MAPSET that substitutes pipeline AND global variables.
    pub with_pipeline: bool,
}

fn flag_on(v: &Value, key: &str) -> bool {
    v.as_object().is_some_and(|o| {
        o.iter().any(|(k, val)| {
            k.eq_ignore_ascii_case(key) && val.as_str().is_some_and(|s| s.trim() == "true")
        })
    })
}

/// For each `%name%` of `names`, how the MAPSETs of a flow tree with global
/// variable substitution use it.
pub(crate) fn variable_uses(flow: &Value, names: &BTreeSet<String>) -> BTreeMap<String, VarUse> {
    fn walk(v: &Value, names: &BTreeSet<String>, depth: usize, out: &mut BTreeMap<String, VarUse>) {
        if depth > MAX_DEPTH {
            return;
        }
        match v {
            Value::Object(o) => {
                if o.get("type").and_then(Value::as_str) == Some("MAPSET")
                    && flag_on(v, "globalVariables")
                {
                    let data = o.get("data").and_then(Value::as_str).unwrap_or("");
                    let pipeline = flag_on(v, "variables");
                    for n in names {
                        if data.contains(&format!("%{n}%")) {
                            let u = out.entry(n.clone()).or_default();
                            if pipeline {
                                u.with_pipeline = true;
                            } else {
                                u.global_only = true;
                            }
                        }
                    }
                }
                for child in o.values() {
                    walk(child, names, depth + 1, out);
                }
            }
            Value::Array(a) => {
                for child in a {
                    walk(child, names, depth + 1, out);
                }
            }
            _ => {}
        }
    }
    let mut out = BTreeMap::new();
    walk(flow, names, 0, &mut out);
    out
}

/// Where an unresolved `globalVar_X` really stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GlobalVarVerdict {
    /// X is a defined global variable: IS flags it anyway.
    Defined,
    /// X is not a global variable but every MAPSET using it also substitutes
    /// pipeline variables: taken from the pipeline at run time.
    Pipeline,
    /// X is missing and a global-only MAPSET uses it: the step fails.
    MissingGlobalOnly,
    /// X is missing and no MAPSET of the holder was found using it.
    MissingNotLocated,
}

pub(crate) fn global_var_verdict(defined: bool, uses: Option<VarUse>) -> GlobalVarVerdict {
    match (defined, uses) {
        (true, _) => GlobalVarVerdict::Defined,
        (false, Some(u)) if u.global_only => GlobalVarVerdict::MissingGlobalOnly,
        (false, Some(u)) if u.with_pipeline => GlobalVarVerdict::Pipeline,
        _ => GlobalVarVerdict::MissingNotLocated,
    }
}

fn type_label(t: Option<&Value>) -> String {
    let Some(t) = t else { return "unknown".into() };
    if let Some(s) = t.get("svc_type").and_then(Value::as_str) {
        return format!("{s} service");
    }
    match t.get("type_name").and_then(Value::as_str) {
        Some("record") => "document type".into(),
        // An unresolved reference carries its own name as type_name.
        Some(other) if !other.contains(':') && other != "unknown" => other.into(),
        _ => "unknown".into(),
    }
}

fn lock_status(v: &Value) -> Option<i64> {
    match v.get("LOCK_STATUS")? {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn lock_label(status: i64) -> &'static str {
    match status {
        2 => "unlocked",
        3 => "locked by you",
        4 => "locked by another user",
        5 => "locked by the system",
        _ => "unknown",
    }
}

/// A dependent locked by someone else blocks changeNSName (STATUS false).
fn is_blocking(entry: &Value) -> bool {
    matches!(
        entry.get("lock").and_then(Value::as_str),
        Some("locked by another user" | "locked by the system")
    )
}

/// One node of a dependency tree, without its children.
fn entry(v: &Value, paths_key: &str) -> Value {
    let full = v.get("name").and_then(Value::as_str).unwrap_or("");
    let (pkg, name) = split_package(full);
    let mut m = Map::new();
    m.insert("name".into(), json!(name));
    if let Some(p) = pkg {
        m.insert("package".into(), json!(p));
    }
    let kind = if global_var_name(name).is_some() {
        "global variable (%name% substitution)".to_string()
    } else {
        type_label(v.get("type"))
    };
    m.insert("type".into(), json!(kind));
    let paths: Vec<&str> = v
        .get(paths_key)
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    if !paths.is_empty() {
        m.insert("paths".into(), json!(paths));
    }
    if let Some(s) = lock_status(v) {
        m.insert("lock".into(), json!(lock_label(s)));
    }
    Value::Object(m)
}

/// getDependents answer -> per checked node, the nodes that reference it.
pub(crate) fn parse_dependents(resp: &Value) -> BTreeMap<String, Vec<Value>> {
    let mut out = BTreeMap::new();
    for (key, tree) in resp
        .get("results")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        let deps: Vec<Value> = tree
            .get("referencedBy")
            .and_then(Value::as_array)
            .map(|a| a.iter().map(|d| entry(d, "paths")).collect())
            .unwrap_or_default();
        if !deps.is_empty() {
            out.insert(split_package(key).1.to_string(), deps);
        }
    }
    out
}

/// getReferences tree of one node -> (direct references, unique names
/// reachable further down).
pub(crate) fn parse_references(tree: &Value) -> (Vec<Value>, Vec<String>) {
    fn walk(v: &Value, depth: usize, acc: &mut BTreeSet<String>) {
        if depth > MAX_DEPTH {
            return;
        }
        for r in v
            .get("reference")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if depth > 0
                && let Some(n) = r.get("name").and_then(Value::as_str)
            {
                acc.insert(split_package(n).1.to_string());
            }
            walk(r, depth + 1, acc);
        }
    }
    let direct: Vec<Value> = tree
        .get("reference")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|r| {
                    let mut e = entry(r, "path");
                    if r.get("status").and_then(Value::as_str) == Some("unresolved") {
                        e["unresolved"] = json!(true);
                    }
                    e
                })
                .collect()
        })
        .unwrap_or_default();
    let mut deeper = BTreeSet::new();
    walk(tree, 0, &mut deeper);
    for d in &direct {
        if let Some(n) = d.get("name").and_then(Value::as_str) {
            deeper.remove(n);
        }
    }
    (direct, deeper.into_iter().collect())
}

/// getUnresolvedReferences tree of one node -> every unresolved reference,
/// with the node that holds it.
pub(crate) fn parse_unresolved(tree: &Value) -> Vec<Value> {
    fn walk(v: &Value, holder: &str, depth: usize, out: &mut Vec<Value>) {
        if depth > MAX_DEPTH {
            return;
        }
        for r in v
            .get("reference")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let name = split_package(r.get("name").and_then(Value::as_str).unwrap_or("")).1;
            if r.get("status").and_then(Value::as_str) == Some("unresolved") {
                let mut e = json!({"missing": name, "in": holder});
                if let Some(p) = r.get("path").and_then(Value::as_array) {
                    let paths: Vec<&str> = p.iter().filter_map(Value::as_str).collect();
                    if !paths.is_empty() {
                        e["paths"] = json!(paths);
                    }
                }
                out.push(e);
            } else {
                walk(r, name, depth + 1, out);
            }
        }
    }
    let root = split_package(tree.get("name").and_then(Value::as_str).unwrap_or("")).1;
    let mut out = Vec::new();
    walk(tree, root, 0, &mut out);
    out
}

/// IS's way of saying "every reference resolves" (getUnresolved NPE).
pub(crate) fn means_nothing_unresolved(error: &str) -> bool {
    error.contains("hasReferences()")
}

/// Folders a node name needs: "a.b.c:x" -> ["a", "a.b", "a.b.c"].
pub(crate) fn folder_chain(ns_name: &str) -> Vec<String> {
    let folder = ns_name.split_once(':').map_or(ns_name, |(f, _)| f);
    let mut out = Vec::new();
    let mut acc = String::new();
    for seg in folder.split('.').filter(|s| !s.is_empty()) {
        if !acc.is_empty() {
            acc.push('.');
        }
        acc.push_str(seg);
        out.push(acc.clone());
    }
    out
}

/// One unresolved reference, located in its holder node.
#[derive(Debug, Default)]
struct Issue {
    paths: BTreeSet<String>,
    /// Checked nodes whose call chain reaches the holder.
    reached_from: BTreeSet<String>,
}

fn error_entries(resp: &Value) -> Map<String, Value> {
    resp.get("errors")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

impl super::ISClient {
    async fn dependency_call(&self, service: &str, nodes: &[String]) -> Result<Value, String> {
        let list: Vec<Value> = nodes.iter().map(|n| json!({"node": n})).collect();
        self.invoke_post(
            &format!("wm.server.ns.dependency:{service}"),
            &json!({"nodes": list}),
        )
        .await
    }

    /// `node_type` of a node ("interface" for a folder), None when absent.
    async fn ns_node_kind(&self, name: &str) -> Result<Option<String>, String> {
        let v = self.node_get_json(name).await?;
        Ok(v.get("node").filter(|n| !n.is_null()).map(|n| {
            n.get("node_type")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_string()
        }))
    }

    /// (package, name) pairs of IS's dependency search, WmRoot entries
    /// dropped unless asked for (IS ignores the filter for them).
    async fn ns_search_names(
        &self,
        filter: Value,
        keep_unfiltered_package: bool,
    ) -> Result<Vec<(String, String)>, String> {
        let resp = self
            .invoke_post("wm.server.ns.dependency:search", &json!({"filter": filter}))
            .await?;
        let mut out: Vec<(String, String)> = resp
            .get("found")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|f| {
                let (p, n) = split_package(f);
                Some((p?.to_string(), n.to_string()))
            })
            .filter(|(p, n)| {
                !n.ends_with(".dsp")
                    && !n.contains('/')
                    && (keep_unfiltered_package || p != UNFILTERED_PACKAGE)
            })
            .collect();
        out.sort_by(|a, b| a.1.cmp(&b.1));
        out.dedup();
        Ok(out)
    }

    /// Every node (services, document types, ...) under a folder, recursively.
    pub(crate) async fn ns_nodes_under(&self, folder: &str) -> Result<Vec<String>, String> {
        let keep = folder.starts_with("wm.");
        let found = self
            .ns_search_names(json!({"nsname": literal_pattern(folder)}), keep)
            .await?;
        let (dot, colon) = (format!("{folder}."), format!("{folder}:"));
        Ok(found
            .into_iter()
            .map(|(_, n)| n)
            .filter(|n| n.starts_with(&dot) || n.starts_with(&colon))
            .collect())
    }

    /// The package a folder belongs to, for deleteNode: the package of the
    /// nodes under it, else of the nodes under its nearest parent.
    pub(crate) async fn ns_folder_package(&self, folder: &str) -> Result<String, String> {
        let mut level = folder.to_string();
        loop {
            let keep = level.starts_with("wm.");
            let found = self
                .ns_search_names(json!({"nsname": literal_pattern(&level)}), keep)
                .await?;
            let (dot, colon) = (format!("{level}."), format!("{level}:"));
            let packages: BTreeSet<String> = found
                .into_iter()
                .filter(|(_, n)| n.starts_with(&dot) || n.starts_with(&colon))
                .map(|(p, _)| p)
                .collect();
            match packages.len() {
                1 => return Ok(packages.into_iter().next().unwrap_or_default()),
                0 => {}
                _ => {
                    return Err(format!(
                        "folder {folder}: nodes under {level} belong to several packages ({}): give `package`",
                        packages.into_iter().collect::<Vec<_>>().join(", ")
                    ));
                }
            }
            match level.rsplit_once('.') {
                Some((parent, _)) => level = parent.to_string(),
                None => {
                    return Err(format!(
                        "cannot tell which package owns folder {folder}: no node under it or its parents. Give `package`; \
                         or, if its package was deleted, it is {LINGERING_FOLDER}"
                    ));
                }
            }
        }
    }

    /// What uses a node -- or, for a folder, what OUTSIDE the folder uses
    /// anything inside it. `safe_to_delete` is the answer node_delete needs.
    pub(crate) async fn ns_dependents_report(&self, node: &str) -> Result<Value, String> {
        let kind = self
            .ns_node_kind(node)
            .await?
            .ok_or_else(|| format!("node {node} does not exist"))?;
        let is_folder = kind == "interface";
        let checked = if is_folder {
            self.ns_nodes_under(node).await?
        } else {
            vec![node.to_string()]
        };
        let kind_label = if is_folder {
            "folder".to_string()
        } else {
            kind
        };
        if checked.is_empty() {
            return Ok(json!({"node": node, "kind": kind_label, "nodes_checked": 0,
                             "dependents": {}, "external_dependents": [], "safe_to_delete": true,
                             "note": "the folder holds no node"}));
        }
        let resp = self.dependency_call("getDependents", &checked).await?;
        let per_node = parse_dependents(&resp);
        let inside: BTreeSet<&str> = checked.iter().map(String::as_str).collect();
        let mut external: BTreeMap<String, Value> = BTreeMap::new();
        for (target, deps) in &per_node {
            for d in deps {
                let name = d.get("name").and_then(Value::as_str).unwrap_or("");
                if inside.contains(name) {
                    continue;
                }
                let e = external.entry(name.to_string()).or_insert_with(|| {
                    let mut e = d.clone();
                    if let Some(o) = e.as_object_mut() {
                        o.remove("paths");
                    }
                    e["uses"] = json!([]);
                    e
                });
                if let Some(a) = e["uses"].as_array_mut() {
                    a.push(json!(target));
                }
            }
        }
        let errors = error_entries(&resp);
        let mut out = json!({
            "node": node,
            "kind": kind_label,
            "nodes_checked": checked.len(),
            "dependents": per_node,
            "external_dependents": external.into_values().collect::<Vec<_>>(),
        });
        let safe = out["external_dependents"]
            .as_array()
            .is_some_and(Vec::is_empty)
            && errors.is_empty();
        out["safe_to_delete"] = json!(safe);
        if !errors.is_empty() {
            out["errors"] = Value::Object(errors);
        }
        Ok(out)
    }

    /// What a node uses: direct references (unresolved ones flagged) and the
    /// nodes reachable through them.
    pub(crate) async fn ns_references_report(&self, node: &str) -> Result<Value, String> {
        let kind = self
            .ns_node_kind(node)
            .await?
            .ok_or_else(|| format!("node {node} does not exist"))?;
        if kind == "interface" {
            return Err(format!(
                "{node} is a folder: references are read per node (service, document type...); \
                 ns_dep_get_unresolved accepts a folder"
            ));
        }
        let resp = self
            .dependency_call("getReferences", &[node.to_string()])
            .await?;
        if let Some(e) = error_entries(&resp).values().next() {
            return Err(format!("getReferences failed for {node}: {e}"));
        }
        let tree = resp
            .get("results")
            .and_then(Value::as_object)
            .and_then(|r| r.values().next());
        let Some(tree) = tree else {
            return Ok(json!({"node": node, "kind": kind, "references": [], "count": 0}));
        };
        let (mut direct, deeper) = parse_references(tree);
        let vars: BTreeSet<String> = direct
            .iter()
            .filter_map(|d| {
                d.get("name")
                    .and_then(Value::as_str)
                    .and_then(global_var_name)
            })
            .map(str::to_string)
            .collect();
        let mut warnings = Vec::new();
        if !vars.is_empty() {
            let verdicts = self
                .global_var_verdicts(&BTreeMap::from([(node.to_string(), vars)]), &mut warnings)
                .await;
            for d in &mut direct {
                let Some(n) = d
                    .get("name")
                    .and_then(Value::as_str)
                    .and_then(global_var_name)
                else {
                    continue;
                };
                let Some(verdict) = verdicts.get(&(node.to_string(), n.to_string())) else {
                    continue;
                };
                let (resolved, text) = match verdict {
                    GlobalVarVerdict::Defined => (true, "defined".to_string()),
                    GlobalVarVerdict::Pipeline => (
                        true,
                        "not a global variable: a pipeline variable (its MAPSET substitutes pipeline variables too)".into(),
                    ),
                    GlobalVarVerdict::MissingGlobalOnly => (
                        false,
                        format!("NOT DEFINED: the step fails with [ISC.0049.9031] Global Variable {n} does not exist"),
                    ),
                    GlobalVarVerdict::MissingNotLocated => (false, "not defined".into()),
                };
                if let Some(o) = d.as_object_mut() {
                    if resolved {
                        o.remove("unresolved");
                    }
                    o.insert("global_variable".into(), json!(text));
                }
            }
        }
        let unresolved: Vec<&Value> = direct
            .iter()
            .filter(|d| d.get("unresolved").is_some())
            .collect();
        let mut out = json!({
            "node": node,
            "type": type_label(tree.get("type")),
            "count": direct.len(),
            "references": direct,
            "unresolved": unresolved.iter().filter_map(|d| d.get("name")).collect::<Vec<_>>(),
            "reachable_through_them": deeper,
        });
        if !warnings.is_empty() {
            out["warnings"] = json!(warnings);
        }
        Ok(out)
    }

    /// Verdicts on `globalVar_X` references (which IS always reports as
    /// unresolved), per holder node: against the global variables, then,
    /// for the undefined ones, against the MAPSETs of the holder's flow. An
    /// empty map (with a warning) when the global variables cannot be listed.
    async fn global_var_verdicts(
        &self,
        refs: &BTreeMap<String, BTreeSet<String>>,
        warnings: &mut Vec<String>,
    ) -> BTreeMap<(String, String), GlobalVarVerdict> {
        let mut out = BTreeMap::new();
        if refs.is_empty() {
            return out;
        }
        let defined: BTreeSet<String> = match self.global_var_list().await {
            Ok(v) => v
                .get("globalVariables")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|g| g.get("key").and_then(Value::as_str))
                .map(str::to_string)
                .collect(),
            Err(e) => {
                warnings.push(format!(
                    "global variables could not be listed ({e}): globalVar_ references are left as IS reports them"
                ));
                return out;
            }
        };
        for (holder, names) in refs {
            let undefined: BTreeSet<String> = names
                .iter()
                .filter(|n| !defined.contains(*n))
                .cloned()
                .collect();
            let uses = if undefined.is_empty() {
                BTreeMap::new()
            } else {
                match self.node_get(holder).await {
                    Ok(v) => {
                        variable_uses(v.pointer("/node/flow").unwrap_or(&Value::Null), &undefined)
                    }
                    Err(e) => {
                        warnings.push(format!(
                            "flow of {holder} unreadable ({e}): its variables count as missing"
                        ));
                        BTreeMap::new()
                    }
                }
            };
            for n in names {
                out.insert(
                    (holder.clone(), n.clone()),
                    global_var_verdict(defined.contains(n), uses.get(n).copied()),
                );
            }
        }
        out
    }

    /// Unresolved references (missing services, document types...) of a
    /// node, of every node under a folder, or of a whole package.
    pub(crate) async fn ns_unresolved_report(
        &self,
        package: Option<&str>,
        node: Option<&str>,
        summary: bool,
    ) -> Result<Value, String> {
        let (scope, nodes) = match (node, package) {
            (Some(n), _) => {
                let kind = self
                    .ns_node_kind(n)
                    .await?
                    .ok_or_else(|| format!("node {n} does not exist"))?;
                if kind == "interface" {
                    (json!({"folder": n}), self.ns_nodes_under(n).await?)
                } else {
                    (json!({"node": n}), vec![n.to_string()])
                }
            }
            (None, Some(p)) => {
                let keep = p == UNFILTERED_PACKAGE;
                let found = self
                    .ns_search_names(json!({"package": literal_pattern(p)}), keep)
                    .await?;
                let nodes: Vec<String> = found
                    .into_iter()
                    .filter(|(pk, _)| pk == p)
                    .map(|(_, n)| n)
                    .collect();
                if nodes.is_empty() {
                    return Err(format!(
                        "package {p} has no node or does not exist (package names are case-sensitive, see package_list)"
                    ));
                }
                (json!({"package": p}), nodes)
            }
            (None, None) => {
                return Err("give package_name, or node_name (a node or a folder)".into());
            }
        };
        if nodes.is_empty() {
            return Ok(
                json!({"scope": scope, "nodes_checked": 0, "unresolved_count": 0, "unresolved": [], "clean": true}),
            );
        }
        let resp = self
            .dependency_call("getUnresolvedReferences", &nodes)
            .await?;
        // One issue per (holder, missing reference): IS repeats it under
        // every checked node whose call chain reaches the holder.
        let mut issues: BTreeMap<(String, String), Issue> = BTreeMap::new();
        for (key, tree) in resp
            .get("results")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            let top = split_package(key).1;
            for i in parse_unresolved(tree) {
                let missing = i
                    .get("missing")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let holder = i
                    .get("in")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let issue = issues.entry((holder.clone(), missing)).or_default();
                issue.paths.extend(
                    i.get("paths")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .map(str::to_string),
                );
                if top != holder {
                    issue.reached_from.insert(top.to_string());
                }
            }
        }
        let mut warnings = Vec::new();
        let mut var_refs: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (holder, missing) in issues.keys() {
            if let Some(n) = global_var_name(missing) {
                var_refs
                    .entry(holder.clone())
                    .or_default()
                    .insert(n.to_string());
            }
        }
        let verdicts = self.global_var_verdicts(&var_refs, &mut warnings).await;
        let checked: BTreeSet<&str> = nodes.iter().map(String::as_str).collect();
        let mut unresolved = Vec::new();
        let mut defined_vars: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut pipeline_vars: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for ((holder, missing), issue) in &issues {
            let mut e = json!({"missing": missing, "in": holder});
            if let Some(n) = global_var_name(missing) {
                e["kind"] = json!("global_variable");
                match verdicts.get(&(holder.clone(), n.to_string())) {
                    Some(GlobalVarVerdict::Defined) => {
                        defined_vars
                            .entry(n.to_string())
                            .or_default()
                            .insert(holder.clone());
                        continue;
                    }
                    Some(GlobalVarVerdict::Pipeline) => {
                        pipeline_vars
                            .entry(n.to_string())
                            .or_default()
                            .insert(holder.clone());
                        continue;
                    }
                    Some(GlobalVarVerdict::MissingGlobalOnly) => {
                        e["detail"] = json!(format!(
                            "global variable {n} is not defined and a MAPSET of {holder} substitutes global variables only: \
                             the step fails with [ISC.0049.9031] Global Variable {n} does not exist \
                             (global_var_add, or also turn on pipeline substitution if {n} is a pipeline variable)"
                        ));
                    }
                    Some(GlobalVarVerdict::MissingNotLocated) => {
                        e["detail"] = json!(format!(
                            "global variable {n} is not defined (no MAPSET of {holder} using %{n}% was found)"
                        ));
                    }
                    None => {}
                }
            } else {
                e["kind"] = json!("node");
            }
            if !issue.paths.is_empty() {
                e["paths"] = json!(issue.paths);
            }
            if !checked.contains(holder.as_str()) {
                e["outside_scope"] = json!(true);
            }
            if !issue.reached_from.is_empty() {
                let shown: Vec<&String> =
                    issue.reached_from.iter().take(MAX_REACHED_FROM).collect();
                e["reached_from"] = json!(shown);
                if issue.reached_from.len() > MAX_REACHED_FROM {
                    e["reached_from_count"] = json!(issue.reached_from.len());
                }
            }
            unresolved.push(e);
        }
        let errors: Map<String, Value> = error_entries(&resp)
            .into_iter()
            .filter(|(_, v)| !v.as_str().is_some_and(means_nothing_unresolved))
            .collect();
        let count = unresolved.len();
        let mut out = json!({
            "scope": scope,
            "nodes_checked": nodes.len(),
            "unresolved_count": count,
        });
        let counts = |m: &BTreeMap<String, BTreeSet<String>>| -> BTreeMap<String, usize> {
            m.iter().map(|(k, v)| (k.clone(), v.len())).collect()
        };
        if summary {
            let mut by_missing: BTreeMap<String, usize> = BTreeMap::new();
            for e in &unresolved {
                let m = e.get("missing").and_then(Value::as_str).unwrap_or("");
                *by_missing.entry(m.to_string()).or_default() += 1;
            }
            out["unresolved"] = json!(by_missing);
            if !defined_vars.is_empty() {
                out["global_variables_defined"] = json!(counts(&defined_vars));
            }
            if !pipeline_vars.is_empty() {
                out["pipeline_variables"] = json!(counts(&pipeline_vars));
            }
        } else {
            out["unresolved"] = json!(unresolved);
            if !defined_vars.is_empty() {
                out["global_variables_defined"] = json!(defined_vars);
            }
            if !pipeline_vars.is_empty() {
                out["pipeline_variables"] = json!(pipeline_vars);
            }
        }
        out["clean"] = json!(count == 0 && errors.is_empty());
        if !defined_vars.is_empty() || !pipeline_vars.is_empty() {
            out["note"] = json!(
                "IS reports every %name% of a MAPSET with global variable substitution as an unresolved globalVar_<name>, \
                 even when the global variable exists. global_variables_defined (defined global variables) and \
                 pipeline_variables (not global variables, used where the MAPSET also substitutes pipeline variables) \
                 are not problems. At run time the pipeline value wins over a global variable of the same name, and a \
                 name found in neither fails the step with [ISC.0049.9031] Global Variable <name> does not exist."
            );
        }
        if !errors.is_empty() {
            out["errors"] = Value::Object(errors);
        }
        if !warnings.is_empty() {
            out["warnings"] = json!(warnings);
        }
        Ok(out)
    }

    /// Nodes whose name contains `text` (case-insensitive).
    pub(crate) async fn ns_search_report(
        &self,
        text: &str,
        node_type: Option<&str>,
        package: Option<&str>,
        limit: usize,
    ) -> Result<Value, String> {
        let mut filter = Map::new();
        if !text.trim().is_empty() {
            filter.insert("nsname".into(), json!(literal_ci_pattern(text.trim())));
        }
        if let Some(t) = node_type.filter(|t| !t.trim().is_empty()) {
            filter.insert("type".into(), json!(search_type(t)?));
        }
        if let Some(p) = package {
            filter.insert("package".into(), json!(literal_pattern(p)));
        }
        let keep = package == Some(UNFILTERED_PACKAGE);
        let needle = text.trim().to_lowercase();
        let hits: Vec<(String, String)> = self
            .ns_search_names(Value::Object(filter), keep)
            .await?
            .into_iter()
            .filter(|(p, n)| n.to_lowercase().contains(&needle) && package.is_none_or(|pk| p == pk))
            .collect();
        let total = hits.len();
        let results: Vec<Value> = hits
            .into_iter()
            .take(limit)
            .map(|(p, n)| json!({"name": n, "package": p}))
            .collect();
        let mut out = json!({
            "search": text,
            "count": total,
            "returned": results.len(),
            "truncated": total > results.len(),
            "results": results,
        });
        if keep && node_type.is_some() {
            out["note"] = json!(
                "IS applies no type filter to WmRoot nodes: names were filtered here, types were not"
            );
        }
        Ok(out)
    }

    /// What renaming/moving `old` to `new` would do, and whether it can.
    pub(crate) async fn ns_rename_plan(
        &self,
        old: &str,
        new: &str,
        target_package: Option<&str>,
    ) -> Result<Value, String> {
        let kind = self
            .ns_node_kind(old)
            .await?
            .ok_or_else(|| format!("node {old} does not exist"))?;
        let mut problems: Vec<String> = Vec::new();
        if kind == "interface" {
            problems.push(format!(
                "{old} is a folder: IS cannot rename a folder with reference updates (changeNSName dies on it); \
                 move its nodes one by one"
            ));
        }
        if !new.contains(':') || new.ends_with(':') || new.starts_with(':') {
            problems.push(format!("new name {new} must be \"folder.sub:name\""));
        }
        if new == old {
            if target_package.is_none() {
                problems.push("new_name equals old_name: give target_package to move the node to another package".into());
            }
        } else if self.ns_node_kind(new).await?.is_some() {
            problems.push(format!("{new} already exists ([ISS.0085.9202])"));
        }
        // changeNSName creates missing folders; a missing TOP-LEVEL folder
        // almost always means a package-name prefix ("MyPkg.x:y").
        let mut folders_to_create = Vec::new();
        for (i, f) in folder_chain(new).iter().enumerate() {
            match self.ns_node_kind(f).await? {
                Some(k) if k == "interface" => {}
                Some(k) => problems.push(format!("{f} exists but is a {k}, not a folder")),
                None if i == 0 => problems.push(format!(
                    "top-level folder {f} does not exist: IS would create it. A package owns one root folder \
                     (its name in lowercase) and node names never start with the package name; \
                     create it first with folder_create if it is really wanted"
                )),
                None => folders_to_create.push(f.clone()),
            }
        }
        let dependents = if kind == "interface" {
            Vec::new()
        } else {
            let resp = self
                .dependency_call("getDependents", &[old.to_string()])
                .await?;
            parse_dependents(&resp)
                .into_values()
                .flatten()
                .collect::<Vec<_>>()
        };
        let blocked: Vec<&Value> = dependents.iter().filter(|d| is_blocking(d)).collect();
        if !blocked.is_empty() {
            problems.push(format!(
                "{} dependent(s) locked by another user or the system: IS would rename nothing (STATUS false)",
                blocked.len()
            ));
        }
        Ok(json!({
            "old_name": old,
            "new_name": new,
            "kind": kind,
            "target_package": target_package,
            "dependents_to_update": dependents,
            "blocked_by_locks": blocked,
            "folders_to_create": folders_to_create,
            "can_rename": problems.is_empty(),
            "problems": problems,
        }))
    }

    /// Rename/move a node with wm.server.ns.dependency:changeNSName and
    /// prove it: old name gone, new one present, dependents now point to it.
    pub(crate) async fn ns_rename(
        &self,
        old: &str,
        new: &str,
        target_package: Option<&str>,
        update_references: bool,
    ) -> Result<Value, String> {
        let plan = self.ns_rename_plan(old, new, target_package).await?;
        if plan["can_rename"] != json!(true) {
            return Err(format!(
                "nothing renamed: {}",
                plan["problems"]
                    .as_array()
                    .map(|a| a
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join("; "))
                    .unwrap_or_default()
            ));
        }
        let lock_before = self.node_lock_status(old).await.ok();
        let mut payload = json!({"oldName": old, "newName": new,
                                 "updateReferences": update_references.to_string()});
        if let Some(p) = target_package {
            payload["targetpkg"] = json!(p);
        }
        let resp = self
            .invoke_post("wm.server.ns.dependency:changeNSName", &payload)
            .await?;
        if resp.get("STATUS").and_then(Value::as_str) == Some("false") {
            return Err(format!(
                "IS renamed nothing (STATUS false): a dependent of {old} is locked by another user or the system"
            ));
        }
        let before: BTreeSet<String> = plan["dependents_to_update"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|d| d.get("name").and_then(Value::as_str))
            .filter(|n| *n != old)
            .map(str::to_string)
            .collect();
        let old_gone = new == old || self.ns_node_kind(old).await?.is_none();
        let new_exists = self.ns_node_kind(new).await?.is_some();
        let mut verification = json!({"old_name_gone": old_gone, "new_name_exists": new_exists});
        let mut problems = Vec::new();
        if !old_gone || !new_exists {
            problems.push("the node is not where it should be".to_string());
        }
        if update_references && !before.is_empty() && new_exists {
            let resp = self
                .dependency_call("getDependents", &[new.to_string()])
                .await?;
            let after: BTreeSet<String> = parse_dependents(&resp)
                .into_values()
                .flatten()
                .filter_map(|d| d.get("name").and_then(Value::as_str).map(str::to_string))
                .collect();
            let not_moved: Vec<&String> = before.difference(&after).collect();
            verification["references_updated"] = json!(before.len() - not_moved.len());
            if !not_moved.is_empty() {
                verification["still_pointing_to_old_name"] = json!(not_moved);
                problems.push(format!(
                    "{} dependent(s) still reference {old}",
                    not_moved.len()
                ));
            }
        }
        let mut out = json!({
            "status": if problems.is_empty() { "renamed" } else { "renamed_with_problems" },
            "old_name": old,
            "new_name": new,
            "kind": plan["kind"],
            "dependents": before,
            "folders_created": plan["folders_to_create"],
            "verification": verification,
        });
        if let Some(p) = target_package {
            out["target_package"] = json!(p);
        }
        if !update_references && !before.is_empty() {
            out["warning"] = json!(format!(
                "update_references=false: {} dependent(s) now reference the missing node {old}",
                before.len()
            ));
        }
        if !problems.is_empty() {
            out["problems"] = json!(problems);
        }
        // moveNode leaves the new node locked for the caller.
        if new_exists {
            let lock = self.release_lock_taken(new, lock_before).await;
            if let Some(o) = out.as_object_mut() {
                o.extend(lock);
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_are_literal() {
        assert_eq!(literal_pattern("a.b:c"), "a\\.b\\:c");
        assert_eq!(literal_ci_pattern("Ab.1"), "[aA][bB]\\.1");
    }

    #[test]
    fn package_prefix_split() {
        assert_eq!(
            split_package("WmPublic/pub.string:concat"),
            (Some("WmPublic"), "pub.string:concat")
        );
        assert_eq!(
            split_package("pub.string:concat"),
            (None, "pub.string:concat")
        );
        assert_eq!(split_package("a.b/c"), (None, "a.b/c"));
        // Variable paths are not "Package/node".
        assert_eq!(
            split_package("globalVar_events/domain/id"),
            (None, "globalVar_events/domain/id")
        );
        assert_eq!(split_package("globalVar_x/y"), (None, "globalVar_x/y"));
        assert_eq!(split_package("P/a/b"), (None, "P/a/b"));
        assert_eq!(
            global_var_name("globalVar_events/domain/id"),
            Some("events/domain/id")
        );
        assert_eq!(global_var_name("globalVar_"), None);
        assert_eq!(global_var_name("a:b"), None);
    }

    #[test]
    fn variable_uses_follow_the_mapset_flags() {
        // Shape of node_get (XML decoded) for MAPSETs, nested in a LOOP.
        let set = |data: &str, pipeline: &str, global: &str| {
            json!({"type": "MAPSET", "field": "/k;1;0", "variables": pipeline, "globalVariables": global,
                   "data": format!("<Values version=\"2.0\"><value name=\"xml\">{data}</value></Values>")})
        };
        let flow = json!({"type": "ROOT", "nodes": [{"type": "LOOP", "nodes": [{"type": "MAP", "nodes": [
            set("%SRC%:%events/domain/id%", "true", "true"),
            set("%SRC%/%onlyGlobal%", "false", "true"),
            set("%pipeOnly%", "true", "false")]}]}]});
        let names: BTreeSet<String> = [
            "SRC",
            "events/domain/id",
            "onlyGlobal",
            "pipeOnly",
            "absent",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let u = variable_uses(&flow, &names);
        assert_eq!(
            u["SRC"],
            VarUse {
                global_only: true,
                with_pipeline: true
            }
        );
        assert_eq!(
            u["events/domain/id"],
            VarUse {
                global_only: false,
                with_pipeline: true
            }
        );
        assert_eq!(
            u["onlyGlobal"],
            VarUse {
                global_only: true,
                with_pipeline: false
            }
        );
        // Pipeline-only MAPSETs are not global references at all.
        assert!(!u.contains_key("pipeOnly") && !u.contains_key("absent"));
        // A defined variable is fine whatever the MAPSET; an undefined one is a
        // pipeline variable only when no global-only MAPSET uses it.
        assert_eq!(global_var_verdict(true, None), GlobalVarVerdict::Defined);
        assert_eq!(
            global_var_verdict(false, Some(u["events/domain/id"])),
            GlobalVarVerdict::Pipeline
        );
        assert_eq!(
            global_var_verdict(false, Some(u["SRC"])),
            GlobalVarVerdict::MissingGlobalOnly
        );
        assert_eq!(
            global_var_verdict(false, None),
            GlobalVarVerdict::MissingNotLocated
        );
        // Flag keys are matched whatever their case.
        assert!(flag_on(
            &json!({"globalvariables": "true"}),
            "globalVariables"
        ));
    }

    #[test]
    fn dependents_are_read_from_referenced_by() {
        // Shape captured from IS 12.1 (getDependents on a document type).
        let resp = json!({"isSuccessful": "true", "results": {"t.deps:order": {
            "name": "Pkg/t.deps:order", "LOCK_STATUS": 3, "type": {"type_name": "record"},
            "referencedBy": [{"name": "Pkg/t.deps:orderSvc", "LOCK_STATUS": 4,
                "type": {"svc_type": "flow", "svc_subtype": "default"},
                "paths": ["/Service Path;1.0/signature;1;subPath;\"/order;4;0;t.deps:order\""]}]}},
            "successfulNodes": ["t.deps:order"], "failedNodes": [], "errors": {}});
        let d = parse_dependents(&resp);
        let e = &d["t.deps:order"][0];
        assert_eq!(e["name"], "t.deps:orderSvc");
        assert_eq!(e["package"], "Pkg");
        assert_eq!(e["type"], "flow service");
        assert_eq!(e["lock"], "locked by another user");
        assert!(is_blocking(e));
        // No dependents: no results entry at all.
        assert!(
            parse_dependents(&json!({"isSuccessful": "false", "successfulNodes": ["x:y"]}))
                .is_empty()
        );
    }

    #[test]
    fn references_split_direct_and_reachable() {
        let tree = json!({"name": "P/a:caller", "reference": [
            {"name": "P/a:hello", "type": {"svc_type": "flow"}, "path": ["/Flow Path;1.0/INVOKE;0"], "status": "reference",
             "reference": [{"name": "WmPublic/pub.string:concat", "type": {"svc_type": "java"}, "status": "reference"}]},
            {"name": "a:missing", "type": {"type_name": "a:missing"}, "status": "unresolved"}]});
        let (direct, deeper) = parse_references(&tree);
        assert_eq!(direct.len(), 2);
        assert_eq!(direct[1]["unresolved"], true);
        assert_eq!(direct[1]["type"], "unknown");
        assert_eq!(deeper, vec!["pub.string:concat".to_string()]);
    }

    #[test]
    fn unresolved_records_the_holder() {
        let tree = json!({"name": "P/a:broken", "reference": [
            {"name": "P/a:ok", "status": "reference", "reference": [
                {"name": "a:gone", "status": "unresolved", "path": ["/Flow Path;1.0/INVOKE;0"]}]},
            {"name": "a:missing", "status": "unresolved", "path": ["/Flow Path;1.0/INVOKE;1"]}]});
        let u = parse_unresolved(&tree);
        assert_eq!(u.len(), 2);
        let gv = json!({"name": "P/a:h", "reference": [
            {"name": "globalVar_events/domain/id", "type": {"type_name": "interface"}, "path": [null], "status": "unresolved"}]});
        assert_eq!(
            parse_unresolved(&gv),
            vec![json!({"missing": "globalVar_events/domain/id", "in": "a:h"})]
        );
        assert_eq!(
            u[0],
            json!({"missing": "a:gone", "in": "a:ok", "paths": ["/Flow Path;1.0/INVOKE;0"]})
        );
        assert_eq!(u[1]["in"], "a:broken");
        assert!(means_nothing_unresolved(
            "Cannot invoke \"com.wm.app.b2b.server.ns.ReferenceData.hasReferences()\" because \"result\" is null"
        ));
    }

    #[test]
    fn folder_chain_lists_every_level() {
        assert_eq!(folder_chain("a.b.c:x"), vec!["a", "a.b", "a.b.c"]);
        assert_eq!(folder_chain("a:x"), vec!["a"]);
    }

    #[test]
    fn search_types() {
        assert_eq!(search_type("document_type").unwrap(), "record");
        assert_eq!(search_type("Flow").unwrap(), "service_flow");
        assert!(search_type("trigger").is_err());
    }
}
