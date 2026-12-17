//! saas_* tools: IBM webMethods Hybrid Integration (SaaS) tenants.
//!
//! A second `#[tool_router]` block on [`WmServer`], merged with the IS tools
//! in `WmServer::all_tools_router`. The tools are only advertised when at
//! least one tenant is configured (WM_SAAS_* or the `saas` section of
//! WM_CONFIG).

use crate::params::*;
use crate::saas::{Body, SaasClient, seg};
use crate::server::{WmServer, error_result, json_result, parse_json};
use rmcp::{handler::server::wrapper::Parameters, model::*, tool, tool_router};
use serde_json::{Value, json};
use std::borrow::Cow;

impl WmServer {
    pub(crate) fn get_saas(&self, tenant: &Option<String>) -> Result<&SaasClient, ErrorData> {
        let name = match tenant.as_deref().or(self.default_saas.as_deref()) {
            Some(n) => n,
            None => {
                return Err(ErrorData {
                    code: ErrorCode::INVALID_PARAMS,
                    message: Cow::Borrowed(
                        "No SaaS tenant configured. Set WM_SAAS_URL (https://<tenant>.<region>.int.ipaas.automation.ibm.com) and WM_SAAS_API_KEY or WM_SAAS_API_KEY_FILE, or add a \"saas\" section to the WM_CONFIG file.",
                    ),
                    data: None,
                });
            }
        };
        self.saas.get(name).map(|c| c.as_ref()).ok_or_else(|| {
            let mut available: Vec<&str> = self.saas.keys().map(|s| s.as_str()).collect();
            available.sort();
            ErrorData {
                code: ErrorCode::INVALID_PARAMS,
                message: Cow::Owned(format!(
                    "Unknown SaaS tenant '{name}'. Available: {available:?}"
                )),
                data: None,
            }
        })
    }
}

/// `{"key": "value"}` JSON text -> query pairs (numbers/booleans stringified).
pub(crate) fn parse_query(q: &Option<String>) -> Result<Vec<(String, String)>, String> {
    let Some(q) = q.as_deref().filter(|q| !q.trim().is_empty()) else {
        return Ok(Vec::new());
    };
    match parse_json(q)? {
        Value::Object(m) => Ok(m
            .into_iter()
            .filter(|(_, v)| !v.is_null())
            .map(|(k, v)| {
                let v = match v {
                    Value::String(s) => s,
                    other => other.to_string(),
                };
                (k, v)
            })
            .collect()),
        _ => Err("query must be a JSON object of name/value pairs".into()),
    }
}

/// Unwrap v1's `{"output": ...}` envelope when it is the only content.
pub(crate) fn output_of(v: Value) -> Value {
    match v {
        Value::Object(mut m) if m.contains_key("output") && m.len() <= 2 => {
            m.remove("output").unwrap_or(Value::Null)
        }
        other => other,
    }
}

pub(crate) const PROJECTS: &str = "/apis/v1/rest/projects";

/// `/apis/v1/rest/projects/<project><suffix>`.
pub(crate) fn project_path(project: &str, suffix: &str) -> String {
    format!("{PROJECTS}/{}{suffix}", seg(project))
}

/// Drop the null members of a JSON object (optional fields left out).
pub(crate) fn strip_nulls(v: Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(m.into_iter().filter(|(_, v)| !v.is_null()).collect()),
        other => other,
    }
}

/// The download link of an export answer, wherever the API version puts it.
fn download_link(v: &Value) -> Option<String> {
    [
        "/output/download_link",
        "/download_link",
        "/output/downloadLink",
        "/downloadLink",
    ]
    .iter()
    .find_map(|p| v.pointer(p).and_then(Value::as_str))
    .map(str::to_string)
}

/// POST an export endpoint and save the archive: either the answer IS the
/// zip, or it is JSON with a pre-signed download link (fetched without the
/// API key).
pub(crate) async fn export_to_file(
    c: &SaasClient,
    path: &str,
    save_to: &str,
) -> Result<Value, String> {
    let r = c.send(reqwest::Method::POST, path, &[], Body::None).await?;
    if r.status.is_success() && r.body.starts_with(b"PK") {
        crate::saas::write_file(save_to, &r.body)?;
        return Ok(json!({"saved_to": save_to, "bytes": r.body.len()}));
    }
    let v = crate::saas::interpret(&r)?;
    let link =
        download_link(&v).ok_or_else(|| format!("export answer has no download link: {v}"))?;
    let bytes = c.download_link(&link, save_to).await?;
    Ok(json!({"saved_to": save_to, "bytes": bytes}))
}

pub(crate) const CONTROL_PLANE: &str = "/apis/v1/rest/control-plane/runtimes";
const GIT_ACCOUNTS: &str = "/apis/v1/rest/configurations/version-control/accounts";

/// `/apis/v1/rest/control-plane/runtimes/<alias><suffix>`.
pub(crate) fn runtime_path(runtime: &str, suffix: &str) -> String {
    format!("{CONTROL_PLANE}/{}{suffix}", seg(runtime))
}

/// Normalize the asset type of the runtime configuration APIs.
fn asset_kind(t: &str) -> Result<&'static str, String> {
    match t
        .trim()
        .to_lowercase()
        .replace(['_', '-', ' '], "")
        .as_str()
    {
        "settings" | "setting" | "extendedsettings" | "extendedsetting" => Ok("settings"),
        "globalvariable" | "globalvariables" | "gv" => Ok("globalvariable"),
        "jms" | "jmsalias" | "jmsaliases" => Ok("jms"),
        "jndi" | "jndialias" | "jndialiases" => Ok("jndi"),
        other => Err(format!(
            "asset_type must be settings, globalvariable, jms or jndi (got {other:?})"
        )),
    }
}

/// Method, path and body of saas_runtime_config_set for one asset kind and
/// mode (create / update / override), following the IWHI runtime
/// configuration APIs.
fn config_set_request(
    kind: &str,
    mode: &str,
    runtime: &str,
    asset_id: Option<&str>,
    value: &str,
) -> Result<(reqwest::Method, String, Value), String> {
    use reqwest::Method;
    if kind == "settings" {
        let id = asset_id.ok_or("asset_id (the watt.* setting name) is required for settings")?;
        if mode != "update" {
            return Err("extended settings only support mode update".into());
        }
        let path = runtime_path(runtime, &format!("/configurations/settings/{}", seg(id)));
        return Ok((Method::PUT, path, json!({ "value": value })));
    }
    let properties = match parse_json(value)? {
        Value::Array(a) => Value::Array(a),
        Value::Object(o) if o.get("properties").is_some_and(Value::is_array) => {
            o["properties"].clone()
        }
        _ => {
            return Err(
                "value must be a JSON array of {\"propertyKey\":...,\"value\":...} (or {\"properties\": [...]})"
                    .into(),
            );
        }
    };
    let body = json!({ "properties": properties });
    let is_designtime = runtime == "default";
    let asset = match (kind, asset_id) {
        ("globalvariable", _) => String::new(),
        (_, Some(id)) => format!("/{}", seg(id)),
        (_, None) => return Err(format!("asset_id (the {kind} alias name) is required")),
    };
    let method = match mode {
        "create" if kind == "globalvariable" => {
            return Err(
                "global variables are created in the Cloud Designtime; use mode update".into(),
            );
        }
        "create" => Method::POST,
        "update" => Method::PUT,
        "override" => Method::PATCH,
        other => {
            return Err(format!(
                "mode must be create, update or override (got {other:?})"
            ));
        }
    };
    if mode == "override" && is_designtime {
        return Err("override applies a Designtime value to a self-managed runtime: pass that runtime's alias, not \"default\"".into());
    }
    if mode != "override" && !is_designtime {
        return Err(format!(
            "{kind} assets are created/updated in the Cloud Designtime only (runtime \"default\"); use mode override for runtime {runtime:?}"
        ));
    }
    let path = runtime_path(runtime, &format!("/configurations/{kind}{asset}"));
    Ok((method, path, body))
}

fn git_account_body(p: &SaasGitAccountParam) -> Value {
    json!({
        "displayName": p.display_name,
        "type": p.provider.trim().to_lowercase(),
        "hostname": p.hostname,
        "credentials": {
            "username": p.username,
            "accessToken": p.access_token,
        },
    })
}

// ── Flows: helpers shared by the saas_flow_* tools ─────────────────────

/// Name and uid of a project given either of them.
pub(crate) async fn resolve_project(
    c: &SaasClient,
    project: &str,
) -> Result<(String, String), String> {
    let v = output_of(c.get(&project_path(project, ""), &[]).await?);
    let name = v
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(project)
        .to_string();
    let uid = v
        .get("uid")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("project {project}: the tenant answered without a uid: {v}"))?
        .to_string();
    Ok((name, uid))
}

