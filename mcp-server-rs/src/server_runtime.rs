//! Runtime-operations tools: per-service audit settings (what the IBM E2E
//! Monitoring agent keys on), the streaming trigger lifecycle (create /
//! update / delete / test events) and the configuration-variables reference
//! used to externalise an MSR's configuration.
//!
//! A separate `#[tool_router]` block on [`WmServer`], merged in
//! `WmServer::all_tools_router`. Grew out of the gaps hit while building the
//! a customer PoC on MSR 12.1 (direct `/invoke` calls and node.ndf edits that
//! had no tool).

use crate::client::ISClient;
use crate::client::config_vars::{mask_properties, mask_variables};
use crate::client::node_props::{AuditTarget, describe_audit};
use crate::client::streaming::{
    alias_full_name, alias_short_name, event_spec_reference, generated_target_service,
    trigger_update_payload,
};
use crate::params::*;
use crate::server::{WmServer, error_result, json_result, parse_json};
use rmcp::{handler::server::wrapper::Parameters, model::*, tool, tool_router};
use serde_json::{Map, Value, json};

/// Upper bound on the services one audit call walks (each costs ~6 requests).
const MAX_AUDIT_SERVICES: usize = 500;

/// The services an audit tool works on: the explicit list, or every service
/// under `package` (`folder`), minus the `exclude` substrings.
async fn resolve_services(
    c: &ISClient,
    services: &Option<Vec<String>>,
    package: &Option<String>,
    folder: &Option<String>,
    exclude: &Option<Vec<String>>,
    flow_only: bool,
) -> Result<Vec<String>, String> {
    let mut names: Vec<String> = match (services, package) {
        (Some(list), _) if !list.is_empty() => list.iter().map(|s| s.trim().to_string()).collect(),
        (_, Some(pkg)) if !pkg.trim().is_empty() => c
            .services_under(pkg.trim(), folder.as_deref().unwrap_or("").trim())
            .await?
            .into_iter()
            .filter(|(_, t)| !flow_only || t == "flow")
            .map(|(n, _)| n)
            .collect(),
        _ => {
            return Err(
                "give `services` (a list of \"folder:name\") or `package` (+ optional `folder`)"
                    .into(),
            );
        }
    };
    let exclude: Vec<&str> = exclude
        .iter()
        .flatten()
        .map(|s| s.as_str())
        .filter(|s| !s.is_empty())
        .collect();
    names.retain(|n| !n.is_empty() && !exclude.iter().any(|x| n.contains(x)));
    names.sort();
    names.dedup();
    if names.len() > MAX_AUDIT_SERVICES {
        return Err(format!(
            "{} services selected; at most {MAX_AUDIT_SERVICES} per call -- narrow `folder` or split the list",
            names.len()
        ));
    }
    Ok(names)
}

/// The "Service Logger" level decides whether per-service settings apply.
async fn service_logger_summary(c: &ISClient) -> Value {
    match c.audit_logger_get("Service Logger").await {
        Ok(v) => {
            let level = v.get("level").and_then(Value::as_str).unwrap_or("unknown");
            let enabled = v.get("isEnabled").cloned().unwrap_or(Value::Null);
            let note = match level {
                "perSvc" => "per-service settings apply (the default)",
                "brief" | "verbose" => {
                    "this level audits EVERY service whatever its own settings (set it back to perSvc with audit_logger_update to use per-service settings)"
                }
                _ => "unknown level",
            };
            json!({"level": level, "enabled": enabled, "note": note})
        }
        Err(e) => json!({"error": e}),
    }
}

#[tool_router(router = runtime_tool_router, vis = "pub(crate)")]
impl WmServer {
    // ── Service audit settings ─────────────────────────────────────────

