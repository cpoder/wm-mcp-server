//! Parameters of the saas_* management tools (public REST APIs of an IWHI
//! tenant: workflows, webhooks, triggers, monitoring, alert rules, project
//! lifecycle, accounts, packages, configurations, schedules, variables,
//! vault, reference data, certificates).

use rmcp::schemars;
use serde::Deserialize;

// ── Workflows ───────────────────────────────────────────────────────────

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasWorkflowGetParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Workflow uid (saas_workflow_list / saas_project_assets)")]
    pub workflow: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasWorkflowEnableParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Workflow uid (saas_workflow_list)")]
    pub workflow: String,
    #[schemars(
        description = "true = activate (enable) the workflow, false = deactivate (disable) it"
    )]
    pub enabled: bool,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

// ── Webhooks and triggers ───────────────────────────────────────────────

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasWebhookListParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Number of entries to skip (paging)")]
    pub skip: Option<u64>,
    #[schemars(description = "Maximum number of entries to return (paging)")]
    pub limit: Option<u64>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasWebhookAuthParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Uid of the webhook-enabled workflow (saas_webhook_list)")]
    pub workflow: String,
    #[schemars(
        description = "Authentication of the webhook URL: none (anyone with the URL), login (tenant login / API key), token (a token appended to the URL; regenerate it with saas_webhook_regenerate)"
    )]
    pub auth: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasWebhookWorkflowParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Uid of the webhook-enabled workflow (saas_webhook_list)")]
    pub workflow: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasTriggerDeleteParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Trigger uid (saas_trigger_list)")]
    pub trigger: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

