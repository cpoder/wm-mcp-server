# IBM webMethods Hybrid Integration -- API-key coverage and gaps

**Scope.** `wm-mcp-server` drives an IBM webMethods Hybrid Integration tenant (webMethods
Integration) with the instance API key (`X-INSTANCE-API-KEY`) **only**. The web console's own
session routes (`/integration/rest/...` with cookies, `/enterprise/v1/...`) are not used. This
document records, for every capability the console offers, whether an API-key route exists on
the tenant today, whether the public API layer already knows a route whose backend is not
deployed yet, and what is still missing, so the remaining gap can be raised with IBM R&D.

**Evidence.** An IBM-hosted development tenant (EMEA region, webMethods Integration 12.x),
2026-10-16. Sources: the OpenAPI documents published on developers.webmethods.io (Projects,
Runtimes, Tenant Configuration, Monitoring 12.0.0 and the deprecated 11.2.1 `WMIO *` set), the
IBM documentation (SSGOVO, SSC74RW_saas), IBM's public CI/CD framework for webMethods.io
(`IBM/webmethods-io-int-cicd`, which moves every asset through the public API), the route table
of the tenant's public API service, the routes the public console JavaScript calls (read from
`https://<tenant>/bundle-min-<cache_tag>.js`, no session used), and the edge routes used by
IBM's VS Code extension for webMethods (API key only). Every verdict is a live probe on the
tenant with a personal API key; the 135 `saas_*` tools of the server cover every "works" row.

## Status check 2026-11-28

- **Creating or updating a classic flow service with the API key is still impossible.** No route was added: `POST|PUT /apis/v1|v2/rest/projects/{p}/flows[/{f}]` answer 404 `API_000`; the API service code (v12.0.9) adds no flow-service route; `POST .../edge/flow` (`createOrUpdateOriginFlowService`) still creates deploy-anywhere flows only.
- Changed on the tenant: `fsl/convert` and deploy-anywhere delete now work; FSL read-back takes the project name instead of the uid; `fsl/validate` and `flow-signature` answer.
- Merged in the API service but not deployed on the test tenant (404): workflow creation from a schema (`POST|PATCH /apis/v1/rest/tool/project/{p}/workflow[/{uid}[/validate]]`), client-application clone, connector action/trigger describe.
- The public developer portal `developers.webmethods.io` is retired (every route answers 410 "Invalid Tenant developers").

## 1. Summary