/// Every flow of a project, flow services and Develop-Anywhere flows alike
/// (the public assets API only lists the former). Route of the tenant's
/// external flow API, used by IBM's own IDE tooling; not in the public API
/// reference.
pub(crate) async fn flow_listing(c: &SaasClient, uid: &str) -> Result<Vec<Value>, String> {
    let v = c
        .get(
            &format!("/integration/rest/external/v1/ut-flow/flows/{}", seg(uid)),
            &[],
        )
        .await?;
    Ok(v.get("flowServices")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default())
}

/// `wmio` = flow service, `edge` = Develop-Anywhere flow.
pub(crate) fn kind_label(raw: &str) -> &'static str {
    match raw {
        "wmio" => "flow_service",
        "edge" => "deploy_anywhere",
        _ => "other",
    }
}

pub(crate) fn parse_kind(kind: &str) -> Result<&'static str, String> {
    match kind.trim().to_lowercase().replace(['-', ' '], "_").as_str() {
        "flow_service" | "flowservice" | "wmio" | "service" => Ok("flow_service"),
        "deploy_anywhere" | "develop_anywhere" | "edge" | "dada" => Ok("deploy_anywhere"),
        other => Err(format!(
            "kind must be flow_service or deploy_anywhere (got {other:?})"
        )),
    }
}

/// `(flow, svc_sig)` from node_get output, a bare node, or {flow, svc_sig}.
pub(crate) fn node_parts(node_data: &str) -> Result<(Value, Value), String> {
    let v = parse_json(node_data)?;
    let node = v.get("node").cloned().unwrap_or(v);
    let flow = node
        .get("flow")
        .cloned()
        .filter(|f| f.get("nodes").is_some())
        .ok_or("node_data has no flow tree (expected node_get output, or {\"flow\": {...}, \"svc_sig\": {...}})")?;
    let sig = node
        .get("svc_sig")
        .cloned()
        .filter(|s| s.get("sig_in").is_some() || s.get("sig_out").is_some())
        .ok_or("node_data has no svc_sig with sig_in / sig_out")?;
    Ok((flow, sig))
}