// ── Monitoring and alert rules ──────────────────────────────────────────

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasMonitorSummaryParam {
    #[schemars(description = "Start of the period, ISO 8601 UTC, e.g. 2026-10-01T00:00:00Z")]
    pub start_date: String,
    #[schemars(description = "End of the period, ISO 8601 UTC, e.g. 2026-10-16T00:00:00Z")]
    pub end_date: String,
    #[schemars(description = "Optional JSON array of project names to restrict to")]
    pub projects: Option<String>,
    #[schemars(
        description = "Optional JSON array of workflow uids / flow service names to restrict to"
    )]
    pub workflows: Option<String>,
    #[schemars(
        description = "Optional JSON array of execution statuses, e.g. [\"success\",\"failed\"] (also: running, stopped, timeout)"
    )]
    pub execution_status: Option<String>,
    #[schemars(description = "Optional context id (business id) to search for")]
    pub context_id: Option<String>,
    #[schemars(description = "Entries to skip (paging)")]
    pub skip: Option<u64>,
    #[schemars(description = "Maximum entries to return (paging)")]
    pub limit: Option<u64>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasMonitorLogParam {
    #[schemars(
        description = "Execution id (`bill_uid` of an entry of saas_monitor_summary, or the run id of saas_workflow_run)"
    )]
    pub execution_id: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasAlertRuleListParam {
    #[schemars(
        description = "Rule type: workflow (WorkflowAlertRule) or flow (FlowAlertRule, flow services)"
    )]
    pub rule_type: String,
    #[schemars(description = "Optional rule name to get one rule instead of the list")]
    pub name: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasAlertRuleSetParam {
    #[schemars(
        description = "Rule type: workflow (WorkflowAlertRule) or flow (FlowAlertRule, flow services)"
    )]
    pub rule_type: String,
    #[schemars(
        description = "JSON object of the rule: {\"name\":\"...\",\"description\":\"...\",\"users\":[\"user@example.com\"],\"events\":{\"failed\":true,\"success\":false,\"timeout\":false},\"integrations\":[{\"name\":\"<workflow uid or flow service name>\",\"type\":\"Workflow\"|\"FlowService\",\"project\":\"<project name>\"}]}"
    )]
    pub rule: String,
    #[schemars(
        description = "Name of an existing rule to update (PUT). Omit to create a new rule (POST) named by `rule.name`."
    )]
    pub update: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasAlertRuleNameParam {
    #[schemars(description = "Rule type: workflow (WorkflowAlertRule) or flow (FlowAlertRule)")]
    pub rule_type: String,
    #[schemars(description = "Rule name (saas_alert_rule_list)")]
    pub name: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasAlertRuleEnableParam {
    #[schemars(description = "Rule type: workflow (WorkflowAlertRule) or flow (FlowAlertRule)")]
    pub rule_type: String,
    #[schemars(description = "Rule name (saas_alert_rule_list)")]
    pub name: String,
    #[schemars(description = "true = activate the rule, false = deactivate it")]
    pub enabled: bool,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

// ── Project lifecycle ───────────────────────────────────────────────────

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasProjectPublishParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Name of the publish (a label shown in the project's Publishes tab)")]
    pub name: String,
    #[schemars(
        description = "Optional destination tenant as JSON {\"url\":\"https://<tenant>.<region>.int.ipaas.automation.ibm.com\",\"api_key\":\"<API key of the destination tenant>\"} (sent as x-instance-api-key; the older username/password pair is passed through as is); omit to publish within this tenant"
    )]
    pub destination: Option<String>,
    #[schemars(
        description = "Allow publishing from a higher product version to a lower one (default false)"
    )]
    pub force: Option<bool>,
    #[schemars(
        description = "Optional JSON object selecting the assets: {\"workflows\":[uids],\"flows\":[names],\"rest_api\":[names],\"soap_api\":[names],\"listener\":[names],\"messaging\":[names]}; omit for everything"
    )]
    pub assets: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasProjectDeployParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(
        description = "Version number of the publish to deploy (from the project's Publishes tab)"
    )]
    pub version: u64,
    #[schemars(
        description = "Optional configurations document (file path or JSON text, shape of saas_project_config_export) carrying the parameters, variables and connections for this environment; required by 12.0 tenants for projects that use them"
    )]
    pub configurations: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasAccountDeleteParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Account uid (saas_account_list)")]
    pub account: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasAccountConfigParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(
        description = "Config uid (`configs` in saas_account_list): the action/trigger configuration to repoint"
    )]
    pub config: String,
    #[schemars(description = "Account uid to use for that configuration (saas_account_list)")]
    pub account: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasConnectionGetParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Connection name (saas_connection_list)")]
    pub name: String,
    #[schemars(description = "Optional connection type shown by saas_connection_list")]
    pub connection_type: Option<String>,
    #[schemars(description = "Optional connector id shown by saas_connection_list")]
    pub connector_id: Option<String>,
    #[schemars(description = "Optional provider name shown by saas_connection_list")]
    pub provider_name: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasPackageSetParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(
        description = "JSON object of the package. Git package: {\"name\":\"<package>\",\"gitServerName\":\"<Git account display name>\",\"gitBranch\":\"main\",\"gitRepository\":\"...\"} ; wpm (registry) package: {\"name\":\"<package>\",\"registryName\":\"...\",\"version\":\"...\"}. Start from saas_package_list output of a similar package."
    )]
    pub package: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasPackageNameParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Package name (saas_package_list)")]
    pub package: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasProjectConfigExportParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Optional local file to write the JSON configuration document to")]
    pub save_to: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasProjectConfigImportParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(
        description = "Path of a JSON configuration document (from saas_project_config_export), or the JSON text itself ({\"apiVersion\",\"metadata\",\"configurations\":{packages,variables,connections,certificates,servicesSchedule},\"globals\":{alertRules,versionControlAccounts}})"
    )]
    pub configuration: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

