# webMethods IS MCP Server -- Technical Reference

## Installation

```bash
npx @wm-mcp-server/cli               # run via npx (no install needed)
npm install -g @wm-mcp-server/cli    # install globally via npm
cargo install wm-mcp-server          # from crates.io (requires Rust)
# or download from https://github.com/cpoder/wm-mcp-server/releases
```

## Configuration

### Single instance (environment variables)

| Variable | Default | Description |
|----------|---------|-------------|
| `WM_IS_URL` | `http://localhost:5555` | IS base URL |
| `WM_IS_USER` | `Administrator` | IS username |
| `WM_IS_PASSWORD` | `manage` | IS password |
| `WM_IS_TIMEOUT` | `30` | HTTP request timeout (seconds) |

### Multiple instances (config file)

Set `WM_CONFIG=/path/to/config.json`:

```json
{
  "instances": {
    "dev": { "url": "http://dev:5555", "user": "Administrator", "password": "manage" },
    "prod": { "url": "http://prod:5555", "user": "Administrator", "password": "secret", "timeout": 60 }
  },
  "default": "dev"
}
```

### SaaS tenants (IBM webMethods Hybrid Integration)

| Variable | Default | Description |
|----------|---------|-------------|
| `WM_SAAS_URL` | - | Tenant URL (`https://<tenant>.<region>.int.ipaas.automation.ibm.com`) |
| `WM_SAAS_API_KEY` | - | API key, sent as `X-INSTANCE-API-KEY` |
| `WM_SAAS_API_KEY_FILE` | - | File with the bare key, or `WM_SAAS_API_KEY=` / `WM_SAAS_URL=` lines |
| `WM_SAAS_TIMEOUT` | `60` | HTTP timeout (seconds) |
| `WM_SAAS_NAME` | `saas` | Tenant name used by the `tenant` parameter |

In a `WM_CONFIG` file: `"saas": {"emea-dev": {"url": "https://...", "api_key_file": "/home/me/.wm-mcp/saas.env", }}, "default_saas": "emea-dev"`.

## Tools Reference (493 tools with a SaaS tenant, 355 without)

### Server & Instances (3)
`list_instances`, `is_status`, `is_shutdown`

### Packages & Namespace (22)
`package_list`, `package_create`, `package_reload`, `package_enable`, `package_disable`, `package_delete`, `package_info`, `package_dependencies`, `package_jar_list`, `package_settings`, `package_compile`, `package_add_depend`, `package_del_depend`, `package_add_startup_service`, `package_remove_startup_service`, `package_jar_delete`, `node_list`, `node_get`, `node_delete`, `node_unlock`, `folder_create`, `install_jars`

### Flow Services (5)
`flow_service_create`, `put_node`, `service_invoke`, `document_type_create`, `mapset_value`

`put_node` keeps the stored properties of an existing service that the payload does not restate (putNode would reset auditoption to Never), applies `stateless` / `caching` / `retry_*` / `allowedHTTPMethods` through `serviceInfoSet` (putNode ignores them), and reads large definitions from `node_data_file` (one node or an ordered array; stdio, or HTTP with `WM_ALLOW_LOCAL_FILES=true`).

### Java Services (2)
`java_service_create`, `java_service_get`

`java_service_create` creates or updates a Java service: method body (or `body_file`), imports, the folder's shared code, inputs/outputs in a short form (`{name, type: string|object|record|document, dim, fields, ref}`), then compiles with javac through `wm.server.ns:putSource`. IS keeps one Java class per folder: imports and shared code are folder-wide, imports are only added, and a sibling that does not compile breaks the whole folder. A javac failure comes back as an error with the diagnostics and the previous source is put back. `put_node` also creates Java services (svc_type `java`, `svc_subtype` defaulted: without it every compile of the folder fails).

### FSL Generation (3)
`dsl_validate`, `fsl_deploy`, `fsl_extract`