| Capability | API key today | Route | Status |
|---|---|---|---|
| Projects: list, get, create, update, delete, share, revoke, transfer, export, import, publish, deploy, deployments, versions, repo migration | works | `/apis/v1/rest/projects...`, `/apis/v2/rest/projects/{p}/migrate`, `/integration/rest/external/v1/ut-flow/edge/{p}/version` | verified |
| Flow services: export, import, delete, run without input | works | `/apis/v1/rest/projects/{p}/flows/{f}/...` (proxied to `/integration/rest/external/v1/ut-flow/export|import|delete`) | `run` ignores its body |
| Flow services: invoke with input | partial | `POST /integration/rest/external/integration/run/development/{uid}/{flow}` | only after the "Invoke over HTTP" switch is set in the console |
| Flow services: **create or update the flow tree** | **no** | console `POST /integration/rest/ut-flow/flowservice/{uid}/{flow}` | **gap 1**: the external API only has export / import / delete, and `flow-import` refuses any package that is not IBM-signed ("The zip file is not valid because it is either modified...") |
| Flow services: **enable "Invoke over HTTP"** | **no** | console `PUT /integration/rest/ut-flow/flow/export/{flow}?projectName={uid}` | **gap 2** |
| Flow services: test run on the Cloud Designtime | **no** | console `POST /integration/rest/assembly/run/{flow}?projectName={uid}` | **gap 3** (HTTP invocation covers it once the switch is on) |
| Flow services: read the definition back | partial | `saas_flow_export` zip (`flow.xml`, `node.ndf`) | export only |
| Deploy-anywhere flows: list, create | works | `GET /integration/rest/external/v1/ut-flow/flows/{uid}`, `POST .../edge/flow` | verified |
| Deploy-anywhere flows: **execute** (Cloud Designtime or a runtime) | **works** | `POST /integration/rest/api/edge/flow/execute/{uid}/{flow}` (+ `?agentGroup=&agentID=`), JSON or XML input, answer `{result: pipeline}` | verified: the IS -> SaaS migration is now compared end to end with the API key (`saas_flow_compare_with_is`, 3/3 identical) |
| Deploy-anywhere flows: read back as FSL | works | `GET /integration/rest/external/v1/ut-flow/edge/flow/fsl/{project name}/{flow}` | verified; since 2026-11 the project NAME is required (a uid fails with an NPE "FlowSvcImpl.getFlowRoot() ... node is null"), the opposite of 2026-10 |
| Deploy-anywhere flows: delete | **works** (since 2026-11) | `DELETE .../edge/flow/{uid}/{flow}` (IDE route) | verified 2026-11-28 by project uid; the name fails ("projectAlias is null"); was 405 in 2026-10 |
| FSL to flow JSON conversion | **works** (since 2026-11) | `POST .../edge/flow/fsl/convert` `{fslText}` (used by IBM's own agent tooling) | verified 2026-11-28 on the tenant's own read-back (`status: SUCCESS`, `flowJson`); a minimal hand-written service still fails with an NPE |
| Deploy-anywhere flows: create from FSL | **works** (since 2026-11) | `fsl/validate` + `fsl/convert` + `POST .../edge/flow` | verified 2026-11-28 end to end (create, FSL read-back, execute, delete) -- wm-mcp-server `saas_flow_create_from_fsl` |
| Reference data: list / get | **regressed** (2026-11) | `GET /apis/v1/rest/projects/{p}/referencedata[/{name}]` answers `{"output": {}}` although the data exists; the editor route `GET .../ut-flow/referencedata/{uid}[/{name}]` (now `{wmio: [...], daf: {}}`) has it | the public layer does not map the response flattened in BIC-71029; wm-mcp-server falls back to the editor route |
| FSL validation | works | `POST .../edge/flow/fsl/validate` `{fslText}` | `{status, errorCount, validationErrors["Line l:c - msg"]}` |
| Flow services: read the signature | works | `GET .../ut-flow/flow-signature/{uid}/{flow}` (`daf-signature` for deploy-anywhere) | verified on a classic flow service |
| Workflows: list, get, create (blank), activate, deactivate, run, status, logs, payload, restart, retry settings, export, import, delete | works | `/apis/v1|v2/rest/...` | verified |
| Webhooks, triggers | works | `/apis/v1/rest/projects/{p}/webhook-flows...`, `/trigger-flows`, `/triggers/{uid}`, `/workflow/triggers` | verified |
| Monitoring: execution summary and log, workflow log export, audit log export, flow-service log export | works | `/apis/v1/rest/monitor/...`, `/integration/rest/api/v1/projects/flowservice/execution/logs/download` | flow-service export takes query parameters, not the documented JSON body |
| Alert rules | works | `/apis/v1/rest/configurations/alert-rules` | a rule needs a recipient and starts inactive |
| Parameters, variables, vault, schedules, reference data, certificates, packages, configurations export/import | works | `/apis/v1|v2/rest/projects/{p}/configurations/...`, `/apis/v1/rest/configurations/variables` | `.../variables/sync` answers 404 at both the API layer and the backend |
| Connections, workflow accounts, connector accounts, Git accounts, users (`/users/me`), roles | works | `/apis/v1/rest/...` | verified |
| Runtimes: register, pair, enable, disable, ping, deregister, replicas, manifest, configuration assets, security stores | works | `/apis/v1/rest/control-plane/runtimes...` | verified |
| Runtimes: restart, detailed status, diagnostics, share, metadata, password regeneration | **no** | console `/integration/rest/edge/runtimes/{agentID}/restart`, `/status`, `/instances/status`, `/integration/rest/runtimes/{id}/access`, `/secret/reset` | **gap 6** |
| Deploy anywhere: sync a project to its runtimes | API layer only | `POST /apis/v2/rest/projects/{p}/sync` -> backend `POST /integration/rest/projects/{p}/sync` | **backend answers 404 (ORIGIN_4003)** on this tenant -- gap 7a |
| Deploy anywhere: map runtimes to a project, regenerate mappings, virtual runtimes | **no** | console `/integration/rest/projects/{name}/runtimes/bulk-map`, `/regenerate-mappings`, `/integration/rest/dada/projects/{name}/virtual-runtimes` | gap 7b |
| REST / SOAP API definitions: list | works | `GET /apis/v1/rest/projects/{p}/apis?type=rest|soap` | verified (undocumented) |
| REST API: Swagger document, invocation | works | `GET /integration/rest/api/rad/development/{uid}/{api}/swagger.json`, `<method> /integration/restv2/development/{uid}/{api}/{resource}` | published APIs only |
| REST / SOAP API definitions: create, update, delete, access network | **no** | console `/integration/rest/rad...`, `/integration/rest/wsd...` (§3.1) | **gap 8**; moving an API between projects / tenants works through project export + import |
| Listeners: list with state | works | `GET /apis/v1/rest/projects/{p}/assets?complete=true` | verified |
| Listeners: enable / disable, create, delete, notifications | **no** | console `/integration/rest/adapters/listeners...`, `/integration/rest/streaming/listener...` | **gap 9** |
| Messaging: destinations, subscribers, triggers | **no** | console `/integration/rest/messaging/...`, `/enterprise/v1/messaging/subscriber`, `/integration/rest/streaming/triggers` | **gap 9** |
| Client applications: list, create, update, delete, credentials | API layer only | `GET/POST/PATCH/DELETE /apis/v1/rest/configurations/clientApplications`, `POST .../manage-credentials` -> backend `/integration/rest/configurations/clientApplications...`, `/integration/rest/dada/client-applications/credentials/bulk` | **backend answers 404 (IC_1118 / IC_1119)** on this tenant -- gap 10 |
| Ingresses: list, create, delete | API layer only | `GET/POST/DELETE /apis/v1/rest/configurations/clientApplications/ingresses` -> backend `/integration/rest/dada/client-applications/ingresses/bulk` | backend answers 404 -- gap 10 |
| Deploy-anywhere services catalogue (for ingresses) | API layer only | `GET /apis/v1/rest/dada/services` -> backend `/integration/rest/dada/assets/services` | API layer answers "API Not Found" on this tenant -- gap 10 |
| MCP tools (expose flow services / workflows to AI agents) | **no** | console `/integration/rest/mcp/...` | gap 11 |

The 135 `saas_*` tools wrap every "works" row and the "API layer only" rows (they pass the
tenant's answer on, with a message naming the backend code). The "no" rows are the request to
R&D; the "API layer only" rows are a request to deploy the backend that the public API already
expects.

## 2. What the gaps block

1. **Flow service authoring (gaps 1-3).** A classic flow service cannot be created, updated or
   switched to HTTP invocation through the API. Only deploy-anywhere flows can be authored by an
   automation; for them the whole cycle now works with the API key (create, execute, compare,
   read back as FSL), delete excepted.
2. **Deploy-anywhere lifecycle (gaps 4, 5, 7).** Delete and FSL conversion are not served by
   this tenant version although IBM's own IDE and agent tooling call them. Project sync has a
   public route but no backend; runtime mapping and virtual runtimes stay console-only, so an
   automated deployment to an edge runtime cannot finish without a person.
3. **API exposure (gap 8).** REST and SOAP APIs can be listed, read (Swagger) and invoked but
   not defined, published or deleted through the API. The console does it with one JSON document
   (§3.1); the CI/CD framework moves APIs with project export / import.
4. **Events (gap 9).** Listener states, listener notifications, messaging destinations,
   subscribers and messaging triggers are configured in the console only; the API exposes a
   read-only view through the assets listing.
5. **Ingress (gap 10).** The public bulk API for client applications, credentials and ingresses
   exists in the API layer; its backend is not deployed on this tenant, so exposing a
   deploy-anywhere asset to an external client application still needs the console.
6. **Runtime operations (gap 6).** Restart, detailed replica status, diagnostics and password
   regeneration are console-only, so an automation that changes a security store or an ingress
   cannot finish the required restart.

## 3. Console contracts observed (what an API-key equivalent should carry)

Routes and payload shapes read from the console code; listed so that R&D can mirror them under
`/apis/v1/rest/...` or accept the API key on them. The MCP server never calls them.

### 3.1 REST API definitions (`/integration/rest/rad`, deploy-anywhere: `/integration/rest/dada/rad`)

- `GET /integration/rest/rad?projectName={uid}&stageName=stage00` -> `{rads: [...]}`.
- `GET /integration/rest/rad/{name}?projectName={uid}` -> `serviceData` document:
  `node_nsName` (`fld_<tenant>_stage00.projects.<uid>.rad:<name>`, or `project.<project>.rad:<name>`),
  `is_public`, `generalInfo` (basePath `/integration/restv2/development/<uid>/<name>`, swagger
  URLs), `appInfo` (appVersion, title, contact, license), `isSwaggerFirst`,
  `restResources[] {path, operations[] {integrationType "flow", nsName <flow service>,
  operationType, parameters[], responses[] {statusCode, description, returnOutput}}}`,
  `apiType "Swagger 2.0"`.
- `POST /integration/rest/rad?creationMethod=INTEGRATION_FIRST|SWAGGER_FIRST|OPENAPI3_FIRST&projectName={uid}`,
  multipart part `inputData` = `{"integration":{"serviceData":<document>}}` (+ `swaggerFile`);
  `PUT /integration/rest/rad?projectName={uid}` with the same JSON document for updates;
  `DELETE /integration/rest/rad/{name}?stageName=stage00&isSwaggerFirst=false&projectName={uid}`;
  `PUT /integration/rest/rad/accesssettings?projectName={uid}`
  `{"integration":{"serviceData":{"restAPIDescriptors":[{"node_nsName","isPublic","isPrivate"}]}}}`.

### 3.2 Flow services (`/integration/rest/ut-flow`)

- `POST /integration/rest/ut-flow/flowservice/{uid}/{flow}` body `{displayName, flowName,
  flowJson (string), containsErrors, svc_sig, gitCommitMessage, svc_in_validator_options,
  svc_out_validator_options, auditoption, cache}` -- the same document the external
  `POST /integration/rest/external/v1/ut-flow/edge/flow` accepts for deploy-anywhere flows
  (`projectName`, `edgeServer` added). Exposing this document under the external API would close
  gap 1.
- `PUT /integration/rest/ut-flow/flow/export/{flow}?projectName={uid}`
  `{"integration":{"serviceData":{"stages":[{"stageName":"stage00","markExportable":true,"isPrivate":false}]}}}`
  = the "Invoke over HTTP" switch.
- `POST /integration/rest/assembly/run/{flow}?projectName={uid}` (IDataXMLCoder body) = Run.
- `GET /integration/rest/ut-flow/flowservice/{uid}/{flow}` = the flow document.

### 3.3 Deploy anywhere (`/integration/rest/dada`, `/integration/rest/edge`)

- `POST /integration/rest/dada/projects/{name}/sync/runtimes?async=false {"runtimes":[alias]}`
  (verified 2026-10-08 with a session). The public `POST /apis/v2/rest/projects/{p}/sync`
  expects `POST /integration/rest/projects/{p}/sync` on the runtime service, absent here.
- `/integration/rest/projects/{name}/runtimes` (GET), `/runtimes/bulk-map` (POST),
  `/runtimes/bulk-delete` (DELETE), `/runtimes/regenerate-mappings` (GET),
  `/integration/rest/dada/projects/{name}/virtual-runtimes` (GET/POST/PUT/DELETE),
  `POST /integration/rest/edge/runtimes/{agentID}/restart`, `GET .../{agentID}/status`,
  `GET .../{agentID}/instances/status`, `DELETE /integration/rest/edge/flow/{uid}/{flow}`.

### 3.4 Client applications and ingresses

Public bulk API (already in the API layer, backend missing on this tenant):
`POST /apis/v1/rest/configurations/clientApplications {clientApplications:[{name, display_name,
description, network_type PUBLIC|PRIVATE|INTERNAL}]}`, `GET ...?hasIngress=&names=&projects=`,
`PATCH` (same body), `DELETE ...?names=&force=`,
`POST .../manage-credentials {action generate|regenerate|revoke, names:[...], force}`,
`GET .../ingresses?client_application_names=&projects=`,
`POST .../ingresses {ingresses:[{client_application_name, project_name, asset_type DAF_SERVICE|PACKAGE_SERVICE|PACKAGE_API, asset_urn, asset_name, package_name?, runtimes:[names]}]}`
(additive upsert), `DELETE .../ingresses {ingresses:[...]}`, `GET /apis/v1/rest/dada/services?projects=&asset_types=`.
Console equivalents: `/enterprise/v1/client-applications[/{app}[/ingresses[/{urn}]|/manage-credentials|/dependencies]]`
with a `project_uid` header, and `GET /integration/rest/dada/client-applications/projects/{uid}/endpoints?clientApp&nsName`
for the runtime URLs (`https://<host>:443/rad/project.<project>.rad:<Api>/<resource>`).

### 3.5 Events (`/integration/rest/adapters`, `/integration/rest/streaming`, `/integration/rest/messaging`, `/enterprise/v1/messaging`)

- Adapter listeners: `POST /integration/rest/adapters/listeners?projectName={uid}&context=...`
  `{"integration":{"serviceData":{"adapterListenerData":[{providerName, adapterID,
  listenerListData:[{listenerData:{listenerName, listenerTemplate, connectionName, status,
  listenerSettings}}]}]}}}`, `POST .../listeners/{name}/enable|disable?projectName&providerName&adapterID`,
  `DELETE .../listeners/{name}?...`, listener notifications under `.../listener-notifications`.
- Streaming listeners: `/integration/rest/streaming/listener?projectName`, `.../listener/state`,
  triggers `/integration/rest/streaming/triggers[/{name}|/enable|/disable]?projectName`.
- Messaging: `/integration/rest/messaging/admin/destinations?projectName&type=queue|topic`
  (GET/POST/DELETE, body `{queueName|topicName, capacity}`), `/integration/rest/messaging/subscribers?projectName`,
  `POST|PUT /enterprise/v1/messaging/subscriber?projectName` (`{subscriber:{name, destinations,
  routingRules, state, accountName, connectorId, providerName, properties}}`),
  `DELETE /enterprise/v1/messaging/subscriber?subscriberName&projectName`,
  `PATCH /integration/rest/messaging/subscribers/subscriber?projectName` (bulk state).

## 4. Documentation discrepancies found while implementing (for the doc team)

- `POST /apis/v1/rest/projects/{p}/flows/{f}/run` ignores its request body; flow services with
  inputs must be invoked through the HTTP invocation URL.
- The single project-variable read is documented as `POST .../configurations/variables/{name}`;
  the tenant answers 404 to POST and 200 to GET.
- `POST .../configurations/variables/sync?keys=&type=` answers "404: API Not Found" in every
  documented form (v1, v2, `keys=[]`, `keys=["x"]`, JSON body).
- `/integration/rest/api/v1/projects/flowservice/execution/logs/download` is documented as a GET
  with a JSON body; the tenant answers 400 to it and 200 to the same fields as query parameters.
- An alert rule created with `POST /apis/v1/rest/configurations/alert-rules` is inactive until
  `/activate` is called, and the request is refused ("Please send valid parameters") without a
  recipient in `users`.
- The deploy-anywhere execution route is documented as `{hostname}/wmia/rest/api/edge/flow/execute/{project_id}/{flow_name}`
  with Basic auth and XML; on the tenant it is served at
  `/integration/rest/api/edge/flow/execute/{uid}/{flow}` with the API key, JSON or XML.
- The deploy-anywhere flow labels are written unescaped into the generated `flow.xml`
  (`NAME="%x% == "a""`), which truncates the expression; the FSL read-back shows the truncated
  label and the FSL conversion route rejects it. Single-quoted literals avoid it.

## 5. Proposed API-key additions, in priority order

1. Flow service create / update / read (the `ut-flow/flowservice` document, already accepted by
   the external route for deploy-anywhere flows) and the "Invoke over HTTP" switch, under
   `/apis/v1/rest/projects/{p}/flows/{f}`.
2. Deploy the backend behind the public client-application / ingress / credentials / deploy-anywhere
   services / project sync routes on 12.x tenants (the API layer already serves them).
3. ~~Deploy-anywhere delete and a working `fsl/convert`~~ (both served since 2026-11); document the accepted FSL dialect and keep one project identifier (name or uid) across the `edge/flow` routes.
4. Runtime mapping, virtual runtimes, runtime restart / status under the control-plane API.
5. REST API definitions (the `rad` document) and the access-network switch.
6. Listener state, listener creation, messaging destinations / subscribers / triggers.