// ── Schedules ───────────────────────────────────────────────────────────

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasScheduleListParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(
        description = "Optional flow service name: get the schedules of that flow service only"
    )]
    pub flow: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasScheduleSetParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(
        description = "Flow service to schedule. Omit to import several schedules at once (`schedule` is then a JSON array with a `serviceName` per entry)."
    )]
    pub flow: Option<String>,
    #[schemars(
        description = "JSON object of the schedule: {\"scheduleType\":\"recurring\"|\"runOnce\",\"recurrenceType\":\"minutes\"|\"hourly\"|\"daily\"|\"weekly\"|\"monthly\",\"recurrenceInterval\":15,\"executionTime\":[hour,minute],\"startDate\":<epoch ms>,\"endDate\":<epoch ms>,\"runOnceType\":\"...\",\"pipeline\":{<input pipeline>}} -- start from saas_schedule_list output of an existing schedule"
    )]
    pub schedule: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasScheduleFlowParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Flow service name whose schedules are targeted")]
    pub flow: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasScheduleControlParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Flow service name whose schedules are targeted")]
    pub flow: String,
    #[schemars(description = "status (current state), pause or resume")]
    pub action: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

// ── Project variables and vault ─────────────────────────────────────────

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasProjectVariableListParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Optional variable name to get one variable instead of the list")]
    pub name: Option<String>,
    #[schemars(description = "Variable type (default projectVariable)")]
    pub var_type: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasProjectVariableSetParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Variable name (key)")]
    pub key: String,
    #[schemars(description = "Variable value")]
    pub value: String,
    #[schemars(description = "Mask the value as a password (default false)")]
    pub is_password: Option<bool>,
    #[schemars(
        description = "Global (tenant-level vault-backed) variable instead of a project one (default false)"
    )]
    pub is_global: Option<bool>,
    #[schemars(
        description = "true = update the existing variable (PUT), false/omitted = create it (POST)"
    )]
    pub update: Option<bool>,
    #[schemars(description = "Variable type (default projectVariable)")]
    pub var_type: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasProjectVariableDeleteParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Variable name")]
    pub name: String,
    #[schemars(description = "Variable type (default projectVariable)")]
    pub var_type: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasProjectVariableSyncParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(
        description = "Comma-separated variable names (keys) to synchronize to the runtimes"
    )]
    pub keys: String,
    #[schemars(description = "Variable type (default projectVariable)")]
    pub var_type: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasVaultListParam {
    #[schemars(description = "Optional vault item name to get one item instead of the list")]
    pub name: Option<String>,
    #[schemars(description = "Optional filter text applied by the tenant to the list")]
    pub filter: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasVaultSetParam {
    #[schemars(description = "Vault item name (key)")]
    pub key: String,
    #[schemars(description = "Value")]
    pub value: String,
    #[schemars(description = "Mask the value as a password (default false; creation only)")]
    pub is_password: Option<bool>,
    #[schemars(
        description = "true = update the existing item (PUT value), false/omitted = create it (POST)"
    )]
    pub update: Option<bool>,
    #[schemars(
        description = "On creation, overwrite an existing item of the same name (default false)"
    )]
    pub overwrite: Option<bool>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasVaultNameParam {
    #[schemars(description = "Vault item name")]
    pub name: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasVaultSyncParam {
    #[schemars(description = "Vault item name")]
    pub name: String,
    #[schemars(
        description = "Optional comma-separated project names whose variables are synchronized with the item (default: all)"
    )]
    pub projects: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

// ── Reference data and certificates ─────────────────────────────────────

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasRefDataListParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(
        description = "Optional reference data name to get its detail (content) instead of the list"
    )]
    pub name: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasRefDataSetParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Reference data name")]
    pub name: String,
    #[schemars(description = "Local path of the CSV/text file holding the data")]
    pub file: String,
    #[schemars(description = "Optional description")]
    pub description: Option<String>,
    #[schemars(description = "File encoding (default UTF-8)")]
    pub file_encoding: Option<String>,
    #[schemars(description = "Field separator (default ,)")]
    pub field_separator: Option<String>,
    #[schemars(description = "Text qualifier, e.g. \" (default none)")]
    pub text_qualifier: Option<String>,
    #[schemars(
        description = "true = replace an existing reference data of that name (PUT), false/omitted = create (POST)"
    )]
    pub update: Option<bool>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasRefDataNameParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Reference data name (saas_refdata_list)")]
    pub name: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasCertificateListParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(
        description = "Optional certificate name to get one certificate (then certificate_type is required)"
    )]
    pub name: Option<String>,
    #[schemars(
        description = "Certificate type as listed (e.g. keystore, truststore, client certificate); required with `name`"
    )]
    pub certificate_type: Option<String>,
    #[schemars(description = "true = list the available certificate providers instead")]
    pub providers: Option<bool>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasCertificateDeleteParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Certificate name (saas_certificate_list)")]
    pub name: String,
    #[schemars(description = "Certificate type as listed by saas_certificate_list")]
    pub certificate_type: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

