//! Moving an Integration Server flow service into an IWHI project.
//!
//! The tenant stores a project flow as the same `FlowElement` tree IS uses
//! (it decodes the posted JSON with `IDataJSONCoder` into `FlowRoot`), so an
//! on-premises flow read with `node_get` is almost what the tenant wants.
//! Almost: the IWHI flow editor resolves every INVOKE through its catalog of
//! built-in services and marks the step "associated action is not chosen"
//! unless the step carries the catalog group as its label (flow.xml
//! `<INVOKE NAME="String" SERVICE="pub.string:concat">`). [`cloudify_flow`]
//! adds those labels and hints, drops the MAP `source`/`target` design-time
//! XML the editor does not read, and repairs `%$null%` conditions.

use super::catalog::PUBLIC_SERVICES;
use serde_json::{Map, Value, json};

/// What [`cloudify_flow`] changed or could not guarantee.
#[derive(Debug, Default)]
pub struct CloudifyReport {
    /// Services called by the flow, in order of first appearance.
    pub services: Vec<String>,
    /// Automatic repairs (condition rewrites...).
    pub fixes: Vec<String>,
    /// Things the caller must check (services unknown to the cloud catalog,
    /// references to other flows / document types that must exist first).
    pub warnings: Vec<String>,
}

/// Catalog lookup: (group display name, group name, display name, transformer).
pub fn catalog_entry(service: &str) -> Option<(&'static str, &'static str, &'static str, bool)> {
    PUBLIC_SERVICES
        .binary_search_by(|(s, ..)| (*s).cmp(service))
        .ok()
        .map(|i| {
            let (_, g, gn, d, t) = PUBLIC_SERVICES[i];
            (g, gn, d, t)
        })
}

/// Group of a service that is not itself in the catalog but lives in a
/// folder whose other services are (`pub.flow:debugLog` -> "Flow").
fn group_by_folder(service: &str) -> Option<(&'static str, &'static str)> {
    let folder = service.split(':').next()?;
    PUBLIC_SERVICES
        .iter()
        .find(|(s, ..)| s.split(':').next() == Some(folder))
        .map(|(_, g, gn, ..)| (*g, *gn))
}

/// IS writes a missing variable as `%$null%` when FSL says `$null`: a
/// reference to a pipeline variable literally named "$null". IS 12.1 happens
/// to evaluate it as null; the IWHI Cloud Designtime does not (verified: the
/// branch meant for empty input ran for "Alice"). The keyword is `$null`.
pub fn fix_null_keyword(expr: &str) -> Option<String> {
    expr.contains("%$null%")
        .then(|| expr.replace("%$null%", "$null"))
}

/// Adapt a flow tree (the `flow` of `node_get`) for the IWHI flow editor.
///
/// The tenant's flow-service backend reads the editor's model, not just the
/// IS tree: every control step carries `node_hints` (`itemType: CONTROLS`,
/// its name, its place in the tree), a standalone MAP is a TRANSFORM whose
/// hints repeat the constant values it sets, and an INVOKE says
/// `xmlMapsetSupported`. Without that, verified on the tenant: the MAPSET of
/// an INVOKE input is silently not applied, and the project export fails
/// with `elementNodeHints is null`. Shapes copied from flows built in the
/// console and read back with its own API.
pub fn cloudify_flow(flow: &Value) -> (Value, CloudifyReport) {
    let mut report = CloudifyReport::default();
    let mut out = flow.clone();
    let mut line = 0usize;
    if let Some(Value::Array(children)) = out.get_mut("nodes") {
        convert_if_chains(children, &mut report);
        for (i, c) in children.iter_mut().enumerate() {
            walk(c, &[i], Parent::Other, &mut line, &mut report);
        }
    }
    (out, report)
}

#[derive(Clone, Copy, PartialEq)]
enum Parent {
    Other,
    /// Children of the BRANCH "IF" are its arms.
    IfBranch,
    /// Children of a standalone MAP (TRANSFORM).
    Transform,
}