### Flow Debugging (7)
`flow_debug_start`, `flow_debug_execute` (stepOver/stepIn/stepOut/resume/stop), `flow_debug_close`, `flow_debug_insert_breakpoints`, `flow_debug_remove_all_breakpoints`, `flow_debug_set_pipeline`, `flow_debug_stop_service`

### Unit Testing & Mocking (14)
`test_suite_create`, `test_suite_list`, `test_suite_get`, `test_run`, `test_check_status`, `test_report`, `test_text_report`, `test_junit_report`, `mock_load`, `mock_clear`, `mock_clear_all`, `mock_list`, `mock_suspend`, `mock_resume`

Authors and runs Unit Test Framework suites (ex-WmTestSuite) through the `WmUnitTestManager` package. `test_suite_create` writes the same files Designer's plugin produces -- `resources/test/setup/<suite>.xml` plus IDataXMLCoder pipeline files under `resources/test/data/<suite>/` -- from a JSON description of the test cases (input/expected pipelines, JXPath field assertions, expected exceptions, mocks by pipeline / alternate service / exception, `record` mode that snapshots a live invocation like Designer's "Generate Tests"); Designer opens the result and `mode=append` adds cases to Designer-made suites. Files go to the filesystem when the IS packages directory is reachable, otherwise through `pub.file:stringToFile` (needs the directory in `watt.server.file.canWritePaths`). Reference: resource `wm://docs/unit-test-reference`. `test_text_report` / `test_junit_report` return the reports as raw text / JUnit XML (the `<properties>` block is stripped unless `include_properties` is true). Mock scopes are `server` (default, the only one that persists across MCP calls since every call is a new IS session), `user` and `session`; `global` is accepted as an alias of `server`.

### Document Type Generation (5 + 2 SAP)
`doctype_gen_from_json`, `doctype_gen_from_json_schema`, `doctype_gen_from_xsd`, `doctype_gen_from_xml`, `doctype_gen_from_dtd`, `sap_idoc_doctype_create`, `sap_rfc_doctype_create`

### Namespace Dependencies (6)
`ns_dep_get_dependents`, `ns_dep_get_references`, `ns_dep_get_unresolved`, `ns_dep_search`, `ns_dep_refactor_preview`, `ns_dep_refactor`