    #[tool(
        description = "Read the audit configuration of services (what Designer shows under Properties > Audit), from their stored node.ndf.\n\nPer service: enable (never / always / top_level), log_on (error / error_success / error_success_start), include_pipeline, the raw auditoption + auditsettings, and e2e_traced -- true when the IBM E2E Monitoring agent (MSR 12.1) will emit a span for it: auditoption 1 (Always) with start, success and error logging. auditoption 2 means top-level only: a service called from another flow is not audited and gets no span. Also returns the Service Logger level: brief/verbose audit every service regardless of these settings, perSvc applies them.\n\nSelect services with `services`, or `package` (+ `folder`, recursive) and `exclude`."
    )]
    async fn service_audit_get(
        &self,
        Parameters(p): Parameters<ServiceAuditGetParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_client(&p.instance)?;
        let names = match resolve_services(c, &p.services, &p.package, &p.folder, &p.exclude, false)
            .await
        {
            Ok(n) => n,
            Err(e) => return error_result(&e),
        };
        let mut services = Vec::with_capacity(names.len());
        for n in &names {
            services.push(c.service_audit_read(n).await);
        }
        let traced = services
            .iter()
            .filter(|s| s.get("e2e_traced") == Some(&Value::Bool(true)))
            .count();
        json_result(&json!({
            "service_logger": service_logger_summary(c).await,
            "count": services.len(),
            "e2e_traced": traced,
            "services": services,
        }))
    }

    #[tool(
        description = "Set the audit configuration of flow services (Designer: Properties > Audit) -- e.g. to make the IBM E2E Monitoring agent trace them, which the defaults do: enable=always, log_on=error_success_start, include_pipeline=never.\n\nauditoption values: always = 1, top_level = 2 (only when invoked at the top of the call stack: nested services are NOT audited), never = 0. Only putNode writes these settings and, for a flow, putNode replaces the whole node (a partial node would erase the flow), so each service is rebuilt from its complete stored properties (exportNode node.ndf) + its flow tree (getNode), written with put_node (step-count verification), then read back: the audit values must be stored and no other property may have moved (`drift`). Services already configured are left untouched (unchanged); non-flow services are skipped. dry_run=true reports without writing.\n\nput_node keeps these settings when a flow is redeployed (preserve_properties), so this is needed once per service, not after every deploy. Select with `services`, or `package` (+ `folder`, recursive) and `exclude`."
    )]
    async fn service_audit_set(
        &self,
        Parameters(p): Parameters<ServiceAuditSetParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_client(&p.instance)?;
        let target = match AuditTarget::from_params(
            p.enable.as_deref(),
            p.log_on.as_deref(),
            p.include_pipeline.as_deref(),
        ) {
            Ok(t) => t,
            Err(e) => return error_result(&e),
        };
        let names =
            match resolve_services(c, &p.services, &p.package, &p.folder, &p.exclude, true).await {
                Ok(n) => n,
                Err(e) => return error_result(&e),
            };
        let dry_run = p.dry_run.unwrap_or(false);
        let mut reports = Vec::with_capacity(names.len());
        let mut summary: Map<String, Value> = Map::new();
        for n in &names {
            let r = c.service_audit_apply(n, &target, dry_run).await;
            let status = r
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("failed")
                .to_string();
            let count = summary.get(&status).and_then(Value::as_u64).unwrap_or(0) + 1;
            summary.insert(status, json!(count));
            reports.push(r);
        }
        let failed = summary.get("failed").and_then(Value::as_u64).unwrap_or(0);
        let body = json!({
            "target": describe_audit(&json!({
                "auditoption": target.option,
                "auditsettings": target.settings_json(),
            })),
            "dry_run": dry_run,
            "summary": summary,
            "service_logger": service_logger_summary(c).await,
            "services": reports,
        });
        if failed > 0 {
            return error_result(&serde_json::to_string_pretty(&body).unwrap_or_default());
        }
        json_result(&body)
    }

    // ── Streaming trigger lifecycle ────────────────────────────────────

    #[tool(
        description = "Create a streaming (Kafka) trigger without Designer (wm.server.streaming:createTrigger), and optionally wire and enable it.\n\nIS GENERATES the service the trigger invokes: \"<folder>.<triggerName>_:<label>_target\", whose input is the document <label> { header { timestamp, eventId }, key, value } (SINGLE_EVENT window). The answer names it (generated_service). With handler_service, that generated service is written to INVOKE the handler with the same pipeline (the handler receives <label>); otherwise put your logic in the generated service with put_node.\n\nChecked before anything is written: the event specification exists (streaming_event_source_create) and belongs to the given alias (streaming_connection_create). Checked after: the trigger is registered and IS generated its target service; with enable (default true) the trigger must reach ENABLED, otherwise the answer is an error that says the trigger EXISTS but is disabled. Test it with streaming_send_events, then streaming_trigger_list (consumerTotalEvents)."
    )]
    async fn streaming_trigger_create(
        &self,
        Parameters(p): Parameters<StreamingTriggerCreateParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_client(&p.instance)?;
        let name = p.trigger_name.trim().to_string();
        if !name.contains(':') {
            return error_result(
                "trigger_name must be \"folder.sub:triggerName\" (IS refuses a name without ':')",
            );
        }
        let label = p
            .label
            .as_deref()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .unwrap_or("event")
            .to_string();
        // The source must resolve, or IS registers a trigger without target
        // service that can never be enabled.
        let spec = match c.streaming_event_spec_get(&p.event_spec).await {
            Ok(s) => s,
            Err(e) => return error_result(&e),
        };
        let reference = event_spec_reference(&p.event_spec);
        let spec_alias = spec
            .get("connectionAliasName")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if alias_full_name(&p.alias_name) != spec_alias {
            return error_result(&format!(
                "event specification {reference} belongs to alias {spec_alias}, not {}",
                alias_full_name(&p.alias_name)
            ));
        }
        if c.streaming_trigger_get(&name).await.is_ok() {
            return error_result(&format!(
                "streaming trigger {name} already exists (streaming_trigger_update / streaming_trigger_delete)"
            ));
        }
        let expected_target = generated_target_service(&name, &label);
        let mut trigger = Map::new();
        trigger.insert("aliasName".into(), json!(alias_short_name(&p.alias_name)));
        trigger.insert("enabled".into(), json!("false"));
        let opt_num = |v: Option<u32>| v.map(|n| json!(n.to_string()));
        for (k, v) in [
            ("minConsumers", opt_num(p.min_consumers)),
            ("maxConsumers", opt_num(p.max_consumers)),
            ("pollingRequestSize", opt_num(p.polling_request_size)),
            ("pollingInterval", opt_num(p.polling_interval_secs)),
            ("commitMode", p.commit_mode.as_deref().map(|s| json!(s))),
            (
                "failureAction",
                p.failure_action.as_deref().map(|s| json!(s)),
            ),
            (
                "transientFailureAction",
                p.transient_failure_action.as_deref().map(|s| json!(s)),
            ),
            ("executeUser", p.execute_user.as_deref().map(|s| json!(s))),
        ] {
            if let Some(v) = v {
                trigger.insert(k.into(), v);
            }
        }
        if p.polling_interval_secs.is_some() {
            trigger.insert("pollingIntervalUnit".into(), json!("SECONDS"));
        }
        trigger.insert(
            "source".into(),
            json!([{"label": label, "referenceId": reference}]),
        );
        // `process` is mandatory ([ISS.0179.9200]) but carries no target:
        // NSStreamingTrigger.setFromData reads `target` at the TRIGGER level
        // only. A target nested in process is dropped without a word (the
        // trigger is created disabled, and validate() skips disabled
        // triggers), no service is generated, and enabling later fails with
        // [ISS.0179.9201]. IS renames the INVOKE_SERVICE target to the
        // service it generates (createAssets), whatever name is sent.
        trigger.insert("process".into(), json!([{"processId": "p1"}]));
        trigger.insert(
            "target".into(),
            json!({
                "type": "INVOKE_SERVICE",
                "parameters": {"nameValue": [{"name": "serviceName", "value": expected_target}]}
            }),
        );
        let payload = json!({
            "triggerName": name,
            "packageName": p.package.trim(),
            "trigger": Value::Object(trigger),
        });
        if let Err(e) = c.streaming_trigger_create_raw(&payload).await {
            return error_result(&format!("createTrigger failed: {e}"));
        }

        let entry = match c.streaming_trigger_get(&name).await {
            Ok(t) => t,
            Err(e) => {
                return error_result(&format!(
                    "createTrigger answered OK but the trigger is not registered: {e}"
                ));
            }
        };
        let Some(generated) = entry
            .pointer("/trigger/target/parameters/serviceName")
            .and_then(Value::as_str)
            .map(str::to_string)
        else {
            return error_result(&format!(
                "trigger {name} was created WITHOUT a target service (IS generates it only when the source resolves): \
                 check the event specification {reference}, then streaming_trigger_delete and create it again"
            ));
        };
        let generated_exists = c.node_exists(&generated).await.unwrap_or(false);

        let mut problems: Vec<String> = Vec::new();
        let mut handler_report = Value::Null;
        if let Some(handler) = p
            .handler_service
            .as_deref()
            .map(str::trim)
            .filter(|h| !h.is_empty())
        {
            if !generated_exists {
                problems.push(format!(
                    "the generated service {generated} does not exist, so the handler was not wired"
                ));
            } else {
                let node = json!({
                    "node_nsName": generated,
                    "node_pkg": p.package.trim(),
                    "node_type": "service",
                    "svc_type": "flow",
                    "svc_subtype": "default",
                    "svc_sigtype": "java 3.5",
                    "node_comment": format!("Streaming trigger {name} target: delegates to {handler}"),
                    "flow": {
                        "type": "ROOT", "version": "3.0", "cleanup": "true",
                        "nodes": [{
                            "type": "INVOKE", "service": handler,
                            "validate-in": "$none", "validate-out": "$none",
                            "nodes": [
                                {"type": "MAP", "mode": "INPUT", "nodes": []},
                                {"type": "MAP", "mode": "OUTPUT", "nodes": []}
                            ]
                        }]
                    }
                });
                match c.put_node(&node, true, true).await {
                    Ok(v) => {
                        handler_report =
                            json!({"service": handler, "wired_in": generated, "put_node": v})
                    }
                    Err(e) => problems.push(format!(
                        "writing the generated service {generated} failed: {e}"
                    )),
                }
            }
        }

        let want_enabled = p.enable.unwrap_or(true);
        if want_enabled {
            if let Err(e) = c.streaming_trigger_enable(&name).await {
                problems.push(format!("enableTriggers failed: {e}"));
            } else if let Err(e) = c.streaming_trigger_wait(&name, 10).await {
                problems.push(format!("not running 10 s after enableTriggers: {e}"));
            }
        }
        let state = c.streaming_trigger_state(&name).await.unwrap_or_default();
        // createTrigger's createAssets leaves the generated folder and service
        // locked for the caller (lockingMode=full): give back what this call
        // created, so Designer users can open them.
        let generated_folder = generated
            .split_once(':')
            .map_or(generated.as_str(), |(f, _)| f)
            .to_string();
        let mut locks_released = Vec::new();
        let mut lock_warnings = Vec::new();
        for n in [generated.as_str(), generated_folder.as_str(), name.as_str()] {
            let r = c.release_lock_taken(n, None).await;
            if r.get("lock").and_then(Value::as_str) == Some("released") {
                locks_released.push(n.to_string());
            }
            if let Some(w) = r.get("lock_warning").and_then(Value::as_str) {
                lock_warnings.push(w.to_string());
            }
        }
        let mut body = json!({
            "status": "created",
            "trigger": name,
            "package": p.package.trim(),
            "event_spec": reference,
            "topic": spec.get("destinationName"),
            "label": label,
            "generated_service": generated,
            "generated_service_input": format!("{label} {{ header {{ timestamp, eventId }}, key, value }}"),
            "state": state,
        });
        if !handler_report.is_null() {
            body["handler"] = handler_report;
        }
        if !locks_released.is_empty() {
            body["locks_released"] = json!(locks_released);
        }
        if !lock_warnings.is_empty() {
            body["lock_warnings"] = json!(lock_warnings);
        }
        if want_enabled && state != "ENABLED" {
            problems.push(format!(
                "the trigger EXISTS but is {} (wanted ENABLED): check the alias with streaming_connection_list / streaming_connection_test, then streaming_trigger_enable",
                if state.is_empty() { "in an unknown state" } else { &state }
            ));
        }
        if !problems.is_empty() {
            body["problems"] = json!(problems);
            return error_result(&serde_json::to_string_pretty(&body).unwrap_or_default());
        }
        json_result(&body)
    }

    #[tool(
        description = "Update a streaming trigger (wm.server.streaming:updateTrigger): max consumers, execute user, resource monitoring service, enabled state. Never call updateTrigger by hand with the reported record: its runtime keys (configurationParameters, clientIdValue ...) and the spec copy in `source` make it fail with HTTP 500, which stops the trigger. updateTrigger rebuilds the trigger from what it receives (absent fields take defaults, a missing uniqueId gets regenerated) and stores it as the node.ndf, so the COMPLETE current definition is read from getTriggerReport and sent back with the changes, then read back to confirm."
    )]
    async fn streaming_trigger_update(
        &self,
        Parameters(p): Parameters<StreamingTriggerUpdateParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_client(&p.instance)?;
        let name = p.trigger_name.trim().to_string();
        let current = match c.streaming_trigger_get(&name).await {
            Ok(t) => t,
            Err(e) => return error_result(&e),
        };
        let package = p
            .package
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| {
                current
                    .get("node_pkg")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_default();
        let unique_before = current.pointer("/trigger/uniqueId").cloned();
        let mut changes = Map::new();
        if let Some(n) = p.max_consumers {
            changes.insert("maxConsumers".into(), json!(n.to_string()));
        }
        if let Some(r) = p.resource_monitor_service.as_deref() {
            changes.insert("resourceMonitorSvc".into(), json!(r.trim()));
        }
        if let Some(u) = p.execute_user.as_deref() {
            changes.insert("executeUser".into(), json!(u));
        }
        let changed: Vec<String> = changes.keys().cloned().collect();
        if !changes.is_empty() {
            let payload = trigger_update_payload(&current, &package, &changes);
            if let Err(e) = c.streaming_trigger_update_raw(&payload).await {
                return error_result(&format!("updateTrigger failed: {e}"));
            }
        }
        match p.enabled {
            Some(true) => {
                if let Err(e) = c.streaming_trigger_enable(&name).await {
                    return error_result(&format!("enableTriggers failed: {e}"));
                }
            }
            Some(false) => {
                if let Err(e) = c.streaming_trigger_disable(&name).await {
                    return error_result(&format!("disableTriggers failed: {e}"));
                }
            }
            None => {}
        }
        let after = match c.streaming_trigger_get(&name).await {
            Ok(t) => t,
            Err(e) => {
                return error_result(&format!(
                    "updated, but the trigger cannot be read back: {e}"
                ));
            }
        };
        let t = after.get("trigger").cloned().unwrap_or(Value::Null);
        let mut mismatches = Vec::new();
        for (k, v) in &changes {
            let unset = |x: Option<&Value>| x.is_none_or(|x| x.is_null() || x == "");
            if t.get(k) != Some(v) && !(unset(t.get(k)) && unset(Some(v))) {
                mismatches.push(format!(
                    "{k} is {}, expected {v}",
                    t.get(k).unwrap_or(&Value::Null)
                ));
            }
        }
        // A trigger made by createTrigger has no uniqueId (NSTrigger.init runs
        // before setNSName); setFromData then derives it from the trigger
        // name (Base64 digest), so only a change of an existing id matters.
        if let Some(before) = unique_before
            .as_ref()
            .and_then(Value::as_str)
            .filter(|u| !u.is_empty())
            && t.get("uniqueId").and_then(Value::as_str) != Some(before)
        {
            mismatches.push(format!(
                "uniqueId changed from {before} to {} (consumer identity)",
                t.get("uniqueId").unwrap_or(&Value::Null)
            ));
        }
        let state = t
            .pointer("/triggerRuntimeData/state")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        match p.enabled {
            Some(true) if state != "ENABLED" => {
                mismatches.push(format!("state is {state}, expected ENABLED"))
            }
            Some(false) if state != "DISABLED" => {
                mismatches.push(format!("state is {state}, expected DISABLED"))
            }
            _ => {}
        }
        let body = json!({
            "trigger": name,
            "changed": changed,
            "maxConsumers": t.get("maxConsumers"),
            "executeUser": t.get("executeUser"),
            "resourceMonitorSvc": t.get("resourceMonitorSvc"),
            "state": state,
            "status": t.pointer("/triggerRuntimeData/status"),
        });
        if !mismatches.is_empty() {
            return error_result(
                &serde_json::to_string_pretty(
                    &json!({"error": mismatches.join("; "), "trigger": body}),
                )
                .unwrap_or_default(),
            );
        }
        json_result(&body)
    }

    #[tool(
        description = "Delete a streaming trigger (wm.server.streaming:deleteTrigger), then confirm it is gone. Reports whether the services IS generated for it (\"<folder>.<trigger>_:<label>_target\") are still there afterwards, so you can remove them with node_delete if they are no longer needed."
    )]
    async fn streaming_trigger_delete(
        &self,
        Parameters(p): Parameters<StreamingTriggerDeleteParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_client(&p.instance)?;
        let name = p.trigger_name.trim().to_string();
        let mut generated: Vec<String> = Vec::new();
        let known = match c.streaming_trigger_get(&name).await {
            Ok(t) => {
                generated = t
                    .pointer("/trigger/source")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|s| s.get("label").and_then(Value::as_str))
                    .map(|l| generated_target_service(&name, l))
                    .collect();
                if let Some(s) = t
                    .pointer("/trigger/target/parameters/serviceName")
                    .and_then(Value::as_str)
                    && !generated.iter().any(|x| x == s)
                {
                    generated.push(s.to_string());
                }
                true
            }
            Err(_) => false,
        };
        // Try even when the report does not list it: the node may exist
        // without being registered.
        if let Err(e) = c.streaming_trigger_delete(&name).await {
            return error_result(&format!(
                "deleteTrigger failed{}: {e}",
                if known {
                    ""
                } else {
                    " (and getTriggerReport does not know the trigger)"
                }
            ));
        }
        if c.streaming_trigger_get(&name).await.is_ok() {
            return error_result(&format!(
                "deleteTrigger answered OK but {name} is still registered"
            ));
        }
        let mut left = Vec::new();
        for g in &generated {
            if c.node_exists(g).await.unwrap_or(false) {
                left.push(g.clone());
            }
        }
        json_result(&json!({
            "status": "deleted",
            "trigger": name,
            "generated_services_left": left,
        }))
    }

    #[tool(
        description = "Publish test events to the topic of a streaming event specification, through its own connection alias and coders (wm.server.streaming:forward -- the WmRoot sendEvents service is not operational on MSR 12.1) -- no external producer needed to exercise a streaming trigger. events = JSON array of {\"key\": ..., \"value\": ...} (a bare string is taken as the value). Check consumption with streaming_trigger_list (consumerTotalEvents) or the handler's own effects.\n\nLimits observed on MSR 12.1 (WmStreaming): Kafka record HEADERS can be neither set nor read -- an event carries key, value, partition and timestamp only, and extra fields under `header` are dropped without error; `header.timestamp` must be epoch milliseconds (an ISO date throws NumberFormatException). Put correlation ids and metadata in the value."
    )]
    async fn streaming_send_events(
        &self,
        Parameters(p): Parameters<StreamingSendEventsParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_client(&p.instance)?;
        let events = match parse_json(&p.events) {
            Ok(Value::Array(a)) => a,
            Ok(Value::Object(o)) => vec![Value::Object(o)],
            Ok(_) => {
                return error_result("events must be a JSON array of {\"key\", \"value\"} objects");
            }
            Err(e) => return error_result(&e),
        };
        if events.is_empty() {
            return error_result("events is empty");
        }
        let events: Vec<Value> = events
            .into_iter()
            .map(|e| match e {
                Value::Object(_) => e,
                other => json!({"value": other}),
            })
            .collect();
        let spec = match c.streaming_event_spec_get(&p.event_spec).await {
            Ok(s) => s,
            Err(e) => return error_result(&e),
        };
        let spec_alias = spec
            .get("connectionAliasName")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if let Some(a) = p.alias_name.as_deref().filter(|a| !a.trim().is_empty())
            && alias_full_name(a) != spec_alias
        {
            return error_result(&format!(
                "event specification {} belongs to alias {spec_alias}, not {}",
                event_spec_reference(&p.event_spec),
                alias_full_name(a)
            ));
        }
        let count = events.len();
        match c.streaming_send_events(&spec, &Value::Array(events)).await {
            Ok(_) => json_result(&json!({
                "status": "sent",
                "count": count,
                "alias": spec_alias,
                "event_spec": spec.get("referenceId"),
                "topic": spec.get("destinationName"),
            })),
            Err(e) => error_result(&format!("forward failed: {e}")),
        }
    }

    // ── Configuration variables ────────────────────────────────────────

    // ── Java services ──────────────────────────────────────────────────

    #[tool(
        description = "Create or update a JAVA service (code + signature) and compile it -- what Designer does, without Designer.\n\nGive the method body (the statements inside `public static final void <name>(IData pipeline)`), optional imports and the inputs/outputs. Steps: the service is created when missing (serviceAdd java + putNode with svc_subtype=default, without which every compile of the folder fails with an NPE \"subStr\"); the signature is written through put_node (stored properties preserved); the source goes through wm.server.ns:putSource and javac compiles the folder's class; the stored body is read back (`verification`).\n\nIS keeps ONE Java class per folder: imports and shared code are folder-wide (imports are only added; `shared` replaces the folder's shared code -- read it with java_service_get first), and a sibling service that does not compile breaks the compile of all of them. A javac failure (IS answers HTTP 200 with ok=false) is returned as an error with the compiler diagnostics, and the previous source is put back so the running class and the folder stay intact. Locks taken on the service and the folder are given back.\n\nThen test it with service_invoke (\"folder.sub:name\"). Prerequisites: package and folder exist (package_create, folder_create); doc types referenced with type document exist."
    )]
    async fn java_service_create(
        &self,
        Parameters(p): Parameters<JavaServiceCreateParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_client(&p.instance)?;
        let body = match (&p.body, &p.body_file) {
            (Some(_), Some(_)) => return error_result("give body OR body_file, not both"),
            (Some(b), None) => Some(b.clone()),
            (None, Some(f)) => match self.read_local_text(f) {
                Ok(t) => Some(t),
                Err(e) => return error_result(&e),
            },
            (None, None) => None,
        };
        let signature = if p.inputs.is_some() || p.outputs.is_some() {
            let sig_in =
                crate::client::java_services::signature_record(p.inputs.as_deref().unwrap_or(&[]));
            let sig_out =
                crate::client::java_services::signature_record(p.outputs.as_deref().unwrap_or(&[]));
            match (sig_in, sig_out) {
                (Ok(i), Ok(o)) => Some(json!({"sig_in": i, "sig_out": o})),
                (Err(e), _) | (_, Err(e)) => return error_result(&e),
            }
        } else {
            None
        };
        let imports = p.imports.clone().unwrap_or_default();
        let spec = crate::client::java_services::JavaServiceSpec {
            service: &p.service,
            package: p.package.trim(),
            body: body.as_deref(),
            imports: &imports,
            shared: p.shared.as_deref(),
            signature,
            comment: p.comment.as_deref(),
            compile: p.compile.unwrap_or(true),
        };
        match c.java_service_write(spec).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Read a JAVA service: method body, the folder-wide imports and shared code (one Java class per folder), and the signature. Use it before java_service_create to edit code, and before changing `shared`, which every Java service of the folder uses. Warns when the node lacks svc_subtype (the folder then cannot compile)."
    )]
    async fn java_service_get(
        &self,
        Parameters(p): Parameters<JavaServiceGetParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_client(&p.instance)?;
        match c.java_service_get(p.service.trim()).await {
            Ok(v) => json_result(&v),
            Err(e) => error_result(&e),
        }
    }

    #[tool(
        description = "Read the configuration-variables reference of an MSR / containerised IS (wm.server.configurationvariables) -- the exact keys to put in the file named by SAG_IS_CONFIG_PROPERTIES (application.properties), whose values may use $env{VAR}.\n\nkind=template (default): every key the server accepts with its current value (getTemplate), e.g. artConnection.<Pkg>.<folder.path>.<conn>.connectionSettings.password, streamingAlias.<Pkg>.wm_default..eda..alias\\:<alias>.host (dots doubled, colon escaped), globalvariable.<NAME>.value / .isSecure. kind=applied: what the server loaded from that file. kind=variables: the environment variables it references. Secret-looking values are masked (IS masks its own; clear text under password/secret/token/key names is masked here). Use `filter` to keep matching keys only."
    )]
    async fn config_variables_get(
        &self,
        Parameters(p): Parameters<ConfigVariablesGetParam>,
    ) -> Result<CallToolResult, ErrorData> {
        let c = self.get_client(&p.instance)?;
        let kind = p
            .kind
            .as_deref()
            .unwrap_or("template")
            .trim()
            .to_ascii_lowercase();
        let filter = p.filter.as_deref();
        match kind.as_str() {
            "template" | "applied" => {
                let service = if kind == "template" {
                    "wm.server.configurationvariables:getTemplate"
                } else {
                    "wm.server.configurationvariables:getAppliedTemplate"
                };
                match c.config_variables_text(service).await {
                    Ok(text) => {
                        let (props, keys, masked) = mask_properties(&text, filter);
                        let header = format!(
                            "# {kind}: {keys} key(s){}{}\n",
                            filter
                                .map(|f| format!(" matching \"{f}\""))
                                .unwrap_or_default(),
                            if masked > 0 {
                                format!(", {masked} clear-text secret value(s) masked")
                            } else {
                                String::new()
                            }
                        );
                        Ok(CallToolResult::success(vec![Content::text(
                            header + &props,
                        )]))
                    }
                    Err(e) => error_result(&format!("{service} failed: {e}")),
                }
            }
            "variables" => match c
                .invoke_get("wm.server.configurationvariables:getVariablesMap")
                .await
            {
                Ok(map) => {
                    let (vars, masked) = mask_variables(&map, filter);
                    json_result(&json!({"variables": vars, "masked": masked}))
                }
                Err(e) => error_result(&format!("getVariablesMap failed: {e}")),
            },
            other => error_result(&format!(
                "kind must be \"template\", \"applied\" or \"variables\" (got \"{other}\")"
            )),
        }
    }
}
