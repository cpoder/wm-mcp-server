//! saas_* management tools: the public REST APIs of an IWHI tenant that the
//! first batch (projects, flows, runtimes) left out -- workflows, webhooks,
//! triggers, monitoring, alert rules, project lifecycle (publish / deploy,
//! accounts, packages, configurations), schedules, variables, vault,
//! reference data and certificates. API key only.
//!
//! Endpoint contracts: the OpenAPI 3.0 documents "Projects", "Monitoring"
//! and "Tenant Configuration" 12.0.0 published on developers.webmethods.io
//! (category integration), plus the deprecated 11.2.1 "WMIO Certificates
//! API" for certificates.

use crate::params::*;
use crate::saas::{Body, SaasClient, seg};
use crate::server::{WmServer, error_result, json_result, parse_json};
use crate::server_saas::{
    create_flow, flow_listing, kind_label, node_parts, output_of, parse_query, project_path,
    resolve_project, strip_nulls,
};
use rmcp::{handler::server::wrapper::Parameters, model::*, tool, tool_router};
use serde_json::{Value, json};

const ALERT_RULES: &str = "/apis/v1/rest/configurations/alert-rules";
const VAULT: &str = "/apis/v1/rest/configurations/variables";
const STORES: &str = "/apis/v1/rest/control-plane/runtimes/security/stores";
const CLIENT_APPS: &str = "/apis/v1/rest/configurations/clientApplications";

fn store_type(t: &str) -> Result<&'static str, String> {
    match t.trim().to_lowercase().as_str() {
        "identify" | "keystore" | "key" => Ok("identify"),
        "trust" | "truststore" => Ok("trust"),
        other => Err(format!(
            "store_type must be identify or trust (got {other:?})"
        )),
    }
}

/// `workflow` / `flow` (and the tenant's own spellings) -> alert rule type.
fn alert_rule_type(t: &str) -> Result<&'static str, String> {
    match t
        .trim()
        .to_lowercase()
        .replace(['_', '-', ' '], "")
        .as_str()
    {
        "workflow" | "workflows" | "workflowalertrule" => Ok("WorkflowAlertRule"),
        "flow" | "flows" | "flowservice" | "flowservices" | "flowalertrule" => Ok("FlowAlertRule"),
        other => Err(format!(
            "rule_type must be workflow or flow (got {other:?})"
        )),
    }
}

/// Optional JSON array parameter -> Vec<Value>.
fn opt_array(name: &str, s: &Option<String>) -> Result<Option<Vec<Value>>, String> {
    match s.as_deref().filter(|s| !s.trim().is_empty()) {
        None => Ok(None),
        Some(t) => match parse_json(t)? {
            Value::Array(a) => Ok(Some(a)),
            Value::String(one) => Ok(Some(vec![Value::String(one)])),
            _ => Err(format!("{name} must be a JSON array")),
        },
    }
}

/// JSON object parameter (the text of the object).
fn json_object(name: &str, s: &str) -> Result<Value, String> {
    match parse_json(s)? {
        v @ Value::Object(_) => Ok(v),
        _ => Err(format!("{name} must be a JSON object")),
    }
}

/// "No data found" is how the tenant says "empty list" on some routes.
fn empty_on_no_data(r: Result<Value, String>) -> Result<Value, String> {
    match r {
        Err(e) if e.contains("No data found") => Ok(json!({"objects": [], "count": 0})),
        other => other,
    }
}

fn var_type(t: &Option<String>) -> String {
    t.as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("projectVariable")
        .to_string()
}

/// Multipart fields of a reference data upload.
fn refdata_fields(p: &SaasRefDataSetParam) -> Vec<(&'static str, String)> {
    vec![
        ("name", p.name.clone()),
        ("description", p.description.clone().unwrap_or_default()),
        (
            "file_encoding",
            p.file_encoding.clone().unwrap_or_else(|| "UTF-8".into()),
        ),
        (
            "field_separator",
            p.field_separator.clone().unwrap_or_else(|| ",".into()),
        ),
        (
            "text_qualifier",
            p.text_qualifier.clone().unwrap_or_default(),
        ),
    ]
}

/// Read a JSON document given as a file path or as JSON text.
pub(crate) fn json_file_or_text(s: &str) -> Result<Value, String> {
    let t = s.trim();
    if t.starts_with('{') || t.starts_with('[') {
        return parse_json(t);
    }
    let text = std::fs::read_to_string(t).map_err(|e| format!("cannot read {t}: {e}"))?;
    parse_json(&text)
}

async fn get_project_json(
    c: &SaasClient,
    project: &str,
    suffix: &str,
    query: &[(String, String)],
) -> Result<Value, String> {
    c.get(&project_path(project, suffix), query)
        .await
        .map(output_of)
}

#[tool_router(router = saas_mgmt_tool_router, vis = "pub(crate)")]
impl WmServer {
    // ── Workflows ──────────────────────────────────────────────────────

    // ── FSL (Flow Service Language) with the API key ───────────────────

