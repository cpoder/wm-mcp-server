//! Parameters of the saas_* tools (IBM webMethods Hybrid Integration).

use rmcp::schemars;
use serde::Deserialize;

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasTenantParam {
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasApiCallParam {
    #[schemars(description = "HTTP method: GET, POST, PUT, PATCH or DELETE")]
    pub method: String,
    #[schemars(
        description = "Path relative to the tenant root, starting with /apis/ -- e.g. /apis/v1/rest/projects or /apis/v1/rest/control-plane/runtimes. Percent-encode names that contain spaces. Never a full URL: the API key is only sent to the configured tenant."
    )]
    pub path: String,
    #[schemars(
        description = "Optional JSON object of query parameters, e.g. {\"includeInstances\":\"true\"}"
    )]
    pub query: Option<String>,
    #[schemars(description = "Optional JSON request body (sent as application/json)")]
    pub body: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasProjectParam {
    #[schemars(
        description = "Project name as returned by saas_project_list (the `name` field, e.g. \"MY_PROJECT\" -- not the display alias)"
    )]
    pub project: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

// ── Control plane: runtimes ─────────────────────────────────────────────

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasRuntimeListParam {
    #[schemars(
        description = "Also list the replicas (instances) of each runtime with their status. Default false."
    )]
    pub include_instances: Option<bool>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasRuntimeParam {
    #[schemars(
        description = "Runtime alias as returned by saas_runtime_list (`name`), e.g. \"EdgeRuntime_MY_EDGE\""
    )]
    pub runtime: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasRuntimeGetParam {
    #[schemars(description = "Runtime alias as returned by saas_runtime_list (`name`)")]
    pub runtime: String,
    #[schemars(description = "Include the replicas (instances) and their status. Default true.")]
    pub include_instances: Option<bool>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasRuntimeRegisterParam {
    #[schemars(
        description = "Name (alias) of the new self-managed runtime, e.g. \"EdgeRuntime_MY_LAPTOP\""
    )]
    pub name: String,
    #[schemars(description = "Optional description")]
    pub description: Option<String>,
    #[schemars(
        description = "PRIVATE (default: only the owner can use it) or PUBLIC (all users of the tenant)"
    )]
    pub visibility: Option<String>,
    #[schemars(
        description = "Validity of the pairing token in seconds (default 900 = 15 min, single use)"
    )]
    pub ttl: Option<i64>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasRuntimePairParam {
    #[schemars(description = "Runtime alias as returned by saas_runtime_list (`name`)")]
    pub runtime: String,
    #[schemars(
        description = "Validity of the pairing token in seconds. Default 900 (15 min, single use); -1 = no expiry."
    )]
    pub ttl: Option<i64>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasRuntimeUpdateParam {
    #[schemars(description = "Runtime alias as returned by saas_runtime_list (`name`)")]
    pub runtime: String,
    #[schemars(description = "New description")]
    pub description: Option<String>,
    #[schemars(
        description = "public or private (the documentation says visibility is fixed at registration: expect a refusal)"
    )]
    pub visibility: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasRuntimeInstanceParam {
    #[schemars(description = "Runtime alias as returned by saas_runtime_list (`name`)")]
    pub runtime: String,
    #[schemars(
        description = "Replica id (`instanceID` from saas_runtime_get). Omit to ping the runtime as a whole."
    )]
    pub instance_id: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasRuntimeReplicaParam {
    #[schemars(description = "Runtime alias as returned by saas_runtime_list (`name`)")]
    pub runtime: String,
    #[schemars(description = "Replica id (`instanceID` from saas_runtime_get)")]
    pub instance_id: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasManifestDownloadParam {
    #[schemars(description = "Runtime alias as returned by saas_runtime_list (`name`)")]
    pub runtime: String,
    #[schemars(
        description = "Optional local file to write the YAML manifest to (the manifest embeds wpm registry tokens: prefer a file over printing it)"
    )]
    pub save_to: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasManifestUploadParam {
    #[schemars(description = "Runtime alias as returned by saas_runtime_list (`name`)")]
    pub runtime: String,
    #[schemars(description = "Local path of the YAML manifest file to upload")]
    pub file: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasRuntimeVariablesGetParam {
    #[schemars(description = "Runtime alias as returned by saas_runtime_list (`name`)")]
    pub runtime: String,
    #[schemars(
        description = "Optional name of one configuration variable (e.g. artConnection.<pkg>....connectionSettings.portNumber); omit to get them all"
    )]
    pub name: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasRuntimeVariablesSetParam {
    #[schemars(description = "Runtime alias as returned by saas_runtime_list (`name`)")]
    pub runtime: String,
    #[schemars(
        description = "JSON object of variable name -> new value, e.g. {\"artConnection.MyPkg....connectionSettings.portNumber\":\"5432\"}. Names must already exist in the manifest (see saas_runtime_variables_get); an unknown name is ignored by the tenant. The runtime must be restarted to apply them."
    )]
    pub variables: String,
    #[schemars(
        description = "Manifest configuration group the variables belong to (default \"server\")"
    )]
    pub group: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

