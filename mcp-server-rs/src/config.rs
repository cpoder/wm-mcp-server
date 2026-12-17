//! Configuration for one or more webMethods IS instances, plus optional
//! IBM webMethods Hybrid Integration (SaaS) tenants.
//!
//! Load order:
//! 1. If `WM_CONFIG` env var is set, read that JSON file.
//! 2. Otherwise, build a single-instance config from `WM_IS_*` env vars.
//!
//! SaaS tenants come from the `saas` section of the `WM_CONFIG` file, or,
//! when there is none, from the `WM_SAAS_*` env vars.

use serde::Deserialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Deserialize)]
pub struct InstanceConfig {
    pub url: String,
    #[serde(default = "default_user")]
    pub user: String,
    #[serde(default = "default_password")]
    pub password: String,
    #[serde(default = "default_timeout")]
    pub timeout: u64,
}

fn default_user() -> String {
    "Administrator".into()
}
fn default_password() -> String {
    "manage".into()
}
fn default_timeout() -> u64 {
    30
}

/// One IBM webMethods Hybrid Integration (SaaS) tenant as written in the
/// `saas` section of the `WM_CONFIG` file, or built from `WM_SAAS_*`.
#[derive(Clone, Default, Deserialize)]
pub struct SaasConfig {
    /// webMethods Integration tenant URL, e.g.
    /// `https://<tenant>.<region>.int.ipaas.automation.ibm.com`.
    #[serde(default)]
    pub url: Option<String>,
    /// API key generated in the IBM SaaS Console, sent as `X-INSTANCE-API-KEY`.
    #[serde(default)]
    pub api_key: Option<String>,
    /// File holding the key instead of the config itself: either the bare key,
    /// or an env file with `WM_SAAS_API_KEY=...` (and optionally
    /// `WM_SAAS_URL=...`). Keeps the secret out of a checked-in `.mcp.json`.
    #[serde(default)]
    pub api_key_file: Option<String>,
    #[serde(default = "default_saas_timeout")]
    pub timeout: u64,
}

fn default_saas_timeout() -> u64 {
    60
}

/// A SaaS tenant after the key file has been read. A tenant whose
/// configuration is broken is still registered, with `problem` set, so the
/// IS tools keep working and every SaaS tool reports the cause instead of the
/// whole server refusing to start.
#[derive(Clone)]
pub struct SaasTenant {
    pub url: String,
    pub api_key: Option<String>,
    /// Where the key came from, for `saas_status` (never the key itself).
    pub key_source: String,
    pub timeout: u64,
    pub problem: Option<String>,
}

impl std::fmt::Debug for SaasTenant {
    // Hand-written so the API key can never end up in a log line.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SaasTenant")
            .field("url", &self.url)
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .field("key_source", &self.key_source)
            .field("timeout", &self.timeout)
            .field("problem", &self.problem)
            .finish()
    }
}

impl SaasConfig {
    /// Read the key file (if any) and settle url + key. Explicit values win
    /// over the ones found in the file.
    pub fn resolve(&self) -> SaasTenant {
        let mut url = self.url.clone().filter(|u| !u.trim().is_empty());
        let mut api_key = self.api_key.clone().filter(|k| !k.trim().is_empty());
        let mut key_source = if api_key.is_some() {
            "inline api_key".to_string()
        } else {
            "missing".to_string()
        };
        let mut problem = None;

        if let Some(path) = self.api_key_file.as_deref().filter(|p| !p.is_empty()) {
            match std::fs::read_to_string(path) {
                Ok(content) => {
                    let (vars, bare) = parse_key_file(&content);
                    if url.is_none() {
                        url = vars.get("WM_SAAS_URL").cloned();
                    }
                    if api_key.is_none() {
                        api_key = vars.get("WM_SAAS_API_KEY").cloned().or(bare);
                        if api_key.is_some() {
                            key_source = format!("file {path}");
                        } else {
                            problem = Some(format!(
                                "{path} holds no WM_SAAS_API_KEY=... line and is not a bare key"
                            ));
                        }
                    }
                }
                Err(e) => problem = Some(format!("cannot read API key file {path}: {e}")),
            }
        }

        let url = url.map(|u| u.trim().trim_end_matches('/').to_string());
        match &url {
            None => {
                problem.get_or_insert_with(|| {
                    "no tenant URL: set WM_SAAS_URL (e.g. https://<tenant>.<region>.int.ipaas.automation.ibm.com)"
                        .into()
                });
            }
            Some(u) if !u.starts_with("https://") && !u.starts_with("http://") => {
                problem.get_or_insert_with(|| format!("tenant URL {u} must start with https://"));
            }
            Some(_) => {}
        }
        if api_key.is_none() {
            problem.get_or_insert_with(|| {
                "no API key: set WM_SAAS_API_KEY or WM_SAAS_API_KEY_FILE (key generated in the IBM SaaS Console)"
                    .into()
            });
        }

        SaasTenant {
            url: url.unwrap_or_default(),
            api_key,
            key_source,
            timeout: self.timeout,
            problem,
        }
    }
}

