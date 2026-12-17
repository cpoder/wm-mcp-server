use rmcp::schemars;
use serde::Deserialize;

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SchedulerTaskAddParam {
    #[schemars(
        description = "JSON string with task settings. Required: service (full path), description, type (once/repeat/complex), target (\"$any\" or server name). For once: date (yyyy/MM/dd) and time (HH:mm:ss) -- startDate/startTime are accepted and renamed. For repeat: interval in SECONDS (IS multiplies by 1000; or interval_ms, converted), start-date (yyyy/MM/dd), start-time (HH:mm:ss) -- startDate/startTime are renamed; IS silently ignores other keys and starts the task now. Optional: runAsUser (default: the MCP account -- a task without it runs with no rights and fails with Access Denied), doNotOverlap (\"true\": skip a run while the previous one is still going), end-date, end-time (or endDate/endTime), inputs (JSON string of service input params)."
    )]
    pub settings: String,
    #[schemars(description = "Target IS instance name (omit for default)")]
    pub instance: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SchedulerTaskOidParam {
    #[schemars(description = "Task OID (UUID returned from task creation)")]
    pub oid: String,
    #[schemars(description = "Target IS instance name (omit for default)")]
    pub instance: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SchedulerTaskUpdateParam {
    #[schemars(description = "Task OID")]
    pub oid: String,
    #[schemars(description = "JSON string with settings to update (same fields as addTask)")]
    pub settings: String,
    #[schemars(description = "Target IS instance name (omit for default)")]
    pub instance: Option<String>,
}