// ── Control plane: runtime configuration assets ────────────────────────

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasRuntimeConfigListParam {
    #[schemars(
        description = "Runtime alias: \"default\" = Cloud Designtime, \"CloudRuntime\" = Cloud Runtime, or a self-managed runtime alias"
    )]
    pub runtime: String,
    #[schemars(
        description = "Asset type: settings (extended settings watt.*), globalvariable, jms (JMS aliases) or jndi (JNDI aliases)"
    )]
    pub asset_type: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasRuntimeConfigGetParam {
    #[schemars(
        description = "Runtime alias: \"default\" = Cloud Designtime, \"CloudRuntime\" = Cloud Runtime, or a self-managed runtime alias"
    )]
    pub runtime: String,
    #[schemars(description = "Asset type: settings, globalvariable, jms or jndi")]
    pub asset_type: String,
    #[schemars(
        description = "Asset id from saas_runtime_config_list (`assetId`), e.g. watt.server.coder.responseAsXML, a global variable key, a JMS/JNDI alias name"
    )]
    pub asset_id: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasRuntimeConfigSetParam {
    #[schemars(
        description = "Runtime alias. create/update act on the Cloud Designtime (\"default\"; settings may also target CloudRuntime or a self-managed runtime); override applies Designtime-defined global variables / JMS / JNDI aliases to one self-managed runtime."
    )]
    pub runtime: String,
    #[schemars(description = "Asset type: settings, globalvariable, jms or jndi")]
    pub asset_type: String,
    #[schemars(
        description = "Asset id: the extended setting name (watt.*), the JMS/JNDI alias name. Omit for globalvariable (the variables are named inside `properties`)."
    )]
    pub asset_id: Option<String>,
    #[schemars(
        description = "settings: the new value as a string. globalvariable/jms/jndi: JSON array of {\"propertyKey\":...,\"value\":...}, e.g. [{\"propertyKey\":\"globalvariable.MyPkg.url.value\",\"value\":\"https://x\"}] or [{\"propertyKey\":\"aliasName\",\"value\":\"LocalJMS\"}, ...]"
    )]
    pub value: String,
    #[schemars(
        description = "create (new JMS/JNDI alias), update (existing asset, default), or override (per self-managed runtime value of a Designtime asset)"
    )]
    pub mode: Option<String>,
    #[schemars(
        description = "Also push the change to the runtime now (updateRuntime=true). Default false: the value is applied at the next restart or saas_runtime_config_sync."
    )]
    pub sync: Option<bool>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasRuntimeConfigSyncParam {
    #[schemars(
        description = "Runtime alias: \"default\", \"CloudRuntime\" or a self-managed runtime alias"
    )]
    pub runtime: String,
    #[schemars(description = "Asset type: settings, globalvariable, jms or jndi")]
    pub asset_type: String,
    #[schemars(
        description = "Asset id to synchronize (setting name, JMS/JNDI alias). Omit for globalvariable (synchronizes all global variables)."
    )]
    pub asset_id: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasJmsStateParam {
    #[schemars(
        description = "Runtime alias: \"default\", \"CloudRuntime\" or a self-managed runtime alias"
    )]
    pub runtime: String,
    #[schemars(description = "JMS alias name")]
    pub alias: String,
    #[schemars(description = "true to enable, false to disable (applied immediately)")]
    pub enabled: bool,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