// ── Executions (v2 APIs) ────────────────────────────────────────────────

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasExecutionParam {
    #[schemars(
        description = "Workflow execution id: run_id of saas_workflow_run, or bill_uid (vbid...) from saas_monitor_summary"
    )]
    pub execution_id: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasExecutionLogsParam {
    #[schemars(description = "Workflow execution id (run_id / bill_uid)")]
    pub execution_id: String,
    #[schemars(description = "Sort direction asc (default) or desc")]
    pub direction: Option<String>,
    #[schemars(description = "Sort field (default created_at)")]
    pub field: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasWorkflowRestartParam {
    #[schemars(
        description = "Execution id (run_id / bill_uid) of the failed, stopped or timed-out execution"
    )]
    pub execution_id: String,
    #[schemars(
        description = "Optional new payload as JSON {\"data\":{...},\"query\":{...},\"headers\":{...}}; omit to reuse the original payload"
    )]
    pub payload: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasWorkflowRetryParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Workflow uid (saas_workflow_list)")]
    pub workflow: String,
    #[schemars(description = "Enable (true) or disable (false) the retry of failed actions")]
    pub enable: bool,
    #[schemars(description = "Minutes between attempts, 1-60 (default 3)")]
    pub retry_interval: Option<u64>,
    #[schemars(
        description = "Maximum number of attempts (default 1); retry_interval x max_attempts must stay below 180"
    )]
    pub max_attempts: Option<u64>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasLogsDownloadParam {
    #[schemars(description = "Start date, YYYY-MM-DD (or ISO 8601)")]
    pub start_date: String,
    #[schemars(description = "End date, YYYY-MM-DD (or ISO 8601)")]
    pub end_date: String,
    #[schemars(description = "Local path of the archive to write (zip holding the csv / json)")]
    pub save_to: String,
    #[schemars(description = "Optional JSON array of project uids")]
    pub projects: Option<String>,
    #[schemars(description = "Optional JSON array of workflow uids")]
    pub workflows: Option<String>,
    #[schemars(description = "Optional JSON array of statuses, e.g. [\"success\",\"failed\"]")]
    pub execution_status: Option<String>,
    #[schemars(description = "Optional context id")]
    pub context_id: Option<String>,
    #[schemars(
        description = "Time zone of the dates, e.g. Europe/Paris (default: tenant time zone)"
    )]
    pub timezone: Option<String>,
    #[schemars(description = "csv (default) or json")]
    pub format: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasAuditLogsParam {
    #[schemars(description = "Start date, YYYY-MM-DD")]
    pub start_date: String,
    #[schemars(description = "End date, YYYY-MM-DD")]
    pub end_date: String,
    #[schemars(description = "Local path of the archive to write")]
    pub save_to: String,
    #[schemars(description = "Time zone of the dates, e.g. Europe/Paris")]
    pub timezone: Option<String>,
    #[schemars(description = "Optional search text (user, asset name...)")]
    pub query: Option<String>,
    #[schemars(description = "csv (default) or json")]
    pub format: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasFlowRestartParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Flow service name")]
    pub flow: String,
    #[schemars(
        description = "Execution id of the failed execution (Monitor > Flow service executions, or the log export)"
    )]
    pub execution_id: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasFlowLogsDownloadParam {
    #[schemars(description = "Start, ISO 8601 (2026-10-01T00:00:00.000Z) or YYYY-MM-DD")]
    pub start_date: String,
    #[schemars(description = "End, ISO 8601 or YYYY-MM-DD")]
    pub end_date: String,
    #[schemars(description = "Local path of the file to write")]
    pub save_to: String,
    #[schemars(description = "csv (default) or json")]
    pub format: Option<String>,
    #[schemars(description = "Name given to the export file (default FlowServiceLogs)")]
    pub file_name: Option<String>,
    #[schemars(description = "Optional JSON array of flow service names")]
    pub flows: Option<String>,
    #[schemars(description = "Optional JSON array of project uids")]
    pub projects: Option<String>,
    #[schemars(
        description = "Optional JSON array of statuses: \"Completed Successfully\", \"Failed\", \"Fault\", \"Empty Data Set\", \"Completed with Errors\", \"Integration is in-progress.\", \"Restarted Failed Execution\", \"Restarted Successful Execution\""
    )]
    pub status: Option<String>,
    #[schemars(description = "Optional custom context id to search")]
    pub context_id: Option<String>,
    #[schemars(description = "Exact match of the context id (default false)")]
    pub exact_match: Option<bool>,
    #[schemars(description = "Time zone, e.g. Europe/Paris (default: tenant time zone)")]
    pub timezone: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasWorkflowImportParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Local path of the workflow export .zip (saas_workflow_export)")]
    pub file: String,
    #[schemars(
        description = "true = replace the workflow of the same name (version bumped, or created with the exported uid); false/omitted = a new workflow is created even if the name already exists"
    )]
    pub overwrite: Option<bool>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

