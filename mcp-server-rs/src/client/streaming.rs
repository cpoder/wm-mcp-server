use serde_json::{Map, Value, json};

impl super::ISClient {
    // ── Streaming (WmStreaming) ────────────────────────────────────────

    pub async fn streaming_connection_list(&self) -> Result<Value, String> {
        self.invoke_get("wm.server.streaming:getConnectionAliasReport")
            .await
    }

    pub async fn streaming_connection_create(&self, settings: &Value) -> Result<Value, String> {
        self.invoke_post("wm.server.streaming:createConnectionAlias", settings)
            .await
            .and_then(checked)
    }

    pub async fn streaming_connection_enable(&self, name: &str) -> Result<Value, String> {
        self.invoke_post(
            "wm.server.streaming:enableConnectionAlias",
            &json!({"name": name}),
        )
        .await
        .and_then(checked)
    }

    pub async fn streaming_connection_disable(&self, name: &str) -> Result<Value, String> {
        self.invoke_post(
            "wm.server.streaming:disableConnectionAlias",
            &json!({"name": name}),
        )
        .await
        .and_then(checked)
    }

    /// deleteConnectionAlias only knows the qualified name
    /// (`wm_default.eda.alias:<alias>`), unlike enable/disable.
    pub async fn streaming_connection_delete(&self, name: &str) -> Result<Value, String> {
        self.invoke_post(
            "wm.server.streaming:deleteConnectionAlias",
            &json!({"name": alias_full_name(name)}),
        )
        .await
        .and_then(checked)
    }

    pub async fn streaming_connection_test(&self, name: &str) -> Result<Value, String> {
        self.invoke_post(
            "wm.server.streaming:testConnectionAlias",
            &json!({"name": name}),
        )
        .await
        .and_then(checked)
    }

    pub async fn streaming_providers(&self) -> Result<Value, String> {
        self.invoke_get("wm.server.streaming:getAvailableProviders")
            .await
    }

    pub async fn streaming_event_source_list(
        &self,
        alias_name: Option<&str>,
    ) -> Result<Value, String> {
        let mut payload = json!({});
        if let Some(name) = alias_name {
            payload
                .as_object_mut()
                .unwrap()
                .insert("aliasName".into(), json!(name));
        }
        self.invoke_post("wm.server.streaming:getEventSourceReport", &payload)
            .await
    }

    /// createEventSourceFlat (MSR 12.1) reads create_referenceId (qualified
    /// "folder:name"), eventSpecPackage, create_aliasName (qualified alias),
    /// destinationName, destinationType=TOPIC and the keyType*/valueType*
    /// coder fields. directCall=true makes it raise its errors instead of
    /// answering HTTP 200 with success=false.
    pub async fn streaming_event_source_create(&self, settings: &Value) -> Result<Value, String> {
        let mut settings = settings.clone();
        if let Some(o) = settings.as_object_mut() {
            o.insert("directCall".into(), json!("true"));
        }
        self.invoke_post("wm.server.streaming:createEventSourceFlat", &settings)
            .await
            .and_then(checked)
    }

    pub async fn streaming_event_source_delete(
        &self,
        alias_name: &str,
        reference_id: &str,
    ) -> Result<Value, String> {
        self.invoke_post(
            "wm.server.streaming:deleteEventSource",
            &json!({
                "delete_referenceId": event_spec_reference(reference_id),
                "aliasName": alias_full_name(alias_name),
                "directCall": "true",
            }),
        )
        .await
        .and_then(checked)
    }

    /// One event specification as getEventSourceReport describes it.
    pub(crate) async fn streaming_event_spec_get(&self, spec: &str) -> Result<Value, String> {
        let reference = event_spec_reference(spec);
        let report = self.streaming_event_source_list(None).await?;
        report
            .get("eventSourceDataList")
            .and_then(Value::as_array)
            .and_then(|l| {
                l.iter()
                    .find(|e| e.get("referenceId").and_then(Value::as_str) == Some(reference.as_str()))
            })
            .cloned()
            .ok_or_else(|| {
                format!(
                    "event specification {reference} not found (create it with streaming_event_source_create)"
                )
            })
    }