// ── Version control (Git) accounts ──────────────────────────────────────

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasGitAccountParam {
    #[schemars(description = "Account display name, e.g. \"githubacc\"")]
    pub display_name: String,
    #[schemars(
        description = "Provider type: github, gitlab, azure or bitbucket (create/update are not supported for Bitbucket)"
    )]
    pub provider: String,
    #[schemars(description = "Git host, e.g. github.com")]
    pub hostname: String,
    #[schemars(description = "Git user name")]
    pub username: String,
    #[schemars(description = "Personal access token of that user")]
    pub access_token: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasGitAccountNameParam {
    #[schemars(description = "Account display name from saas_git_account_list")]
    pub display_name: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

// ── Projects ────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasProjectGetParam {
    #[schemars(description = "Project name (saas_project_list `name`) or uid")]
    pub project: String,
    #[schemars(description = "Also list the collaborators of a private project (default false)")]
    pub include_collaborators: Option<bool>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasProjectDeleteParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(
        description = "true = force the deletion even when the project still holds assets that other projects reference (sends force_delete with the confirmation \"Delete <name>\")"
    )]
    pub force: Option<bool>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasProjectCreateParam {
    #[schemars(
        description = "Project name (letters, digits, _; it becomes the deploy-anywhere package name)"
    )]
    pub name: String,
    #[schemars(description = "Optional description")]
    pub description: Option<String>,
    #[schemars(
        description = "private (default: owner + collaborators) or public (every user of the tenant)"
    )]
    pub visibility: Option<String>,
    #[schemars(
        description = "Optional fixed uid (24 characters, unique): keeps the same uid across environments so publishes map onto this project"
    )]
    pub uid: Option<String>,
    #[schemars(
        description = "Optional external Git repository as JSON {\"gitAccountName\":\"<Git account display name>\",\"pathToRepository\":\"owner/repo\",\"branch\":\"main\"} for a deploy-anywhere project synchronized with your own Git; omit for the platform repository"
    )]
    pub external_git: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasProjectUpdateParam {
    #[schemars(description = "Current project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "New project name (omit to keep it)")]
    pub new_name: Option<String>,
    #[schemars(description = "New description (omit to keep it)")]
    pub description: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasProjectAssetsParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(
        description = "Return the detailed asset descriptions (complete=true) instead of ids/names only. Default false."
    )]
    pub detailed: Option<bool>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasProjectExportParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Local path of the .zip file to write, e.g. /tmp/MyProject.zip")]
    pub save_to: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasProjectShareParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(
        description = "JSON object user -> rights: {\"user@example.com\":{\"read\":true,\"write\":false}, ...}"
    )]
    pub collaborators: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasProjectRevokeParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Comma-separated user names (emails) whose access is revoked")]
    pub users: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasProjectTransferParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "User name (email) of the new owner")]
    pub username: String,
    #[schemars(description = "Keep the previous owner as a collaborator (default true)")]
    pub keep_previous_owner: Option<bool>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasProjectVersionParam {
    #[schemars(
        description = "Project name (saas_project_list `name`); the project must be linked to an external Git repository"
    )]
    pub project: String,
    #[schemars(description = "Current version of the base branch, e.g. 1.0.0")]
    pub current_version: String,
    #[schemars(description = "Version to give the base branch after the release, e.g. 2.0.0")]
    pub new_version: String,
    #[schemars(description = "Include uncommitted (local) changes in the release (default false)")]
    pub include_local_changes: Option<bool>,
    #[schemars(description = "Base branch (default main)")]
    pub base_branch: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasProjectMigrateRepoParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Display name of the Git account (saas_git_account_list)")]
    pub git_account: String,
    #[schemars(description = "Repository path, e.g. owner/repo")]
    pub path_to_repository: String,
    #[schemars(description = "Branch, e.g. main")]
    pub branch: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasProjectImportParam {
    #[schemars(description = "Local path of the project export .zip")]
    pub file: String,
    #[schemars(
        description = "Optional new name for the imported project (needed when a project of the same name but another uid exists; not supported on deploy-anywhere tenants)"
    )]
    pub new_project_name: Option<String>,
    #[schemars(description = "private or public (default: as exported)")]
    pub visibility: Option<String>,
    #[schemars(
        description = "Optional configurations document (file path or JSON text, shape of saas_project_config_export) applied on import: variables, connections, certificates, schedules"
    )]
    pub configurations: Option<String>,
    #[schemars(
        description = "Create a new deployment version and records (default false: version=false)"
    )]
    pub new_version: Option<bool>,
    #[schemars(
        description = "Allow importing from a higher product version into a lower one (default true)"
    )]
    pub force: Option<bool>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