// ── Runtime security stores (control plane) ─────────────────────────────

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasStoreListParam {
    #[schemars(
        description = "Optional store name to get one store (with its certificates) instead of the list"
    )]
    pub name: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasStoreNameParam {
    #[schemars(description = "Security store name (saas_runtime_store_list)")]
    pub name: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasStoreUploadParam {
    #[schemars(description = "Security store name (saas_runtime_store_list)")]
    pub name: String,
    #[schemars(
        description = "identify (keystore: private key + certificate) or trust (truststore: CA certificates)"
    )]
    pub store_type: String,
    #[schemars(description = "Local path of the JKS / PKCS12 file")]
    pub file: String,
    #[schemars(description = "JKS or PKCS12")]
    pub file_type: String,
    #[schemars(description = "Password of the store file")]
    pub password: String,
    #[schemars(description = "Alias to take from the file (identify stores)")]
    pub alias: Option<String>,
    #[schemars(
        description = "Optional JSON object alias -> key password, e.g. {\"myalias\":\"secret\"}"
    )]
    pub aliases: Option<String>,
    #[schemars(description = "Optional description")]
    pub description: Option<String>,
    #[schemars(description = "true = only inspect the file (list its aliases) without uploading")]
    pub inspect_only: Option<bool>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasStoreEntryParam {
    #[schemars(description = "Security store name (saas_runtime_store_list)")]
    pub name: String,
    #[schemars(description = "identify or trust")]
    pub store_type: String,
    #[schemars(description = "Certificate alias (saas_runtime_store_list)")]
    pub alias: String,
    #[schemars(description = "For downloads: local path to write the certificate to")]
    pub save_to: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

// ── REST API invocation (API key) ───────────────────────────────────────

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasRestApiInvokeParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(
        description = "REST API name (saas_listener_list lists the project's REST APIs under rest_apis)"
    )]
    pub api: String,
    #[schemars(description = "Resource path, e.g. /orders or /orders/42")]
    pub path: String,
    #[schemars(description = "HTTP method: GET, POST, PUT, PATCH or DELETE (default POST)")]
    pub method: Option<String>,
    #[schemars(description = "Optional JSON request body (POST/PUT/PATCH)")]
    pub body: Option<String>,
    #[schemars(description = "Optional JSON object of query parameters")]
    pub query: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

// ── REST / SOAP API listing, deployments, connector accounts, identity ──

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasApiListParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "rest (default) or soap")]
    pub kind: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasRestApiSwaggerParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "REST API name (saas_rest_api_list)")]
    pub name: String,
    #[schemars(description = "Optional local file to write the Swagger JSON to")]
    pub save_to: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