/// Names of the fields of a signature record (sig_in / sig_out).
fn sig_fields(sig: &Value, which: &str) -> Vec<String> {
    sig.pointer(&format!("/{which}/rec_fields"))
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|f| {
                    f.get("field_name")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Adapt the tree for the cloud editor and create a Develop-Anywhere flow
/// with the API key (the tenant's external edge API, the one IBM's own IDE
/// tooling uses), then check it is listed.
pub(crate) async fn create_flow(
    c: &SaasClient,
    project: &str,
    flow_name: &str,
    kind: &str,
    flow: &Value,
    svc_sig: &Value,
    commit_message: Option<&str>,
) -> Result<Value, String> {
    if flow_name.is_empty()
        || !flow_name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
    {
        return Err(format!(
            "flow name {flow_name:?}: use letters, digits and _ only"
        ));
    }
    let kind = parse_kind(kind)?;
    if kind != "deploy_anywhere" {
        return Err("kind flow_service: the tenant offers no API-key route to create a classic flow service (gap documented in SAAS_API_GAP.md). Create a deploy-anywhere flow (kind deploy_anywhere), or create the flow service in the console / import an export with saas_flow_import".into());
    }
    let (name, uid) = resolve_project(c, project).await?;
    let (cloud_flow, report) = crate::saas::flow::cloudify_flow(flow);
    let payload = json!({
        "displayName": flow_name,
        "flowName": flow_name,
        "flowJson": cloud_flow.to_string(),
        "containsErrors": false,
        "svc_sig": svc_sig,
        "gitCommitMessage": commit_message.unwrap_or("created by wm-mcp-server"),
        "svc_in_validator_options": "none",
        "svc_out_validator_options": "none",
        "auditoption": "2",
        "projectName": uid,
        "edgeServer": Value::Null,
    });
    let answer = c
        .post("/integration/rest/external/v1/ut-flow/edge/flow", Some(&payload))
        .await
        .map_err(|e| {
            if e.contains("already exists") {
                format!("{e} -- the tenant has no API-key route to overwrite a Develop-Anywhere flow: delete it first (saas_flow_delete) or pick another name")
            } else {
                e
            }
        })?;
    let ns_name = answer
        .pointer("/integration/serviceData/nsName")
        .or_else(|| answer.pointer("/integration/serviceData/serviceFullName"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let listed = flow_listing(c, &uid).await.ok().and_then(|l| {
        l.into_iter()
            .find(|f| f.get("name").and_then(Value::as_str) == Some(flow_name))
    });
    let verification = match &listed {
        Some(f) => {
            let raw = f.get("type").and_then(Value::as_str).unwrap_or("");
            json!({"status": if kind_label(raw) == kind { "ok" } else { "unexpected kind" }, "listed_as": kind_label(raw)})
        }
        None => {
            json!({"status": "not listed", "hint": "the tenant accepted the flow but does not list it: check the project in the console"})
        }
    };
    Ok(json!({
        "project": name,
        "project_uid": uid,
        "flow": flow_name,
        "kind": kind,
        "ns_name": ns_name,
        "verification": verification,
        "services_called": report.services,
        "fixes": report.fixes,
        "warnings": report.warnings,
    }))
}

/// Run a flow service over its HTTP invocation URL with the API key: the
/// JSON body is the input pipeline, the answer the output pipeline. (The
/// public `POST /apis/v1/rest/projects/{p}/flows/{f}/run` ignores its body:
/// verified, the flow receives no input.)
pub(crate) async fn invoke_flow(
    c: &SaasClient,
    uid: &str,
    flow: &str,
    input: &Value,
) -> Result<Value, String> {
    let path = format!(
        "/integration/rest/external/integration/run/development/{}/{}",
        seg(uid),
        seg(flow)
    );
    c.post(&path, Some(input)).await.map_err(|e| {
        if e.contains("UnknownServiceException") {
            format!("{e} -- no flow service {flow:?} in this project: a Develop-Anywhere flow has no API-key execution route (it runs from the console or on a runtime)")
        } else if e.contains("not enabled to be invoked over HTTP") {
            format!("{e} -- switch on \"Invoke over HTTP\" on the flow service's Overview page in the console (no API-key route sets it)")
        } else {
            e
        }
    })
}

/// `(agentGroup, agentID)` of a runtime by name through the control plane;
/// the Cloud Designtime when `runtime` is None.
pub(crate) async fn runtime_agent(
    c: &SaasClient,
    runtime: Option<&str>,
) -> Result<(String, String), String> {
    let list = c.get(CONTROL_PLANE, &[]).await?;
    let runtimes = list.as_array().cloned().unwrap_or_default();
    let wanted = runtime.map(str::to_lowercase);
    let found = runtimes.iter().find(|r| {
        let names = ["name", "actualName", "displayName"]
            .iter()
            .filter_map(|k| r.get(*k).and_then(Value::as_str))
            .map(str::to_lowercase)
            .collect::<Vec<_>>();
        match &wanted {
            Some(w) => names.iter().any(|n| n == w),
            None => names
                .iter()
                .any(|n| n == "clouddesigntime" || n == "cloud designtime"),
        }
    });
    let r = found.ok_or_else(|| match runtime {
        Some(n) => format!("no runtime named {n:?} (see saas_runtime_list)"),
        None => "the Cloud Designtime is not in saas_runtime_list".to_string(),
    })?;
    let id = r
        .get("agentID")
        .and_then(Value::as_str)
        .ok_or("runtime without agentID")?;
    let group = r
        .get("agentGroup")
        .and_then(Value::as_str)
        .unwrap_or("default");
    Ok((group.to_string(), id.to_string()))
}

/// Execute a Develop-Anywhere flow with the API key on the Cloud Designtime
/// or on a runtime: `POST /integration/rest/api/edge/flow/execute/<uid>/<flow>`
/// (JSON input pipeline; verified 2026-10-16), answer `{result: <pipeline>}`
/// plus routing fields that are not produced by the flow and are dropped.
pub(crate) async fn execute_flow(
    c: &SaasClient,
    uid: &str,
    flow: &str,
    input: &Value,
    runtime: Option<&str>,
) -> Result<Value, String> {
    let path = format!(
        "/integration/rest/api/edge/flow/execute/{}/{}",
        seg(uid),
        seg(flow)
    );
    let query: Vec<(String, String)> = match runtime {
        Some(r) => {
            let (group, id) = runtime_agent(c, Some(r)).await?;
            vec![("agentGroup".into(), group), ("agentID".into(), id)]
        }
        None => Vec::new(),
    };
    let v = c
        .call(reqwest::Method::POST, &path, &query, Body::Json(input))
        .await
        .map_err(|e| {
            if e.contains("Unknown service") {
                format!("{e} -- no deploy-anywhere flow {flow:?} in this project (a classic flow service is invoked with saas_flow_invoke)")
            } else {
                e
            }
        })?;
    let mut out = v.get("result").cloned().unwrap_or(v);
    if let Value::Object(m) = &mut out {
        for k in [
            "agentGroup",
            "agentID",
            "readFromInputStream",
            "serviceName",
            "tenantId",
        ] {
            m.remove(k);
        }
    }
    Ok(out)
}

#[tool_router(router = saas_tool_router, vis = "pub(crate)")]
impl WmServer {
    // ── Tenant ─────────────────────────────────────────────────────────

    #[tool(
        description = "Check the connection to an IBM webMethods Hybrid Integration (SaaS) tenant: URL, where the API key comes from, and a live authenticated call (project count). Run this first when a saas_* tool fails with 401/403.\n\nAuthentication is an API key generated in the IBM SaaS Console (Access management > instance > API keys), sent as the X-INSTANCE-API-KEY header. A personal key has the permissions of its user; a service-ID key can only run flows/workflows (no create/update/delete)."
    )]
    async fn saas_status(
        &self,
        Parameters(p): Parameters<SaasTenantParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let t = c.tenant();
        let mut out = json!({
            "url": c.base_url(),
            "api_key_source": t.key_source,
            "timeout_secs": t.timeout,
        });
        if let Some(problem) = c.problem() {
            out["status"] = json!("misconfigured");
            out["problem"] = json!(problem);
            return error_result(&serde_json::to_string_pretty(&out).unwrap_or_default());
        }
        let started = std::time::Instant::now();
        match c.get("/apis/v1/rest/projects", &[]).await {
            Ok(v) => {
                let projects = output_of(v);
                out["status"] = json!("connected");
                out["latency_ms"] = json!(started.elapsed().as_millis() as u64);
                out["project_count"] = json!(projects.as_array().map(|a| a.len()));
                json_result(&out)
            }
            Err(e) => {
                out["status"] = json!("error");
                out["error"] = json!(e);
                error_result(&serde_json::to_string_pretty(&out).unwrap_or_default())
            }
        }
    }

    #[tool(
        description = "Call any REST endpoint of the SaaS tenant with its API key -- the escape hatch for the public APIs that have no dedicated saas_* tool. Read 'wm://docs/saas-reference' first for the endpoint catalogue; do not invent paths.\n\nThe path is relative to the tenant (https://<tenant>.<region>.int.ipaas.automation.ibm.com), e.g. GET /apis/v1/rest/projects, GET /apis/v1/rest/projects/<project>/assets, GET /apis/v1/rest/control-plane/runtimes. Returns the JSON answer (or {status, text} for a non-JSON body); errors come back with the tenant's message (IWHI answers some failures with HTTP 200 + code -1, which is reported as an error too)."
    )]
    async fn saas_api_call(
        &self,
        Parameters(p): Parameters<SaasApiCallParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let method = match p.method.trim().to_uppercase().as_str() {
            "GET" => reqwest::Method::GET,
            "POST" => reqwest::Method::POST,
            "PUT" => reqwest::Method::PUT,
            "PATCH" => reqwest::Method::PATCH,
            "DELETE" => reqwest::Method::DELETE,
            other => return error_result(&format!("unsupported method {other:?}")),
        };
        if !p.path.starts_with("/apis/") && !p.path.starts_with("/integration/rest/external/") {
            return error_result(
                "path must start with /apis/ (public REST APIs) or /integration/rest/external/ (API-key edge endpoints); the console's own /integration/rest routes need a browser session and are off limits for this server",
            );
        }
        let query = match parse_query(&p.query) {
            Ok(q) => q,
            Err(e) => return error_result(&e),
        };
        let body = match p.body.as_deref().filter(|b| !b.trim().is_empty()) {
            None => None,
            Some(b) => match parse_json(b) {
                Ok(v) => Some(v),
                Err(e) => return error_result(&e),
            },
        };
        let b = body.as_ref().map(Body::Json).unwrap_or(Body::None);
        match c.call(method, &p.path, &query, b).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    // ── Projects ───────────────────────────────────────────────────────

    #[tool(
        description = "List the projects of the SaaS tenant (webMethods Integration). The `name` of each project is what every other saas_project_* / saas_flow_* / saas_workflow_* tool takes as `project`."
    )]
    async fn saas_project_list(
        &self,
        Parameters(p): Parameters<SaasTenantParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        match c.get("/apis/v1/rest/projects", &[]).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Get one project of the SaaS tenant (uid, name, visibility, workflow / flow service counts, dates; include_collaborators=true adds who it is shared with)."
    )]
    async fn saas_project_get(
        &self,
        Parameters(p): Parameters<SaasProjectGetParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let path = format!("/apis/v1/rest/projects/{}", seg(&p.project));
        let q: Vec<(String, String)> = if p.include_collaborators.unwrap_or(false) {
            vec![("includeCollaborators".into(), "true".into())]
        } else {
            Vec::new()
        };
        match c.get(&path, &q).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }
    #[tool(
        description = "Create a project on the SaaS tenant (private by default). On a deploy-anywhere tenant the project gets an IS package of the same name; external_git links it to your own Git repository instead of the platform one; a fixed uid keeps publishes mapped across environments."
    )]
    async fn saas_project_create(
        &self,
        Parameters(p): Parameters<SaasProjectCreateParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let mut body = json!({ "name": p.name });
        if let Some(d) = &p.description {
            body["description"] = json!(d);
        }
        if let Some(v) = &p.visibility {
            let v = v.trim().to_lowercase();
            if v != "private" && v != "public" {
                return error_result("visibility must be private or public");
            }
            body["visibility"] = json!(v);
        }
        if let Some(u) = &p.uid {
            body["UID"] = json!(u);
        }
        if let Some(g) = &p.external_git {
            match parse_json(g) {
                Ok(v @ Value::Object(_)) => {
                    body["externalGitDetails"] = v;
                    body["syncStorage"] = json!("git");
                }
                _ => return error_result("external_git must be a JSON object"),
            }
        }
        match c.post(PROJECTS, Some(&body)).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(description = "Rename a project and/or change its description.")]
    async fn saas_project_update(
        &self,
        Parameters(p): Parameters<SaasProjectUpdateParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        if p.new_name.is_none() && p.description.is_none() {
            return error_result("nothing to change: pass new_name and/or description");
        }
        let body = json!({
            "name": p.new_name.as_deref().unwrap_or(&p.project),
            "description": p.description,
        });
        let body = strip_nulls(body);
        match c.put(&project_path(&p.project, ""), &body).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Delete a project of the SaaS tenant with everything in it (workflows, flow services, APIs, parameters...). Irreversible: export it first with saas_project_export if in doubt."
    )]
    async fn saas_project_delete(
        &self,
        Parameters(p): Parameters<SaasProjectDeleteParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let r = if p.force.unwrap_or(false) {
            let body = json!({
                "force_delete": true,
                "confirm_project_name": format!("Delete {}", p.project),
            });
            c.call(
                reqwest::Method::DELETE,
                &project_path(&p.project, ""),
                &[],
                Body::Json(&body),
            )
            .await
        } else {
            c.delete(&project_path(&p.project, ""), &[]).await
        };
        match r {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "List the assets of a project: workflows (by uid), flow services (by name), REST/SOAP APIs, listeners, messaging... These ids/names are what the saas_flow_* and saas_workflow_* tools take."
    )]
    async fn saas_project_assets(
        &self,
        Parameters(p): Parameters<SaasProjectAssetsParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let q: Vec<(String, String)> = if p.detailed.unwrap_or(false) {
            vec![("complete".into(), "true".into())]
        } else {
            Vec::new()
        };
        match c.get(&project_path(&p.project, "/assets"), &q).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Export a whole project to a local .zip (the tenant builds the archive and returns a download link that is fetched without the API key). The archive can be re-imported with saas_project_import, here or on another tenant."
    )]
    async fn saas_project_export(
        &self,
        Parameters(p): Parameters<SaasProjectExportParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let path = project_path(&p.project, "/export");
        match export_to_file(c, &path, &p.save_to).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Import a project export (.zip from saas_project_export) into the tenant, optionally under another name (new_project_name), with a visibility and a configurations document (variables, connections...). The tenant records a deployment and deploys the latest version. Importing into the tenant the export came from is refused."
    )]
    async fn saas_project_import(
        &self,
        Parameters(p): Parameters<SaasProjectImportParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let mut fields: Vec<(&str, &str)> = Vec::new();
        if let Some(n) = p.new_project_name.as_deref() {
            fields.push(("new_project_name", n));
        }
        if let Some(v) = p.visibility.as_deref() {
            fields.push(("visibility", v));
        }
        let configurations = match p.configurations.as_deref().filter(|s| !s.trim().is_empty()) {
            None => None,
            Some(s) => match crate::server_saas_mgmt::json_file_or_text(s) {
                Ok(v) => Some(v.to_string()),
                Err(e) => return error_result(&e),
            },
        };
        let json_fields: Vec<(&str, &str)> = configurations
            .as_deref()
            .map(|c| vec![("configurations", c)])
            .unwrap_or_default();
        let q = vec![
            (
                "version".to_string(),
                p.new_version.unwrap_or(false).to_string(),
            ),
            ("force".to_string(), p.force.unwrap_or(true).to_string()),
        ];
        match c
            .upload_parts(
                reqwest::Method::POST,
                "/apis/v1/rest/project-import",
                &q,
                &fields,
                &json_fields,
                Some(("project", &p.file)),
            )
            .await
        {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Share a private project with users (read and/or write): JSON {\"user@example.com\":{\"read\":true,\"write\":false}}. Owner or administrator only. The answer lists the users added and those not found."
    )]
    async fn saas_project_share(
        &self,
        Parameters(p): Parameters<SaasProjectShareParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let collaborators = match parse_json(&p.collaborators) {
            Ok(v @ Value::Object(_)) => v,
            Ok(_) => {
                return error_result("collaborators must be a JSON object user -> {read, write}");
            }
            Err(e) => return error_result(&e),
        };
        let body = json!({"collaborators": collaborators});
        match c
            .post(&project_path(&p.project, "/collaborators"), Some(&body))
            .await
        {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Revoke the access of users (comma-separated) to a private project. Owner or administrator only."
    )]
    async fn saas_project_revoke(
        &self,
        Parameters(p): Parameters<SaasProjectRevokeParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let users: Vec<String> = p
            .users
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if users.is_empty() {
            return error_result("users must name at least one user");
        }
        let body = json!({"collaborators": users});
        match c
            .call(
                reqwest::Method::DELETE,
                &project_path(&p.project, "/collaborators"),
                &[],
                Body::Json(&body),
            )
            .await
        {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Transfer the ownership of a private project to another user (owner or administrator only); the previous owner stays a collaborator unless keep_previous_owner=false."
    )]
    async fn saas_project_transfer(
        &self,
        Parameters(p): Parameters<SaasProjectTransferParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let body = json!({
            "username": p.username,
            "keepPreviousOwnerAsCollaborator": p.keep_previous_owner.unwrap_or(true),
        });
        match c.put(&project_path(&p.project, "/ownership"), &body).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Create a release version of a deploy-anywhere project linked to an external Git repository: a release branch is created from the base branch at current_version and the base branch is bumped to new_version (semantic versions). API key route of the ut-flow edge API."
    )]
    async fn saas_project_version_create(
        &self,
        Parameters(p): Parameters<SaasProjectVersionParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let q = vec![
            ("currentVersion".to_string(), p.current_version.clone()),
            ("newVersion".to_string(), p.new_version.clone()),
            (
                "includeLocalChanges".to_string(),
                p.include_local_changes.unwrap_or(false).to_string(),
            ),
            (
                "baseBranch".to_string(),
                p.base_branch.clone().unwrap_or_else(|| "main".into()),
            ),
        ];
        let path = format!(
            "/integration/rest/external/v1/ut-flow/edge/{}/version",
            seg(&p.project)
        );
        match c
            .call(reqwest::Method::POST, &path, &q, Body::Json(&json!({})))
            .await
        {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Move a deploy-anywhere project from the platform-managed Git repository to an external Git repository (account from saas_git_account_list, repository path, branch)."
    )]
    async fn saas_project_migrate_repo(
        &self,
        Parameters(p): Parameters<SaasProjectMigrateRepoParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let body = json!({"externalGitDetails": {
            "gitAccountName": p.git_account,
            "pathToRepository": p.path_to_repository,
            "branch": p.branch,
        }});
        let path = format!("/apis/v2/rest/projects/{}/migrate", seg(&p.project));
        match c.post(&path, Some(&body)).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    // ── Flow services ──────────────────────────────────────────────────

    #[tool(
        description = "Export one flow service (with its dependencies) of a SaaS project to a local .zip, for saas_flow_import into another project or tenant."
    )]
    async fn saas_flow_export(
        &self,
        Parameters(p): Parameters<SaasFlowExportParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let path = project_path(&p.project, &format!("/flows/{}/export", seg(&p.flow)));
        match export_to_file(c, &path, &p.save_to).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Import a flow service export (.zip from saas_flow_export) into a SaaS project."
    )]
    async fn saas_flow_import(
        &self,
        Parameters(p): Parameters<SaasAssetImportParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let path = project_path(&p.project, "/flow-import");
        match c.upload(&path, "recipe", &p.file, &[]).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Delete a flow service of a SaaS project (public API). Irreversible: export it first if in doubt. A deploy-anywhere flow is deleted through the IDE route (project uid) and checked gone from the listing; tenant versions that answer 405 there are reported."
    )]
    async fn saas_flow_delete(
        &self,
        Parameters(p): Parameters<SaasFlowParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let r = async {
            let (_, uid) = resolve_project(c, &p.project).await?;
            let listing = flow_listing(c, &uid).await.unwrap_or_default();
            let kind = listing
                .iter()
                .find(|f| f.get("name").and_then(Value::as_str) == Some(p.flow.as_str()))
                .and_then(|f| f.get("type").and_then(Value::as_str))
                .map(kind_label)
                .unwrap_or("flow_service");
            if kind == "deploy_anywhere" {
                // Served with the API key since Nov. 2026 (405 before), by
                // project uid only (the name fails: "projectAlias is null").
                let path = format!(
                    "/integration/rest/external/v1/ut-flow/edge/flow/{}/{}",
                    seg(&uid),
                    seg(&p.flow)
                );
                let answer = c.delete(&path, &[]).await.map_err(|e| {
                    if e.contains("405") {
                        format!("{} is a deploy-anywhere flow and this tenant version answers 405 to the API-key delete route (gap in SAAS_API_GAP.md): delete it in the console", p.flow)
                    } else {
                        e
                    }
                })?;
                let still = flow_listing(c, &uid)
                    .await
                    .unwrap_or_default()
                    .iter()
                    .any(|f| f.get("name").and_then(Value::as_str) == Some(p.flow.as_str()));
                if still {
                    return Err(format!("the tenant answered {answer} but {} is still listed in the project", p.flow));
                }
                return Ok(json!({"status": "deleted", "flow": p.flow, "kind": "deploy_anywhere", "answer": answer}));
            }
            let path = project_path(&p.project, &format!("/flows/{}", seg(&p.flow)));
            c.delete(&path, &[]).await.map(output_of)
        }
        .await;
        match r {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "List every flow of a SaaS project with its kind: flow_service (classic flow service, `fld_..._stage00.projects.<uid>.integrations:<name>`, invocable over HTTP) or deploy_anywhere (Develop-Anywhere flow of the project's IS package, `project.<project>.integrations:<name>`). saas_project_assets only shows flow services."
    )]
    async fn saas_flow_list(
        &self,
        Parameters(p): Parameters<SaasFlowListParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let r = async {
            let (name, uid) = resolve_project(c, &p.project).await?;
            let flows: Vec<Value> = flow_listing(c, &uid)
                .await?
                .into_iter()
                .map(|f| {
                    let raw = f.get("type").and_then(Value::as_str).unwrap_or("");
                    json!({
                        "name": f.get("name"),
                        "kind": kind_label(raw),
                        "ns_name": f.get("serviceFullName"),
                        "created_by": f.get("createdBy"),
                        "last_modified": f.get("lastModifiedDate"),
                        "description": f.get("description"),
                    })
                })
                .collect();
            Ok::<Value, String>(json!({"project": name, "project_uid": uid, "flows": flows}))
        }
        .await;
        match r {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Create a Develop-Anywhere flow in a SaaS project from a flow tree in put_node format (typically node_get output from an Integration Server), with the API key (kind deploy_anywhere; kind flow_service is refused: no API-key route exists). The flow runs in the project's IS package: execute it with saas_flow_execute (Cloud Designtime or a runtime); delete it with saas_flow_delete. From FSL text: saas_flow_create_from_fsl.\n\nThe tree is adapted to the cloud flow editor first: INVOKE steps get the catalog label (\"String\" for pub.string:*) and hints, otherwise the console shows \"associated action is not chosen\"; IS 12.1 IF/ELSE sequences become the BRANCH \"IF\" the editor uses; `%$null%` conditions become `$null`. The answer lists these fixes, warnings (services unknown to the cloud) and a listing check. Referenced document types and called flows must exist in the project first."
    )]
    async fn saas_flow_create(
        &self,
        Parameters(p): Parameters<SaasFlowCreateParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let r = async {
            let (flow, sig) = node_parts(&p.node_data)?;
            create_flow(
                c,
                &p.project,
                &p.flow_name,
                &p.kind,
                &flow,
                &sig,
                p.commit_message.as_deref(),
            )
            .await
        }
        .await;
        match r {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Migrate a flow service from an Integration Server to a SaaS project in one call: reads it with node_get on the IS instance, adapts the tree for the cloud editor and creates it as a Develop-Anywhere flow (kind deploy_anywhere, API key; a classic flow service cannot be created through the API). Then run it with saas_flow_execute, prove it with saas_flow_compare_with_is and read it back with saas_flow_fsl_get. Document types and other services the flow uses are reported, not migrated: create them in the project first."
    )]
    async fn saas_flow_migrate_from_is(
        &self,
        Parameters(p): Parameters<SaasFlowMigrateParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let is = self.get_client(&p.instance)?;
        let c = self.get_saas(&p.tenant)?;
        let r = async {
            let got = is.node_get(&p.service).await?;
            let node = got.get("node").cloned().unwrap_or(got);
            let (flow, sig) = node_parts(&node.to_string())?;
            let local = p
                .service
                .rsplit(':')
                .next()
                .unwrap_or(&p.service)
                .to_string();
            let name = p.flow_name.clone().unwrap_or(local);
            let mut v = create_flow(
                c,
                &p.project,
                &name,
                &p.kind,
                &flow,
                &sig,
                Some(&format!(
                    "{} migrated from Integration Server by wm-mcp-server",
                    p.service
                )),
            )
            .await?;
            let doc_types = crate::saas::flow::referenced_doc_types(&node);
            v["source"] = json!({"service": p.service, "document_types_used": doc_types});
            Ok::<Value, String>(v)
        }
        .await;
        match r {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Invoke a flow service of a SaaS project with the API key and get its output pipeline: POST of the input JSON to its HTTP invocation URL (…/integration/rest/external/integration/run/development/<project uid>/<flow>). The flow service's \"Invoke over HTTP\" switch must be on (console; no API-key route sets it). Develop-Anywhere flows cannot be invoked this way."
    )]
    async fn saas_flow_invoke(
        &self,
        Parameters(p): Parameters<SaasFlowRunParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let r = async {
            let input = match p.input.as_deref().filter(|s| !s.trim().is_empty()) {
                None => json!({}),
                Some(s) => match parse_json(s)? {
                    v @ Value::Object(_) => v,
                    _ => return Err("input must be a JSON object".to_string()),
                },
            };
            let (_, uid) = resolve_project(c, &p.project).await?;
            invoke_flow(c, &uid, &p.flow, &input).await
        }
        .await;
        match r {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Execute a Develop-Anywhere flow of a SaaS project with the API key and get its output pipeline: on the Cloud Designtime by default, or on the self-managed runtime named in `runtime`. Classic flow services are invoked with saas_flow_invoke instead. (Route verified on 2026-10-16: POST /integration/rest/api/edge/flow/execute/<project uid>/<flow>.)"
    )]
    async fn saas_flow_execute(
        &self,
        Parameters(p): Parameters<SaasFlowExecuteParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let r = async {
            let input = match p.input.as_deref().filter(|s| !s.trim().is_empty()) {
                None => json!({}),
                Some(s) => match parse_json(s)? {
                    v @ Value::Object(_) => v,
                    _ => return Err("input must be a JSON object".to_string()),
                },
            };
            let (_, uid) = resolve_project(c, &p.project).await?;
            execute_flow(c, &uid, &p.flow, &input, p.runtime.as_deref()).await
        }
        .await;
        match r {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Check that a flow migrated to SaaS behaves like the original on the Integration Server: runs each input pipeline on both sides and compares the results field by field (the IS service's output signature by default, or the whole pipeline). The SaaS side is saas_flow_execute for a deploy-anywhere flow (Cloud Designtime) and the HTTP invocation for a classic flow service (its \"Invoke over HTTP\" switch must be on)."
    )]
    async fn saas_flow_compare_with_is(
        &self,
        Parameters(p): Parameters<SaasFlowCompareParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let is = self.get_client(&p.instance)?;
        let c = self.get_saas(&p.tenant)?;
        let r = async {
            let inputs: Vec<Value> = match parse_json(&p.inputs)? {
                Value::Array(a) if !a.is_empty() => a,
                _ => return Err("inputs must be a non-empty JSON array of objects".to_string()),
            };
            let mode = p.compare.as_deref().unwrap_or("outputs").to_lowercase();
            let got = is.node_get(&p.service).await?;
            let node = got.get("node").cloned().unwrap_or(got);
            let out_fields = node.get("svc_sig").map(|s| sig_fields(s, "sig_out")).unwrap_or_default();
            if mode == "outputs" && out_fields.is_empty() {
                return Err(format!("{} declares no output field: use compare=pipeline", p.service));
            }
            let flow = p
                .flow
                .clone()
                .unwrap_or_else(|| p.service.rsplit(':').next().unwrap_or(&p.service).to_string());
            let (name, uid) = resolve_project(c, &p.project).await?;
            let listing = flow_listing(c, &uid).await?;
            let raw = listing
                .iter()
                .find(|f| f.get("name").and_then(Value::as_str) == Some(flow.as_str()))
                .and_then(|f| f.get("type").and_then(Value::as_str))
                .ok_or_else(|| format!("no flow {flow:?} in project {name} (see saas_flow_list)"))?;
            let kind = kind_label(raw);
            let via = if kind == "flow_service" { "invoke" } else { "execute" };
            let mut cases = Vec::new();
            let (mut same, mut diff, mut failed) = (0, 0, 0);
            for input in inputs {
                let is_side = is.service_invoke(&p.service, Some(&input), None).await;
                let saas_side = if via == "invoke" {
                    invoke_flow(c, &uid, &flow, &input).await
                } else {
                    execute_flow(c, &uid, &flow, &input, None).await
                };
                let case = match (&is_side, &saas_side) {
                    (Ok(a), Ok(b)) => {
                        let fields: Vec<String> = if mode == "pipeline" {
                            let mut k: Vec<String> = a
                                .as_object()
                                .into_iter()
                                .flat_map(|m| m.keys().cloned())
                                .chain(b.as_object().into_iter().flat_map(|m| m.keys().cloned()))
                                .collect();
                            k.sort();
                            k.dedup();
                            k
                        } else {
                            out_fields.clone()
                        };
                        let differences: Vec<Value> = fields
                            .iter()
                            .filter(|f| a.get(f.as_str()) != b.get(f.as_str()))
                            .map(|f| json!({"field": f, "is": a.get(f.as_str()), "saas": b.get(f.as_str())}))
                            .collect();
                        if differences.is_empty() {
                            same += 1;
                        } else {
                            diff += 1;
                        }
                        let pick = |v: &Value| -> Value {
                            if mode == "pipeline" {
                                v.clone()
                            } else {
                                Value::Object(
                                    fields
                                        .iter()
                                        .map(|f| (f.clone(), v.get(f.as_str()).cloned().unwrap_or(Value::Null)))
                                        .collect(),
                                )
                            }
                        };
                        json!({"input": input, "identical": differences.is_empty(), "is": pick(a), "saas": pick(b), "differences": differences})
                    }
                    _ => {
                        failed += 1;
                        json!({
                            "input": input,
                            "identical": false,
                            "is": is_side.clone().unwrap_or_else(|e| json!({"error": e})),
                            "saas": saas_side.clone().unwrap_or_else(|e| json!({"error": e})),
                        })
                    }
                };
                cases.push(case);
            }
            Ok::<Value, String>(json!({
                "service": p.service,
                "project": name,
                "flow": flow,
                "kind": kind,
                "via": via,
                "compared": if mode == "pipeline" { json!("whole pipeline") } else { json!(out_fields) },
                "summary": {"cases": same + diff + failed, "identical": same, "different": diff, "errors": failed},
                "cases": cases,
            }))
        }
        .await;
        match r {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    // ── Workflows ──────────────────────────────────────────────────────

    #[tool(
        description = "Start a workflow of a SaaS project (workflow uid). Asynchronous: the answer carries a run_id to poll with saas_workflow_run_status; the step logs are in saas_workflow_execution_logs. The optional input JSON is sent as the request body (only workflows started by a webhook / REST API trigger read it)."
    )]
    async fn saas_workflow_run(
        &self,
        Parameters(p): Parameters<SaasWorkflowRunParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let input = match p.input.as_deref().filter(|s| !s.trim().is_empty()) {
            None => None,
            Some(s) => match parse_json(s) {
                Ok(v @ Value::Object(_)) => Some(v),
                Ok(_) => return error_result("input must be a JSON object"),
                Err(e) => return error_result(&e),
            },
        };
        let path = project_path(&p.project, &format!("/workflows/{}/run", seg(&p.workflow)));
        match c.post(&path, input.as_ref()).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Status (and result when finished) of a workflow run started with saas_workflow_run."
    )]
    async fn saas_workflow_run_status(
        &self,
        Parameters(p): Parameters<SaasWorkflowRunStatusParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let path = project_path(&p.project, &format!("/workflow-run/{}", seg(&p.run_id)));
        match c.get(&path, &[]).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Create a blank workflow in a SaaS project (to be designed in the console or replaced by saas_workflow_import)."
    )]
    async fn saas_workflow_create(
        &self,
        Parameters(p): Parameters<SaasWorkflowCreateParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let body = json!({ "name": p.name, "description": p.description.as_deref().unwrap_or("") });
        match c
            .post(&project_path(&p.project, "/workflows"), Some(&body))
            .await
        {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Export one workflow of a SaaS project to a local .zip, for saas_workflow_import into another project or tenant."
    )]
    async fn saas_workflow_export(
        &self,
        Parameters(p): Parameters<SaasWorkflowExportParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let path = project_path(
            &p.project,
            &format!("/workflows/{}/export", seg(&p.workflow)),
        );
        match export_to_file(c, &path, &p.save_to).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Import a workflow export (.zip from saas_workflow_export) into a SaaS project. Without overwrite=true a workflow of the same name is NOT replaced: a second one is created. Custom actions carried by the zip always overwrite the existing ones."
    )]
    async fn saas_workflow_import(
        &self,
        Parameters(p): Parameters<SaasWorkflowImportParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let path = project_path(&p.project, "/workflow-import");
        let extra: Vec<(&str, &str)> = if p.overwrite.unwrap_or(false) {
            vec![("overwrite", "true")]
        } else {
            Vec::new()
        };
        match c.upload(&path, "recipe", &p.file, &extra).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Delete a workflow from a SaaS project. Irreversible: export it first if in doubt."
    )]
    async fn saas_workflow_delete(
        &self,
        Parameters(p): Parameters<SaasWorkflowParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let path = project_path(&p.project, &format!("/workflows/{}", seg(&p.workflow)));
        match c.delete(&path, &[]).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    // ── Project parameters ─────────────────────────────────────────────

    #[tool(
        description = "List the parameters of a SaaS project (key, value, required, isPassword, uid), or one of them with param_id."
    )]
    async fn saas_param_list(
        &self,
        Parameters(p): Parameters<SaasParamListParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let suffix = match &p.param_id {
            Some(id) => format!("/params/{}", seg(id)),
            None => "/params".to_string(),
        };
        match c.get(&project_path(&p.project, &suffix), &[]).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Create a project parameter, or update one when param_id is given (all fields are rewritten)."
    )]
    async fn saas_param_set(
        &self,
        Parameters(p): Parameters<SaasParamSetParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let body = json!({
            "key": p.key,
            "value": p.value,
            "required": p.required.unwrap_or(false),
            "isPassword": p.is_password.unwrap_or(false),
        });
        let r = match &p.param_id {
            Some(id) => {
                c.put(
                    &project_path(&p.project, &format!("/params/{}", seg(id))),
                    &body,
                )
                .await
            }
            None => {
                c.post(&project_path(&p.project, "/params"), Some(&body))
                    .await
            }
        };
        match r {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(description = "Delete a project parameter by uid (from saas_param_list).")]
    async fn saas_param_delete(
        &self,
        Parameters(p): Parameters<SaasParamDeleteParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let path = project_path(&p.project, &format!("/params/{}", seg(&p.param_id)));
        match c.delete(&path, &[]).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    // ── Connections ────────────────────────────────────────────────────

    #[tool(
        description = "List the connections (connector accounts, deploy-anywhere connections) of a SaaS project with their state and settings (secrets are blanked by the tenant). Optional filters by provider, connector id or name."
    )]
    async fn saas_connection_list(
        &self,
        Parameters(p): Parameters<SaasConnectionListParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let q: Vec<(String, String)> = [
            ("providerName", &p.provider_name),
            ("connectorID", &p.connector_id),
            ("connectionName", &p.connection_name),
        ]
        .into_iter()
        .filter_map(|(k, v)| v.as_ref().map(|v| (k.to_string(), v.clone())))
        .collect();
        match c
            .get(&project_path(&p.project, "/configurations/connections"), &q)
            .await
        {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Create a connection in a SaaS project, or update the connection `name`. The JSON shape is provider specific: start from saas_connection_list output of a similar connection."
    )]
    async fn saas_connection_set(
        &self,
        Parameters(p): Parameters<SaasConnectionSetParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let body = match parse_json(&p.connection) {
            Ok(v @ Value::Object(_)) => v,
            Ok(_) => return error_result("connection must be a JSON object"),
            Err(e) => return error_result(&e),
        };
        let r = match &p.name {
            Some(n) => {
                let path = project_path(
                    &p.project,
                    &format!("/configurations/connections/{}", seg(n)),
                );
                c.put(&path, &body).await
            }
            None => {
                c.post(
                    &project_path(&p.project, "/configurations/connections"),
                    Some(&body),
                )
                .await
            }
        };
        match r {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Delete a connection of a SaaS project. Pass the connector id / provider name / type shown by saas_connection_list; force=true deletes it even while in use."
    )]
    async fn saas_connection_delete(
        &self,
        Parameters(p): Parameters<SaasConnectionDeleteParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let mut q: Vec<(String, String)> = [
            ("connectionType", &p.connection_type),
            ("connectorID", &p.connector_id),
            ("providerName", &p.provider_name),
        ]
        .into_iter()
        .filter_map(|(k, v)| v.as_ref().map(|v| (k.to_string(), v.clone())))
        .collect();
        q.push(("force".into(), p.force.unwrap_or(false).to_string()));
        q.push((
            "deployAnywhere".into(),
            p.deploy_anywhere.unwrap_or(false).to_string(),
        ));
        let path = project_path(
            &p.project,
            &format!("/configurations/connections/{}", seg(&p.name)),
        );
        match c.delete(&path, &q).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    // ── Control plane: runtimes ────────────────────────────────────────

    #[tool(
        description = "List the runtimes of the hybrid control plane: the Cloud Designtime / Cloud Runtime and every registered self-managed runtime (an Integration Server paired with the tenant), with status (Running, Stopped...), owner, visibility and permissions. include_instances=true adds the replicas. A runtime can be Ready yet disabled (`enabled` 0/false): every console sync / deploy to it then fails (\"Deploy to Edge Runtime failed\") until saas_runtime_enable; such runtimes are listed in `disabled_runtimes`."
    )]
    async fn saas_runtime_list(
        &self,
        Parameters(p): Parameters<SaasRuntimeListParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let q = vec![(
            "includeInstances".to_string(),
            p.include_instances.unwrap_or(false).to_string(),
        )];
        match c.get(CONTROL_PLANE, &q).await {
            Ok(mut v) => {
                let disabled = disabled_runtimes(&v);
                if !disabled.is_empty()
                    && let Some(o) = v.as_object_mut()
                {
                    o.insert("disabled_runtimes".into(), json!(disabled));
                    o.insert("warning".into(), json!(DISABLED_RUNTIME_HINT));
                }
                json_result(&v)
            }
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Get one runtime of the hybrid control plane, with its replicas (instanceID, status) unless include_instances=false. Check `enabled`: a runtime can be Ready yet disabled (0/false, e.g. after a container restart); syncs and deploys to it then fail until saas_runtime_enable -- a `warning` says so."
    )]
    async fn saas_runtime_get(
        &self,
        Parameters(p): Parameters<SaasRuntimeGetParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let q = vec![(
            "includeInstances".to_string(),
            p.include_instances.unwrap_or(true).to_string(),
        )];
        match c.get(&runtime_path(&p.runtime, ""), &q).await {
            Ok(mut v) => {
                if runtime_disabled(&v)
                    && let Some(o) = v.as_object_mut()
                {
                    o.insert("warning".into(), json!(DISABLED_RUNTIME_HINT));
                }
                json_result(&v)
            }
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Register a new self-managed runtime (e.g. an on-premises Integration Server) with the hybrid control plane. Returns the pairing material: pairingCode and the env block SAG_IS_CLOUD_REGISTER_URL / SAG_IS_CLOUD_REGISTER_TOKEN / SAG_IS_EDGE_CLOUD_ALIAS to start the runtime with (docker run -e ...), plus imageRegistryURL. The runtime stays offline until an instance starts with that token; the token is single-use and expires after `ttl` seconds (default 15 min) -- use saas_runtime_pair for a new one."
    )]
    async fn saas_runtime_register(
        &self,
        Parameters(p): Parameters<SaasRuntimeRegisterParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let mut body = json!({ "name": p.name });
        if let Some(d) = &p.description {
            body["description"] = json!(d);
        }
        if let Some(v) = &p.visibility {
            let v = v.trim().to_uppercase();
            if v != "PRIVATE" && v != "PUBLIC" {
                return error_result("visibility must be PRIVATE or PUBLIC");
            }
            body["visibility"] = json!(v);
        }
        if let Some(t) = p.ttl {
            body["ttl"] = json!(t);
        }
        match c.post(CONTROL_PLANE, Some(&body)).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Generate a new pairing token for a registered runtime (to start a new replica, or because the previous token expired). Returns the same material as saas_runtime_register (SAG_IS_CLOUD_REGISTER_URL / _TOKEN / SAG_IS_EDGE_CLOUD_ALIAS). ttl in seconds, default 900; -1 = no expiry."
    )]
    async fn saas_runtime_pair(
        &self,
        Parameters(p): Parameters<SaasRuntimePairParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let q: Vec<(String, String)> = p
            .ttl
            .map(|t| vec![("ttl".to_string(), t.to_string())])
            .unwrap_or_default();
        let path = runtime_path(&p.runtime, "/instances/new-pairing-request");
        match c.call(reqwest::Method::POST, &path, &q, Body::None).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Change the description of a registered runtime (and, if the tenant allows it, its visibility; the documentation says visibility is fixed at registration)."
    )]
    async fn saas_runtime_update(
        &self,
        Parameters(p): Parameters<SaasRuntimeUpdateParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        if p.description.is_none() && p.visibility.is_none() {
            return error_result("nothing to change: pass description and/or visibility");
        }
        let body = strip_nulls(json!({
            "description": p.description,
            "visibility": p.visibility.as_ref().map(|v| v.trim().to_lowercase()),
        }));
        match c.put(&runtime_path(&p.runtime, ""), &body).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(description = "Enable a registered runtime in the hybrid control plane.")]
    async fn saas_runtime_enable(
        &self,
        Parameters(p): Parameters<SaasRuntimeParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        match c.post(&runtime_path(&p.runtime, "/enable"), None).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Disable a registered runtime in the hybrid control plane (it stays registered)."
    )]
    async fn saas_runtime_disable(
        &self,
        Parameters(p): Parameters<SaasRuntimeParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        match c.post(&runtime_path(&p.runtime, "/disable"), None).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Ping a runtime (or one of its replicas with instance_id) through the control plane to check that it is connected and answering. {\"$status\":\"success\"} when it is; HTTP 500 when the runtime is not reachable."
    )]
    async fn saas_runtime_ping(
        &self,
        Parameters(p): Parameters<SaasRuntimeInstanceParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let suffix = match &p.instance_id {
            Some(i) => format!("/instances/{}/ping", seg(i)),
            None => "/ping".to_string(),
        };
        match c.post(&runtime_path(&p.runtime, &suffix), None).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Deregister a self-managed runtime and all its replicas from the control plane. The replicas keep running where they are but can no longer talk to the tenant. Irreversible: check saas_runtime_get first."
    )]
    async fn saas_runtime_deregister(
        &self,
        Parameters(p): Parameters<SaasRuntimeParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        match c.delete(&runtime_path(&p.runtime, ""), &[]).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Remove one replica (instance_id from saas_runtime_get) of a self-managed runtime."
    )]
    async fn saas_runtime_replica_delete(
        &self,
        Parameters(p): Parameters<SaasRuntimeReplicaParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let path = runtime_path(&p.runtime, &format!("/instances/{}", seg(&p.instance_id)));
        match c.delete(&path, &[]).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Download the manifest of a self-managed runtime: YAML listing its packages (with wpm registry and token) and its configuration variables (connection settings...). Used to rebuild the runtime image or to review its configuration. Pass save_to to write it to a file instead of returning it (it contains registry tokens)."
    )]
    async fn saas_runtime_manifest_download(
        &self,
        Parameters(p): Parameters<SaasManifestDownloadParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let path = format!("{CONTROL_PLANE}/manifest/{}/download", seg(&p.runtime));
        let r = match c.send(reqwest::Method::POST, &path, &[], Body::None).await {
            Ok(r) => r,
            Err(e) => return error_result(&e),
        };
        if !r.status.is_success() {
            return error_result(&crate::saas::describe_saas_error(r.status, r.text().trim()));
        }
        let text = r.text();
        if let Err(e) = crate::saas::interpret(&r) {
            return error_result(&e);
        }
        match &p.save_to {
            Some(dest) => match crate::saas::write_file(dest, text.as_bytes()) {
                Ok(()) => json_result(&json!({"saved_to": dest, "bytes": text.len()})),
                Err(e) => error_result(&e),
            },
            None => crate::server::text_result(&text),
        }
    }

    #[tool(
        description = "Upload a replacement YAML manifest for a self-managed runtime (packages + configuration variables). The runtime must be restarted to apply it."
    )]
    async fn saas_runtime_manifest_upload(
        &self,
        Parameters(p): Parameters<SaasManifestUploadParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let path = format!("{CONTROL_PLANE}/manifest/{}/upload", seg(&p.runtime));
        match c.upload(&path, "file", &p.file, &[]).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Read the configuration variables of a self-managed runtime's manifest (connection settings of adapters, etc.), grouped as [{name, properties:[{name, value}]}]; or the value of one variable with `name`."
    )]
    async fn saas_runtime_variables_get(
        &self,
        Parameters(p): Parameters<SaasRuntimeVariablesGetParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let mut path = format!(
            "{CONTROL_PLANE}/manifest/{}/configurations",
            seg(&p.runtime)
        );
        if let Some(n) = &p.name {
            path.push('/');
            path.push_str(&seg(n));
        }
        match c.get(&path, &[]).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Set configuration variables of a self-managed runtime's manifest (e.g. the host/port/user of an adapter connection for this environment). The names must already exist (saas_runtime_variables_get): the tenant ignores unknown names. Restart the runtime to apply."
    )]
    async fn saas_runtime_variables_set(
        &self,
        Parameters(p): Parameters<SaasRuntimeVariablesSetParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let vars = match parse_json(&p.variables) {
            Ok(Value::Object(m)) if !m.is_empty() => m,
            Ok(_) => {
                return error_result("variables must be a non-empty JSON object {name: value}");
            }
            Err(e) => return error_result(&e),
        };
        let properties: Vec<Value> = vars
            .into_iter()
            .map(|(name, v)| {
                let value = match v {
                    Value::String(s) => s,
                    other => other.to_string(),
                };
                json!({"name": name, "value": value})
            })
            .collect();
        let body = json!([{
            "name": p.group.as_deref().unwrap_or("server"),
            "properties": properties,
        }]);
        let path = format!(
            "{CONTROL_PLANE}/manifest/{}/configurations",
            seg(&p.runtime)
        );
        match c.patch(&path, Some(&body)).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    // ── Control plane: runtime configuration assets ───────────────────

    #[tool(
        description = "List the configuration assets of a runtime: extended settings (asset_type=settings), global variables (globalvariable), JMS aliases (jms) or JNDI aliases (jndi). runtime \"default\" = Cloud Designtime, \"CloudRuntime\" = Cloud Runtime, or a self-managed runtime alias. Values created on the Designtime reach other runtimes only after override + sync."
    )]
    async fn saas_runtime_config_list(
        &self,
        Parameters(p): Parameters<SaasRuntimeConfigListParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let kind = match asset_kind(&p.asset_type) {
            Ok(k) => k,
            Err(e) => return error_result(&e),
        };
        match c
            .get(
                &runtime_path(&p.runtime, &format!("/configurations/{kind}")),
                &[],
            )
            .await
        {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Read one configuration asset of a runtime: the value of an extended setting ({propertyKey, value}), a global variable, or the properties of a JMS / JNDI alias."
    )]
    async fn saas_runtime_config_get(
        &self,
        Parameters(p): Parameters<SaasRuntimeConfigGetParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let kind = match asset_kind(&p.asset_type) {
            Ok(k) => k,
            Err(e) => return error_result(&e),
        };
        let path = runtime_path(
            &p.runtime,
            &format!("/configurations/{kind}/{}", seg(&p.asset_id)),
        );
        match c.get(&path, &[]).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Create, update or override a runtime configuration asset.\n\n- settings: value = the new value of the extended setting asset_id (e.g. watt.server.coder.responseAsXML = \"true\"); runtime default, CloudRuntime or a self-managed runtime.\n- globalvariable: value = [{\"propertyKey\":\"globalvariable.<Pkg>.<name>.value\",\"value\":\"...\"}]; mode update on runtime \"default\" (Cloud Designtime), mode override on a self-managed runtime.\n- jms / jndi: asset_id = alias name, value = [{\"propertyKey\":\"aliasName\",\"value\":...}, ...]; mode create/update on \"default\" only, override on a self-managed runtime.\n\nChanges are applied at the next runtime restart unless sync=true (or saas_runtime_config_sync)."
    )]
    async fn saas_runtime_config_set(
        &self,
        Parameters(p): Parameters<SaasRuntimeConfigSetParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let kind = match asset_kind(&p.asset_type) {
            Ok(k) => k,
            Err(e) => return error_result(&e),
        };
        let mode = p.mode.as_deref().unwrap_or("update").trim().to_lowercase();
        let q = vec![(
            "updateRuntime".to_string(),
            p.sync.unwrap_or(false).to_string(),
        )];
        let (method, path, body) =
            match config_set_request(kind, &mode, &p.runtime, p.asset_id.as_deref(), &p.value) {
                Ok(x) => x,
                Err(e) => return error_result(&e),
            };
        match c.call(method, &path, &q, Body::Json(&body)).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Push a configuration asset to a runtime now (extended setting, JMS/JNDI alias by asset_id; all global variables when asset_type=globalvariable). The answer only says the synchronization started: check the runtime afterwards."
    )]
    async fn saas_runtime_config_sync(
        &self,
        Parameters(p): Parameters<SaasRuntimeConfigSyncParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let kind = match asset_kind(&p.asset_type) {
            Ok(k) => k,
            Err(e) => return error_result(&e),
        };
        let suffix = match (kind, &p.asset_id) {
            ("globalvariable", _) => "/configurations/globalvariable/sync".to_string(),
            (_, Some(id)) => format!("/configurations/{kind}/{}/sync", seg(id)),
            (_, None) => return error_result("asset_id is required for settings, jms and jndi"),
        };
        match c.post(&runtime_path(&p.runtime, &suffix), None).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Enable or disable a JMS alias on a runtime (applied immediately, unlike the other configuration changes)."
    )]
    async fn saas_runtime_jms_state(
        &self,
        Parameters(p): Parameters<SaasJmsStateParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let path = runtime_path(
            &p.runtime,
            &format!("/configurations/jms/{}/properties/state", seg(&p.alias)),
        );
        let body = json!({ "enabled": p.enabled.to_string() });
        match c.patch(&path, Some(&body)).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    // ── Version control (Git) accounts ────────────────────────────────

    #[tool(
        description = "List the Git (version control) accounts of the tenant used by deploy-anywhere projects: provider type, user, display name, owner, whether the token is still valid."
    )]
    async fn saas_git_account_list(
        &self,
        Parameters(p): Parameters<SaasTenantParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        match c.get(GIT_ACCOUNTS, &[]).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Create a Git (version control) account on the tenant from a user name + personal access token (GitHub, GitLab, Azure; not Bitbucket). Validate the token first with saas_git_account_validate."
    )]
    async fn saas_git_account_create(
        &self,
        Parameters(p): Parameters<SaasGitAccountParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        match c.post(GIT_ACCOUNTS, Some(&git_account_body(&p))).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Update a Git (version control) account of the tenant (e.g. a renewed access token). Not supported for Bitbucket."
    )]
    async fn saas_git_account_update(
        &self,
        Parameters(p): Parameters<SaasGitAccountParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        match c.put(GIT_ACCOUNTS, &git_account_body(&p)).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Check a Git user name + access token against the provider without saving anything: returns whether it works and when the token expires."
    )]
    async fn saas_git_account_validate(
        &self,
        Parameters(p): Parameters<SaasGitAccountParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let path = format!("{GIT_ACCOUNTS}/validate");
        match c.post(&path, Some(&git_account_body(&p))).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(description = "Delete a Git (version control) account of the tenant by display name.")]
    async fn saas_git_account_delete(
        &self,
        Parameters(p): Parameters<SaasGitAccountNameParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let path = format!("{GIT_ACCOUNTS}/{}", seg(&p.display_name));
        match c.delete(&path, &[]).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_object_becomes_pairs() {
        let q = parse_query(&Some(
            r#"{"includeInstances":true,"skip":0,"name":"a b","x":null}"#.into(),
        ))
        .unwrap();
        assert!(q.contains(&("includeInstances".into(), "true".into())));
        assert!(q.contains(&("skip".into(), "0".into())));
        assert!(q.contains(&("name".into(), "a b".into())));
        assert_eq!(q.len(), 3);
        assert!(parse_query(&Some("[1]".into())).is_err());
        assert!(parse_query(&None).unwrap().is_empty());
    }

    #[test]
    fn asset_kinds_are_normalized() {
        assert_eq!(asset_kind("Settings").unwrap(), "settings");
        assert_eq!(asset_kind("global_variable").unwrap(), "globalvariable");
        assert_eq!(asset_kind("JMS").unwrap(), "jms");
        assert!(asset_kind("ports").is_err());
    }

    #[test]
    fn config_set_requests_follow_the_iwhi_contract() {
        use reqwest::Method;
        let (m, path, body) =
            config_set_request("settings", "update", "default", Some("watt.a.b"), "true").unwrap();
        assert_eq!(m, Method::PUT);
        assert_eq!(
            path,
            "/apis/v1/rest/control-plane/runtimes/default/configurations/settings/watt.a.b"
        );
        assert_eq!(body, json!({"value": "true"}));

        let props = r#"[{"propertyKey":"globalvariable.P.k.value","value":"v"}]"#;
        let (m, path, body) =
            config_set_request("globalvariable", "update", "default", None, props).unwrap();
        assert_eq!(m, Method::PUT);
        assert_eq!(
            path,
            "/apis/v1/rest/control-plane/runtimes/default/configurations/globalvariable"
        );
        assert_eq!(body["properties"][0]["value"], "v");

        let (m, path, _) =
            config_set_request("globalvariable", "override", "Edge 1", None, props).unwrap();
        assert_eq!(m, Method::PATCH);
        assert_eq!(
            path,
            "/apis/v1/rest/control-plane/runtimes/Edge%201/configurations/globalvariable"
        );

        let (m, path, _) =
            config_set_request("jms", "create", "default", Some("LocalJMS"), props).unwrap();
        assert_eq!(m, Method::POST);
        assert!(path.ends_with("/default/configurations/jms/LocalJMS"));

        // Designtime-only creation, runtime-only override.
        assert!(config_set_request("jms", "create", "Edge1", Some("A"), props).is_err());
        assert!(config_set_request("jndi", "override", "default", Some("A"), props).is_err());
        assert!(config_set_request("jms", "update", "default", None, props).is_err());
        assert!(config_set_request("globalvariable", "update", "default", None, "{}").is_err());
    }

    #[test]
    fn output_envelope_is_unwrapped_only_when_alone() {
        assert_eq!(output_of(json!({"output": [1, 2]})), json!([1, 2]));
        assert_eq!(output_of(json!({"output": 1, "error": null})), json!(1));
        let other = json!({"output": 1, "a": 2, "b": 3});
        assert_eq!(output_of(other.clone()), other);
        assert_eq!(output_of(json!([1])), json!([1]));
    }
}