fn walk(
    v: &mut Value,
    path: &[usize],
    parent: Parent,
    line: &mut usize,
    report: &mut CloudifyReport,
) {
    let Value::Object(n) = v else { return };
    let ty = n
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if ty == "BRANCH" {
        branch_as_if(n, report);
    }
    for key in ["condition", "label"] {
        if let Some(fixed) = n
            .get(key)
            .and_then(Value::as_str)
            .and_then(fix_null_keyword)
        {
            report.fixes.push(format!(
                "{ty} {key}: `%$null%` (a variable named \"$null\") rewritten as the keyword `$null`: {fixed}"
            ));
            n.insert(key.into(), json!(fixed));
        }
    }
    let index = *path.last().unwrap_or(&0);
    let path_str = path
        .iter()
        .map(usize::to_string)
        .collect::<Vec<_>>()
        .join(".");
    let is_mapping = matches!(ty.as_str(), "MAPCOPY" | "MAPSET" | "MAPDELETE");
    if !is_mapping {
        *line += 1;
    }
    let position =
        json!({"nodePathNew": path_str, "nodeIndex": index, "lineNumberForDebug": *line});
    let mut child_parent = Parent::Other;
    match ty.as_str() {
        "INVOKE" | "MAPINVOKE" => {
            n.insert("nodeIndex".into(), json!(index));
            invoke(n, &position, *line, report);
        }
        "MAP" => {
            // Design-time signatures IS keeps as XML strings; the editor
            // rebuilds them and the runtime never reads them.
            for key in ["source", "target"] {
                if n.get(key).is_some_and(Value::is_string) {
                    n.remove(key);
                }
            }
            if n.get("mode").and_then(Value::as_str) == Some("STANDALONE") {
                let sets = constant_sets(n.get("nodes"));
                let mut hints = json!({
                    "itemType": "CONTROLS",
                    "name": "TRANSFORM",
                    "ui_step_index": *line,
                    "xmlMapsetSupported": true,
                    "map": null,
                    "mapSet": sets,
                    "mapDelete": null,
                    "transformer": null,
                    "lookupTransformer": null,
                });
                merge(&mut hints, &position);
                n.entry("node_hints").or_insert(hints);
                child_parent = Parent::Transform;
            }
        }
        "MAPSET" => {
            if n.get("label")
                .and_then(Value::as_str)
                .unwrap_or("")
                .is_empty()
            {
                n.insert("label".into(), json!("Setter"));
            }
            if let Some(clean) = n
                .get("data")
                .and_then(Value::as_str)
                .and_then(strip_type_record)
            {
                n.insert("data".into(), json!(clean));
            }
            if parent == Parent::Transform {
                n.entry("node_hints").or_insert(json!({}));
            }
        }
        "MAPCOPY" | "MAPDELETE" => {}
        _ => {
            let label = n
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let is_if = ty == "BRANCH"
                && label == "IF"
                && n.get("evaluate-labels").and_then(Value::as_str) == Some("true");
            let name = if is_if {
                "IF".to_string()
            } else if parent == Parent::IfBranch && ty == "SEQUENCE" {
                let (fixed, unsafe_left) = xml_safe_label(&label);
                if let Some(fixed) = fixed {
                    report.fixes.push(format!(
                        "IF arm `{label}` written as `{fixed}` (the tenant does not escape \" or < in flow.xml labels)"
                    ));
                    n.insert("label".into(), json!(fixed));
                }
                if unsafe_left {
                    report.warnings.push(format!(
                        "IF arm `{label}` still holds \", < or &: the tenant writes labels unescaped into flow.xml, the expression will be cut there on runtimes -- rewrite it (single quotes, >, separate arms)"
                    ));
                }
                if label == "$default" {
                    "ELSE".to_string()
                } else if index == 0 {
                    "IF".to_string()
                } else {
                    "ELSEIF".to_string()
                }
            } else {
                n.get("form")
                    .and_then(Value::as_str)
                    .map(str::to_uppercase)
                    .unwrap_or_else(|| ty.clone())
            };
            let mut hints = json!({"name": name, "itemType": "CONTROLS"});
            if is_if {
                hints["config"] = json!({
                    "displayLabel": "field_name",
                    "toolTipLabel": "name",
                    "showLeafLabelOnly": true,
                    "allowConstantValueInput": true,
                    "focusOnLoad": true,
                    "specialCharsAllowed": false,
                    "resetOnfocusout": true,
                    "displayIcon": true,
                });
                child_parent = Parent::IfBranch;
            }
            merge(&mut hints, &position);
            n.entry("node_hints").or_insert(hints);
        }
    }
    if let Some(Value::Array(children)) = n.get_mut("nodes") {
        convert_if_chains(children, report);
        for (i, c) in children.iter_mut().enumerate() {
            let mut p = path.to_vec();
            p.push(i);
            walk(c, &p, child_parent, line, report);
        }
    }
}

fn merge(into: &mut Value, from: &Value) {
    if let (Value::Object(a), Value::Object(b)) = (into, from) {
        for (k, v) in b {
            a.insert(k.clone(), v.clone());
        }
    }
}

/// IS stores a MAPSET value with a `<record name="type">` field descriptor
/// after the value; the console does not, and keeps the bare value.
fn strip_type_record(data: &str) -> Option<String> {
    let start = data.find("<record name=\"type\"")?;
    let end = start + data[start..].find("</record>")? + "</record>".len();
    Some(
        format!("{}{}", &data[..start], &data[end..])
            .trim()
            .to_string(),
    )
}