/// Parse a key file: `KEY=VALUE` lines (optional `export `, optional quotes,
/// `#` comments) and, when the file has no assignment at all, its single
/// non-comment line as a bare key.
pub fn parse_key_file(content: &str) -> (HashMap<String, String>, Option<String>) {
    let mut vars = HashMap::new();
    let mut plain = Vec::new();
    for line in content.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line).trim();
        match line.split_once('=') {
            Some((k, v)) => {
                let v = v.trim();
                let v = v
                    .strip_prefix('"')
                    .and_then(|s| s.strip_suffix('"'))
                    .or_else(|| v.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
                    .unwrap_or(v);
                vars.insert(k.trim().to_string(), v.to_string());
            }
            None => plain.push(line.to_string()),
        }
    }
    let bare = (vars.is_empty() && plain.len() == 1).then(|| plain.remove(0));
    (vars, bare)
}

#[derive(Clone, Deserialize)]
pub struct FileConfig {
    pub instances: HashMap<String, InstanceConfig>,
    /// Optional default instance name. If omitted, the first key is used.
    pub default: Option<String>,
    /// Optional SaaS tenants, by name.
    #[serde(default)]
    pub saas: HashMap<String, SaasConfig>,
    /// Optional default tenant name. If omitted, the alphabetically first one.
    pub default_saas: Option<String>,
}

pub struct AppConfig {
    pub instances: HashMap<String, InstanceConfig>,
    pub default_instance: String,
    /// SaaS tenants (IBM webMethods Hybrid Integration), by name. Empty = none.
    pub saas: HashMap<String, SaasTenant>,
    pub default_saas: Option<String>,
    /// Tool scopes to expose. Empty = all tools. Set via WM_SCOPES env var (comma-separated).
    /// Valid scopes: admin, develop, fsl-develop, adapters, messaging, monitor, deploy, network, saas, readonly
    pub scopes: Vec<String>,
    /// Extra `Host` authorities accepted in HTTP mode, on top of the loopback
    /// defaults. Set via WM_ALLOWED_HOSTS (comma-separated), e.g.
    /// "mcp.example.com,mcp.example.com:8080". Empty = loopback only.
    /// A single `*` disables Host validation entirely.
    pub allowed_hosts: Vec<String>,
}

impl AppConfig {
    /// Load config from `WM_CONFIG` file or fall back to `WM_IS_*` env vars.
    pub fn load() -> Result<Self, String> {
        if let Ok(path) = std::env::var("WM_CONFIG") {
            Self::from_file(&path)
        } else {
            Ok(Self::from_env())
        }
    }

    fn from_file(path: &str) -> Result<Self, String> {
        let content =
            std::fs::read_to_string(path).map_err(|e| format!("Cannot read {path}: {e}"))?;
        let file: FileConfig =
            serde_json::from_str(&content).map_err(|e| format!("Invalid config JSON: {e}"))?;

        if file.instances.is_empty() {
            return Err("Config file has no instances defined".into());
        }

        let default_instance = file
            .default
            .or_else(|| file.instances.keys().next().cloned())
            .unwrap();

        if !file.instances.contains_key(&default_instance) {
            return Err(format!(
                "Default instance '{}' not found in instances",
                default_instance
            ));
        }

        // No `saas` section: the WM_SAAS_* variables may still add a tenant,
        // so a WM_CONFIG written for IS alone does not lock SaaS out.
        let (saas, default_saas) = if file.saas.is_empty() {
            Self::saas_from_env()
        } else {
            let saas: HashMap<String, SaasTenant> = file
                .saas
                .iter()
                .map(|(name, cfg)| (name.clone(), cfg.resolve()))
                .collect();
            let default_saas = match file.default_saas {
                Some(d) if !saas.contains_key(&d) => {
                    return Err(format!("Default SaaS tenant '{d}' not found in saas"));
                }
                Some(d) => Some(d),
                None => saas.keys().min().cloned(),
            };
            (saas, default_saas)
        };

        Ok(Self {
            instances: file.instances,
            default_instance,
            saas,
            default_saas,
            scopes: Self::load_scopes(),
            allowed_hosts: Self::load_allowed_hosts(),
        })
    }