// ── Client applications and ingresses (public bulk API) ─────────────────

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasClientAppListParam {
    #[schemars(description = "true = only applications with ingresses; omit for all")]
    pub with_ingress: Option<bool>,
    #[schemars(description = "Optional comma-separated application names")]
    pub names: Option<String>,
    #[schemars(
        description = "Optional comma-separated project names (applications used in these projects)"
    )]
    pub projects: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasClientAppSetParam {
    #[schemars(
        description = "JSON array of client applications: [{\"name\":\"orders_app\",\"display_name\":\"Orders app\",\"description\":\"...\",\"network_type\":\"PUBLIC\"}] (network_type PUBLIC, PRIVATE or INTERNAL)"
    )]
    pub applications: String,
    #[schemars(
        description = "true = update the named applications (PATCH); false/omitted = create them (POST)"
    )]
    pub update: Option<bool>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasClientAppDeleteParam {
    #[schemars(description = "Comma-separated client application names")]
    pub names: String,
    #[schemars(description = "true = also delete their ingresses and credentials")]
    pub force: Option<bool>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasClientAppCredentialsParam {
    #[schemars(description = "Comma-separated client application names")]
    pub names: String,
    #[schemars(
        description = "generate, regenerate or revoke (Basic-auth credentials, shown once in the answer)"
    )]
    pub action: String,
    #[schemars(description = "true = revoke even when the application still has ingresses")]
    pub force: Option<bool>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasIngressListParam {
    #[schemars(description = "Optional comma-separated client application names")]
    pub applications: Option<String>,
    #[schemars(description = "Optional comma-separated project names")]
    pub projects: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasIngressSetParam {
    #[schemars(
        description = "JSON array of ingresses: [{\"client_application_name\":\"orders_app\",\"project_name\":\"MyProject\",\"asset_type\":\"DAF_SERVICE\",\"asset_urn\":\"project.myproject.integrations:createOrder\",\"asset_name\":\"createOrder\",\"runtimes\":[\"EdgeRuntime_1\"]}] (asset_type DAF_SERVICE, PACKAGE_SERVICE or PACKAGE_API; PACKAGE_* also need package_name). Writes are additive: only new runtimes are added."
    )]
    pub ingresses: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasIngressDeleteParam {
    #[schemars(
        description = "JSON array of the ingresses to remove: [{\"client_application_name\":\"...\",\"project_name\":\"...\",\"asset_urn\":\"...\",\"runtimes\":[...]}] (omit runtimes to remove the ingress from every runtime)"
    )]
    pub ingresses: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasDadaServiceListParam {
    #[schemars(
        description = "Optional comma-separated project names (default: every deploy-anywhere project you can read)"
    )]
    pub projects: Option<String>,
    #[schemars(
        description = "Optional comma-separated asset types, e.g. DAF_SERVICE,PACKAGE_SERVICE,PACKAGE_API"
    )]
    pub asset_types: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasFslValidateParam {
    #[schemars(
        description = "FSL (Flow Service Language) text of one service, e.g. the output of saas_flow_fsl_get or fsl_extract"
    )]
    pub fsl: Option<String>,
    #[schemars(
        description = "Instead of fsl: path of a local file holding the FSL (stdio; on HTTP only with WM_ALLOW_LOCAL_FILES=true)"
    )]
    pub fsl_file: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasFlowFromFslParam {
    #[schemars(description = "Target project name (saas_project_list `name`) or uid")]
    pub project: String,
    #[schemars(
        description = "Name of the new flow (letters, digits, _). It must not exist yet; it overrides the service name written in the FSL."
    )]
    pub flow_name: String,
    #[schemars(description = "FSL text of the service (the dialect saas_flow_fsl_get returns)")]
    pub fsl: Option<String>,
    #[schemars(description = "Instead of fsl: path of a local file holding the FSL")]
    pub fsl_file: Option<String>,
    #[schemars(description = "Optional commit message recorded in the project's Git history")]
    pub commit_message: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}