    /// The package of a connection alias (short or qualified name).
    pub(crate) async fn streaming_alias_package(&self, alias: &str) -> Result<String, String> {
        let full = alias_full_name(alias);
        let list = self
            .invoke_get("wm.server.streaming:getConnectionAliasAndPackageList")
            .await?;
        list.get("aliasList")
            .and_then(Value::as_array)
            .and_then(|l| {
                l.iter()
                    .find(|a| a.get("aliasName").and_then(Value::as_str) == Some(full.as_str()))
            })
            .and_then(|a| a.get("packageName").and_then(Value::as_str))
            .map(str::to_string)
            .ok_or_else(|| {
                format!("streaming connection alias {full} not found (streaming_connection_list)")
            })
    }

    pub async fn streaming_trigger_list(&self) -> Result<Value, String> {
        self.invoke_get("wm.server.streaming:getTriggerReport")
            .await
    }

    pub async fn streaming_trigger_enable(&self, name: &str) -> Result<Value, String> {
        self.invoke_post(
            "wm.server.streaming:enableTriggers",
            &json!({"triggerNameList": [name]}),
        )
        .await
    }

    pub async fn streaming_trigger_disable(&self, name: &str) -> Result<Value, String> {
        self.invoke_post(
            "wm.server.streaming:disableTriggers",
            &json!({"triggerNameList": [name]}),
        )
        .await
    }

    /// `suspendTriggers` catches its own exceptions and answers HTTP 200 with
    /// the error text in `message` (enable/disable throw), so the trigger
    /// state is read back to tell success from failure.
    pub async fn streaming_trigger_suspend(&self, name: &str) -> Result<Value, String> {
        let answer = self
            .invoke_post(
                "wm.server.streaming:suspendTriggers",
                &json!({"triggerNameList": [name]}),
            )
            .await?;
        let state = self.streaming_trigger_state(name).await.unwrap_or_default();
        if !state.eq_ignore_ascii_case("SUSPENDED") {
            let message = answer
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("(no message)");
            return Err(format!(
                "suspendTriggers answered HTTP 200 (\"{message}\") but trigger {name} is {} -- \
                 the service reports failures in its message instead of raising them",
                if state.is_empty() {
                    "in an unknown state"
                } else {
                    &state
                }
            ));
        }
        Ok(json!({"status": "suspended", "trigger": name, "message": answer.get("message")}))
    }

    /// One trigger as `getTriggerReport` describes it (`triggerDataList[0]`),
    /// or an error when IS does not know the trigger.
    pub(crate) async fn streaming_trigger_get(&self, name: &str) -> Result<Value, String> {
        let report = self
            .invoke_post(
                "wm.server.streaming:getTriggerReport",
                &json!({"triggerName": name}),
            )
            .await?;
        // With triggerName, getTriggerReport answers {triggerData} (absent
        // when unknown); without it, {triggerDataList}.
        report
            .get("triggerData")
            .filter(|t| t.is_object())
            .or_else(|| {
                report
                    .get("triggerDataList")
                    .and_then(Value::as_array)
                    .and_then(|l| {
                        l.iter()
                            .find(|t| t.get("node_nsName").and_then(Value::as_str) == Some(name))
                    })
            })
            .cloned()
            .ok_or_else(|| format!("streaming trigger {name} not found (getTriggerReport)"))
    }

    /// `ENABLED` / `DISABLED` / `SUSPENDED` (triggerRuntimeData.state).
    pub(crate) async fn streaming_trigger_state(&self, name: &str) -> Result<String, String> {
        let t = self.streaming_trigger_get(name).await?;
        Ok(t.pointer("/trigger/triggerRuntimeData/state")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string())
    }

    pub(crate) async fn streaming_trigger_create_raw(
        &self,
        payload: &Value,
    ) -> Result<Value, String> {
        self.invoke_post("wm.server.streaming:createTrigger", payload)
            .await
    }

    pub(crate) async fn streaming_trigger_update_raw(
        &self,
        payload: &Value,
    ) -> Result<Value, String> {
        self.invoke_post("wm.server.streaming:updateTrigger", payload)
            .await
    }

    pub(crate) async fn streaming_trigger_delete(&self, name: &str) -> Result<Value, String> {
        self.invoke_post(
            "wm.server.streaming:deleteTrigger",
            &json!({"triggerName": name}),
        )
        .await
    }