    /// One tenant from `WM_SAAS_URL` / `WM_SAAS_API_KEY` /
    /// `WM_SAAS_API_KEY_FILE` / `WM_SAAS_TIMEOUT`, named `WM_SAAS_NAME`
    /// (default "saas"). None of the three set = no tenant.
    fn saas_from_env() -> (HashMap<String, SaasTenant>, Option<String>) {
        let var = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
        let cfg = SaasConfig {
            url: var("WM_SAAS_URL"),
            api_key: var("WM_SAAS_API_KEY"),
            api_key_file: var("WM_SAAS_API_KEY_FILE"),
            timeout: var("WM_SAAS_TIMEOUT")
                .and_then(|s| s.parse().ok())
                .unwrap_or_else(default_saas_timeout),
        };
        if cfg.url.is_none() && cfg.api_key.is_none() && cfg.api_key_file.is_none() {
            return (HashMap::new(), None);
        }
        let name = var("WM_SAAS_NAME").unwrap_or_else(|| "saas".into());
        let mut tenant = cfg.resolve();
        if tenant.key_source == "inline api_key" {
            tenant.key_source = "env WM_SAAS_API_KEY".into();
        }
        (HashMap::from([(name.clone(), tenant)]), Some(name))
    }

    fn load_scopes() -> Vec<String> {
        Self::load_csv_env("WM_SCOPES")
    }

    fn load_allowed_hosts() -> Vec<String> {
        Self::load_csv_env("WM_ALLOWED_HOSTS")
    }

    fn load_csv_env(var: &str) -> Vec<String> {
        std::env::var(var)
            .ok()
            .map(|s| parse_csv(&s))
            .unwrap_or_default()
    }

    fn from_env() -> Self {
        let instance = InstanceConfig {
            url: std::env::var("WM_IS_URL").unwrap_or_else(|_| "http://localhost:5555".into()),
            user: std::env::var("WM_IS_USER").unwrap_or_else(|_| "Administrator".into()),
            password: std::env::var("WM_IS_PASSWORD").unwrap_or_else(|_| "manage".into()),
            timeout: std::env::var("WM_IS_TIMEOUT")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(30),
        };

        let name = std::env::var("WM_IS_NAME").unwrap_or_else(|_| "default".into());
        let mut instances = HashMap::new();
        instances.insert(name.clone(), instance);
        let (saas, default_saas) = Self::saas_from_env();

        Self {
            instances,
            default_instance: name,
            saas,
            default_saas,
            scopes: Self::load_scopes(),
            allowed_hosts: Self::load_allowed_hosts(),
        }
    }
}