    #[tool(
        description = "Validate FSL text (Flow Service Language) with the tenant's own grammar (POST .../ut-flow/edge/flow/fsl/validate, API key). Answers status SUCCESS / FAILED with every error as {line, column, message}. Use it before saas_flow_create_from_fsl, or to check FSL produced by fsl_extract on an Integration Server."
    )]
    async fn saas_fsl_validate(
        &self,
        Parameters(p): Parameters<SaasFslValidateParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let fsl = match self.fsl_text(&p.fsl, &p.fsl_file) {
            Ok(f) => f,
            Err(e) => return error_result(&e),
        };
        match fsl_validate(c, &fsl).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Create a deploy-anywhere flow in a SaaS project from FSL text, with the API key only: the FSL is validated (fsl/validate: errors with line and column), converted to a flow tree by the tenant (fsl/convert), created like saas_flow_create (POST .../edge/flow, listing check), then read back as FSL (saas_flow_fsl_get) to prove it. The dialect is the one saas_flow_fsl_get returns; start from such a read-back when unsure. A CLASSIC flow service cannot be created this way (no API-key route): the result is kind deploy_anywhere, run it with saas_flow_execute, delete it with saas_flow_delete."
    )]
    async fn saas_flow_create_from_fsl(
        &self,
        Parameters(p): Parameters<SaasFlowFromFslParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let fsl = match self.fsl_text(&p.fsl, &p.fsl_file) {
            Ok(f) => f,
            Err(e) => return error_result(&e),
        };
        let r = async {
            let check = fsl_validate(c, &fsl).await?;
            if check.get("status").and_then(Value::as_str) != Some("SUCCESS") {
                return Err(serde_json::to_string_pretty(&json!({
                    "error": "FSL validation failed: nothing was created",
                    "validation": check,
                }))
                .unwrap_or_default());
            }
            let conv = c
                .post(
                    "/integration/rest/external/v1/ut-flow/edge/flow/fsl/convert",
                    Some(&json!({"fslText": fsl})),
                )
                .await
                .map_err(|e| {
                    format!("the tenant could not convert the FSL (nothing was created): {e}")
                })?;
            let flow_json = conv
                .get("flowJson")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("fsl/convert answered without flowJson: {conv}"))?;
            let (flow, sig) = node_parts(flow_json)?;
            let mut v = create_flow(
                c,
                &p.project,
                &p.flow_name,
                "deploy_anywhere",
                &flow,
                &sig,
                p.commit_message.as_deref(),
            )
            .await?;
            let (name, uid) = resolve_project(c, &p.project).await?;
            v["fsl_readback"] = match fsl_readback(c, &name, &uid, &p.flow_name).await {
                Ok(t) => json!({"status": "ok", "fsl": t}),
                Err(e) => json!({"status": "unreadable", "error": e}),
            };
            Ok::<Value, String>(v)
        }
        .await;
        match r {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Read the signature (inputs / outputs, IS field records) of a flow of a SaaS project with the API key: classic flow services through ut-flow/flow-signature, deploy-anywhere flows through ut-flow/daf-signature. The only API-key read of a classic flow service's definition besides the export zip."
    )]
    async fn saas_flow_signature(
        &self,
        Parameters(p): Parameters<SaasFlowParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let r = async {
            let (name, uid) = resolve_project(c, &p.project).await?;
            let listing = flow_listing(c, &uid).await?;
            let raw = listing
                .iter()
                .find(|f| f.get("name").and_then(Value::as_str) == Some(p.flow.as_str()))
                .and_then(|f| f.get("type").and_then(Value::as_str))
                .ok_or_else(|| {
                    format!(
                        "no flow {:?} in project {name} (see saas_flow_list)",
                        p.flow
                    )
                })?;
            let kind = kind_label(raw);
            let route = if kind == "deploy_anywhere" {
                "daf-signature"
            } else {
                "flow-signature"
            };
            let mut last = String::new();
            for proj in [uid.as_str(), name.as_str()] {
                let path = format!(
                    "/integration/rest/external/v1/ut-flow/{route}/{}/{}",
                    seg(proj),
                    seg(&p.flow)
                );
                match c.get(&path, &[]).await {
                    Ok(v) => {
                        return Ok(
                            json!({"project": name, "flow": p.flow, "kind": kind, "signature": v}),
                        );
                    }
                    Err(e) => last = e,
                }
            }
            Err(last)
        }
        .await;
        match r {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "List the workflows of a SaaS project (uid, name, description, active state, triggers...). The uid is what saas_workflow_get / _run / _export / _delete / _set_enabled take."
    )]
    async fn saas_workflow_list(
        &self,
        Parameters(p): Parameters<SaasProjectParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let path = format!("/apis/v2/rest/projects/{}/workflows", seg(&p.project));
        match c.get(&path, &[]).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Get a workflow of a SaaS project: name, description, active state, trigger, actions, settings."
    )]
    async fn saas_workflow_get(
        &self,
        Parameters(p): Parameters<SaasWorkflowGetParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        match get_project_json(
            c,
            &p.project,
            &format!("/workflows/{}", seg(&p.workflow)),
            &[],
        )
        .await
        {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Activate (enable) or deactivate (disable) a workflow of a SaaS project: an inactive workflow ignores its trigger / webhook and cannot be run."
    )]
    async fn saas_workflow_set_enabled(
        &self,
        Parameters(p): Parameters<SaasWorkflowEnableParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let action = if p.enabled { "activate" } else { "deactivate" };
        let path = project_path(
            &p.project,
            &format!("/workflows/{}/{action}", seg(&p.workflow)),
        );
        match c.put(&path, &json!({})).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    // ── Webhooks and triggers ──────────────────────────────────────────

    #[tool(
        description = "List the webhook-enabled workflows of a SaaS project with their webhook URL and authentication (none / login / token)."
    )]
    async fn saas_webhook_list(
        &self,
        Parameters(p): Parameters<SaasWebhookListParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let q: Vec<(String, String)> = [("skip", p.skip), ("limit", p.limit)]
            .into_iter()
            .filter_map(|(k, v)| v.map(|v| (k.to_string(), v.to_string())))
            .collect();
        match empty_on_no_data(get_project_json(c, &p.project, "/webhook-flows", &q).await) {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Set the authentication of a workflow's webhook: none (public URL), login (tenant credentials / API key) or token (secret token in the URL; the answer carries the new URL)."
    )]
    async fn saas_webhook_set_auth(
        &self,
        Parameters(p): Parameters<SaasWebhookAuthParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let auth = p.auth.trim().to_lowercase();
        if !matches!(auth.as_str(), "none" | "login" | "token") {
            return error_result("auth must be none, login or token");
        }
        let path = project_path(
            &p.project,
            &format!("/webhook-flows/{}/auth", seg(&p.workflow)),
        );
        match c.post(&path, Some(&json!({"auth": auth}))).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Regenerate the webhook URL of a workflow (the previous URL stops working immediately: update the callers)."
    )]
    async fn saas_webhook_regenerate(
        &self,
        Parameters(p): Parameters<SaasWebhookWorkflowParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let path = project_path(
            &p.project,
            &format!("/webhook-flows/{}/reset", seg(&p.workflow)),
        );
        match c.put(&path, &json!({})).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "List the trigger-enabled workflows of a SaaS project (connector triggers such as a new Salesforce record, polling, schedules) with the trigger uid, type and configuration."
    )]
    async fn saas_trigger_list(
        &self,
        Parameters(p): Parameters<SaasWebhookListParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let q: Vec<(String, String)> = [("skip", p.skip), ("limit", p.limit)]
            .into_iter()
            .filter_map(|(k, v)| v.map(|v| (k.to_string(), v.to_string())))
            .collect();
        match empty_on_no_data(get_project_json(c, &p.project, "/trigger-flows", &q).await) {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Delete a workflow trigger of a SaaS project (the workflow stays, without its trigger). Irreversible."
    )]
    async fn saas_trigger_delete(
        &self,
        Parameters(p): Parameters<SaasTriggerDeleteParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let path = project_path(&p.project, &format!("/triggers/{}", seg(&p.trigger)));
        match c.delete(&path, &[]).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    // ── Monitoring ─────────────────────────────────────────────────────

    #[tool(
        description = "Execution summary of workflows and flow services over a period (the Monitor > Execution results data): one entry per execution with status, duration, project, workflow/flow and the execution id (bill_uid) to pass to saas_monitor_execution_log. Filter by projects, workflows, statuses or a context id."
    )]
    async fn saas_monitor_summary(
        &self,
        Parameters(p): Parameters<SaasMonitorSummaryParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let r = async {
            let mut body = json!({"start_date": p.start_date, "end_date": p.end_date});
            if let Some(a) = opt_array("projects", &p.projects)? {
                body["projects"] = Value::Array(a);
            }
            if let Some(a) = opt_array("workflows", &p.workflows)? {
                body["workflows"] = Value::Array(a);
            }
            if let Some(a) = opt_array("execution_status", &p.execution_status)? {
                body["execution_status"] = Value::Array(a);
            }
            if let Some(ctx) = &p.context_id {
                body["context_id"] = json!(ctx);
            }
            let q: Vec<(String, String)> = [("skip", p.skip), ("limit", p.limit)]
                .into_iter()
                .filter_map(|(k, v)| v.map(|v| (k.to_string(), v.to_string())))
                .collect();
            c.call(
                reqwest::Method::POST,
                "/apis/v1/rest/monitor/summary",
                &q,
                Body::Json(&body),
            )
            .await
            .map(output_of)
        }
        .await;
        match r {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Execution log of one workflow / flow service execution: the steps with their status, timing and payloads (execution id = bill_uid from saas_monitor_summary or the run id returned by saas_workflow_run)."
    )]
    async fn saas_monitor_execution_log(
        &self,
        Parameters(p): Parameters<SaasMonitorLogParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let path = format!(
            "/apis/v1/rest/monitor/workflow-execution/logs/{}",
            seg(&p.execution_id)
        );
        match c.get(&path, &[]).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    // ── Alert rules ────────────────────────────────────────────────────

    #[tool(
        description = "List the alert rules of the tenant for workflows (rule_type workflow) or flow services (rule_type flow): name, enabled, events (failed / success / timeout), recipients, monitored integrations. Pass `name` to get one rule."
    )]
    async fn saas_alert_rule_list(
        &self,
        Parameters(p): Parameters<SaasAlertRuleListParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let t = match alert_rule_type(&p.rule_type) {
            Ok(t) => t,
            Err(e) => return error_result(&e),
        };
        let q = vec![("type".to_string(), t.to_string())];
        let path = match &p.name {
            Some(n) => format!("{ALERT_RULES}/{}", seg(n)),
            None => ALERT_RULES.to_string(),
        };
        match c.get(&path, &q).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Create an alert rule (email notifications on failed / successful / timed-out executions of selected workflows or flow services), or update one when `update` names an existing rule."
    )]
    async fn saas_alert_rule_set(
        &self,
        Parameters(p): Parameters<SaasAlertRuleSetParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let r = async {
            let t = alert_rule_type(&p.rule_type)?;
            let rule = json_object("rule", &p.rule)?;
            if rule.get("users").and_then(Value::as_array).is_none_or(|u| u.is_empty()) {
                return Err("rule.users must list at least one recipient (email of a tenant user): the tenant refuses a rule without one (\"Please send valid parameters\")".into());
            }
            let q = vec![("type".to_string(), t.to_string())];
            match &p.update {
                Some(name) => {
                    c.call(
                        reqwest::Method::PUT,
                        &format!("{ALERT_RULES}/{}", seg(name)),
                        &q,
                        Body::Json(&rule),
                    )
                    .await
                }
                None => {
                    c.call(reqwest::Method::POST, ALERT_RULES, &q, Body::Json(&rule))
                        .await
                }
            }
            .map(output_of)
        }
        .await;
        match r {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(description = "Delete an alert rule of the tenant.")]
    async fn saas_alert_rule_delete(
        &self,
        Parameters(p): Parameters<SaasAlertRuleNameParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let t = match alert_rule_type(&p.rule_type) {
            Ok(t) => t,
            Err(e) => return error_result(&e),
        };
        let q = vec![("type".to_string(), t.to_string())];
        match c
            .delete(&format!("{ALERT_RULES}/{}", seg(&p.name)), &q)
            .await
        {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(description = "Activate or deactivate an alert rule of the tenant.")]
    async fn saas_alert_rule_set_enabled(
        &self,
        Parameters(p): Parameters<SaasAlertRuleEnableParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let t = match alert_rule_type(&p.rule_type) {
            Ok(t) => t,
            Err(e) => return error_result(&e),
        };
        let action = if p.enabled { "activate" } else { "deactivate" };
        let q = vec![("type".to_string(), t.to_string())];
        let path = format!("{ALERT_RULES}/{}/{action}", seg(&p.name));
        match c.call(reqwest::Method::POST, &path, &q, Body::None).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    // ── Project lifecycle ──────────────────────────────────────────────

    #[tool(
        description = "Publish a SaaS project: snapshot its assets (all of them, or the workflows / flows / REST & SOAP APIs / listeners / messaging listed in `assets`) as a new version, in this tenant or in a destination tenant (classic cross-environment promotion). Deploy a version afterwards with saas_project_deploy. Deploy-anywhere projects publish through Git instead (console)."
    )]
    async fn saas_project_publish(
        &self,
        Parameters(p): Parameters<SaasProjectPublishParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let r = async {
            let mut body = json!({"name": p.name});
            if let Some(d) = &p.destination {
                let mut d = json_object("destination", d)?;
                if d.get("url").and_then(Value::as_str).is_none() {
                    return Err("destination needs url".into());
                }
                if let Some(key) = d.get("api_key").cloned() {
                    d["x-instance-api-key"] = key;
                    d.as_object_mut().map(|m| m.remove("api_key"));
                }
                if d.get("x-instance-api-key").is_none()
                    && (d.get("username").is_none() || d.get("password").is_none())
                {
                    return Err("destination needs api_key (or username + password)".into());
                }
                body["destination_tenant_detail"] = d;
            }
            if let Some(a) = &p.assets
                && let Value::Object(m) = json_object("assets", a)? {
                    for (k, v) in m {
                        if !matches!(
                            k.as_str(),
                            "workflows" | "flows" | "rest_api" | "soap_api" | "listener" | "messaging"
                        ) {
                            return Err(format!(
                                "assets: unknown key {k:?} (workflows, flows, rest_api, soap_api, listener, messaging)"
                            ));
                        }
                        body[k] = v;
                    }
                }
            let q: Vec<(String, String)> = if p.force.unwrap_or(false) {
                vec![("force".into(), "true".into())]
            } else {
                Vec::new()
            };
            c.call(reqwest::Method::POST, &project_path(&p.project, "/publish"), &q, Body::Json(&body))
                .await
                .map(output_of)
        }
        .await;
        match r {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Deploy a published version of a SaaS project (the version number of a publish, see the project's Publishes tab): makes that version the one that runs. Pass `configurations` (shape of saas_project_config_export) to set the parameters, variables and connections of this environment: 12.0 tenants require it when the project uses them."
    )]
    async fn saas_project_deploy(
        &self,
        Parameters(p): Parameters<SaasProjectDeployParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let mut body = json!({"version": p.version});
        if let Some(s) = p.configurations.as_deref().filter(|s| !s.trim().is_empty()) {
            match json_file_or_text(s) {
                Ok(v) => body["configurations"] = v,
                Err(e) => return error_result(&e),
            }
        }
        match c
            .post(&project_path(&p.project, "/deploy"), Some(&body))
            .await
        {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "List the connector accounts of a SaaS project as the workflow side sees them (accounts.connections, accounts.auths) with the configs (action / trigger configurations) that use them. Flow-service connections are listed by saas_connection_list."
    )]
    async fn saas_account_list(
        &self,
        Parameters(p): Parameters<SaasProjectParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        match get_project_json(c, &p.project, "/accounts", &[]).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Delete a connector account of a SaaS project by uid (saas_account_list). Irreversible."
    )]
    async fn saas_account_delete(
        &self,
        Parameters(p): Parameters<SaasAccountDeleteParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let path = project_path(&p.project, &format!("/accounts/{}", seg(&p.account)));
        match c.delete(&path, &[]).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Repoint an action / trigger configuration of a SaaS project to another account (config uid and account uid from saas_account_list), e.g. after importing a project into another tenant."
    )]
    async fn saas_account_config_update(
        &self,
        Parameters(p): Parameters<SaasAccountConfigParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let path = project_path(&p.project, &format!("/configs/{}", seg(&p.config)));
        match c.put(&path, &json!({"account": p.account})).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Get one connection of a SaaS project (flow-service connector account or deploy-anywhere connection): type, state, settings (secrets blanked)."
    )]
    async fn saas_connection_get(
        &self,
        Parameters(p): Parameters<SaasConnectionGetParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let q: Vec<(String, String)> = [
            ("connectionType", &p.connection_type),
            ("connectorID", &p.connector_id),
            ("providerName", &p.provider_name),
        ]
        .into_iter()
        .filter_map(|(k, v)| v.as_ref().map(|v| (k.to_string(), v.clone())))
        .collect();
        let suffix = format!("/configurations/connections/{}", seg(&p.name));
        match get_project_json(c, &p.project, &suffix, &q).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "List the custom packages of a deploy-anywhere SaaS project (Git or wpm registry packages added to the project's runtime image)."
    )]
    async fn saas_package_list(
        &self,
        Parameters(p): Parameters<SaasProjectParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        match get_project_json(c, &p.project, "/configurations/packages", &[]).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Add a custom package to a deploy-anywhere SaaS project (from a Git repository or a wpm package registry); or update its configuration (branch, version) with update=true via saas_package_update."
    )]
    async fn saas_package_add(
        &self,
        Parameters(p): Parameters<SaasPackageSetParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let body = match json_object("package", &p.package) {
            Ok(v) => v,
            Err(e) => return error_result(&e),
        };
        match c
            .post(
                &project_path(&p.project, "/configurations/packages"),
                Some(&body),
            )
            .await
        {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Update a custom package of a deploy-anywhere SaaS project: {\"projectPackageName\":\"<current name>\",\"name\":\"...\",\"gitServerName\":\"...\",\"gitBranch\":\"...\"}."
    )]
    async fn saas_package_update(
        &self,
        Parameters(p): Parameters<SaasPackageSetParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let body = match json_object("package", &p.package) {
            Ok(v) => v,
            Err(e) => return error_result(&e),
        };
        match c
            .put(&project_path(&p.project, "/configurations/packages"), &body)
            .await
        {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(description = "Remove a custom package from a deploy-anywhere SaaS project.")]
    async fn saas_package_delete(
        &self,
        Parameters(p): Parameters<SaasPackageNameParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let path = project_path(
            &p.project,
            &format!("/configurations/packages/{}", seg(&p.package)),
        );
        match c.delete(&path, &[]).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Export the configurations of a SaaS project as one JSON document: packages, variables, connections (secrets blanked), certificates, service schedules, plus the global alert rules and version-control accounts. Re-import it (here or on another tenant) with saas_project_config_import."
    )]
    async fn saas_project_config_export(
        &self,
        Parameters(p): Parameters<SaasProjectConfigExportParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let v = match get_project_json(c, &p.project, "/configurations", &[]).await {
            Ok(v) => v,
            Err(e) => return error_result(&e),
        };
        match &p.save_to {
            Some(dest) => {
                let text = serde_json::to_string_pretty(&v).unwrap_or_default();
                match crate::saas::write_file(dest, text.as_bytes()) {
                    Ok(()) => json_result(&json!({"saved_to": dest, "bytes": text.len()})),
                    Err(e) => error_result(&e),
                }
            }
            None => json_result(&v),
        }
    }

    #[tool(
        description = "Import a configurations document (from saas_project_config_export, file path or JSON text) into a SaaS project. Passwords and secrets are not carried by exports: set them again afterwards (saas_connection_set, saas_project_variable_set)."
    )]
    async fn saas_project_config_import(
        &self,
        Parameters(p): Parameters<SaasProjectConfigImportParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let body = match json_file_or_text(&p.configuration) {
            Ok(v) => v,
            Err(e) => return error_result(&e),
        };
        match c
            .put(&project_path(&p.project, "/configurations"), &body)
            .await
        {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    // ── Schedules ──────────────────────────────────────────────────────

    #[tool(
        description = "List the execution schedules of the flow services of a SaaS project (or of one flow service with `flow`): type, recurrence, next runs, input pipeline."
    )]
    async fn saas_schedule_list(
        &self,
        Parameters(p): Parameters<SaasScheduleListParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let suffix = match &p.flow {
            Some(f) => format!("/configurations/schedulers/{}", seg(f)),
            None => "/configurations/schedulers".to_string(),
        };
        match get_project_json(c, &p.project, &suffix, &[]).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Schedule a flow service of a SaaS project (create the schedule of `flow` from a JSON object), or import several schedules at once when `flow` is omitted and `schedule` is a JSON array (each entry with serviceName). Existing schedules of a flow service are replaced."
    )]
    async fn saas_schedule_set(
        &self,
        Parameters(p): Parameters<SaasScheduleSetParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let r = async {
            let body = parse_json(&p.schedule)?;
            let (path, body) = match &p.flow {
                Some(f) => {
                    if !body.is_object() {
                        return Err("schedule must be a JSON object when flow is given".into());
                    }
                    (
                        project_path(
                            &p.project,
                            &format!("/configurations/schedulers/{}", seg(f)),
                        ),
                        body,
                    )
                }
                None => {
                    let arr = match body {
                        Value::Array(a) => Value::Array(a),
                        v @ Value::Object(_) => Value::Array(vec![v]),
                        _ => return Err("schedule must be a JSON array for an import".into()),
                    };
                    (project_path(&p.project, "/configurations/schedulers"), arr)
                }
            };
            c.post(&path, Some(&body)).await.map(output_of)
        }
        .await;
        match r {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(description = "Delete the schedules of a flow service of a SaaS project.")]
    async fn saas_schedule_delete(
        &self,
        Parameters(p): Parameters<SaasScheduleFlowParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let path = project_path(
            &p.project,
            &format!("/configurations/schedulers/{}", seg(&p.flow)),
        );
        match c.delete(&path, &[]).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Status, pause or resume of the schedules of a flow service of a SaaS project (action = status | pause | resume)."
    )]
    async fn saas_schedule_control(
        &self,
        Parameters(p): Parameters<SaasScheduleControlParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let action = p.action.trim().to_lowercase();
        if !matches!(action.as_str(), "status" | "pause" | "resume") {
            return error_result("action must be status, pause or resume");
        }
        let path = project_path(
            &p.project,
            &format!("/configurations/schedulers/{}/{action}", seg(&p.flow)),
        );
        match c.post(&path, None).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    // ── Project variables ──────────────────────────────────────────────

    #[tool(
        description = "List the project variables of a SaaS project (key, value unless password, isPassword, isGlobal), or get one with `name`. Project variables parameterize flow services and connections per environment; global ones are backed by the tenant vault."
    )]
    async fn saas_project_variable_list(
        &self,
        Parameters(p): Parameters<SaasProjectVariableListParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let q = vec![("type".to_string(), var_type(&p.var_type))];
        // The OpenAPI document declares the single-variable read as POST;
        // the tenant only answers GET (verified 2026-10-16).
        let suffix = match &p.name {
            Some(n) => format!("/configurations/variables/{}", seg(n)),
            None => "/configurations/variables".to_string(),
        };
        let r = c.get(&project_path(&p.project, &suffix), &q).await;
        match r {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Create a project variable of a SaaS project, or update it with update=true. Then saas_project_variable_sync pushes the new value to the runtimes that use it."
    )]
    async fn saas_project_variable_set(
        &self,
        Parameters(p): Parameters<SaasProjectVariableSetParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let q = vec![("type".to_string(), var_type(&p.var_type))];
        let body = json!({
            "key": p.key,
            "value": p.value,
            "isPassword": p.is_password.unwrap_or(false),
            "isGlobal": p.is_global.unwrap_or(false),
        });
        let r = if p.update.unwrap_or(false) {
            let path = project_path(
                &p.project,
                &format!("/configurations/variables/{}", seg(&p.key)),
            );
            c.call(reqwest::Method::PUT, &path, &q, Body::Json(&body))
                .await
        } else {
            let path = project_path(&p.project, "/configurations/variables");
            c.call(reqwest::Method::POST, &path, &q, Body::Json(&body))
                .await
        };
        match r {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(description = "Delete a project variable of a SaaS project.")]
    async fn saas_project_variable_delete(
        &self,
        Parameters(p): Parameters<SaasProjectVariableDeleteParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let q = vec![("type".to_string(), var_type(&p.var_type))];
        let path = project_path(
            &p.project,
            &format!("/configurations/variables/{}", seg(&p.name)),
        );
        match c.delete(&path, &q).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Pull the vault values into the project variables bound to them (comma-separated keys; empty = all), as documented for 12.0. Note: the test tenant answered 404 \"API Not Found\" to every form of this route on 2026-10-16; if it fails, use saas_vault_sync on the vault item instead."
    )]
    async fn saas_project_variable_sync(
        &self,
        Parameters(p): Parameters<SaasProjectVariableSyncParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let q = vec![
            ("type".to_string(), var_type(&p.var_type)),
            ("keys".to_string(), p.keys.clone()),
        ];
        let path = project_path(&p.project, "/configurations/variables/sync");
        match c.call(reqwest::Method::POST, &path, &q, Body::None).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    // ── Vault ──────────────────────────────────────────────────────────

    #[tool(
        description = "List the vault items of the tenant (tenant-level variables shared by projects; values of password items are hidden), or get one with `name`."
    )]
    async fn saas_vault_list(
        &self,
        Parameters(p): Parameters<SaasVaultListParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let r = match &p.name {
            Some(n) => c.get(&format!("{VAULT}/{}", seg(n)), &[]).await,
            None => {
                let q: Vec<(String, String)> = p
                    .filter
                    .as_ref()
                    .map(|f| vec![("filter".to_string(), f.clone())])
                    .unwrap_or_default();
                c.get(VAULT, &q).await
            }
        };
        match r {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Create a vault item of the tenant (key, value, isPassword), or update the value of an existing one with update=true. Project variables bound to the item follow after saas_vault_sync."
    )]
    async fn saas_vault_set(
        &self,
        Parameters(p): Parameters<SaasVaultSetParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let r = if p.update.unwrap_or(false) {
            c.put(
                &format!("{VAULT}/{}", seg(&p.key)),
                &json!({"value": p.value}),
            )
            .await
        } else {
            let body = json!({
                "key": p.key,
                "value": p.value,
                "isPassword": p.is_password.unwrap_or(false),
            });
            let q = vec![(
                "overwrite".to_string(),
                p.overwrite.unwrap_or(false).to_string(),
            )];
            c.call(reqwest::Method::POST, VAULT, &q, Body::Json(&body))
                .await
        };
        match r {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(description = "Delete a vault item of the tenant.")]
    async fn saas_vault_delete(
        &self,
        Parameters(p): Parameters<SaasVaultNameParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        match c.delete(&format!("{VAULT}/{}", seg(&p.name)), &[]).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Synchronize the project variables bound to a vault item with its current value (all projects, or the comma-separated `projects`)."
    )]
    async fn saas_vault_sync(
        &self,
        Parameters(p): Parameters<SaasVaultSyncParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let q: Vec<(String, String)> = p
            .projects
            .as_ref()
            .map(|s| vec![("projects".to_string(), s.clone())])
            .unwrap_or_default();
        let path = format!("{VAULT}/{}/sync", seg(&p.name));
        match c.call(reqwest::Method::POST, &path, &q, Body::None).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    // ── Reference data ─────────────────────────────────────────────────

    #[tool(
        description = "List the reference data (lookup tables loaded from CSV) of a SaaS project, or get the content of one with `name`."
    )]
    async fn saas_refdata_list(
        &self,
        Parameters(p): Parameters<SaasRefDataListParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let suffix = match &p.name {
            Some(n) => format!("/referencedata/{}", seg(n)),
            None => "/referencedata".to_string(),
        };
        let r = async {
            let v = get_project_json(c, &p.project, &suffix, &[]).await?;
            let empty = v.as_object().is_some_and(|o| o.is_empty()) || v.is_null();
            if !empty {
                return Ok::<Value, String>(v);
            }
            // Since 2026-11 the flow editor answers this list as {wmio: [...],
            // daf: {...}} and the public /apis layer returns {} for both the
            // list and one entry, though the data is there. Read it from the
            // editor's own API-key route instead.
            let (_, uid) = resolve_project(c, &p.project).await?;
            let path = match &p.name {
                Some(n) => format!(
                    "/integration/rest/external/v1/ut-flow/referencedata/{}/{}",
                    seg(&uid),
                    seg(n)
                ),
                None => format!(
                    "/integration/rest/external/v1/ut-flow/referencedata/{}",
                    seg(&uid)
                ),
            };
            let raw = c.get(&path, &[]).await?;
            let data = raw
                .pointer("/integration/serviceData")
                .cloned()
                .unwrap_or(raw);
            Ok(match (&p.name, data.get("wmio")) {
                (None, Some(_)) => json!({
                    "referenceData": data.get("wmio").cloned().unwrap_or(json!([])),
                    "deployAnywhere": data.get("daf").cloned().unwrap_or(json!({})),
                }),
                _ => data,
            })
        }
        .await;
        match r {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Create reference data in a SaaS project from a local CSV/text file (name, encoding, separator, qualifier), or replace an existing one with update=true."
    )]
    async fn saas_refdata_set(
        &self,
        Parameters(p): Parameters<SaasRefDataSetParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let fields = refdata_fields(&p);
        let extra: Vec<(&str, &str)> = fields.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let (method, path) = if p.update.unwrap_or(false) {
            (
                reqwest::Method::PUT,
                project_path(&p.project, &format!("/referencedata/{}", seg(&p.name))),
            )
        } else {
            (
                reqwest::Method::POST,
                project_path(&p.project, "/referencedata"),
            )
        };
        match c.upload_with(method, &path, "file", &p.file, &extra).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Delete reference data of a SaaS project (flow services that look it up will fail)."
    )]
    async fn saas_refdata_delete(
        &self,
        Parameters(p): Parameters<SaasRefDataNameParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let path = project_path(&p.project, &format!("/referencedata/{}", seg(&p.name)));
        match c.delete(&path, &[]).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    // ── Runtime security stores (control plane) ────────────────────────

    #[tool(
        description = "List the security stores of the hybrid control plane (keystore = identify, truststore = trust) used by the runtimes for TLS, with their certificates; or one store with `name`. The tenant store <Tenant>_Runtime holds the IBM-signed default certificate."
    )]
    async fn saas_runtime_store_list(
        &self,
        Parameters(p): Parameters<SaasStoreListParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let q = match &p.name {
            Some(n) => vec![("name".to_string(), n.clone())],
            None => vec![("fetch".to_string(), "all".to_string())],
        };
        match c.get(STORES, &q).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Create an empty security store (keystore + truststore pair) in the hybrid control plane."
    )]
    async fn saas_runtime_store_create(
        &self,
        Parameters(p): Parameters<SaasStoreNameParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        match c.post(STORES, Some(&json!({"name": p.name}))).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Upload a JKS / PKCS12 file into a security store: store_type identify (keystore: private key + certificate, give the alias and key passwords) or trust (truststore: CA certificates). inspect_only=true lists the aliases of the file without uploading. Runtimes using the store need a restart."
    )]
    async fn saas_runtime_store_upload(
        &self,
        Parameters(p): Parameters<SaasStoreUploadParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let r = async {
            let st = store_type(&p.store_type)?;
            let ft = p.file_type.trim().to_uppercase();
            if ft != "JKS" && ft != "PKCS12" {
                return Err("file_type must be JKS or PKCS12".into());
            }
            let request = strip_nulls(json!({
                "description": p.description,
                "type": ft,
                "alias": p.alias,
                "password": p.password,
            }))
            .to_string();
            let aliases = match &p.aliases {
                Some(a) => Some(json_object("aliases", a)?.to_string()),
                None => None,
            };
            let mut json_fields: Vec<(&str, &str)> = vec![("request", &request)];
            if let Some(a) = aliases.as_deref() {
                json_fields.push(("aliases", a));
            }
            let action = if p.inspect_only.unwrap_or(false) {
                "load"
            } else {
                "upload"
            };
            let path = format!("{STORES}/{}/{action}", seg(&p.name));
            let q = vec![("type".to_string(), st.to_string())];
            c.upload_parts(
                reqwest::Method::POST,
                &path,
                &q,
                &[],
                &json_fields,
                Some(("file", &p.file)),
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
        description = "Download one certificate of a security store (alias of the identify or trust side) to save_to, or delete it (delete=true; certificates of the tenant store cannot be restored)."
    )]
    async fn saas_runtime_store_entry(
        &self,
        Parameters(p): Parameters<SaasStoreEntryParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let st = match store_type(&p.store_type) {
            Ok(s) => s,
            Err(e) => return error_result(&e),
        };
        let Some(dest) = &p.save_to else {
            return error_result(
                "save_to is required to download the certificate (use saas_runtime_store_entry_delete to remove one)",
            );
        };
        let path = format!("{STORES}/{}/download", seg(&p.name));
        let q = vec![
            ("type".to_string(), st.to_string()),
            ("alias".to_string(), p.alias.clone()),
        ];
        match c.send(reqwest::Method::GET, &path, &q, Body::None).await {
            Ok(r) if r.status.is_success() => match crate::saas::write_file(dest, &r.body) {
                Ok(()) => json_result(&json!({"saved_to": dest, "bytes": r.body.len()})),
                Err(e) => error_result(&e),
            },
            Ok(r) => error_result(&crate::saas::describe_saas_error(r.status, r.text().trim())),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Delete one certificate (alias) from the identify or trust side of a security store. Irreversible for the tenant store."
    )]
    async fn saas_runtime_store_entry_delete(
        &self,
        Parameters(p): Parameters<SaasStoreEntryParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let st = match store_type(&p.store_type) {
            Ok(s) => s,
            Err(e) => return error_result(&e),
        };
        let path = format!("{STORES}/{}/entries/{}", seg(&p.name), seg(&p.alias));
        let q = vec![("type".to_string(), st.to_string())];
        match c.delete(&path, &q).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Make a security store the default one of the environment (only one default; runtimes reference it as DEFAULT_IS_KEYSTORE / DEFAULT_IS_TRUSTSTORE)."
    )]
    async fn saas_runtime_store_set_default(
        &self,
        Parameters(p): Parameters<SaasStoreNameParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        match c
            .post(
                &format!("{STORES}/change-default"),
                Some(&json!({"storeName": p.name})),
            )
            .await
        {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Delete a security store of the hybrid control plane (the tenant store <Tenant>_Runtime cannot be deleted)."
    )]
    async fn saas_runtime_store_delete(
        &self,
        Parameters(p): Parameters<SaasStoreNameParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        match c.delete(&format!("{STORES}/{}", seg(&p.name)), &[]).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    // ── Events, REST API invocation, flow read-back (API key) ─────────

    #[tool(
        description = "List the event sources of a SaaS project with the API key: adapter listeners (SAP, Kafka adapter...) with provider / adapter ids, state and last error, messaging subscribers, plus the REST / SOAP APIs, flows and workflows of the project (the assets listing). Changing a listener's state, creating listeners, subscribers or destinations has no API-key route (see SAAS_API_GAP.md); REST and SOAP APIs are also listed by saas_rest_api_list."
    )]
    async fn saas_listener_list(
        &self,
        Parameters(p): Parameters<SaasProjectParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let path = project_path(&p.project, "/assets");
        match c
            .get(&path, &[("complete".to_string(), "true".to_string())])
            .await
        {
            Ok(v) => {
                let v = output_of(v);
                let mut listeners = Vec::new();
                for family in v
                    .get("listener")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    let provider = family.get("providerName").cloned();
                    let adapter = family.get("adapterID").cloned();
                    for l in family
                        .get("listenerListData")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                    {
                        let mut d = l.get("listenerData").cloned().unwrap_or(l.clone());
                        if let Value::Object(m) = &mut d {
                            m.insert(
                                "providerName".into(),
                                provider.clone().unwrap_or(Value::Null),
                            );
                            m.insert("adapterID".into(), adapter.clone().unwrap_or(Value::Null));
                        }
                        listeners.push(d);
                    }
                }
                json_result(&json!({
                    "listeners": listeners,
                    "messaging": v.get("messaging").cloned().unwrap_or(json!([])),
                    "rest_apis": v.get("rest").cloned().unwrap_or(json!([])),
                    "soap_apis": v.get("soap").cloned().unwrap_or(json!([])),
                    "flows": v.get("flows").cloned().unwrap_or(json!([])),
                    "workflows": v.get("workflows").cloned().unwrap_or(json!([])),
                }))
            }
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Invoke a resource of a cloud REST API of a SaaS project with the API key: <method> https://<tenant>/integration/restv2/development/<project uid>/<api><path>. The API must exist and be public (list them with saas_rest_api_list; defining or publishing one has no API-key route, see SAAS_API_GAP.md). Returns the response of the mapped flow service or workflow."
    )]
    async fn saas_rest_api_invoke(
        &self,
        Parameters(p): Parameters<SaasRestApiInvokeParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let r = async {
            let (_, uid) = resolve_project(c, &p.project).await?;
            let method = match p
                .method
                .as_deref()
                .unwrap_or("POST")
                .trim()
                .to_uppercase()
                .as_str()
            {
                "GET" => reqwest::Method::GET,
                "POST" => reqwest::Method::POST,
                "PUT" => reqwest::Method::PUT,
                "PATCH" => reqwest::Method::PATCH,
                "DELETE" => reqwest::Method::DELETE,
                other => return Err(format!("unsupported method {other:?}")),
            };
            if !p.path.starts_with('/') {
                return Err("path must start with /".into());
            }
            let path = format!(
                "/integration/restv2/development/{}/{}{}",
                seg(&uid),
                seg(&p.api),
                p.path
            );
            let query = parse_query(&p.query)?;
            let body = match p.body.as_deref().filter(|b| !b.trim().is_empty()) {
                None => None,
                Some(b) => Some(parse_json(b)?),
            };
            let b = body.as_ref().map(Body::Json).unwrap_or(Body::None);
            c.call(method, &path, &query, b).await
        }
        .await;
        match r {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Read a Develop-Anywhere flow of a SaaS project back as Flow Script (FSL) with the API key (the tenant's external edge API): the material to review the flow or to redeploy it on an Integration Server with fsl_deploy. Classic flow services have no API-key read-back: export them with saas_flow_export (the zip holds flow.xml)."
    )]
    async fn saas_flow_fsl_get(
        &self,
        Parameters(p): Parameters<SaasFlowParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let r = async {
            let (name, uid) = resolve_project(c, &p.project).await?;
            let listing = flow_listing(c, &uid).await?;
            let raw = listing
                .iter()
                .find(|f| f.get("name").and_then(Value::as_str) == Some(p.flow.as_str()))
                .and_then(|f| f.get("type").and_then(Value::as_str))
                .ok_or_else(|| format!("no flow {:?} in project {name} (see saas_flow_list)", p.flow))?;
            if kind_label(raw) != "deploy_anywhere" {
                return Err(format!("{} is a classic flow service: no API-key read-back exists, export it with saas_flow_export", p.flow));
            }
            // The tenant resolves this route by project NAME since Nov. 2026 (a
            // uid now fails with an NPE "FlowSvcImpl.getFlowRoot() ... node is
            // null"); October tenants took the uid. Name first, uid as fallback.
            let fsl_at = |proj: &str| {
                format!(
                    "/integration/rest/external/v1/ut-flow/edge/flow/fsl/{}/{}",
                    seg(proj),
                    seg(&p.flow)
                )
            };
            let v = match c.get(&fsl_at(&name), &[]).await {
                Ok(v) if v.get("fslText").is_some() => v,
                first => match c.get(&fsl_at(&uid), &[]).await {
                    Ok(v) if v.get("fslText").is_some() => v,
                    _ => first?,
                },
            };
            Ok::<Value, String>(json!({
                "project": name,
                "flow": p.flow,
                "kind": "deploy_anywhere",
                "fsl": v.get("fslText").cloned().unwrap_or(Value::Null),
                "service_name": v.get("serviceName").cloned().unwrap_or(Value::Null),
            }))
        }
        .await;
        match r {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    // ── REST / SOAP API listing, Swagger, deployments, accounts, identity ─

    #[tool(
        description = "List the REST APIs (kind rest, default) or SOAP APIs (kind soap) defined in a SaaS project, with the API key (GET /apis/v1/rest/projects/{p}/apis?type=...). Defining or publishing an API has no API-key route (SAAS_API_GAP.md); invoking a public one: saas_rest_api_invoke."
    )]
    async fn saas_rest_api_list(
        &self,
        Parameters(p): Parameters<SaasApiListParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let kind = p.kind.as_deref().unwrap_or("rest").trim().to_lowercase();
        if kind != "rest" && kind != "soap" {
            return error_result("kind must be rest or soap");
        }
        let q = vec![("type".to_string(), kind)];
        match get_project_json(c, &p.project, "/apis", &q).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Swagger 2.0 document of a cloud REST API of a SaaS project, with the API key (the API's own swagger.json URL: /integration/rest/api/rad/development/<project uid>/<api>/swagger.json). Only existing, published APIs answer; otherwise the tenant says it cannot fetch the descriptor."
    )]
    async fn saas_rest_api_swagger(
        &self,
        Parameters(p): Parameters<SaasRestApiSwaggerParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let r = async {
            let (_, uid) = resolve_project(c, &p.project).await?;
            let path = format!(
                "/integration/rest/api/rad/development/{}/{}/swagger.json",
                seg(&uid),
                seg(&p.name)
            );
            let resp = c.send(reqwest::Method::GET, &path, &[], Body::None).await?;
            let text = resp.text();
            if !resp.status.is_success() {
                return Err(crate::saas::describe_saas_error(resp.status, text.trim()));
            }
            let doc: Value = serde_json::from_str(text.trim()).map_err(|_| {
                format!(
                    "the tenant answered no Swagger document for {}: {}",
                    p.name,
                    text.trim().chars().take(200).collect::<String>()
                )
            })?;
            match &p.save_to {
                Some(dest) => {
                    let pretty = serde_json::to_string_pretty(&doc).unwrap_or_default();
                    crate::saas::write_file(dest, pretty.as_bytes())?;
                    Ok::<Value, String>(json!({"saved_to": dest, "bytes": pretty.len()}))
                }
                None => Ok::<Value, String>(doc),
            }
        }
        .await;
        match r {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "List the deployments (published versions) of a SaaS project: version, name, date, assets -- what saas_project_deploy takes as `version`."
    )]
    async fn saas_project_deployment_list(
        &self,
        Parameters(p): Parameters<SaasProjectParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        match get_project_json(c, &p.project, "/deployments", &[]).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "List the connector accounts of a SaaS project as the connector catalog sees them (GET /apis/v1/rest/projects/{p}/connector/accounts): provider, connector, account uid."
    )]
    async fn saas_connector_account_list(
        &self,
        Parameters(p): Parameters<SaasProjectParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        match get_project_json(c, &p.project, "/connector/accounts", &[]).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Identity behind the API key: user uid, name, email and roles on the tenant (GET /apis/v1/rest/users/me). Useful to know which projects and operations the key can reach."
    )]
    async fn saas_user_me(
        &self,
        Parameters(p): Parameters<SaasTenantParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        match c.get("/apis/v1/rest/users/me", &[]).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    // Public routes of the tenant API layer. On tenants whose IS-side
    // backend does not serve them yet the
    // answer is the tenant's own 404 (IC_1118 / IC_1119 / ORIGIN_4003); the
    // tools pass it on unchanged.

    #[tool(
        description = "List the client applications of the tenant (the third-party applications that reach deploy-anywhere assets through ingresses) with the API key: GET /apis/v1/rest/configurations/clientApplications. Filters: with_ingress, names, projects. Tenants whose backend does not serve this route yet answer 404 (IC_1118): see SAAS_API_GAP.md."
    )]
    async fn saas_client_application_list(
        &self,
        Parameters(p): Parameters<SaasClientAppListParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let mut q: Vec<(String, String)> = Vec::new();
        if let Some(b) = p.with_ingress {
            q.push(("hasIngress".into(), b.to_string()));
        }
        if let Some(n) = &p.names {
            q.push(("names".into(), n.clone()));
        }
        if let Some(pr) = &p.projects {
            q.push(("projects".into(), pr.clone()));
        }
        match c.get(CLIENT_APPS, &q).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Create client applications (or update them with update=true) with the API key: POST/PATCH /apis/v1/rest/configurations/clientApplications {clientApplications:[...]}. Then generate their credentials with saas_client_application_credentials and attach ingresses with saas_ingress_set. Tenants whose backend does not serve this route yet answer 404: see SAAS_API_GAP.md."
    )]
    async fn saas_client_application_set(
        &self,
        Parameters(p): Parameters<SaasClientAppSetParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let apps = match parse_json(&p.applications) {
            Ok(Value::Array(a)) if !a.is_empty() => a,
            Ok(v @ Value::Object(_)) => vec![v],
            _ => return error_result("applications must be a non-empty JSON array of objects"),
        };
        let body = json!({"clientApplications": apps});
        let method = if p.update.unwrap_or(false) {
            reqwest::Method::PATCH
        } else {
            reqwest::Method::POST
        };
        match c.call(method, CLIENT_APPS, &[], Body::Json(&body)).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Delete client applications by name with the API key (DELETE /apis/v1/rest/configurations/clientApplications?names=...&force=...); force=true also removes their ingresses and credentials."
    )]
    async fn saas_client_application_delete(
        &self,
        Parameters(p): Parameters<SaasClientAppDeleteParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let q = vec![
            ("names".to_string(), p.names.clone()),
            ("force".to_string(), p.force.unwrap_or(false).to_string()),
        ];
        match c.delete(CLIENT_APPS, &q).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Generate, regenerate or revoke the Basic-auth credentials of client applications with the API key (POST /apis/v1/rest/configurations/clientApplications/manage-credentials {action, names, force}). Credentials are shown once; regenerating invalidates the previous ones on every ingress of the application."
    )]
    async fn saas_client_application_credentials(
        &self,
        Parameters(p): Parameters<SaasClientAppCredentialsParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let action = p.action.trim().to_lowercase();
        if !matches!(action.as_str(), "generate" | "regenerate" | "revoke") {
            return error_result("action must be generate, regenerate or revoke");
        }
        let names: Vec<String> = p
            .names
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if names.is_empty() {
            return error_result("names must list at least one client application");
        }
        let body = json!({"action": action, "names": names, "force": p.force.unwrap_or(false)});
        match c
            .post(&format!("{CLIENT_APPS}/manage-credentials"), Some(&body))
            .await
        {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "List the ingresses of the tenant with the API key (GET /apis/v1/rest/configurations/clientApplications/ingresses), optionally for some client applications or projects: asset, type, project, runtimes."
    )]
    async fn saas_ingress_list(
        &self,
        Parameters(p): Parameters<SaasIngressListParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let mut q: Vec<(String, String)> = Vec::new();
        if let Some(a) = &p.applications {
            q.push(("client_application_names".into(), a.clone()));
        }
        if let Some(pr) = &p.projects {
            q.push(("projects".into(), pr.clone()));
        }
        match c.get(&format!("{CLIENT_APPS}/ingresses"), &q).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Create ingresses (additive: new runtimes are added to existing ingresses) with the API key: POST /apis/v1/rest/configurations/clientApplications/ingresses {ingresses:[{client_application_name, project_name, asset_type, asset_urn, asset_name, runtimes}]}. Sync the runtimes afterwards (saas_project_sync). Answers list the ingresses written and warnings per item."
    )]
    async fn saas_ingress_set(
        &self,
        Parameters(p): Parameters<SaasIngressSetParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let items = match parse_json(&p.ingresses) {
            Ok(Value::Array(a)) if !a.is_empty() => a,
            Ok(v @ Value::Object(_)) => vec![v],
            _ => return error_result("ingresses must be a non-empty JSON array of objects"),
        };
        match c
            .post(
                &format!("{CLIENT_APPS}/ingresses"),
                Some(&json!({"ingresses": items})),
            )
            .await
        {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Remove ingresses (from some runtimes, or entirely) with the API key: DELETE /apis/v1/rest/configurations/clientApplications/ingresses {ingresses:[...]}."
    )]
    async fn saas_ingress_delete(
        &self,
        Parameters(p): Parameters<SaasIngressDeleteParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let items = match parse_json(&p.ingresses) {
            Ok(Value::Array(a)) if !a.is_empty() => a,
            Ok(v @ Value::Object(_)) => vec![v],
            _ => return error_result("ingresses must be a non-empty JSON array of objects"),
        };
        let body = json!({"ingresses": items});
        match c
            .call(
                reqwest::Method::DELETE,
                &format!("{CLIENT_APPS}/ingresses"),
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
        description = "List the deploy-anywhere services (flow services, package services, package APIs) an ingress can expose, across projects, with the API key: GET /apis/v1/rest/dada/services?projects=&asset_types=. Returns the asset URNs saas_ingress_set needs."
    )]
    async fn saas_dada_service_list(
        &self,
        Parameters(p): Parameters<SaasDadaServiceListParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let mut q: Vec<(String, String)> = Vec::new();
        if let Some(pr) = &p.projects {
            q.push(("projects".into(), pr.clone()));
        }
        if let Some(t) = &p.asset_types {
            q.push(("asset_types".into(), t.clone()));
        }
        match c.get("/apis/v1/rest/dada/services", &q).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Synchronize a deploy-anywhere SaaS project to every runtime mapped to it, with the API key (POST /apis/v2/rest/projects/{p}/sync, no body): pushes the project package, its assets, connections and ingress configuration. Required after connection or ingress changes and after a deployment. Tenants whose runtime service does not serve this route yet answer 404 (ORIGIN_4003): see SAAS_API_GAP.md."
    )]
    async fn saas_project_sync(
        &self,
        Parameters(p): Parameters<SaasProjectParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let path = format!("/apis/v2/rest/projects/{}/sync", seg(&p.project));
        match c.post(&path, None).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    // ── Certificates ───────────────────────────────────────────────────

    #[tool(
        description = "List the certificates configured in a SaaS project (keystores, truststores, client certificates used by connections and mTLS), get one with name + certificate_type, or list the certificate providers with providers=true."
    )]
    async fn saas_certificate_list(
        &self,
        Parameters(p): Parameters<SaasCertificateListParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let (suffix, q) = if p.providers.unwrap_or(false) {
            (
                "/configurations/certificates/providers".to_string(),
                Vec::new(),
            )
        } else if let Some(n) = &p.name {
            let Some(t) = &p.certificate_type else {
                return error_result("certificate_type is required with name");
            };
            (
                format!("/configurations/certificates/{}", seg(n)),
                vec![("certificateType".to_string(), t.clone())],
            )
        } else {
            ("/configurations/certificates".to_string(), Vec::new())
        };
        match get_project_json(c, &p.project, &suffix, &q).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Delete a certificate of a SaaS project (name + certificate_type from saas_certificate_list)."
    )]
    async fn saas_certificate_delete(
        &self,
        Parameters(p): Parameters<SaasCertificateDeleteParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let q = vec![("certificateType".to_string(), p.certificate_type.clone())];
        let path = project_path(
            &p.project,
            &format!("/configurations/certificates/{}", seg(&p.name)),
        );
        match c.delete(&path, &q).await {
            Ok(v) => json_result(&output_of(v)),
            Err(e) => error_result(&e),
        }
    }
}

