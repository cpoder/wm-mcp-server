mod client;
mod config;
mod params;
mod prompts;
mod resources;
mod saas;
mod scopes;
mod server;
mod server_runtime;
mod server_saas;
mod server_saas_mgmt;

use client::ISClient;
use config::AppConfig;
use rmcp::{ServiceExt, transport::stdio};
use saas::SaasClient;
use server::WmServer;
use std::collections::HashMap;
use std::sync::Arc;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Log to stderr -- stdout is the MCP JSON-RPC transport (stdio mode)
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env()
                .add_directive(tracing::Level::INFO.into()),
        )
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .init();

    let config = AppConfig::load().map_err(|e| anyhow::anyhow!(e))?;

    let mut clients = HashMap::new();
    for (name, inst) in &config.instances {
        tracing::info!("Registering IS instance '{}' at {}", name, inst.url);
        let client = ISClient::new(&inst.url, &inst.user, &inst.password, inst.timeout);
        clients.insert(name.clone(), Arc::new(client));
    }

    let mut saas = HashMap::new();
    for (name, tenant) in &config.saas {
        match &tenant.problem {
            None => tracing::info!(
                "Registering SaaS tenant '{}' at {} (key: {})",
                name,
                tenant.url,
                tenant.key_source
            ),
            Some(p) => tracing::warn!("SaaS tenant '{}' registered but unusable: {}", name, p),
        }
        saas.insert(name.clone(), Arc::new(SaasClient::new(tenant)));
    }
    let saas = SaasSetup {
        clients: saas,
        default: config.default_saas.clone(),
    };

    // Parse CLI args: --http <port> for HTTP mode, default is stdio
    let args: Vec<String> = std::env::args().collect();
    let http_port = args
        .iter()
        .position(|a| a == "--http")
        .and_then(|i| args.get(i + 1))
        .and_then(|p| p.parse::<u16>().ok());

    if !config.scopes.is_empty() {
        tracing::info!("Tool scopes: {:?}", config.scopes);
    }

    if let Some(port) = http_port {
        run_http(
            clients,
            config.default_instance,
            saas,
            config.scopes,
            config.allowed_hosts,
            port,
        )
        .await
    } else {
        run_stdio(clients, config.default_instance, saas, config.scopes).await
    }
}

/// SaaS tenants handed to every `WmServer` (one per HTTP session).
#[derive(Clone)]
struct SaasSetup {
    clients: HashMap<String, Arc<SaasClient>>,
    default: Option<String>,
}

async fn run_stdio(
    clients: HashMap<String, Arc<ISClient>>,
    default_instance: String,
    saas: SaasSetup,
    scopes: Vec<String>,
) -> anyhow::Result<()> {
    tracing::info!(
        "Starting MCP server (stdio, {} instance(s), default: '{}')",
        clients.len(),
        default_instance,
    );

    let service = WmServer::new(clients, default_instance)
        .with_saas(saas.clients, saas.default)
        .with_scopes(scopes)
        .with_local_files(true)
        .serve(stdio())
        .await?;
    service.waiting().await?;
    Ok(())
}

async fn run_http(
    clients: HashMap<String, Arc<ISClient>>,
    default_instance: String,
    saas: SaasSetup,
    scopes: Vec<String>,
    allowed_hosts: Vec<String>,
    port: u16,
) -> anyhow::Result<()> {
    use rmcp::transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
    };
    use tokio_util::sync::CancellationToken;

    tracing::info!(
        "Starting MCP server (HTTP on port {}, {} instance(s), default: '{}')",
        port,
        clients.len(),
        default_instance,
    );

    let ct = CancellationToken::new();

    // A remote client must not make the server read local files (put_node
    // node_data_file) unless the operator opts in.
    let local_files = std::env::var("WM_ALLOW_LOCAL_FILES")
        .is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes"));
    if local_files {
        tracing::warn!(
            "WM_ALLOW_LOCAL_FILES set: HTTP clients may make the server read local files"
        );
    }

    let config = StreamableHttpServerConfig::default()
        .with_stateful_mode(true)
        .with_json_response(false)
        .with_sse_keep_alive(Some(std::time::Duration::from_secs(30)))
        .with_cancellation_token(ct.child_token());

    // The transport validates the inbound `Host` header to block DNS rebinding
    // (RUSTSEC-2026-0189) and ships a loopback-only allowlist. That default is
    // right for a local stdio-style deployment but rejects gateway deployments
    // reached under a real hostname, so WM_ALLOWED_HOSTS opts those in. Entries
    // are added to the loopback defaults rather than replacing them, keeping
    // local health checks working.
    let config = match config::resolve_allowed_hosts(&config.allowed_hosts, &allowed_hosts) {
        None => {
            tracing::warn!(
                "WM_ALLOWED_HOSTS=* -- Host validation disabled; the server is exposed to \
                 DNS rebinding attacks. Prefer listing explicit hostnames."
            );
            config.disable_allowed_hosts()
        }
        Some(hosts) => {
            if allowed_hosts.is_empty() {
                tracing::info!(
                    "Accepting loopback Hosts only ({hosts:?}); \
                     set WM_ALLOWED_HOSTS to add hostnames"
                );
            } else {
                tracing::info!("Accepting Hosts: {hosts:?}");
            }
            config.with_allowed_hosts(hosts)
        }
    };

    let service: StreamableHttpService<WmServer, LocalSessionManager> = StreamableHttpService::new(
        move || {
            Ok(WmServer::new(clients.clone(), default_instance.clone())
                .with_saas(saas.clients.clone(), saas.default.clone())
                .with_scopes(scopes.clone())
                .with_local_files(local_files))
        },
        Default::default(),
        config,
    );

    let router = axum::Router::new().nest_service("/mcp", service);

    let listener = tokio::net::TcpListener::bind(format!("0.0.0.0:{port}"))
        .await
        .map_err(|e| anyhow::anyhow!("Failed to bind port {port}: {e}"))?;

    tracing::info!("MCP HTTP server listening on http://0.0.0.0:{port}/mcp");

    axum::serve(listener, router)
        .with_graceful_shutdown(async move {
            tokio::signal::ctrl_c()
                .await
                .expect("failed to install Ctrl+C handler");
            tracing::info!("Shutting down...");
            ct.cancel();
        })
        .await?;

    Ok(())
}