    /// Wait until an enabled trigger runs (`waitForTrigger`, error otherwise).
    pub(crate) async fn streaming_trigger_wait(
        &self,
        name: &str,
        secs: u32,
    ) -> Result<Value, String> {
        self.invoke_post(
            "wm.server.streaming:waitForTrigger",
            &json!({"triggerName": name, "waitTimeInSec": secs.to_string()}),
        )
        .await
    }

    /// Publish events with `wm.server.streaming:forward` (the WmRoot
    /// `sendEvents` service has no Java method on MSR 12.1:
    /// [ISS.0026.9102] "not operational"). `spec` is the event specification
    /// as reported by getEventSourceReport (alias, topic, coders).
    pub(crate) async fn streaming_send_events(
        &self,
        spec: &Value,
        events: &Value,
    ) -> Result<Value, String> {
        let field = |k: &str| {
            spec.get(k)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        self.invoke_post(
            "wm.server.streaming:forward",
            &json!({
                "eventSourceName": field("referenceId"),
                "connectionAliasName": field("connectionAliasName"),
                "destinationName": field("destinationName"),
                "destinationType": spec.get("destinationType").and_then(Value::as_str).unwrap_or("TOPIC"),
                "events": events,
            }),
        )
        .await
    }
}

/// WmRoot streaming admin services report many failures as HTTP 200 with
/// `success: "false"` and the reason in `message`.
fn checked(v: Value) -> Result<Value, String> {
    let failed = match v.get("success") {
        Some(Value::String(s)) => s.eq_ignore_ascii_case("false"),
        Some(Value::Bool(b)) => !b,
        _ => false,
    };
    if failed {
        Err(v
            .get("message")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| v.to_string()))
    } else {
        Ok(v)
    }
}

/// Connection aliases are nodes `wm_default.eda.alias:<alias>`; triggers
/// name them short, event specifications and deleteConnectionAlias need the
/// qualified name.
pub(crate) fn alias_full_name(alias: &str) -> String {
    let a = alias.trim();
    if a.contains(':') {
        a.to_string()
    } else {
        format!("wm_default.eda.alias:{a}")
    }
}

/// The short alias name a trigger's `aliasName` expects.
pub(crate) fn alias_short_name(alias: &str) -> String {
    let a = alias.trim();
    a.rsplit_once(':').map(|(_, n)| n).unwrap_or(a).to_string()
}

/// Event specifications are addressed by `wm_default.eda.eventspec:<name>`;
/// a bare name gets that prefix.
pub(crate) fn event_spec_reference(spec: &str) -> String {
    let s = spec.trim();
    if s.contains(':') {
        s.to_string()
    } else {
        format!("wm_default.eda.eventspec:{s}")
    }
}

/// Name of the service IS generates for a streaming trigger's source:
/// `folder.sub:trigger` + label `raw` -> `folder.sub.trigger_:raw_target`.
pub(crate) fn generated_target_service(trigger_name: &str, label: &str) -> String {
    let (folder, local) = trigger_name.split_once(':').unwrap_or(("", trigger_name));
    if folder.is_empty() {
        format!("{local}_:{label}_target")
    } else {
        format!("{folder}.{local}_:{label}_target")
    }
}

/// Runtime/display fields of a `getTriggerReport` trigger record that are not
/// part of its definition (stripped before sending it back to updateTrigger).
/// `uniqueId` and `parallelStreamsPoolSize` ARE definition: NSTrigger
/// .setFromData generates a new uniqueId when it is absent.
const TRIGGER_RUNTIME_KEYS: &[&str] = &[
    "aliasRuntimeData",
    "triggerRuntimeData",
    "triggerConsumers",
    "configurationParameters",
    "lastDispatcherStatusChange",
    "lastDispatcherStatusChangeDisplay",
    "clientIdDisplay",
    "clientIdValue",
    "consumerCleanupDelayDisplay",
    "consumerExpansionDelayDisplay",
    "pollingIntervalDisplay",
];

