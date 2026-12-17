//! Parameters of the runtime-operations tools (server_runtime.rs): service
//! audit settings, streaming trigger lifecycle, configuration variables.

use serde::Deserialize;

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ServiceAuditGetParam {
    #[schemars(
        description = "Services to read, as \"folder.sub:name\". Alternatively give `package` (and optionally `folder`) to read every service under it."
    )]
    pub services: Option<Vec<String>>,
    #[schemars(
        description = "Package whose services to read (all of them, or those under `folder`)"
    )]
    pub package: Option<String>,
    #[schemars(
        description = "Folder inside `package`, walked recursively (e.g. \"acme.orders\"); omit for the whole package"
    )]
    pub folder: Option<String>,
    #[schemars(
        description = "Skip services whose name contains one of these substrings (e.g. [\".monitor\", \".ui.\", \".admin\"])"
    )]
    pub exclude: Option<Vec<String>>,
    #[schemars(description = "Target IS instance name (omit for default)")]
    pub instance: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ServiceAuditSetParam {
    #[schemars(
        description = "Services to configure, as \"folder.sub:name\". Alternatively give `package` (and optionally `folder`)."
    )]
    pub services: Option<Vec<String>>,
    #[schemars(
        description = "Package whose flow services to configure (all, or those under `folder`)"
    )]
    pub package: Option<String>,
    #[schemars(
        description = "Folder inside `package`, walked recursively; omit for the whole package"
    )]
    pub folder: Option<String>,
    #[schemars(
        description = "Skip services whose name contains one of these substrings (e.g. polled UI/monitoring services: [\".monitor\", \".ui.\"])"
    )]
    pub exclude: Option<Vec<String>>,
    #[schemars(
        description = "\"always\" (default, auditoption 1), \"top_level\" (auditoption 2: audited only when invoked at the top of the call stack -- a service called from another flow is NOT audited, and gets no E2E span), \"never\" (auditoption 0)"
    )]
    pub enable: Option<String>,
    #[schemars(
        description = "When to write an audit record: \"error_success_start\" (default: start, success and error), \"error_success\", \"error\""
    )]
    pub log_on: Option<String>,
    #[schemars(
        description = "Include the pipeline in the record: \"never\" (default), \"on_error\", \"always\" (heavy: every invocation stores its pipeline)"
    )]
    pub include_pipeline: Option<String>,
    #[schemars(description = "Only report what would change, write nothing (default false)")]
    pub dry_run: Option<bool>,
    #[schemars(description = "Target IS instance name (omit for default)")]
    pub instance: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct StreamingTriggerCreateParam {
    #[schemars(
        description = "Trigger name \"folder.sub:triggerName\" (must contain ':'; the folder must exist). IS generates the service the trigger invokes as \"folder.sub.triggerName_:<label>_target\"."
    )]
    pub trigger_name: String,
    #[schemars(description = "Package that owns the trigger")]
    pub package: String,
    #[schemars(
        description = "Streaming connection alias name (as in streaming_connection_list, without the wm_default.eda.alias: prefix)"
    )]
    pub alias_name: String,
    #[schemars(
        description = "Event specification to consume: its name (\"ordersCreated\") or full reference id (\"wm_default.eda.eventspec:ordersCreated\"), see streaming_event_source_list"
    )]
    pub event_spec: String,
    #[schemars(
        description = "Source label (default \"event\"): the name of the document the generated target service receives -- <label> { header { timestamp, eventId }, key, value }"
    )]
    pub label: Option<String>,
    #[schemars(
        description = "Optional handler flow service. The generated target service is then written to INVOKE it with the same pipeline, so the handler receives the <label> document. Without it, put the logic in the generated service yourself (put_node)."
    )]
    pub handler_service: Option<String>,
    #[schemars(
        description = "Enable the trigger after creation (default true). Enabling fails if the alias is not running."
    )]
    pub enable: Option<bool>,
    #[schemars(description = "Minimum consumers (default 1)")]
    pub min_consumers: Option<u32>,
    #[schemars(
        description = "Maximum consumers (default 1; more than the topic's partitions is refused when the alias validates it)"
    )]
    pub max_consumers: Option<u32>,
    #[schemars(description = "Events fetched per poll (default 100)")]
    pub polling_request_size: Option<u32>,
    #[schemars(description = "Polling interval in seconds (default 5)")]
    pub polling_interval_secs: Option<u32>,
    #[schemars(
        description = "Commit mode: \"CLIENT\" or \"AUTO\" (IS default stores CLIENT_ASYNC)"
    )]
    pub commit_mode: Option<String>,
    #[schemars(
        description = "On a failed event: \"NONE\" (default), \"COMMIT_AND_SUSPEND\", \"ROLLBACK_AND_SUSPEND\""
    )]
    pub failure_action: Option<String>,
    #[schemars(
        description = "On a transient error: \"NONE\" (default), \"COMMIT_AND_SUSPEND\", \"ROLLBACK_AND_SUSPEND\""
    )]
    pub transient_failure_action: Option<String>,
    #[schemars(description = "User the target service runs as (default: the caller)")]
    pub execute_user: Option<String>,
    #[schemars(description = "Target IS instance name (omit for default)")]
    pub instance: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct StreamingTriggerUpdateParam {
    #[schemars(description = "Trigger name \"folder.sub:triggerName\"")]
    pub trigger_name: String,
    #[schemars(description = "Package that owns the trigger (default: read from the trigger)")]
    pub package: Option<String>,
    #[schemars(description = "New maximum number of consumers")]
    pub max_consumers: Option<u32>,
    #[schemars(description = "New execute user")]
    pub execute_user: Option<String>,
    #[schemars(
        description = "Resource monitoring service (\"folder:service\", Designer: Properties > Resource monitoring service) that IS calls to decide when a trigger suspended for a transient error may resume; \"\" removes it"
    )]
    pub resource_monitor_service: Option<String>,
    #[schemars(description = "Enable (true) or disable (false) the trigger")]
    pub enabled: Option<bool>,
    #[schemars(description = "Target IS instance name (omit for default)")]
    pub instance: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct StreamingTriggerDeleteParam {
    #[schemars(description = "Trigger name \"folder.sub:triggerName\"")]
    pub trigger_name: String,
    #[schemars(description = "Target IS instance name (omit for default)")]
    pub instance: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct StreamingSendEventsParam {
    #[schemars(
        description = "Optional check: the connection alias the event specification must belong to (the events always go through the spec's own alias)"
    )]
    pub alias_name: Option<String>,
    #[schemars(
        description = "Event specification (name or wm_default.eda.eventspec:<name>) whose alias, topic and coders are used"
    )]
    pub event_spec: String,
    #[schemars(
        description = "JSON array of events: [{\"key\": \"k1\", \"value\": \"...\"}]. value (and key) must match the spec's coders: a string for STRING/JSON specs."
    )]
    pub events: String,
    #[schemars(description = "Target IS instance name (omit for default)")]
    pub instance: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ConfigVariablesGetParam {
    #[schemars(
        description = "\"template\" (default): every key the server accepts in its configuration-variables file (SAG_IS_CONFIG_PROPERTIES / application.properties) with the current values -- the reference for key spelling; \"applied\": what the server loaded from that file; \"variables\": the environment variables the file references (secret-looking values masked)"
    )]
    pub kind: Option<String>,
    #[schemars(
        description = "Keep only lines/keys containing this text (case-insensitive), e.g. \"artConnection\", \"streamingAlias\", \"globalvariable.\""
    )]
    pub filter: Option<String>,
    #[schemars(description = "Target IS instance name (omit for default)")]
    pub instance: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct JavaServiceCreateParam {
    #[schemars(
        description = "Service as \"folder.sub:name\" (never prefixed with the package; the folder must exist -- folder_create). Created when missing, updated otherwise."
    )]
    pub service: String,
    #[schemars(description = "Package that owns the service")]
    pub package: String,
    #[schemars(
        description = "Method body: the statements inside `public static final void <name>(IData pipeline) throws ServiceException { ... }`, e.g. \"IDataCursor c = pipeline.getCursor(); String n = IDataUtil.getString(c, \\\"name\\\"); IDataUtil.put(c, \\\"greeting\\\", \\\"Hello \\\" + n); c.destroy();\". com.wm.data.*, com.wm.util.Values, com.wm.app.b2b.server.Service and ServiceException are already imported. Omit to keep the stored body."
    )]
    pub body: Option<String>,
    #[schemars(
        description = "Instead of body: path of a local file holding the method body (stdio; on HTTP only with WM_ALLOW_LOCAL_FILES=true)"
    )]
    pub body_file: Option<String>,
    #[schemars(
        description = "Imports to add, e.g. [\"java.util.UUID\", \"java.time.*\"]. FOLDER-WIDE (one Java class per folder): added to the stored ones, never removed."
    )]
    pub imports: Option<Vec<String>>,
    #[schemars(
        description = "Shared code of the folder's class (static helpers, constants), REPLACING the stored one -- it is common to every Java service of the folder: read it with java_service_get first. Omit to keep it."
    )]
    pub shared: Option<String>,
    #[schemars(
        description = "Input fields. Short form [{\"name\": \"id\"}, {\"name\": \"tags\", \"type\": \"string\", \"dim\": 1}, {\"name\": \"order\", \"type\": \"record\", \"fields\": [...]}, {\"name\": \"lines\", \"type\": \"document\", \"dim\": 1, \"ref\": \"folder:docType\"}, {\"name\": \"o\", \"type\": \"object\"}], or fields in IS form (node_type ...). Giving inputs or outputs rewrites the whole signature (both sides); omit both to keep it."
    )]
    pub inputs: Option<Vec<serde_json::Value>>,
    #[schemars(description = "Output fields, same forms as inputs")]
    pub outputs: Option<Vec<serde_json::Value>>,
    #[schemars(description = "Service comment (Designer: Properties > Comments)")]
    pub comment: Option<String>,
    #[schemars(
        description = "Compile the folder's class after saving (default true). false = save the source only; the previous class keeps running."
    )]
    pub compile: Option<bool>,
    #[schemars(description = "Target IS instance name (omit for default)")]
    pub instance: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct JavaServiceGetParam {
    #[schemars(description = "Java service as \"folder.sub:name\"")]
    pub service: String,
    #[schemars(description = "Target IS instance name (omit for default)")]
    pub instance: Option<String>,
}
