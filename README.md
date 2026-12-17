# webMethods Integration Server MCP Server

[![CI](https://github.com/cpoder/wm-mcp-server/actions/workflows/ci.yml/badge.svg)](https://github.com/cpoder/wm-mcp-server/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/wm-mcp-server.svg)](https://crates.io/crates/wm-mcp-server)
[![npm](https://img.shields.io/npm/v/@wm-mcp-server/cli.svg)](https://www.npmjs.com/package/@wm-mcp-server/cli)

An [MCP (Model Context Protocol)](https://modelcontextprotocol.io/) server that gives AI assistants full control over [webMethods Integration Server](https://www.ibm.com/docs/en/webmethods-integration/wm-integration-server/11.1.0) -- replacing webMethods Designer for most development and administration tasks.

Single ~4MB binary, no runtime dependencies, works with any remote IS instance via pure HTTP APIs.

Compatible with any MCP client: [IBM Bob](https://www.ibm.com/products/bob), [Claude Code](https://claude.ai/claude-code), Claude Desktop, Cursor, Windsurf, etc.

## What can it do?

| Area | What the AI can do | Tools |
|---|---|---|
| **Flow services** | Create services with full logic (INVOKE, MAP, BRANCH, LOOP, TRY/CATCH), signatures, test them; redeploys keep the stored properties (audit, stateless, retry, HTTP methods) | 5 |
| **Java services** | Create / update Java services without Designer: method body, imports, shared code, signature, javac compile with diagnostics and rollback, read back | 2 |
| **FSL generation** | Validate, compile/deploy, and decompile flow services from Flow Service Language (FSL) source text | 3 |
| **Flow debugging** | Step-by-step execution, inspect pipeline at each step, set breakpoints, modify variables | 7 |
| **Unit testing** | Author Designer-compatible test suites (pipelines, field assertions, mocks, recorded snapshots), run them, show readable / JUnit / text reports, mock services | 14 |
| **Namespace dependencies** | Safe-delete check (node or folder), references, unresolved refs of a package, folder or node (missing nodes, undefined global variables), node search, rename/move with reference rewrite | 6 |
| **Adapter services** | Browse database tables/columns interactively, create Select/Insert/CustomSQL services -- like Designer | 5 |
| **JDBC/SAP/OPC adapters** | Create connections, listeners, notifications, query metadata | 20 |
| **Document type generation** | Generate IS doc types from JSON, JSON Schema, XSD, XML, DTD samples, SAP IDoc/RFC | 7 |
| **Flat file schemas** | Create/read/delete flat file schemas and dictionaries | 4 |
| **Kafka streaming** | Create Kafka connections, event specifications, triggers (create / update / delete without Designer, handler wiring), publish test events | 18 |
| **JMS messaging** | Create JMS connections and triggers via JNDI providers | 20 |
| **MQTT messaging** | Create MQTT connections and triggers | 12 |
| **Pub/Sub triggers** | Manage messaging triggers, inspect status, get stats | 9 |
| **Messaging** | Connection management, CSQ, publishable doc types, publish/deliver messages | 11 |
| **Package marketplace** | Browse, search, and install packages from [packages.webmethods.io](https://packages.webmethods.io) | 7 |
| **Scheduler** | Create/manage scheduled tasks (one-time, repeating, complex) | 10 |
| **Users & access** | Create users/groups, manage ACLs, assign ACLs to nodes, account locking, default access | 21 |
| **Server admin** | Health, stats, thread dumps, logs, thread/session kill, SSL cache, license info | 15 |
| **Packages & namespace** | Full CRUD, settings, compile, dependencies, startup services, JAR management, namespace locks | 22 |
| **Ports & port access** | HTTP/FTP/FilePolling/WebSocket listener management + per-port access control | 14 |
| **URL aliases** | Clean REST URL routing with CRUD | 5 |
| **JDBC pools** | Connection pool CRUD, driver management | 8 |
| **Global & configuration variables** | Global variable management; MSR configuration-variables reference (exact keys for SAG_IS_CONFIG_PROPERTIES, secrets masked) | 6 |
| **Remote servers** | IS-to-IS remote server aliases | 4 |
| **Web services** | REST/SOAP endpoint CRUD, OpenAPI generation, connector refresh | 13 |
| **Auditing** | Audit logger management, per-service audit settings (what the IBM E2E Monitoring agent traces) | 7 |
| **OAuth** | Client registration, scopes, token management, settings | 9 |
| **JWT** | Issuer management, global JWT settings | 6 |
| **SFTP** | Server and user alias management, connection testing | 9 |
| **HTTP proxy** | Proxy server alias CRUD | 6 |
| **Cache manager** | Cache CRUD, reset | 6 |
| **Logger config** | View/change log levels for all loggers, server logging config | 5 |
| **SAML** | SAML issuer management | 3 |
| **LDAP** | LDAP server configuration | 4 |
| **Outbound passwords** | Stored password management for adapter connections | 3 |
| **Enterprise gateway** | Threat protection rules and DoS settings | 7 |
| **Security** | Keystores, truststores, security settings, password policy | 6 |
| **Quiesce mode** | Graceful server drain | 3 |
| **Health indicators** | Server health indicator management | 3 |
| **Alerts** | Alert notifier enable/disable/status | 3 |
| **IP access** | Global IP allow/deny rules | 4 |
| **WebSocket** | Session management, endpoint creation, broadcast | 4 |
| **SaaS (IBM webMethods Hybrid Integration)** | API-key only: projects and their lifecycle (publish, deploy, share, versions), flow services and Develop-Anywhere flows (create from a flow tree or from FSL, migrate from IS, execute, compare with IS, FSL validation and read-back, delete, signatures), workflows / webhooks / triggers, monitoring and alert rules, configuration (parameters, variables, vault, schedules, reference data, certificates, packages), connections and accounts, REST / SOAP API listing and invocation, event listing, hybrid control plane (runtimes, configuration, security stores), plus the public client-application / ingress / sync routes. What the tenant keeps for its web console is listed in SAAS_API_GAP.md | 138 |

**493 tools (355 without a SaaS tenant) + 9 interactive prompts + 10 RAG resources** in total. **184 end-to-end tests** validated against a live IS with real infrastructure (Mosquitto MQTT broker, ActiveMQ JMS, MySQL).

### Interactive setup wizards (prompts)

The AI can guide you step-by-step through setting up:

| Prompt | What it does |
|---|---|
| `setup_jdbc_connection` | Walks through JDBC connection + adapter service creation, browses tables/columns interactively |
| `setup_kafka_streaming` | Sets up Kafka connection alias + event specification |
| `setup_jms_connection` | Creates JNDI provider + JMS connection (guides JAR installation) |
| `setup_mqtt_connection` | Sets up MQTT connection + trigger subscription |
| `setup_sap_connection` | Configures SAP adapter connection |
| `setup_scheduled_task` | Schedules a service for execution |
| `setup_rest_api` | Exposes services via OpenAPI or imports an API spec |
| `setup_user_management` | Creates users, groups, ACLs |
| `setup_oauth` | Registers OAuth clients and scopes |

## Quick Start

### 1. Install

```bash
# Via npx (no install needed)
npx @wm-mcp-server/cli

# Or install globally via npm
npm install -g @wm-mcp-server/cli

# Or from crates.io (requires Rust)
cargo install wm-mcp-server

# Or download a pre-built binary from Releases
# https://github.com/cpoder/wm-mcp-server/releases
```

Binaries available for: Linux (x86_64, aarch64), macOS (x86_64, Apple Silicon), Windows (x86_64).

### 2. Configure your MCP client

Add to `.mcp.json` in your project directory:

```json
{
  "mcpServers": {
    "webmethods-is": {
      "command": "npx",
      "args": ["-y", "@wm-mcp-server/cli"],
      "env": {
        "WM_IS_URL": "http://your-is-host:5555",
        "WM_IS_USER": "Administrator",
        "WM_IS_PASSWORD": "your-password"
      }
    }
  }
}
```

Or if installed globally / via cargo:

```json
{
  "mcpServers": {
    "webmethods-is": {
      "command": "wm-mcp-server",
      "env": {
        "WM_IS_URL": "http://your-is-host:5555",
        "WM_IS_USER": "Administrator",
        "WM_IS_PASSWORD": "your-password"
      }
    }
  }
}
```

#### Multiple IS instances

Create a config file (e.g., `wm-instances.json`):

```json
{
  "instances": {
    "dev": { "url": "http://dev-host:5555", "user": "Administrator", "password": "manage" },
    "prod": { "url": "http://prod-host:5555", "user": "Administrator", "password": "secret", "timeout": 60 }
  },
  "default": "dev"
}
```

```json
{
  "mcpServers": {
    "webmethods-is": {
      "command": "wm-mcp-server",
      "env": { "WM_CONFIG": "/path/to/wm-instances.json" }
    }
  }
}
```

Every tool accepts an optional `instance` parameter. Use `list_instances` to see what's configured.

### Optional: a webMethods SaaS tenant (IBM webMethods Hybrid Integration)

The `saas_*` tools appear as soon as a tenant is configured:

| Variable | Meaning |
|---|---|
| `WM_SAAS_URL` | webMethods Integration tenant URL, e.g. `https://<tenant>.<region>.int.ipaas.automation.ibm.com` |
| `WM_SAAS_API_KEY` or `WM_SAAS_API_KEY_FILE` | API key generated in the IBM SaaS Console (account > instance > API Keys > Generate key), sent as `X-INSTANCE-API-KEY`. The file holds the bare key or `WM_SAAS_API_KEY=...` (and optionally `WM_SAAS_URL=...`) lines, which keeps the secret out of a checked-in `.mcp.json` |
| `WM_SAAS_TIMEOUT`, `WM_SAAS_NAME` | Timeout in seconds (default 60) and tenant name (default `saas`) |

Several tenants can be declared in the `WM_CONFIG` file under `"saas": {"<name>": {"url": ..., "api_key_file": ...}}`; the tools take a `tenant` parameter. Start with `saas_status`, and read the `wm://docs/saas-reference` resource. The server only ever uses the API key. Deploy-anywhere flows are created, executed, compared with the source Integration Server and read back as FSL with it; the operations the tenant reserves to its web console (classic flow service creation, REST API definitions, listeners, messaging, runtime restart) and the public routes whose backend is not deployed yet (ingresses, client applications, project sync) are documented in [SAAS_API_GAP.md](SAAS_API_GAP.md).

### 3. Use

**Natural language examples:**

> "Create a flow service that greets the user by name"

The AI creates the package, folders, service with full flow logic, and tests it.

> "Set up a JDBC connection to my SQL Server and create a Select service for the orders table"

The AI uses the `setup_jdbc_connection` prompt to walk you through credentials, then browses your database tables/columns interactively (like Designer) to build the adapter service.

> "Debug the helloWorld service step by step"

The AI starts a debug session, steps through each flow step, shows you the pipeline state at each breakpoint.

> "Install JcPublicTools from the package registry"

The AI searches packages.webmethods.io, downloads the package from GitHub, installs it into IS, and activates it.

> "Run the test suite for MyPackage and show me the results"

The AI executes the unit tests, waits for completion, and retrieves the JUnit report.

> "Create an MQTT connection to my Mosquitto broker and subscribe to sensor/temperature"

The AI creates the connection, enables it, verifies connectivity, and sets up a trigger.

> "Move orders.api:createOrder to my SaaS project FR_ORDERS and prove it behaves the same"

The AI reads the flow on the IS, adapts it to the cloud flow editor (step labels, IF blocks, editor hints), creates it as a flow service with HTTP invocation enabled, then runs your test inputs on both sides and reports the differences field by field.

## How it works

```
AI Assistant ──MCP (stdio/HTTP)──> wm-mcp-server (Rust) ──HTTP/JSON──> webMethods IS (port 5555)
                                          │
                                          ├──HTTPS──> packages.webmethods.io (marketplace)
                                          │
                                          └──HTTPS──> IBM webMethods Hybrid Integration tenant (saas_* tools)
```

All operations use IS built-in HTTP services. No filesystem access needed for most operations (marketplace install requires local access to the IS packages directory).

Flow services are created via `wm.server.ns/putNode` which accepts the full flow tree as JSON -- the same `FlowElement` / `Values` serialization used internally by the IS runtime. The server includes 10 embedded RAG resources: a SaaS (IBM webMethods Hybrid Integration) reference, comprehensive flow language documentation, 15 working putNode examples (including TRY/CATCH, LOOP, BRANCH, MAPINVOKE, transactions), adapter connection and adapter service configuration guides, an FSL language reference, a Unit Test Framework reference (suite authoring, mocks, reports), and on-prem provisioning / database setup notes.

### Transport modes

- **stdio** (default): Standard MCP stdio transport, works with all MCP clients
- **HTTP**: `wm-mcp-server --http 8080` starts a Streamable HTTP server at `/mcp` for MCP gateways

### Allowed hosts (HTTP mode)

To block DNS rebinding attacks, the HTTP transport validates the inbound `Host`
header and accepts **loopback only** (`localhost`, `127.0.0.1`, `::1`) by
default. Requests carrying any other `Host` get `403`.

If the server is reached under a real hostname, list it in `WM_ALLOWED_HOSTS`
(comma-separated). Entries are *added* to the loopback defaults:

```bash
WM_ALLOWED_HOSTS=mcp.example.com,mcp.example.com:8080
WM_ALLOWED_HOSTS='*'   # disables Host validation entirely -- not recommended
```

### Tool scoping

Set `WM_SCOPES` to restrict which tools are exposed (useful for MCP gateways):

```bash
WM_SCOPES=develop,monitor  # Only development and monitoring tools
WM_SCOPES=readonly          # Only read-only tools (list, get, status)
WM_SCOPES=fsl-develop       # Only the FSL generate/validate/deploy/test cycle
```

Available scopes: `admin`, `develop`, `fsl-develop`, `deploy`, `adapters`, `messaging`, `monitor`, `network`, `saas`, `readonly`.

`saas` holds every `saas_*` tool (IBM webMethods Hybrid Integration tenants); they are only listed when a tenant is configured.

`fsl-develop` is a narrow subset of `develop` scoped to the FSL workflow (`dsl_validate`, `fsl_deploy`, `fsl_extract`, `service_invoke`, `node_list`, `node_get`, `node_delete`, `folder_create`, `package_create`, `package_list`, `package_reload`, `package_info`) — use it to expose FSL generation without pulling in SAP, flat-file, doc-type generation, debugging, or unit-testing tools that `develop` also covers.

## Requirements

- webMethods Integration Server 11.x with HTTP access enabled
- IS admin credentials (Administrator or equivalent)
- For JMS: provider client JARs in `WmART/code/jars/static/` + IS restart
- For Kafka streaming: Kafka client JARs in `WmStreaming/code/jars/static/`
- For marketplace install: MCP server needs filesystem access to IS packages directory
- For the `saas_*` tools: an IBM webMethods Hybrid Integration subscription and an API key (personal key for create/update/delete; a service-ID key can only run flows and workflows)

## License

MIT