/// The `mapSet` list of a TRANSFORM's hints: its MAPSETs of plain strings.
fn constant_sets(children: Option<&Value>) -> Value {
    let sets: Vec<Value> = children
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|c| c.get("type").and_then(Value::as_str) == Some("MAPSET"))
        .filter_map(|c| {
            let field = c.get("field").and_then(Value::as_str)?;
            let data = c.get("data").and_then(Value::as_str)?;
            let value = xml_string_value(data)?;
            Some(json!({
                "field": field,
                "value": value,
                "variableSubstitution": false,
                "overwrite": true,
                "globalVariables": false,
            }))
        })
        .collect();
    Value::Array(sets)
}

/// Text of `<value name="xml">...</value>` in an XMLValues MAPSET payload.
fn xml_string_value(data: &str) -> Option<String> {
    let open = "<value name=\"xml\">";
    let start = data.find(open)? + open.len();
    let end = start + data[start..].find("</value>")?;
    Some(
        data[start..end]
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&amp;", "&"),
    )
}

/// The tenant writes an arm's label into the deployed flow.xml unescaped:
/// `<SEQUENCE NAME="%s% == "OK"">` (seen on a runtime, 2026-10-08), so the
/// expression is cut at the first double quote and the arm never matches --
/// the root cause of "string comparisons are always false on the Cloud
/// Designtime". IS reads single-quoted literals the same way: rewrite
/// `"lit"` as `'lit'` when `lit` holds no quote of either kind.
pub fn single_quote_literals(expr: &str) -> Option<String> {
    if !expr.contains('"') {
        return None;
    }
    let mut out = String::with_capacity(expr.len());
    let mut chars = expr.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                // an existing single-quoted literal: copy it untouched
                out.push(c);
                for d in chars.by_ref() {
                    out.push(d);
                    if d == '\'' {
                        break;
                    }
                }
            }
            '"' => {
                let mut lit = String::new();
                let mut closed = false;
                for d in chars.by_ref() {
                    if d == '"' {
                        closed = true;
                        break;
                    }
                    lit.push(d);
                }
                if !closed || lit.contains('\'') || lit.contains('\\') {
                    return None;
                }
                out.push('\'');
                out.push_str(&lit);
                out.push('\'');
            }
            c => out.push(c),
        }
    }
    Some(out)
}

/// The same unescaped flow.xml cuts a label at its first `<` too
/// (`%n% < 3` reads back as `%n% `). `>` is legal in an XML attribute, so a
/// comparison `a < b` is written `b > a` (and `a <= b` as `b >= a`) when both
/// operands are simple: a `%variable%`, a number, a '...' literal or `$null`.
pub fn flip_less_than(expr: &str) -> Option<String> {
    fn operand_end(s: &[char], mut i: usize) -> Option<usize> {
        // s[i] starts an operand; returns the index just past it
        match s.get(i)? {
            '%' => {
                i += 1;
                while *s.get(i)? != '%' {
                    i += 1;
                }
                Some(i + 1)
            }
            '\'' => {
                i += 1;
                while *s.get(i)? != '\'' {
                    i += 1;
                }
                Some(i + 1)
            }
            '$' => {
                let word: String = s[i..].iter().take(5).collect();
                (word == "$null").then_some(i + 5)
            }
            c if c.is_ascii_digit() || *c == '-' || *c == '.' => {
                i += 1;
                while s.get(i).is_some_and(|c| c.is_ascii_digit() || *c == '.') {
                    i += 1;
                }
                Some(i)
            }
            _ => None,
        }
    }
    fn operand_start(s: &[char], end: usize) -> Option<usize> {
        // s[..end] ends with an operand; returns its first index
        let last = *s.get(end.checked_sub(1)?)?;
        let mut i = end - 1;
        match last {
            '%' | '\'' => {
                let q = last;
                i = i.checked_sub(1)?;
                while s[i] != q {
                    i = i.checked_sub(1)?;
                }
                Some(i)
            }
            'l' if end >= 5 && s[end - 5..end].iter().collect::<String>() == "$null" => {
                Some(end - 5)
            }
            c if c.is_ascii_digit() || c == '.' => {
                while i > 0 && (s[i - 1].is_ascii_digit() || s[i - 1] == '.') {
                    i -= 1;
                }
                if i > 0 && s[i - 1] == '-' {
                    i -= 1;
                }
                Some(i)
            }
            _ => None,
        }
    }
    let mut s: Vec<char> = expr.chars().collect();
    let mut changed = false;
    let mut in_quote = false;
    let mut k = 0;
    while k < s.len() {
        let c = s[k];
        if c == '\'' {
            in_quote = !in_quote;
        } else if c == '<' && !in_quote {
            let or_equal = s.get(k + 1) == Some(&'=');
            let op_len = if or_equal { 2 } else { 1 };
            // left operand: skip spaces back
            let mut le = k;
            while le > 0 && s[le - 1] == ' ' {
                le -= 1;
            }
            let ls = operand_start(&s, le)?;
            let mut rs = k + op_len;
            while s.get(rs) == Some(&' ') {
                rs += 1;
            }
            let re = operand_end(&s, rs)?;
            let left: String = s[ls..le].iter().collect();
            let right: String = s[rs..re].iter().collect();
            let rewritten = format!("{right} {} {left}", if or_equal { ">=" } else { ">" });
            let tail: Vec<char> = s[re..].to_vec();
            s.truncate(ls);
            s.extend(rewritten.chars());
            k = s.len();
            s.extend(tail);
            changed = true;
            continue;
        }
        k += 1;
    }
    changed.then(|| s.into_iter().collect())
}