/// The complete updateTrigger pipeline for a reported trigger entry
/// (getTriggerReport `triggerData`) with `changes` applied to its `trigger`
/// record. updateTrigger runs NSStreamingTrigger.setFromData on it -- every
/// absent field gets its default (consumers 1, polling 5 s, a NEW uniqueId,
/// trigger_type "broker-trigger"...) -- and stores the whole pipeline as the
/// node.ndf, so the node-level keys are sent back too.
pub(crate) fn trigger_update_payload(
    entry: &Value,
    package: &str,
    changes: &Map<String, Value>,
) -> Value {
    let mut payload = entry.clone();
    let name = entry.get("node_nsName").cloned().unwrap_or(Value::Null);
    if let Some(o) = payload.as_object_mut() {
        let mut def = trigger_definition(o.get("trigger").unwrap_or(&Value::Null));
        if let Some(d) = def.as_object_mut() {
            for (k, v) in changes {
                d.insert(k.clone(), v.clone());
            }
        }
        o.insert("trigger".into(), def);
        o.insert("triggerName".into(), name);
        o.insert("packageName".into(), json!(package));
    }
    payload
}

/// The definition part of a reported trigger record: runtime fields removed,
/// and the event specification copy inside each source dropped (IS resolves
/// it from the referenceId).
pub(crate) fn trigger_definition(reported: &Value) -> Value {
    let mut def = reported.clone();
    if let Some(o) = def.as_object_mut() {
        for k in TRIGGER_RUNTIME_KEYS {
            o.remove(*k);
        }
        if let Some(sources) = o.get_mut("source").and_then(Value::as_array_mut) {
            for s in sources {
                if let Some(so) = s.as_object_mut() {
                    so.remove("specification");
                }
            }
        }
    }
    def
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_spec_names_get_the_eda_prefix() {
        assert_eq!(
            event_spec_reference("orders"),
            "wm_default.eda.eventspec:orders"
        );
        assert_eq!(
            event_spec_reference("wm_default.eda.eventspec:orders"),
            "wm_default.eda.eventspec:orders"
        );
    }

    #[test]
    fn generated_target_follows_the_is_pattern() {
        assert_eq!(
            generated_target_service("acme.orders.processor:rawEventTrigger", "raw"),
            "acme.orders.processor.rawEventTrigger_:raw_target"
        );
    }

    #[test]
    fn trigger_definition_drops_runtime_fields_only() {
        let reported = json!({
            "aliasName": "a", "maxConsumers": "1", "triggerConsumers": [], "uniqueId": "x",
            "triggerRuntimeData": {"state": "ENABLED"},
            "source": [{"label": "raw", "referenceId": "wm_default.eda.eventspec:s",
                        "specification": {"topicName": "t"}}]
        });
        let d = trigger_definition(&reported);
        assert_eq!(
            d,
            json!({"aliasName": "a", "maxConsumers": "1", "uniqueId": "x",
                   "source": [{"label": "raw", "referenceId": "wm_default.eda.eventspec:s"}]})
        );
    }

    #[test]
    fn update_payload_is_the_complete_entry() {
        let entry = json!({"node_type": "webMethods/trigger", "node_nsName": "a.b:t",
                           "node_pkg": "P", "trigger_type": "streaming-trigger",
                           "trigger": {"maxConsumers": "1", "uniqueId": "u", "triggerConsumers": []}});
        let mut changes = Map::new();
        changes.insert("maxConsumers".into(), json!("2"));
        let p = trigger_update_payload(&entry, "P", &changes);
        assert_eq!(p["triggerName"], "a.b:t");
        assert_eq!(p["packageName"], "P");
        assert_eq!(p["trigger_type"], "streaming-trigger");
        assert_eq!(p["trigger"], json!({"maxConsumers": "2", "uniqueId": "u"}));
    }

    #[test]
    fn alias_names() {
        assert_eq!(alias_full_name("P_k"), "wm_default.eda.alias:P_k");
        assert_eq!(
            alias_full_name("wm_default.eda.alias:P_k"),
            "wm_default.eda.alias:P_k"
        );
        assert_eq!(alias_short_name("wm_default.eda.alias:P_k"), "P_k");
        assert_eq!(alias_short_name("P_k"), "P_k");
    }

    #[test]
    fn success_false_is_an_error() {
        assert!(checked(json!({"success": "false", "message": "boom"})).is_err());
        assert!(checked(json!({"success": "true"})).is_ok());
        assert!(checked(json!({"x": 1})).is_ok());
    }
}