// ── Flow services ───────────────────────────────────────────────────────

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasFlowParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(
        description = "Flow service name as listed by saas_project_assets (e.g. \"createOrder\")"
    )]
    pub flow: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasFlowRunParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Flow service name as listed by saas_project_assets")]
    pub flow: String,
    #[schemars(
        description = "JSON object with the input pipeline of the flow service, e.g. {\"orderId\":\"42\"}. Omit for no input."
    )]
    pub input: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasFlowExportParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Flow service name as listed by saas_project_assets")]
    pub flow: String,
    #[schemars(description = "Local path of the .zip file to write")]
    pub save_to: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasAssetImportParam {
    #[schemars(description = "Target project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Local path of the export .zip to import")]
    pub file: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

// ── Workflows ───────────────────────────────────────────────────────────

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasWorkflowParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(
        description = "Workflow uid as listed by saas_project_assets (e.g. \"fla95fc030gfb181194bb363\")"
    )]
    pub workflow: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasWorkflowRunParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Workflow uid as listed by saas_project_assets")]
    pub workflow: String,
    #[schemars(description = "Optional JSON object passed as the workflow input")]
    pub input: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasWorkflowRunStatusParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Run id returned by saas_workflow_run")]
    pub run_id: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasWorkflowExportParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Workflow uid as listed by saas_project_assets")]
    pub workflow: String,
    #[schemars(description = "Local path of the .zip file to write")]
    pub save_to: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasWorkflowCreateParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Name of the new (blank) workflow")]
    pub name: String,
    #[schemars(description = "Optional description")]
    pub description: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

// ── Project parameters ──────────────────────────────────────────────────

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasParamListParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Optional parameter uid, to get a single parameter")]
    pub param_id: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasParamSetParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(
        description = "Parameter uid to update (from saas_param_list); omit to create a new parameter"
    )]
    pub param_id: Option<String>,
    #[schemars(description = "Parameter name (key)")]
    pub key: String,
    #[schemars(description = "Parameter value")]
    pub value: String,
    #[schemars(description = "Whether a value is mandatory. Default false.")]
    pub required: Option<bool>,
    #[schemars(description = "Store the value as a masked password. Default false.")]
    pub is_password: Option<bool>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasParamDeleteParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Parameter uid (from saas_param_list)")]
    pub param_id: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

// ── Connections (deploy-anywhere / connector accounts) ──────────────────

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasConnectionListParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Optional filter: provider name, e.g. WmSalesforceProvider")]
    pub provider_name: Option<String>,
    #[schemars(description = "Optional filter: connector id")]
    pub connector_id: Option<String>,
    #[schemars(description = "Optional filter: connection name")]
    pub connection_name: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasConnectionSetParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(
        description = "Existing connection name to update; omit to create a new connection"
    )]
    pub name: Option<String>,
    #[schemars(
        description = "Connection JSON: {\"name\":...,\"deployAnywhere\":true,\"sourceMetadata\":{\"connectorId\":...,\"providerName\":...,\"version\":...},\"data\":{\"connectionconfiguration.cr.username\":...,...}}. Copy the shape of an existing connection from saas_connection_list; the data keys are provider specific."
    )]
    pub connection: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasConnectionDeleteParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Connection name")]
    pub name: String,
    #[schemars(
        description = "Connector id (sourceMetadata.connectorID from saas_connection_list)"
    )]
    pub connector_id: Option<String>,
    #[schemars(description = "Provider name (sourceMetadata.providerName)")]
    pub provider_name: Option<String>,
    #[schemars(description = "Connection type (sourceMetadata.connectionType)")]
    pub connection_type: Option<String>,
    #[schemars(description = "Delete even if the connection is in use. Default false.")]
    pub force: Option<bool>,
    #[schemars(description = "true for a deploy-anywhere connection. Default false.")]
    pub deploy_anywhere: Option<bool>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