/// Make a branch label survive the tenant's unescaped flow.xml: single quotes
/// for literals, `>` for `<`. Returns the new label and whether a character
/// the tenant cannot carry (`"`, `<`, `&`) is still there.
pub fn xml_safe_label(expr: &str) -> (Option<String>, bool) {
    let mut cur = expr.to_string();
    let mut changed = false;
    if let Some(q) = single_quote_literals(&cur) {
        cur = q;
        changed = true;
    }
    if let Some(f) = flip_less_than(&cur) {
        cur = f;
        changed = true;
    }
    let unsafe_left = cur.contains('"') || cur.contains('<') || cur.contains('&');
    (changed.then_some(cur), unsafe_left)
}

/// The IWHI flow editor has no "switch" form of BRANCH: it models every
/// conditional as the BRANCH labelled "IF" in label-expression mode (see
/// [`convert_if_chains`]). A BRANCH on a switch value, or a label-expression
/// BRANCH not labelled "IF", shows up there as a Branch of unconfigured
/// sequences (reported by a user on 2026-10-08). Rewrite both as IF / ELSE IF /
/// ELSE with the same semantics: a switch label `L` becomes `%var% == "L"`,
/// `$null` becomes `%var% == $null`, an empty label `%var% == ""`, a regex label
/// `/re/` becomes `%var% = /re/`; `$default` stays the ELSE and moves last (IS
/// tries it only when no other label matched); an empty ELSE is dropped (a
/// BRANCH without a matching arm does nothing); an arm that is not a SEQUENCE
/// is wrapped in one, the editor's arms being sequences.
fn branch_as_if(n: &mut Map<String, Value>, report: &mut CloudifyReport) {
    let switch = n
        .get("switch")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let expressions = n.get("evaluate-labels").and_then(Value::as_str) == Some("true");
    let label = n
        .get("label")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if expressions && label == "IF" {
        return;
    }
    if !expressions && switch.is_empty() {
        return;
    }
    let var = switch.trim_start_matches('/').to_string();
    let condition = |arm_label: &str| -> String {
        if expressions || arm_label == "$default" {
            return arm_label.to_string();
        }
        if arm_label == "$null" {
            return format!("%{var}% == $null");
        }
        if arm_label.len() > 1 && arm_label.starts_with('/') && arm_label.ends_with('/') {
            return format!("%{var}% = {arm_label}");
        }
        if arm_label.contains('\'') || arm_label.contains('"') {
            // No escape for a quote inside '...', and a " must never reach the
            // flow.xml attribute: an anchored regex says the same (\x22 = ").
            let re: String = arm_label
                .chars()
                .flat_map(|c| match c {
                    '"' => "\\x22".chars().collect::<Vec<_>>(),
                    c if "\\^$.|?*+()[]{}/".contains(c) => vec!['\\', c],
                    c => vec![c],
                })
                .collect();
            return format!("%{var}% = /^{re}$/");
        }
        format!("%{var}% == '{arm_label}'")
    };
    let children = match n.get_mut("nodes") {
        Some(Value::Array(c)) => std::mem::take(c),
        _ => Vec::new(),
    };
    let mut arms = Vec::with_capacity(children.len());
    let mut default_arm = None;
    for mut child in children {
        let Value::Object(m) = &mut child else {
            continue;
        };
        let arm_label = m
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let mut arm = if m.get("type").and_then(Value::as_str) == Some("SEQUENCE") {
            child
        } else {
            m.remove("label");
            json!({"type": "SEQUENCE", "exit-on": "FAILURE", "nodes": [child]})
        };
        if let Value::Object(a) = &mut arm {
            a.insert("label".into(), json!(condition(&arm_label)));
            a.entry("exit-on").or_insert(json!("FAILURE"));
            a.remove("form");
        }
        if arm_label == "$default" {
            default_arm = Some(arm);
        } else {
            arms.push(arm);
        }
    }
    let n_cases = arms.len();
    if let Some(d) = default_arm {
        let empty = d
            .get("nodes")
            .and_then(Value::as_array)
            .is_none_or(Vec::is_empty);
        if !empty {
            arms.push(d);
        }
    }
    n.insert("nodes".into(), Value::Array(arms));
    n.insert("label".into(), json!("IF"));
    n.insert("evaluate-labels".into(), json!("true"));
    n.remove("switch");
    report.fixes.push(if expressions {
        format!("BRANCH on expressions ({n_cases} arm(s)) labelled \"IF\" for the cloud flow editor")
    } else {
        format!("BRANCH on /{var} ({n_cases} case(s)) rewritten as IF / ELSE IF / ELSE for the cloud flow editor")
    });
}