`ns_dep_get_dependents` answers `safe_to_delete` for a node or a whole folder (only users outside it count); `ns_dep_get_unresolved` scans a package, folder or node for references to missing nodes and undefined global variables (each reported once, where it lives; IS's false positives on `%var%` substitutions sorted out; `summary` mode); `ns_dep_refactor` renames or moves a node and rewrites every reference to it (INVOKE targets, signature document references, typed map paths), then verifies.

### Flat File Schemas (4)
`flatfile_schema_save`, `flatfile_dictionary_create`, `flatfile_schema_get`, `flatfile_schema_delete`

### Package Marketplace (7)
`marketplace_search`, `marketplace_package_info`, `marketplace_package_tags`, `marketplace_package_git`, `marketplace_categories`, `marketplace_registries`, `marketplace_install`

### Ports / Listeners (8)
`port_list`, `port_factory_list`, `port_get`, `port_add`, `port_update`, `port_enable`, `port_disable`, `port_delete`

### URL Aliases (5)
`url_alias_list`, `url_alias_add`, `url_alias_get`, `url_alias_delete`, `url_alias_update`

### Adapter Connections (7)
`adapter_type_list`, `adapter_connection_list`, `adapter_connection_create`, `adapter_connection_enable`, `adapter_connection_disable`, `adapter_connection_metadata`, `adapter_connection_state`

### Adapter Services & Metadata (10)
`adapter_service_create`, `jdbc_custom_sql_create`, `jdbc_batch_insert_create`, `adapter_service_get`, `adapter_service_update`, `adapter_service_template_list`, `adapter_service_template_metadata`, `adapter_resource_domain_lookup`, `adapter_listener_list`, `adapter_listener_create`, `adapter_listener_enable`, `adapter_listener_disable`

### Adapter Notifications (3)
`adapter_notification_list`, `adapter_notification_create_polling`, `adapter_notification_create_listener_based`

### Streaming / Kafka (18)
`streaming_connection_list`, `streaming_connection_create`, `streaming_connection_enable`, `streaming_connection_disable`, `streaming_connection_delete`, `streaming_connection_test`, `streaming_provider_list`, `streaming_event_source_list`, `streaming_event_source_create`, `streaming_event_source_delete`, `streaming_trigger_list`, `streaming_trigger_create`, `streaming_trigger_update`, `streaming_trigger_delete`, `streaming_trigger_enable`, `streaming_trigger_disable`, `streaming_trigger_suspend`, `streaming_send_events`

### JNDI Providers (6)
`jndi_alias_list`, `jndi_alias_get`, `jndi_alias_set`, `jndi_alias_delete`, `jndi_test_lookup`, `jndi_template_list`

### JMS Messaging (14)
`jms_connection_list`, `jms_connection_create`, `jms_connection_update`, `jms_connection_delete`, `jms_connection_enable`, `jms_connection_disable`, `jms_trigger_report`, `jms_trigger_create`, `jms_trigger_update`, `jms_trigger_delete`, `jms_trigger_enable`, `jms_trigger_disable`, `jms_trigger_suspend`, `jms_destination_list`

### MQTT Messaging (12)
`mqtt_connection_list`, `mqtt_connection_create`, `mqtt_connection_update`, `mqtt_connection_delete`, `mqtt_connection_enable`, `mqtt_connection_disable`, `mqtt_trigger_report`, `mqtt_trigger_create`, `mqtt_trigger_delete`, `mqtt_trigger_enable`, `mqtt_trigger_disable`, `mqtt_trigger_suspend`

### Pub/Sub Triggers (9)
`trigger_report`, `trigger_create`, `trigger_delete`, `trigger_get_properties`, `trigger_set_properties`, `trigger_suspend`, `trigger_processing_status`, `trigger_retrieval_status`, `trigger_stats`

### Messaging Connections & Publish (11)
`messaging_connection_list`, `messaging_connection_create`, `messaging_connection_delete`, `messaging_connection_enable`, `messaging_connection_disable`, `messaging_publishable_doctypes`, `messaging_csq_count`, `messaging_csq_clear`, `messaging_publish`, `messaging_publish_and_wait`, `messaging_deliver`

### Scheduler (10)
`scheduler_state`, `scheduler_task_list`, `scheduler_task_get`, `scheduler_task_add`, `scheduler_task_update`, `scheduler_task_cancel`, `scheduler_task_suspend`, `scheduler_task_resume`, `scheduler_pause`, `scheduler_resume`

### Users & Access (21)
`user_list`, `user_add`, `user_delete`, `user_set_disabled`, `user_disabled_list`, `group_list`, `group_add`, `group_delete`, `group_change`, `acl_list`, `acl_add`, `acl_delete`, `acl_assign`, `acl_get_nodes`, `acl_get_default_access`, `acl_set_default_access`, `account_locking_get`, `account_locking_update`, `account_locking_reset`, `account_locked_list`, `account_unlock`

### JDBC Connection Pools (8)
`jdbc_pool_list`, `jdbc_pool_add`, `jdbc_pool_update`, `jdbc_pool_delete`, `jdbc_pool_test`, `jdbc_pool_restart`, `jdbc_driver_list`, `jdbc_function_list`

### Global Variables & Configuration Variables (6)
`global_var_list`, `global_var_get`, `global_var_add`, `global_var_edit`, `global_var_remove`, `config_variables_get`

### Server Monitoring & Admin (15)
`server_health`, `server_stats`, `server_settings`, `server_extended_settings`, `server_service_stats`, `server_thread_dump`, `server_session_list`, `server_license_info`, `server_log`, `server_circuit_breaker_stats`, `server_thread_interrupt`, `server_thread_kill`, `server_session_kill`, `server_ssl_cache_clear`, `ip_access_change_type`

### Remote Servers (4)
`remote_server_list`, `remote_server_add`, `remote_server_delete`, `remote_server_test`

### Auditing (7)
`audit_logger_list`, `audit_logger_get`, `audit_logger_update`, `audit_logger_enable`, `audit_logger_disable`, `service_audit_get`, `service_audit_set`

### OAuth (9)
`oauth_settings_get`, `oauth_settings_update`, `oauth_client_list`, `oauth_client_register`, `oauth_client_delete`, `oauth_scope_list`, `oauth_scope_add`, `oauth_scope_remove`, `oauth_token_list`

### Web Services / REST / OpenAPI (13)
`ws_provider_endpoint_list`, `ws_consumer_endpoint_list`, `ws_wsdl_get`, `ws_consumer_endpoint_add`, `ws_provider_endpoint_add`, `ws_consumer_endpoint_delete`, `ws_provider_endpoint_delete`, `ws_connector_refresh`, `rest_resource_list`, `openapi_doc_get`, `openapi_generate_provider`, `openapi_generate_consumer`, `openapi_refresh_provider`

### SFTP (9)
`sftp_server_list`, `sftp_server_get`, `sftp_server_create`, `sftp_server_delete`, `sftp_test_connection`, `sftp_user_list`, `sftp_user_get`, `sftp_user_create`, `sftp_user_delete`

### HTTP Proxy (6)
`proxy_list`, `proxy_get`, `proxy_create`, `proxy_delete`, `proxy_enable`, `proxy_disable`

### JWT (6)
`jwt_issuer_list`, `jwt_issuer_get`, `jwt_issuer_add`, `jwt_issuer_delete`, `jwt_settings_get`, `jwt_settings_update`

### Quiesce Mode (3)
`quiesce_status`, `quiesce_enable`, `quiesce_disable`

### Health Indicators (3)
`health_indicators_list`, `health_indicator_get`, `health_indicator_change`

### Alerts (3)
`alert_status`, `alert_enable`, `alert_disable`

### IP Access Control (4)
`ip_access_list`, `ip_access_add`, `ip_access_delete`, `ip_access_change_type`

### Password Policy (2)
`password_policy_get`, `password_policy_update`

### Security & Keystore (4)
`keystore_list`, `truststore_list`, `security_settings_get`, `security_settings_update`

### Cache Manager (6)
`cache_manager_list`, `cache_manager_get`, `cache_manager_create`, `cache_manager_update`, `cache_manager_delete`, `cache_reset`

### SAML (3)
`saml_issuer_list`, `saml_issuer_add`, `saml_issuer_delete`

### LDAP (4)
`ldap_settings_get`, `ldap_server_add`, `ldap_server_edit`, `ldap_server_delete`

### Logger Configuration (5)
`logger_list`, `logger_get`, `logger_update`, `logger_server_config_get`, `logger_server_config_update`

### Outbound Passwords (3)
`outbound_password_store`, `outbound_password_retrieve`, `outbound_password_remove`

### Port Access Control (6)
`port_access_list`, `port_access_get`, `port_access_add_nodes`, `port_access_delete_node`, `port_access_set_type`, `port_access_reset`

### Enterprise Gateway (7)
`egw_rules_list`, `egw_dos_get`, `egw_dos_update`, `egw_denied_ip_list`, `egw_rule_add`, `egw_rule_delete`, `egw_rule_update`

### WebSocket (4)
`websocket_sessions_by_port`, `websocket_close_session`, `websocket_endpoint_create`, `websocket_broadcast`

### IBM webMethods Hybrid Integration -- SaaS (135, listed only when a tenant is configured)
- **Tenant & identity**: `saas_status`, `saas_api_call`, `saas_user_me`
- **Projects & lifecycle**: `saas_project_assets`, `saas_project_create`, `saas_project_delete`, `saas_project_deploy`, `saas_project_deployment_list`, `saas_project_export`, `saas_project_get`, `saas_project_import`, `saas_project_list`, `saas_project_migrate_repo`, `saas_project_publish`, `saas_project_revoke`, `saas_project_share`, `saas_project_sync`, `saas_project_transfer`, `saas_project_update`, `saas_project_version_create`
- **Flows (flow services & deploy-anywhere flows)**: `saas_flow_compare_with_is`, `saas_flow_create`, `saas_flow_create_from_fsl`, `saas_flow_delete`, `saas_flow_execute`, `saas_flow_export`, `saas_flow_fsl_get`, `saas_flow_import`, `saas_flow_invoke`, `saas_flow_list`, `saas_flow_logs_download`, `saas_flow_migrate_from_is`, `saas_flow_restart`, `saas_flow_signature`, `saas_fsl_validate`
- **Workflows, webhooks, triggers**: `saas_trigger_delete`, `saas_trigger_list`, `saas_webhook_list`, `saas_webhook_regenerate`, `saas_webhook_set_auth`, `saas_workflow_create`, `saas_workflow_delete`, `saas_workflow_execution_logs`, `saas_workflow_execution_payload`, `saas_workflow_export`, `saas_workflow_get`, `saas_workflow_import`, `saas_workflow_list`, `saas_workflow_restart`, `saas_workflow_retry_settings`, `saas_workflow_run`, `saas_workflow_run_status`, `saas_workflow_set_enabled`
- **Monitoring & alert rules**: `saas_alert_rule_delete`, `saas_alert_rule_list`, `saas_alert_rule_set`, `saas_alert_rule_set_enabled`, `saas_audit_logs_download`, `saas_monitor_execution_log`, `saas_monitor_logs_download`, `saas_monitor_summary`
- **Configuration (parameters, variables, vault, schedules, reference data, certificates, packages)**: `saas_certificate_delete`, `saas_certificate_list`, `saas_package_add`, `saas_package_delete`, `saas_package_list`, `saas_package_update`, `saas_param_delete`, `saas_param_list`, `saas_param_set`, `saas_project_config_export`, `saas_project_config_import`, `saas_project_variable_delete`, `saas_project_variable_list`, `saas_project_variable_set`, `saas_project_variable_sync`, `saas_refdata_delete`, `saas_refdata_list`, `saas_refdata_set`, `saas_schedule_control`, `saas_schedule_delete`, `saas_schedule_list`, `saas_schedule_set`, `saas_vault_delete`, `saas_vault_list`, `saas_vault_set`, `saas_vault_sync`
- **Connections & accounts**: `saas_account_config_update`, `saas_account_delete`, `saas_account_list`, `saas_connection_delete`, `saas_connection_get`, `saas_connection_list`, `saas_connection_set`, `saas_connector_account_list`
- **APIs & events**: `saas_listener_list`, `saas_rest_api_invoke`, `saas_rest_api_list`, `saas_rest_api_swagger`
- **Client applications, ingresses, deploy-anywhere services (public bulk API; served once the tenant backend is deployed)**: `saas_client_application_credentials`, `saas_client_application_delete`, `saas_client_application_list`, `saas_client_application_set`, `saas_dada_service_list`, `saas_ingress_delete`, `saas_ingress_list`, `saas_ingress_set`
- **Git accounts**: `saas_git_account_create`, `saas_git_account_delete`, `saas_git_account_list`, `saas_git_account_update`, `saas_git_account_validate`
- **Hybrid control plane: runtimes, configuration, security stores**: `saas_runtime_config_get`, `saas_runtime_config_list`, `saas_runtime_config_set`, `saas_runtime_config_sync`, `saas_runtime_deregister`, `saas_runtime_disable`, `saas_runtime_enable`, `saas_runtime_get`, `saas_runtime_jms_state`, `saas_runtime_list`, `saas_runtime_manifest_download`, `saas_runtime_manifest_upload`, `saas_runtime_pair`, `saas_runtime_ping`, `saas_runtime_register`, `saas_runtime_replica_delete`, `saas_runtime_store_create`, `saas_runtime_store_delete`, `saas_runtime_store_entry`, `saas_runtime_store_entry_delete`, `saas_runtime_store_list`, `saas_runtime_store_set_default`, `saas_runtime_store_upload`, `saas_runtime_update`, `saas_runtime_variables_get`, `saas_runtime_variables_set`

Tenant configuration: `WM_SAAS_URL`, `WM_SAAS_API_KEY` / `WM_SAAS_API_KEY_FILE`, `WM_SAAS_TIMEOUT`, `WM_SAAS_NAME`, or a `"saas"` section in the `WM_CONFIG` file. The server uses the API key (IBM SaaS Console > instance > API Keys) and nothing else: the public REST APIs, the control plane and the tenant's API-key edge routes. Deploy-anywhere flows are created, executed, compared with the source Integration Server and read back as FSL with the key alone. What the tenant offers only to its web console (creating classic flow services, REST API definitions, listeners, messaging, runtime restart) is not a tool, and the public ingress / client-application / sync routes wait for the tenant backend; `SAAS_API_GAP.md` at the repository root documents all of it for IBM. Reference: resource `wm://docs/saas-reference`.

## Prompts Reference (9 interactive wizards)

| Prompt | What it guides you through |
|---|---|
| `setup_jdbc_connection` | JDBC connection + interactive table/column browsing + adapter service creation |
| `setup_kafka_streaming` | Kafka connection alias + event specification + trigger |
| `setup_jms_connection` | JNDI provider + JMS connection + trigger (including JAR installation guidance) |
| `setup_mqtt_connection` | MQTT connection + trigger subscription |
| `setup_sap_connection` | SAP adapter connection + optional listener |
| `setup_scheduled_task` | Schedule a service (once, repeating, or complex) |
| `setup_rest_api` | Expose services via OpenAPI or import an external API spec |
| `setup_user_management` | Create users, groups, ACLs, manage access control |
| `setup_oauth` | Register OAuth clients, create scopes, configure OAuth settings |

## Servers that restrict administration services

Recent Integration Servers (12.1 fixes, webMethods Edge Runtime) ship a
`restrictedServices.cnf`: about sixty administration services, such as
`wm.server.services:serviceAdd` and `wm.server.access:userList`, answer HTTP 401
`[ISS.0084.9018] Access to the ... service is restricted` to every direct call,
administrators included. The tools go through `wm.server.ns:makeNode` and the
Administrator API (`/admin/...`) instead, with the same answers, so no server
change is needed. Three things have no other route:

| Tool | Service to allow |
|---|---|
| `server_session_kill` | `wm.server.admin:killSession` |
| `account_locked_list` | `wm.server.access:listLockedAccounts` |
| `outbound_password_remove` | `pub.security.outboundPasswords:removePassword` |

and `saml_issuer_add` needs `wm.server.saml:addIssuer` when the issuer is a URL,
which the Administrator API refuses. To allow a service, add its full name to
`restrictedServices.allow` (comma-separated) in `application.properties`, or remove
it from `restrictedServices.cnf`, then restart the server.

The same list applies to your own packages: a flow that calls one of these
services directly is refused too. `GET /admin/service/restricted/<package>` on the
server lists the ones a package uses.

## Prerequisites for specific features

| Feature | Requirement |
|---|---|
| JMS (ActiveMQ, etc.) | Provider client JARs in `WmART/code/jars/static/` + IS restart |
| Kafka streaming | Kafka client JARs in `WmStreaming/code/jars/static/` (included in IS 11.x) |
| MQTT | No additional JARs needed (built into IS) |
| JDBC adapters | JDBC driver JARs in IS classpath (IS ships with DataDirect drivers) |
| SAP adapters | SAP JCo libraries installed |
| SAP doc type gen | Active SAP connection required |
| OPC UA adapters | OPC UA JARs installed |
| Marketplace install | MCP server needs filesystem access to IS packages directory |
| Unit testing | `WmUnitTestManager` package installed and enabled, plus the Unit Test Framework client JARs in `<IS_HOME>/common/lib/testsuite/` (installed with Designer; on a Linux-only IS copy the 9 JARs from a Designer installation, otherwise `test_run` fails with `common/lib/testsuite does not exist` and field assertions with `NoClassDefFoundError com.wm.ps.jxpath`) |