/// Split a comma-separated env var into trimmed, lowercased, non-empty entries.
pub fn parse_csv(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Merge operator-supplied `Host` authorities into the transport's loopback
/// defaults, preserving order and dropping duplicates.
///
/// Returns `None` when the operator asked for validation to be switched off
/// entirely (a single `*` entry), which reopens the DNS-rebinding hole patched
/// by RUSTSEC-2026-0189 and is therefore logged as a warning by the caller.
///
/// Extra hosts are *added* to the defaults rather than replacing them, so
/// loopback health checks keep working once a public hostname is configured.
pub fn resolve_allowed_hosts(defaults: &[String], configured: &[String]) -> Option<Vec<String>> {
    if configured.iter().any(|h| h == "*") {
        return None;
    }
    let mut hosts: Vec<String> = Vec::with_capacity(defaults.len() + configured.len());
    for host in defaults.iter().chain(configured) {
        if !hosts.iter().any(|seen| seen == host) {
            hosts.push(host.clone());
        }
    }
    Some(hosts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defaults() -> Vec<String> {
        ["localhost", "127.0.0.1", "::1"]
            .iter()
            .map(|s| s.to_string())
            .collect()
    }

    #[test]
    fn parse_csv_trims_lowercases_and_drops_empties() {
        assert_eq!(
            parse_csv(" Develop , MONITOR ,, deploy,"),
            vec!["develop", "monitor", "deploy"]
        );
    }

    #[test]
    fn parse_csv_of_blank_input_is_empty() {
        assert!(parse_csv("").is_empty());
        assert!(parse_csv("  ,  , ").is_empty());
    }

    #[test]
    fn no_configured_hosts_keeps_loopback_defaults() {
        assert_eq!(resolve_allowed_hosts(&defaults(), &[]), Some(defaults()));
    }

    #[test]
    fn configured_hosts_are_added_not_substituted() {
        // Regression guard: replacing the defaults would break loopback health
        // checks the moment an operator sets a public hostname.
        let configured = vec!["mcp.example.com".to_string()];
        let merged = resolve_allowed_hosts(&defaults(), &configured).unwrap();
        for host in defaults() {
            assert!(merged.contains(&host), "lost loopback default {host}");
        }
        assert!(merged.contains(&"mcp.example.com".to_string()));
    }

    #[test]
    fn overlapping_hosts_are_deduplicated_in_order() {
        let configured = vec!["localhost".to_string(), "mcp.example.com".to_string()];
        assert_eq!(
            resolve_allowed_hosts(&defaults(), &configured).unwrap(),
            vec!["localhost", "127.0.0.1", "::1", "mcp.example.com"]
        );
    }

    #[test]
    fn wildcard_disables_validation_even_alongside_other_entries() {
        assert_eq!(resolve_allowed_hosts(&defaults(), &["*".to_string()]), None);
        let mixed = vec!["mcp.example.com".to_string(), "*".to_string()];
        assert_eq!(resolve_allowed_hosts(&defaults(), &mixed), None);
    }

    #[test]
    fn wildcard_is_only_honoured_as_a_whole_entry() {
        // "*.example.com" is not a supported wildcard syntax; it must not be
        // mistaken for the disable-everything switch.
        let hosts = vec!["*.example.com".to_string()];
        assert!(resolve_allowed_hosts(&defaults(), &hosts).is_some());
    }

    #[test]
    fn key_file_env_style_with_comments_export_and_quotes() {
        let (vars, bare) = parse_key_file(
            "# type: user API key\nexport WM_SAAS_API_KEY=\"abc-123\"\nWM_SAAS_URL='https://t.int.example'\n\n",
        );
        assert_eq!(vars["WM_SAAS_API_KEY"], "abc-123");
        assert_eq!(vars["WM_SAAS_URL"], "https://t.int.example");
        assert!(bare.is_none());
    }

    #[test]
    fn key_file_with_only_the_key_is_a_bare_key() {
        let (vars, bare) = parse_key_file("# comment\n  k3y-value  \n");
        assert!(vars.is_empty());
        assert_eq!(bare.as_deref(), Some("k3y-value"));
        // Two loose lines are ambiguous: not a bare key.
        assert!(parse_key_file("a\nb\n").1.is_none());
    }

    #[test]
    fn saas_config_reads_url_and_key_from_the_file_and_explicit_values_win() {
        let dir = std::env::temp_dir().join(format!("wm-mcp-cfg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("saas.env");
        std::fs::write(
            &file,
            "WM_SAAS_API_KEY=from-file\nWM_SAAS_URL=https://t.example/\n",
        )
        .unwrap();
        let path = file.to_string_lossy().to_string();

        let t = SaasConfig {
            api_key_file: Some(path.clone()),
            timeout: 60,
            ..Default::default()
        }
        .resolve();
        assert!(t.problem.is_none(), "{:?}", t.problem);
        assert_eq!(t.url, "https://t.example");
        assert_eq!(t.api_key.as_deref(), Some("from-file"));
        assert_eq!(t.key_source, format!("file {path}"));

        let t = SaasConfig {
            url: Some("https://other.example".into()),
            api_key: Some("inline".into()),
            api_key_file: Some(path),
            timeout: 60,
        }
        .resolve();
        assert_eq!(t.url, "https://other.example");
        assert_eq!(t.api_key.as_deref(), Some("inline"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn broken_saas_config_is_kept_with_a_problem_and_never_prints_the_key() {
        let t = SaasConfig {
            api_key: Some("s3cr3t".into()),
            timeout: 60,
            ..Default::default()
        }
        .resolve();
        assert!(t.problem.as_deref().unwrap().contains("WM_SAAS_URL"));
        assert!(!format!("{t:?}").contains("s3cr3t"));

        let t = SaasConfig {
            url: Some("https://t.example".into()),
            api_key_file: Some("/nonexistent/wm-mcp/saas.env".into()),
            timeout: 60,
            ..Default::default()
        }
        .resolve();
        assert!(
            t.problem
                .as_deref()
                .unwrap()
                .contains("cannot read API key file")
        );

        let t = SaasConfig {
            url: Some("ftp://t.example".into()),
            api_key: Some("k".into()),
            timeout: 60,
            ..Default::default()
        }
        .resolve();
        assert!(t.problem.as_deref().unwrap().contains("https://"));
    }
}