/// IS 12.1 compiles `IF / ELSEIF / ELSE` into sibling `SEQUENCE`s with a
/// `form` and a `condition`. The IWHI flow editor models the same step as a
/// `BRANCH` labelled "IF" in label-expression mode whose children are
/// `SEQUENCE`s labelled with their condition, `$default` for ELSE (read
/// back from a flow built in the console); a bare `form: IF` sequence shows
/// up as a plain Sequence there. Same semantics: first true label wins.
fn convert_if_chains(children: &mut Vec<Value>, report: &mut CloudifyReport) {
    let form_of = |v: &Value| -> Option<String> {
        (v.get("type").and_then(Value::as_str) == Some("SEQUENCE"))
            .then(|| v.get("form").and_then(Value::as_str).map(str::to_uppercase))
            .flatten()
    };
    let mut out: Vec<Value> = Vec::with_capacity(children.len());
    let mut i = 0;
    while i < children.len() {
        if form_of(&children[i]).as_deref() != Some("IF") {
            out.push(children[i].take());
            i += 1;
            continue;
        }
        let mut arms = Vec::new();
        let mut j = i;
        while j < children.len() {
            let form = form_of(&children[j]);
            let is_first = j == i;
            match form.as_deref() {
                Some("IF") if is_first => {}
                Some("ELSEIF") if !is_first => {}
                Some("ELSE") if !is_first => {}
                _ => break,
            }
            let mut arm = children[j].take();
            let label = if form.as_deref() == Some("ELSE") {
                "$default".to_string()
            } else {
                arm.get("condition")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string()
            };
            if let Value::Object(m) = &mut arm {
                m.remove("form");
                m.remove("condition");
                m.insert("label".into(), json!(label));
                m.entry("exit-on").or_insert(json!("FAILURE"));
            }
            arms.push(arm);
            j += 1;
            if form.as_deref() == Some("ELSE") {
                break;
            }
        }
        report.fixes.push(format!(
            "IF chain of {} arm(s) (IS SEQUENCE forms) rewritten as the BRANCH \"IF\" the cloud flow editor uses",
            arms.len()
        ));
        out.push(json!({
            "type": "BRANCH",
            "label": "IF",
            "evaluate-labels": "true",
            "comment": "",
            "nodes": arms,
        }));
        i = j;
    }
    *children = out;
}

fn invoke(n: &mut Map<String, Value>, position: &Value, line: usize, report: &mut CloudifyReport) {
    let service = n
        .get("service")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if !report.services.contains(&service) {
        report.services.push(service.clone());
    }
    n.insert("validate-in".into(), Value::Null);
    n.insert("validate-out".into(), Value::Null);

    let (group, group_name, display, transformer) = match catalog_entry(&service) {
        Some((g, gn, d, t)) => (g, gn, d.to_string(), t),
        None => match group_by_folder(&service) {
            Some((g, gn)) => {
                report.warnings.push(format!(
                    "{service} is not in the captured catalog of the cloud flow editor (its folder is): check the step in the console"
                ));
                (
                    g,
                    gn,
                    service.rsplit(':').next().unwrap_or(&service).to_string(),
                    true,
                )
            }
            None => {
                let hint = if service.starts_with("pub.") || service.starts_with("wm.") {
                    "is not a built-in service of the cloud flow editor: it may not exist on the tenant"
                } else {
                    "is not a built-in service: migrate it into the project first (and adjust the service name), or the step stays unresolved"
                };
                report.warnings.push(format!("{service} {hint}"));
                // Still give the step hints: a step without any breaks the
                // project export (`elementNodeHints is null`).
                if !n.contains_key("node_hints") {
                    let mut hints = json!({
                        "name": null,
                        "itemType": "SERVICES",
                        "serviceName": {"serviceName": service},
                        "ui_step_index": line,
                        "xmlMapsetSupported": true,
                        "mapSet": null,
                        "outputMapSet": null,
                    });
                    merge(&mut hints, position);
                    n.insert("node_hints".into(), hints);
                }
                return;
            }
        },
    };
    if n.get("label")
        .and_then(Value::as_str)
        .unwrap_or("")
        .is_empty()
    {
        n.insert("label".into(), json!(group));
    }
    if !n.contains_key("node_hints") {
        let mut hints = json!({
            "name": null,
            "itemType": "SERVICES",
            "serviceInfo": {"groupDisplayName": group, "groupName": group_name, "services": null},
            "serviceName": {
                "displayName": display,
                "serviceName": service,
                "transformerSupport": transformer.to_string(),
            },
            "ui_step_index": line,
            "xmlMapsetSupported": true,
            "mapSet": null,
            "outputMapSet": null,
            "serviceReferenceResolved": true,
            "storeConfigurationResolved": true,
        });
        merge(&mut hints, position);
        n.insert("node_hints".into(), hints);
    }
}