const DISABLED_RUNTIME_HINT: &str = "runtime disabled (enabled = 0/false) even if its status is Ready: console syncs and deploys to it fail (\"Deploy to Edge Runtime failed: An error occurred while processing the admin request\") and nothing reaches it; call saas_runtime_enable";

/// `enabled` is 0/1 or a boolean depending on the route.
fn runtime_disabled(v: &serde_json::Value) -> bool {
    match v.get("enabled") {
        Some(serde_json::Value::Bool(b)) => !b,
        Some(serde_json::Value::Number(n)) => n.as_i64() == Some(0),
        Some(serde_json::Value::String(s)) => matches!(s.as_str(), "0" | "false"),
        _ => false,
    }
}

/// Names of the disabled runtimes in a control-plane listing (any array of
/// objects carrying `enabled`, wherever the tenant nests it).
fn disabled_runtimes(v: &serde_json::Value) -> Vec<String> {
    let mut out = Vec::new();
    fn walk(v: &serde_json::Value, out: &mut Vec<String>) {
        match v {
            serde_json::Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            serde_json::Value::Object(o) => {
                if o.contains_key("enabled") && runtime_disabled(v) {
                    let name = ["name", "alias", "runtimeName"]
                        .iter()
                        .find_map(|k| o.get(*k).and_then(|x| x.as_str()))
                        .unwrap_or("?");
                    out.push(name.to_string());
                } else {
                    o.values().for_each(|x| walk(x, out));
                }
            }
            _ => {}
        }
    }
    walk(v, &mut out);
    out
}

#[cfg(test)]
mod disabled_runtime_tests {
    use super::*;

    #[test]
    fn detects_disabled_runtimes() {
        assert!(runtime_disabled(&json!({"enabled": 0, "status": "Ready"})));
        assert!(runtime_disabled(&json!({"enabled": false})));
        assert!(!runtime_disabled(&json!({"enabled": 1})));
        assert!(!runtime_disabled(&json!({"status": "Ready"})));
        let list = json!({"output": [{"name": "A", "enabled": 1}, {"name": "B", "enabled": 0}]});
        assert_eq!(disabled_runtimes(&list), vec!["B".to_string()]);
    }
}