/// Save an "indirect" download answer (`{output:{message:<pre-signed link>}}`)
/// to `dest` and report the size.
async fn save_indirect(c: &SaasClient, answer: Value, dest: &str) -> Result<Value, String> {
    if answer.get("status").and_then(Value::as_u64) == Some(204) {
        return Ok(json!({"saved_to": Value::Null, "bytes": 0, "empty": true,
            "note": "no execution matched the period and filters (HTTP 204): nothing was written"}));
    }
    let v = output_of(answer);
    let link = v
        .get("message")
        .and_then(Value::as_str)
        .filter(|m| m.starts_with("https://"))
        .ok_or_else(|| format!("the tenant answered without a download link: {v}"))?;
    let bytes = c.download_link(link, dest).await?;
    Ok(json!({"saved_to": dest, "bytes": bytes}))
}

#[tool_router(router = saas_exec_tool_router, vis = "pub(crate)")]
impl WmServer {
    // ── Workflow executions (v2 APIs) ──────────────────────────────────

    #[tool(
        description = "Original input payload of a workflow execution (the event / webhook request that started it): data, query, headers. execution_id = run_id / bill_uid."
    )]
    async fn saas_workflow_execution_payload(
        &self,
        Parameters(p): Parameters<SaasExecutionParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let path = format!("/apis/v2/rest/workflows/{}/payload", seg(&p.execution_id));
        match c.get(&path, &[]).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Detailed step-by-step logs of a workflow execution (each action with status, timing, checkpoint, payload). execution_id = run_id / bill_uid."
    )]
    async fn saas_workflow_execution_logs(
        &self,
        Parameters(p): Parameters<SaasExecutionLogsParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let path = format!(
            "/apis/v2/rest/workflow/execution/{}/logs",
            seg(&p.execution_id)
        );
        let q = vec![
            ("qualifier".to_string(), "workflow".to_string()),
            (
                "direction".to_string(),
                p.direction.clone().unwrap_or_else(|| "asc".into()),
            ),
            (
                "field".to_string(),
                p.field.clone().unwrap_or_else(|| "created_at".into()),
            ),
        ];
        match c.get(&path, &q).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Restart a failed / stopped / timed-out workflow execution, with its original payload or a new one ({\"data\":{...},\"query\":{...},\"headers\":{...}}). Only possible when Restart was enabled in the workflow's execution settings when it first ran. Asynchronous: the answer carries the new bill_uid."
    )]
    async fn saas_workflow_restart(
        &self,
        Parameters(p): Parameters<SaasWorkflowRestartParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let body = match p.payload.as_deref().filter(|s| !s.trim().is_empty()) {
            None => None,
            Some(s) => match json_object("payload", s) {
                Ok(mut v) => {
                    if v.get("type").is_none() {
                        v["type"] = json!("manual-request");
                    }
                    Some(json!({"payload": v}))
                }
                Err(e) => return error_result(&e),
            },
        };
        let path = format!(
            "/apis/v2/rest/execute/workflow/{}/restart",
            seg(&p.execution_id)
        );
        match c.post(&path, body.as_ref()).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Configure the automatic retry of failed actions of a workflow: enable, retry_interval (1-60 minutes, default 3) and max_attempts (default 1; interval x attempts must stay under 180 minutes)."
    )]
    async fn saas_workflow_retry_settings(
        &self,
        Parameters(p): Parameters<SaasWorkflowRetryParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let interval = p.retry_interval.unwrap_or(3);
        let attempts = p.max_attempts.unwrap_or(1);
        if !(1..=60).contains(&interval) {
            return error_result("retry_interval must be between 1 and 60 minutes");
        }
        if interval * attempts >= 180 {
            return error_result("retry_interval x max_attempts must be below 180 minutes");
        }
        let body = json!({"retry_failed_action_execution": {
            "enable": p.enable, "retry_interval": interval, "max_attempts": attempts
        }});
        let path = format!(
            "/apis/v2/rest/projects/{}/workflows/{}/settings",
            seg(&p.project),
            seg(&p.workflow)
        );
        match c.put(&path, &body).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Download the workflow execution logs of a period (the Monitor export, CSV or JSON; the tenant builds the file and its pre-signed link is fetched without the API key). Filters as in saas_monitor_summary (projects = project uids). An empty period answers HTTP 204 and writes nothing."
    )]
    async fn saas_monitor_logs_download(
        &self,
        Parameters(p): Parameters<SaasLogsDownloadParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let r = async {
            let mut body = json!({
                "start_date": p.start_date,
                "end_date": p.end_date,
                "format": p.format.clone().unwrap_or_else(|| "csv".into()),
                "download": "indirect",
            });
            if let Some(a) = opt_array("projects", &p.projects)? {
                body["projects"] = Value::Array(a);
            }
            if let Some(a) = opt_array("workflows", &p.workflows)? {
                body["workflows"] = Value::Array(a);
            }
            if let Some(a) = opt_array("execution_status", &p.execution_status)? {
                body["execution_status"] = Value::Array(a);
            }
            if let Some(ctx) = &p.context_id {
                body["context_id"] = json!(ctx);
            }
            if let Some(tz) = &p.timezone {
                body["timezone"] = json!(tz);
            }
            let answer = c
                .post(
                    "/apis/v1/rest/monitor/workflow-execution/logs/download",
                    Some(&body),
                )
                .await?;
            save_indirect(c, answer, &p.save_to).await
        }
        .await;
        match r {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Download the audit logs of the tenant for a period (who changed what: projects, assets, accounts, runtimes...) as CSV or JSON (the file the tenant serves under a .zip name is the plain CSV/JSON); optional search text."
    )]
    async fn saas_audit_logs_download(
        &self,
        Parameters(p): Parameters<SaasAuditLogsParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let r = async {
            let mut body = json!({
                "startDate": p.start_date,
                "endDate": p.end_date,
                "format": p.format.clone().unwrap_or_else(|| "csv".into()),
                "download": "indirect",
            });
            if let Some(tz) = &p.timezone {
                body["timezone"] = json!(tz);
            }
            if let Some(q) = &p.query {
                body["query"] = json!(q);
            }
            let answer = c
                .post("/apis/v1/rest/monitor/audit-logs/download", Some(&body))
                .await?;
            save_indirect(c, answer, &p.save_to).await
        }
        .await;
        match r {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    // ── Flow service executions ────────────────────────────────────────

    #[tool(
        description = "Restart a failed flow service execution of a SaaS project (execution id from the Monitor > Flow service executions page or the log export). Asynchronous: the flow is submitted again."
    )]
    async fn saas_flow_restart(
        &self,
        Parameters(p): Parameters<SaasFlowRestartParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let path = format!(
            "/apis/v2/rest/projects/{}/flowservices/{}/{}/restart",
            seg(&p.project),
            seg(&p.flow),
            seg(&p.execution_id)
        );
        match c.post(&path, None).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Download the flow service execution logs of a period as CSV or JSON (filters: flow names, project uids, statuses such as \"Completed Successfully\" / \"Failed\", context id, time zone): one line per execution with status, duration, channel, documents processed. Writes save_to; an empty period writes nothing (HTTP 204)."
    )]
    async fn saas_flow_logs_download(
        &self,
        Parameters(p): Parameters<SaasFlowLogsDownloadParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_saas(&p.tenant)?;
        let r = async {
            // The documentation shows a JSON body on a GET; the tenant
            // answers 400 to it and reads query parameters instead
            // (verified 2026-10-16).
            let mut query: Vec<(String, String)> = vec![
                ("startDate".into(), p.start_date.clone()),
                ("endDate".into(), p.end_date.clone()),
                (
                    "fileName".into(),
                    p.file_name
                        .clone()
                        .unwrap_or_else(|| "FlowServiceLogs".into()),
                ),
                (
                    "format".into(),
                    p.format.clone().unwrap_or_else(|| "csv".into()),
                ),
            ];
            let mut push_all = |key: &str, values: Option<Vec<Value>>| {
                for v in values.into_iter().flatten() {
                    let s = match v {
                        Value::String(s) => s,
                        other => other.to_string(),
                    };
                    query.push((key.to_string(), s));
                }
            };
            push_all("integrationNames", opt_array("flows", &p.flows)?);
            push_all("projectName", opt_array("projects", &p.projects)?);
            push_all("status", opt_array("status", &p.status)?);
            if let Some(ctx) = &p.context_id {
                query.push(("customContextID".into(), ctx.clone()));
                query.push((
                    "exactMatchContextID".into(),
                    p.exact_match.unwrap_or(false).to_string(),
                ));
            }
            if let Some(tz) = &p.timezone {
                query.push(("timeZone".into(), tz.clone()));
            }
            let r = c
                .send_with(
                    reqwest::Method::GET,
                    "/integration/rest/api/v1/projects/flowservice/execution/logs/download",
                    &query,
                    Body::None,
                    &[("Accept", "application/octet-stream")],
                )
                .await?;
            if !r.status.is_success() {
                return Err(crate::saas::describe_saas_error(r.status, r.text().trim()));
            }
            let empty = r.status.as_u16() == 204 || r.body.is_empty();
            if !empty {
                crate::saas::write_file(&p.save_to, &r.body)?;
            }
            Ok::<Value, String>(json!({
                "saved_to": if empty { Value::Null } else { json!(p.save_to) },
                "bytes": r.body.len(),
                "empty": empty,
            }))
        }
        .await;
        match r {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alert_rule_types_are_normalized() {
        assert_eq!(alert_rule_type("workflow").unwrap(), "WorkflowAlertRule");
        assert_eq!(alert_rule_type("Flow service").unwrap(), "FlowAlertRule");
        assert_eq!(alert_rule_type("FlowAlertRule").unwrap(), "FlowAlertRule");
        assert!(alert_rule_type("api").is_err());
    }

    #[test]
    fn optional_arrays_accept_arrays_and_single_strings() {
        assert_eq!(opt_array("x", &None).unwrap(), None);
        assert_eq!(
            opt_array("x", &Some("[\"a\",\"b\"]".into())).unwrap(),
            Some(vec![json!("a"), json!("b")])
        );
        assert_eq!(
            opt_array("x", &Some("\"a\"".into())).unwrap(),
            Some(vec![json!("a")])
        );
        assert!(opt_array("x", &Some("{}".into())).is_err());
    }

    #[test]
    fn no_data_found_is_an_empty_list() {
        let v = empty_on_no_data(Err("HTTP 404 Not Found: No data found.".into())).unwrap();
        assert_eq!(v["count"], 0);
        assert!(empty_on_no_data(Err("HTTP 401".into())).is_err());
    }

    #[test]
    fn store_types_are_normalized() {
        assert_eq!(store_type("keystore").unwrap(), "identify");
        assert_eq!(store_type("Trust").unwrap(), "trust");
        assert!(store_type("x").is_err());
    }
}

impl WmServer {
    /// FSL from an inline argument or a local file.
    fn fsl_text(&self, fsl: &Option<String>, file: &Option<String>) -> Result<String, String> {
        match (fsl, file) {
            (Some(_), Some(_)) => Err("give fsl OR fsl_file, not both".into()),
            (Some(t), None) if !t.trim().is_empty() => Ok(t.clone()),
            (None, Some(f)) => self.read_local_text(f),
            _ => Err("fsl (the FSL text) or fsl_file is required".into()),
        }
    }
}

/// `fsl/validate`, errors parsed into {line, column, message}.
async fn fsl_validate(c: &SaasClient, fsl: &str) -> Result<Value, String> {
    let v = c
        .post(
            "/integration/rest/external/v1/ut-flow/edge/flow/fsl/validate",
            Some(&json!({"fslText": fsl})),
        )
        .await?;
    let errors: Vec<Value> = v
        .get("validationErrors")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(parse_fsl_error)
        .collect();
    Ok(json!({
        "status": v.get("status").cloned().unwrap_or(Value::Null),
        "message": v.get("message").cloned().unwrap_or(Value::Null),
        "errors": errors,
    }))
}

/// "Line 12:2 - extraneous input ';'" -> {line, column, message}.
fn parse_fsl_error(e: &str) -> Value {
    let parsed = e.strip_prefix("Line ").and_then(|r| {
        let (pos, msg) = r.split_once(" - ")?;
        let (l, col) = pos.split_once(':')?;
        Some(json!({"line": l.trim().parse::<u64>().ok()?, "column": col.trim().parse::<u64>().ok()?, "message": msg.trim()}))
    });
    parsed.unwrap_or_else(|| json!({"message": e}))
}

/// FSL read-back of a deploy-anywhere flow: by project name (tenants since
/// 2026-11), then by uid (2026-10 tenants).
pub(crate) async fn fsl_readback(
    c: &SaasClient,
    name: &str,
    uid: &str,
    flow: &str,
) -> Result<Value, String> {
    let at = |proj: &str| {
        format!(
            "/integration/rest/external/v1/ut-flow/edge/flow/fsl/{}/{}",
            seg(proj),
            seg(flow)
        )
    };
    let first = c.get(&at(name), &[]).await;
    if let Ok(v) = &first
        && let Some(t) = v.get("fslText")
    {
        return Ok(t.clone());
    }
    match c.get(&at(uid), &[]).await {
        Ok(v) if v.get("fslText").is_some() => Ok(v["fslText"].clone()),
        Ok(v) => Err(format!("no fslText in the answer: {v}")),
        Err(e) => Err(first.err().unwrap_or(e)),
    }
}

#[cfg(test)]
mod fsl_tests {
    use super::parse_fsl_error;

    #[test]
    fn fsl_errors_are_parsed() {
        let e = parse_fsl_error("Line 12:2 - extraneous input ';' expecting {'input', 'output'}");
        assert_eq!(e["line"], 12);
        assert_eq!(e["column"], 2);
        assert_eq!(
            e["message"],
            "extraneous input ';' expecting {'input', 'output'}"
        );
        assert_eq!(parse_fsl_error("odd")["message"], "odd");
    }
}