// ── Flows: creation, migration, invocation, comparison ─────────────────

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasFlowListParam {
    #[schemars(description = "Project name (saas_project_list `name`) or project uid (fl...)")]
    pub project: String,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasFlowCreateParam {
    #[schemars(description = "Target project name (saas_project_list `name`) or uid")]
    pub project: String,
    #[schemars(
        description = "Name of the new flow in the project (letters, digits, _; no folder). It must not exist yet."
    )]
    pub flow_name: String,
    #[schemars(
        description = "deploy_anywhere: a Develop-Anywhere flow of the project's IS package, created with the API key. flow_service is refused: the tenant offers no API-key route to create a classic flow service (create it in the console, or import an export with saas_flow_import)."
    )]
    pub kind: String,
    #[schemars(
        description = "JSON of the service: the answer of node_get on an Integration Server ({\"node\": {...}}), the node itself, or {\"flow\": <ROOT tree>, \"svc_sig\": {\"sig_in\":...,\"sig_out\":...}} in put_node format"
    )]
    pub node_data: String,
    #[schemars(description = "Optional commit message recorded in the project's Git history")]
    pub commit_message: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasFlowMigrateParam {
    #[schemars(
        description = "Full name of the flow service on the Integration Server, e.g. \"orders.api:createOrder\""
    )]
    pub service: String,
    #[schemars(description = "Source IS instance name (omit for the default instance)")]
    pub instance: Option<String>,
    #[schemars(description = "Target SaaS project name (saas_project_list `name`) or uid")]
    pub project: String,
    #[schemars(
        description = "deploy_anywhere: a Develop-Anywhere flow of the project's IS package, created with the API key. flow_service is refused: the tenant offers no API-key route to create a classic flow service (create it in the console, or import an export with saas_flow_import)."
    )]
    pub kind: String,
    #[schemars(
        description = "Name of the flow in the project (default: the service's local name, after ':')"
    )]
    pub flow_name: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasFlowExecuteParam {
    #[schemars(description = "Project name (saas_project_list `name`)")]
    pub project: String,
    #[schemars(description = "Deploy-anywhere flow name (saas_flow_list kind deploy_anywhere)")]
    pub flow: String,
    #[schemars(
        description = "Input pipeline as a JSON object, e.g. {\"name\":\"Alice\"} (default: no input)"
    )]
    pub input: Option<String>,
    #[schemars(
        description = "Runtime to run on (saas_runtime_list `name`); default: the Cloud Designtime"
    )]
    pub runtime: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SaasFlowCompareParam {
    #[schemars(
        description = "Flow service on the Integration Server, e.g. \"orders.api:createOrder\""
    )]
    pub service: String,
    #[schemars(description = "Source IS instance name (omit for the default instance)")]
    pub instance: Option<String>,
    #[schemars(description = "SaaS project name (saas_project_list `name`) or uid")]
    pub project: String,
    #[schemars(description = "Flow name in the project (default: the service's local name)")]
    pub flow: Option<String>,
    #[schemars(
        description = "JSON array of input pipelines to run on both sides, e.g. [{\"name\":\"Alice\"},{\"name\":\"\"},{}]"
    )]
    pub inputs: String,
    #[schemars(
        description = "outputs (default): compare the fields of the IS service's output signature. pipeline: compare every field both sides return."
    )]
    pub compare: Option<String>,
    #[schemars(description = "SaaS tenant name from list_instances (omit for the default tenant)")]
    pub tenant: Option<String>,
}