/// Document types a flow or signature references (RecordRef `;4;` paths and
/// `rec_ref` fields): they must exist in the project before the flow runs.
pub fn referenced_doc_types(node: &Value) -> Vec<String> {
    let mut out = Vec::new();
    collect_refs(node, &mut out);
    out.sort();
    out.dedup();
    out
}

fn collect_refs(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(m) => {
            if let Some(r) = m
                .get("rec_ref")
                .and_then(Value::as_str)
                .filter(|r| !r.is_empty())
            {
                out.push(r.to_string());
            }
            for key in ["from", "to", "field"] {
                if let Some(p) = m.get(key).and_then(Value::as_str) {
                    for seg in p.split('/') {
                        let parts: Vec<&str> = seg.split(';').collect();
                        if parts.len() >= 4 && parts[1] == "4" && !parts[3].is_empty() {
                            out.push(parts[3].to_string());
                        }
                    }
                }
            }
            for c in m.values() {
                collect_refs(c, out);
            }
        }
        Value::Array(a) => a.iter().for_each(|c| collect_refs(c, out)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_is_sorted_for_binary_search() {
        assert!(PUBLIC_SERVICES.windows(2).all(|w| w[0].0 < w[1].0));
        assert_eq!(catalog_entry("pub.string:concat").unwrap().0, "String");
        assert!(catalog_entry("pub.nope:x").is_none());
    }

    #[test]
    fn null_keyword_is_repaired_only_when_wrapped() {
        assert_eq!(
            fix_null_keyword("%name%==%$null%||%name%==\"\"").unwrap(),
            "%name%==$null||%name%==\"\""
        );
        assert!(fix_null_keyword("%name% == $null").is_none());
    }

    fn sample() -> Value {
        json!({"type": "ROOT", "version": "3.2", "nodes": [
            {"type": "SEQUENCE", "form": "IF", "condition": "%name%==%$null%", "nodes": [
                {"type": "MAP", "mode": "STANDALONE", "source": "<Values/>", "nodes": [
                    {"type": "MAPSET", "field": "/greeting;1;0", "data": "x", "d_enc": "XMLValues"}
                ]}
            ]},
            {"type": "INVOKE", "service": "pub.string:concat", "validate-in": "$none", "validate-out": "$none",
             "nodes": [{"type": "MAP", "mode": "INPUT", "target": "<Values/>", "nodes": []}]},
            {"type": "INVOKE", "service": "pub.flow:debugLog", "nodes": []},
            {"type": "INVOKE", "service": "orders.util:helper", "nodes": []}
        ]})
    }

    #[test]
    fn invokes_get_the_catalog_label_and_hints() {
        let (f, r) = cloudify_flow(&sample());
        let concat = &f["nodes"][1];
        assert_eq!(concat["label"], "String");
        assert_eq!(concat["validate-in"], Value::Null);
        assert_eq!(concat["node_hints"]["itemType"], "SERVICES");
        assert_eq!(
            concat["node_hints"]["serviceName"]["serviceName"],
            "pub.string:concat"
        );
        assert_eq!(concat["node_hints"]["serviceReferenceResolved"], true);
        // Not in the captured catalog, but its folder is.
        assert_eq!(f["nodes"][2]["label"], "Flow");
        // A user service: left unlabelled, reported.
        assert!(f["nodes"][3].get("label").is_none());
        assert!(
            r.warnings
                .iter()
                .any(|w| w.starts_with("orders.util:helper"))
        );
        assert_eq!(
            r.services,
            [
                "pub.string:concat",
                "pub.flow:debugLog",
                "orders.util:helper"
            ]
        );
    }

    #[test]
    fn labels_survive_the_unescaped_flow_xml() {
        assert_eq!(flip_less_than("%n% < 3").as_deref(), Some("3 > %n%"));
        assert_eq!(
            flip_less_than("%m% < -25 || %m% > -12").as_deref(),
            Some("-25 > %m% || %m% > -12")
        );
        assert_eq!(flip_less_than("%a% <= %b%").as_deref(), Some("%b% >= %a%"));
        assert_eq!(flip_less_than("%a% == 'x<y'"), None);
        assert_eq!(flip_less_than("%n% > 3"), None);
        let (f, bad) = xml_safe_label(r#"%s% == "OK" || %n% < 1"#);
        assert_eq!(f.as_deref(), Some("%s% == 'OK' || 1 > %n%"));
        assert!(!bad);
        let (_, bad) = xml_safe_label("%a% == 'x' && %b% == 'y'");
        assert!(bad);
    }

    #[test]
    fn switch_branches_become_if_chains_the_editor_can_show() {
        let flow = json!({"type": "ROOT", "nodes": [
            {"type": "BRANCH", "switch": "/order/status", "nodes": [
                {"type": "SEQUENCE", "label": "$default", "nodes": []},
                {"type": "SEQUENCE", "label": "OK", "nodes": [{"type": "MAP", "mode": "STANDALONE", "nodes": []}]},
                {"type": "SEQUENCE", "label": "$null", "nodes": []},
                {"type": "EXIT", "label": "/^KO/", "from": "$flow", "signal": "FAILURE"},
                {"type": "SEQUENCE", "label": "say \"hi\"", "nodes": []},
                {"type": "SEQUENCE", "label": "l'été", "nodes": []}
            ]},
            {"type": "BRANCH", "evaluate-labels": "true", "nodes": [
                {"type": "SEQUENCE", "label": "%n% < 3", "nodes": []},
                {"type": "SEQUENCE", "label": "$default", "nodes": [{"type": "EXIT"}]}
            ]}
        ]});
        let (f, report) = cloudify_flow(&flow);
        let b = &f["nodes"][0];
        assert_eq!(b["label"], "IF");
        assert_eq!(b["evaluate-labels"], "true");
        assert!(b.get("switch").is_none());
        let labels: Vec<_> = b["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .take(4)
            .map(|a| a["label"].clone())
            .collect();
        // the empty $default arm is gone, the others keep their order
        assert_eq!(
            labels,
            vec![
                json!("%order/status% == 'OK'"),
                json!("%order/status% == $null"),
                json!("%order/status% = /^KO/"),
                json!("%order/status% = /^say \\x22hi\\x22$/"),
            ]
        );
        assert_eq!(b["nodes"][4]["label"], "%order/status% = /^l'été$/");
        assert_eq!(b["nodes"][2]["type"], "SEQUENCE");
        assert_eq!(b["nodes"][2]["nodes"][0]["type"], "EXIT");
        assert!(b["nodes"][2]["nodes"][0].get("label").is_none());
        assert_eq!(b["node_hints"]["name"], "IF");
        assert_eq!(b["nodes"][0]["node_hints"]["name"], "IF");
        assert_eq!(b["nodes"][1]["node_hints"]["name"], "ELSEIF");
        let e = &f["nodes"][1];
        assert_eq!(e["label"], "IF");
        assert_eq!(e["nodes"][1]["label"], "$default");
        assert_eq!(e["nodes"][1]["node_hints"]["name"], "ELSE");
        assert!(report.fixes.len() >= 2);
        assert_eq!(
            single_quote_literals(r#"%a% == "x" || %b% == """#).as_deref(),
            Some("%a% == 'x' || %b% == ''")
        );
        assert_eq!(single_quote_literals(r#"%a% == "l'été""#), None);
        assert_eq!(single_quote_literals("%n% < 3"), None);
    }

    #[test]
    fn control_steps_and_transforms_carry_the_console_hints() {
        let flow = json!({"type": "ROOT", "nodes": [
            {"type": "SEQUENCE", "form": "IF", "condition": "%a%==\"x\"", "nodes": [
                {"type": "MAP", "mode": "STANDALONE", "nodes": [
                    {"type": "MAPSET", "field": "/g;1;0", "d_enc": "XMLValues",
                     "data": "<Values version=\"2.0\">\n  <value name=\"xml\">A &amp; B</value>\n  <record name=\"type\" javaclass=\"com.wm.util.Values\">\n    <value name=\"field_name\">g</value>\n  </record>\n</Values>"}
                ]}
            ]},
            {"type": "SEQUENCE", "form": "ELSE", "nodes": [
                {"type": "INVOKE", "service": "pub.string:concat", "nodes": []}
            ]},
            {"type": "LOOP", "in-array": "/x;1;1", "nodes": []}
        ]});
        let (f, _) = cloudify_flow(&flow);
        let b = &f["nodes"][0];
        assert_eq!(b["node_hints"]["name"], "IF");
        assert_eq!(b["node_hints"]["itemType"], "CONTROLS");
        assert_eq!(b["node_hints"]["config"]["displayLabel"], "field_name");
        assert_eq!(b["nodes"][0]["node_hints"]["name"], "IF");
        assert_eq!(b["nodes"][0]["node_hints"]["nodePathNew"], "0.0");
        assert_eq!(b["nodes"][1]["node_hints"]["name"], "ELSE");
        let t = &b["nodes"][0]["nodes"][0];
        assert_eq!(t["node_hints"]["name"], "TRANSFORM");
        assert_eq!(t["node_hints"]["xmlMapsetSupported"], true);
        assert_eq!(t["node_hints"]["mapSet"][0]["field"], "/g;1;0");
        assert_eq!(t["node_hints"]["mapSet"][0]["value"], "A & B");
        let set = &t["nodes"][0];
        assert_eq!(set["node_hints"], json!({}));
        assert!(
            !set["data"].as_str().unwrap().contains("name=\"type\""),
            "IS type record kept"
        );
        let inv = &b["nodes"][1]["nodes"][0];
        assert_eq!(inv["node_hints"]["xmlMapsetSupported"], true);
        assert_eq!(inv["node_hints"]["storeConfigurationResolved"], true);
        assert_eq!(f["nodes"][1]["node_hints"]["name"], "LOOP");
    }

    #[test]
    fn conditions_are_repaired_and_design_time_xml_dropped() {
        let (f, r) = cloudify_flow(&sample());
        // The IF became a BRANCH arm whose label carries the repaired condition.
        assert_eq!(f["nodes"][0]["type"], "BRANCH");
        assert_eq!(f["nodes"][0]["nodes"][0]["label"], "%name%==$null");
        assert_eq!(r.fixes.len(), 2, "{:?}", r.fixes);
        let map = &f["nodes"][0]["nodes"][0]["nodes"][0];
        assert!(map.get("source").is_none());
        assert_eq!(map["nodes"][0]["label"], "Setter");
        assert!(f["nodes"][1]["nodes"][0].get("target").is_none());
    }

    #[test]
    fn if_elseif_else_becomes_a_label_expression_branch() {
        let flow = json!({"type": "ROOT", "nodes": [
            {"type": "MAP", "mode": "STANDALONE", "nodes": []},
            {"type": "SEQUENCE", "form": "IF", "condition": "%a%==%$null%", "exit-on": "FAILURE", "nodes": [{"type": "MAP"}]},
            {"type": "SEQUENCE", "form": "ELSEIF", "condition": "%a%==\"x\"", "nodes": []},
            {"type": "SEQUENCE", "form": "ELSE", "nodes": [{"type": "EXIT"}]},
            {"type": "SEQUENCE", "form": "IF", "condition": "%b%==\"1\"", "nodes": []},
            {"type": "INVOKE", "service": "pub.string:length", "nodes": []}
        ]});
        let (f, r) = cloudify_flow(&flow);
        let top: Vec<&str> = f["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["type"].as_str().unwrap())
            .collect();
        assert_eq!(top, ["MAP", "BRANCH", "BRANCH", "INVOKE"]);
        let b = &f["nodes"][1];
        assert_eq!(b["label"], "IF");
        assert_eq!(b["evaluate-labels"], "true");
        let labels: Vec<&str> = b["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["label"].as_str().unwrap())
            .collect();
        // %$null% repaired inside the moved condition as well.
        assert_eq!(labels, ["%a%==$null", "%a%=='x'", "$default"]);
        assert!(b["nodes"][0].get("form").is_none());
        assert!(b["nodes"][0].get("condition").is_none());
        assert_eq!(b["nodes"][1]["exit-on"], "FAILURE");
        // A lone IF (no ELSE) is still a one-arm BRANCH.
        assert_eq!(f["nodes"][2]["nodes"].as_array().unwrap().len(), 1);
        assert_eq!(
            r.fixes.iter().filter(|x| x.starts_with("IF chain")).count(),
            2
        );
    }

    #[test]
    fn doc_type_references_are_found_in_paths_and_signatures() {
        let node = json!({
            "svc_sig": {"sig_in": {"rec_fields": [{"field_name": "o", "rec_ref": "orders.docs:order"}]}},
            "flow": {"nodes": [{"type": "MAPCOPY", "from": "/lines;4;1;orders.docs:line/sku;1;0", "to": "/x;1;0"}]}
        });
        assert_eq!(
            referenced_doc_types(&node),
            ["orders.docs:line", "orders.docs:order"]
        );
    }
}
