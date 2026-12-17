//! IBM webMethods Hybrid Integration (SaaS) HTTP client.
//!
//! Talks to the public REST APIs of a webMethods Integration tenant
//! (`https://<tenant>.<region>.int.ipaas.automation.ibm.com`): the project
//! APIs under `/apis/v1/rest/projects/...` and `/apis/v2/rest/...`, and the
//! hybrid control plane under `/apis/v1/rest/control-plane/runtimes/...`.
//! Every call carries the API key generated in the IBM SaaS Console as
//! `X-INSTANCE-API-KEY`; Basic authentication with an IBMid is refused by
//! IWHI ("MSCP Bearer Token is invalid"). The API key is the only credential
//! this client ever uses: the web console's session routes are off limits.
//!
//! The key is sent to the configured tenant host only: paths are relative,
//! and export downloads (pre-signed links on another host) go through a
//! separate client that carries no credentials.

pub mod catalog;
pub mod flow;

use crate::config::SaasTenant;
use reqwest::header::{ACCEPT, CONTENT_TYPE, HeaderMap, HeaderValue};
use reqwest::{Client, Method, StatusCode};
use serde_json::{Value, json};

pub const API_KEY_HEADER: &str = "X-INSTANCE-API-KEY";

/// Raw answer of the tenant, before any interpretation.
pub struct SaasResponse {
    pub status: StatusCode,
    pub body: Vec<u8>,
}

impl SaasResponse {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// Request body variants.
pub enum Body<'a> {
    None,
    Json(&'a Value),
    /// Pre-encoded multipart/form-data: (content type with boundary, bytes).
    Multipart(String, Vec<u8>),
}

pub struct SaasClient {
    base_url: String,
    tenant: SaasTenant,
    /// Carries the API key; only ever pointed at `base_url`.
    http: Option<Client>,
    /// No credentials: for pre-signed download links on other hosts.
    plain: Client,
}

impl SaasClient {
    pub fn new(tenant: &SaasTenant) -> Self {
        let timeout = std::time::Duration::from_secs(tenant.timeout.max(1));
        let http = tenant.api_key.as_deref().and_then(|key| {
            let mut headers = HeaderMap::new();
            headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
            let mut value = HeaderValue::from_str(key.trim()).ok()?;
            value.set_sensitive(true);
            headers.insert(API_KEY_HEADER, value);
            Client::builder()
                .timeout(timeout)
                .default_headers(headers)
                .build()
                .ok()
        });
        let plain = Client::builder()
            .timeout(timeout)
            .build()
            .expect("Failed to build HTTP client");
        Self {
            base_url: tenant.url.clone(),
            tenant: tenant.clone(),
            http,
            plain,
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn tenant(&self) -> &SaasTenant {
        &self.tenant
    }

    /// The configuration problem that prevents any call, if there is one.
    pub fn problem(&self) -> Option<String> {
        if let Some(p) = &self.tenant.problem {
            return Some(p.clone());
        }
        if self.http.is_none() {
            return Some(
                "the API key contains characters that are not valid in an HTTP header".into(),
            );
        }
        None
    }

    fn client(&self) -> Result<&Client, String> {
        match (self.problem(), &self.http) {
            (None, Some(c)) => Ok(c),
            (Some(p), _) => Err(format!("SaaS tenant not usable: {p}")),
            (None, None) => Err("SaaS tenant not usable".into()),
        }
    }

    /// Send one request to the tenant. `path` must be relative to the tenant
    /// root (`/apis/...`): the API key never leaves the configured host.
    pub async fn send(
        &self,
        method: Method,
        path: &str,
        query: &[(String, String)],
        body: Body<'_>,
    ) -> Result<SaasResponse, String> {
        self.send_with(method, path, query, body, &[]).await
    }

    /// [`send`](Self::send) with extra request headers (e.g. an `Accept`
    /// for a file download).
    pub async fn send_with(
        &self,
        method: Method,
        path: &str,
        query: &[(String, String)],
        body: Body<'_>,
        headers: &[(&str, &str)],
    ) -> Result<SaasResponse, String> {
        check_relative_path(path)?;
        let client = self.client()?;
        let mut req = client
            .request(method, format!("{}{}", self.base_url, path))
            .query(query);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        req = match body {
            Body::None => req,
            Body::Json(v) => req.json(v),
            Body::Multipart(ct, bytes) => req.header(CONTENT_TYPE, ct).body(bytes),
        };
        let r = req.send().await.map_err(|e| describe_transport_error(&e))?;
        let status = r.status();
        let body = r.bytes().await.map_err(|e| e.to_string())?.to_vec();
        Ok(SaasResponse { status, body })
    }

    /// Send and interpret the answer as JSON: non-2xx statuses, HTML pages
    /// and `code: -1` envelopes become errors carrying the tenant's message.
    pub async fn call(
        &self,
        method: Method,
        path: &str,
        query: &[(String, String)],
        body: Body<'_>,
    ) -> Result<Value, String> {
        let r = self.send(method, path, query, body).await?;
        interpret(&r)
    }

    pub async fn get(&self, path: &str, query: &[(String, String)]) -> Result<Value, String> {
        self.call(Method::GET, path, query, Body::None).await
    }

    pub async fn post(&self, path: &str, body: Option<&Value>) -> Result<Value, String> {
        let b = body.map(Body::Json).unwrap_or(Body::None);
        self.call(Method::POST, path, &[], b).await
    }

    pub async fn put(&self, path: &str, body: &Value) -> Result<Value, String> {
        self.call(Method::PUT, path, &[], Body::Json(body)).await
    }

    pub async fn patch(&self, path: &str, body: Option<&Value>) -> Result<Value, String> {
        let b = body.map(Body::Json).unwrap_or(Body::None);
        self.call(Method::PATCH, path, &[], b).await
    }

    pub async fn delete(&self, path: &str, query: &[(String, String)]) -> Result<Value, String> {
        self.call(Method::DELETE, path, query, Body::None).await
    }

    /// Upload a file as multipart/form-data under `field`, with extra text
    /// fields (e.g. `new_project_name`).
    pub async fn upload(
        &self,
        path: &str,
        field: &str,
        file_path: &str,
        extra: &[(&str, &str)],
    ) -> Result<Value, String> {
        self.upload_with(Method::POST, path, field, file_path, extra)
            .await
    }

    /// Same as [`upload`](Self::upload) with the HTTP method of the route
    /// (reference data updates are PUT multipart).
    pub async fn upload_with(
        &self,
        method: Method,
        path: &str,
        field: &str,
        file_path: &str,
        extra: &[(&str, &str)],
    ) -> Result<Value, String> {
        let bytes =
            std::fs::read(file_path).map_err(|e| format!("cannot read {file_path}: {e}"))?;
        let filename = std::path::Path::new(file_path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "upload.zip".into());
        let (ct, body) = multipart_body(extra, Some((field, &filename, &bytes)));
        self.call(method, path, &[], Body::Multipart(ct, body))
            .await
    }

    /// Multipart upload with text fields, JSON fields and an optional file
    /// part `(field, local path)`, with the API key.
    pub async fn upload_parts(
        &self,
        method: Method,
        path: &str,
        query: &[(String, String)],
        fields: &[(&str, &str)],
        json_fields: &[(&str, &str)],
        file: Option<(&str, &str)>,
    ) -> Result<Value, String> {
        let loaded = match file {
            Some((field, file_path)) => {
                let bytes = std::fs::read(file_path)
                    .map_err(|e| format!("cannot read {file_path}: {e}"))?;
                let filename = std::path::Path::new(file_path)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "upload.bin".into());
                Some((field, filename, bytes))
            }
            None => None,
        };
        let part = loaded
            .as_ref()
            .map(|(f, n, b)| (*f, n.as_str(), b.as_slice()));
        let (ct, body) = multipart_body_ext(fields, json_fields, part);
        self.call(method, path, query, Body::Multipart(ct, body))
            .await
    }

    /// Fetch a pre-signed download link WITHOUT the API key (the link points
    /// at object storage, not at the tenant) and write it to `dest`.
    pub async fn download_link(&self, link: &str, dest: &str) -> Result<u64, String> {
        if !link.starts_with("https://") {
            return Err(format!("refusing to download a non-https link: {link}"));
        }
        let r = self
            .plain
            .get(link)
            .send()
            .await
            .map_err(|e| describe_transport_error(&e))?;
        let status = r.status();
        let bytes = r.bytes().await.map_err(|e| e.to_string())?;
        if !status.is_success() {
            return Err(format!(
                "download of the export failed: HTTP {status}: {}",
                snippet(&String::from_utf8_lossy(&bytes), 300)
            ));
        }
        write_file(dest, &bytes)?;
        Ok(bytes.len() as u64)
    }
}

/// Write bytes to `dest`, creating the parent directory.
pub fn write_file(dest: &str, bytes: &[u8]) -> Result<(), String> {
    let p = std::path::Path::new(dest);
    if let Some(parent) = p.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    std::fs::write(p, bytes).map_err(|e| format!("cannot write {dest}: {e}"))
}

/// Refuse absolute URLs and anything that could redirect the request (and
/// the API key) to another host.
pub fn check_relative_path(path: &str) -> Result<(), String> {
    if !path.starts_with('/') || path.starts_with("//") {
        return Err(format!(
            "path must be relative to the tenant and start with '/' (got {path:?}); \
             the API key is only ever sent to the configured tenant"
        ));
    }
    if path.contains("://") || path.contains('\\') || path.chars().any(char::is_whitespace) {
        return Err(format!("invalid characters in path {path:?}"));
    }
    Ok(())
}

/// Percent-encode one path segment (project names may contain spaces).
pub fn seg(s: &str) -> String {
    urlencoding::encode(s).into_owned()
}

fn describe_transport_error(e: &reqwest::Error) -> String {
    if e.is_timeout() {
        "timeout: the tenant did not answer in time (raise WM_SAAS_TIMEOUT for exports/imports)"
            .into()
    } else if e.is_connect() {
        format!("cannot connect to the tenant: {e}")
    } else {
        e.to_string()
    }
}

fn snippet(s: &str, max: usize) -> String {
    let t = s.trim();
    if t.chars().count() <= max {
        t.to_string()
    } else {
        format!("{}...", t.chars().take(max).collect::<String>())
    }
}

/// Turn a raw answer into JSON or a one-line error.
pub fn interpret(r: &SaasResponse) -> Result<Value, String> {
    let text = r.text();
    let trimmed = text.trim();
    if !r.status.is_success() {
        return Err(describe_saas_error(r.status, trimmed));
    }
    if trimmed.is_empty() {
        return Ok(json!({"status": r.status.as_u16()}));
    }
    if trimmed.starts_with('<') {
        // The tenant answers unknown paths and expired sessions with the
        // console's HTML shell, sometimes with a 200.
        return Err(format!(
            "HTTP {}: the tenant answered an HTML page, not the API (unknown path, or the \
             request was not authenticated): {}",
            r.status,
            snippet(trimmed, 200)
        ));
    }
    match serde_json::from_str::<Value>(trimmed) {
        Ok(v) => match envelope_error(&v) {
            Some(msg) => Err(format!(
                "HTTP {} but the tenant reports an error: {msg}",
                r.status
            )),
            None => Ok(v),
        },
        // Plain-text success bodies (a configuration value, a YAML manifest).
        Err(_) => Ok(json!({"status": r.status.as_u16(), "text": trimmed})),
    }
}

/// The error message carried by an IWHI JSON envelope, if the document is
/// one: `{"integration":{"message":{"code":-1,"description":...}}}`,
/// `{"message":{"code":-1,"description":...}}`, `{"code":-1,"description":...}`,
/// or v1's `{"error": {...}}` with no `output`.
pub fn envelope_error(v: &Value) -> Option<String> {
    let coded = |m: &Value| -> Option<String> {
        let code = m.get("code")?.as_i64()?;
        (code < 0).then(|| {
            m.get("description")
                .or_else(|| m.get("message"))
                .map(|d| {
                    d.as_str()
                        .map(str::to_string)
                        .unwrap_or_else(|| d.to_string())
                })
                .unwrap_or_else(|| format!("code {code}"))
        })
    };
    if let Some(m) = v.pointer("/integration/message")
        && let Some(e) = coded(m)
    {
        return Some(e);
    }
    if let Some(m) = v.get("message").filter(|m| m.is_object())
        && let Some(e) = coded(m)
    {
        return Some(e);
    }
    if let Some(e) = coded(v) {
        return Some(e);
    }
    if v.get("output").is_none()
        && let Some(err) = v.get("error").filter(|e| !e.is_null())
    {
        return Some(error_text(err));
    }
    None
}

fn error_text(err: &Value) -> String {
    match err {
        Value::String(s) => s.clone(),
        Value::Object(o) => o
            .get("message")
            .or_else(|| o.get("description"))
            .or_else(|| o.get("errorMessage"))
            .and_then(Value::as_str)
            .map(|m| match o.get("code") {
                Some(c) if !c.is_null() => format!("{m} (code {c})"),
                _ => m.to_string(),
            })
            .unwrap_or_else(|| err.to_string()),
        _ => err.to_string(),
    }
}

/// One-line description of a failed call, with a hint for the statuses
/// whose cause is always the same.
pub fn describe_saas_error(status: StatusCode, body: &str) -> String {
    // Flow runs answer with the Integration Server's own error document.
    let detail = crate::client::summarize_is_error(body)
        .or_else(|| {
            serde_json::from_str::<Value>(body).ok().and_then(|v| {
                envelope_error(&v).or_else(|| {
                    v.get("message")
                        .or_else(|| v.get("errorMessage"))
                        .or_else(|| v.get("description"))
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
            })
        })
        .unwrap_or_else(|| {
            if body.starts_with('<') {
                "HTML page (the path does not exist on this tenant)".into()
            } else {
                snippet(body, 1500)
            }
        });
    // The public API layer knows the route but the IS-side backend behind it
    // (error codes IC_*, ORIGIN_*) answers its HTML 404: the tenant version
    // does not serve it yet.
    let detail = if detail.contains("<title>404 Not Found</title>")
        || detail.contains("Your requested page not found")
    {
        let code = serde_json::from_str::<Value>(body)
            .ok()
            .and_then(|v| {
                v.pointer("/error/errorSource/errorCode")
                    .or_else(|| v.pointer("/errorSource/errorCode"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_default();
        format!(
            "the tenant's API layer knows this route but its backend{} does not serve it on this tenant version (HTML 404 behind the API): see SAAS_API_GAP.md",
            if code.is_empty() {
                String::new()
            } else {
                format!(" ({code})")
            }
        )
    } else {
        detail
    };
    let hint = match status.as_u16() {
        401 => {
            " -- the API key is missing, expired or revoked (IBM SaaS Console > Access management > API keys), or you are not the owner of this runtime"
        }
        403 => {
            " -- the role behind this API key does not allow this operation (service-ID keys can only run flows/workflows)"
        }
        404 => " -- check the project name / asset id (list them first)",
        _ => "",
    };
    if detail.is_empty() {
        format!("HTTP {status}{hint}")
    } else {
        format!("HTTP {status}: {detail}{hint}")
    }
}

/// Encode a multipart/form-data body by hand (no extra dependency): text
/// fields first, then an optional file part `(field, filename, bytes)`.
pub fn multipart_body(
    fields: &[(&str, &str)],
    file: Option<(&str, &str, &[u8])>,
) -> (String, Vec<u8>) {
    multipart_body_ext(fields, &[], file)
}

/// [`multipart_body`] plus `json_fields`, sent as `application/json` parts
/// (the console and the security-store APIs read their JSON that way).
pub fn multipart_body_ext(
    fields: &[(&str, &str)],
    json_fields: &[(&str, &str)],
    file: Option<(&str, &str, &[u8])>,
) -> (String, Vec<u8>) {
    let boundary = format!(
        "----wm-mcp-{:x}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default()
    );
    let quote = |s: &str| s.replace('"', "%22").replace(['\r', '\n'], " ");
    let mut out = Vec::new();
    for (name, value) in fields {
        out.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"\r\n\r\n{value}\r\n",
                quote(name)
            )
            .as_bytes(),
        );
    }
    for (name, value) in json_fields {
        out.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"; filename=\"blob\"\r\nContent-Type: application/json\r\n\r\n{value}\r\n",
                quote(name)
            )
            .as_bytes(),
        );
    }
    if let Some((name, filename, bytes)) = file {
        out.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"; filename=\"{}\"\r\nContent-Type: application/octet-stream\r\n\r\n",
                quote(name),
                quote(filename)
            )
            .as_bytes(),
        );
        out.extend_from_slice(bytes);
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resp(status: u16, body: &str) -> SaasResponse {
        SaasResponse {
            status: StatusCode::from_u16(status).unwrap(),
            body: body.as_bytes().to_vec(),
        }
    }

    #[test]
    fn relative_paths_only() {
        assert!(check_relative_path("/apis/v1/rest/projects").is_ok());
        assert!(check_relative_path("apis/v1/rest/projects").is_err());
        assert!(check_relative_path("//evil.example/x").is_err());
        assert!(check_relative_path("/redirect?to=https://evil.example").is_err());
        assert!(check_relative_path("/apis/v1/rest/projects/a b").is_err());
    }

    #[test]
    fn segments_are_percent_encoded() {
        assert_eq!(seg("My Project/1"), "My%20Project%2F1");
    }

    #[test]
    fn success_bodies() {
        assert_eq!(interpret(&resp(204, "")).unwrap(), json!({"status": 204}));
        assert_eq!(
            interpret(&resp(200, r#"{"output":[1]}"#)).unwrap(),
            json!({"output": [1]})
        );
        let v = interpret(&resp(200, "version: \"1.0\"\ninfo: x")).unwrap();
        assert_eq!(v["text"], "version: \"1.0\"\ninfo: x");
    }

    #[test]
    fn envelopes_with_negative_codes_are_errors_even_on_200() {
        let e = interpret(&resp(
            200,
            r#"{"integration":{"message":{"code":-1,"description":"Could not find the Edge runtime."}}}"#,
        ))
        .unwrap_err();
        assert!(e.contains("Could not find the Edge runtime."), "{e}");
        let e = interpret(&resp(
            401,
            r#"{"message":{"code":-1,"description":"401-Unauthorized"}}"#,
        ))
        .unwrap_err();
        assert!(
            e.starts_with("HTTP 401 Unauthorized: 401-Unauthorized"),
            "{e}"
        );
        assert!(e.contains("API key"), "{e}");
        // code 0 is a success message, not an error
        assert!(
            interpret(&resp(
                200,
                r#"{"code":0,"description":"Property was updated"}"#
            ))
            .is_ok()
        );
    }

    #[test]
    fn v1_error_wrapper_without_output_is_an_error() {
        let e = interpret(&resp(
            200,
            r#"{"error":{"message":"Project not found","code":404}}"#,
        ))
        .unwrap_err();
        assert!(e.contains("Project not found (code 404)"), "{e}");
        assert!(interpret(&resp(200, r#"{"output":{"a":1},"error":null}"#)).is_ok());
    }

    #[test]
    fn is_error_documents_are_summarized() {
        let body = r#"{"$error":"fld_1.integrations:x","$errorType":"com.wm.app.b2b.server.UnknownServiceException","$errorDump":"x"}"#;
        let e = interpret(&resp(404, body)).unwrap_err();
        assert!(
            e.starts_with("HTTP 404 Not Found: fld_1.integrations:x (UnknownServiceException"),
            "{e}"
        );
    }

    #[test]
    fn proxied_backend_404s_are_explained() {
        let body = r#"{"error":{"message":"\n<!DOCTYPE html><html><head><title>404 Not Found</title></head><body><h2>Your requested page not found!!</h2></body></html>","code":404,"errorSource":{"errorCode":"IC_1118","statusCode":404}}}"#;
        let e = describe_saas_error(StatusCode::NOT_FOUND, body);
        assert!(
            e.contains("(IC_1118)") && e.contains("SAAS_API_GAP.md"),
            "{e}"
        );
    }

    #[test]
    fn html_pages_are_never_mistaken_for_data() {
        let e = interpret(&resp(200, "<!DOCTYPE html><html>console</html>")).unwrap_err();
        assert!(e.contains("HTML page"), "{e}");
        let e = interpret(&resp(404, "<html>nope</html>")).unwrap_err();
        assert!(e.contains("does not exist on this tenant"), "{e}");
    }

    #[test]
    fn multipart_body_has_fields_file_and_closing_boundary() {
        let (ct, body) = multipart_body(
            &[("new_project_name", "Copy")],
            Some(("project", "p.zip", b"PK\x03\x04")),
        );
        let boundary = ct.strip_prefix("multipart/form-data; boundary=").unwrap();
        let text = String::from_utf8_lossy(&body);
        assert!(text.contains("name=\"new_project_name\"\r\n\r\nCopy\r\n"));
        assert!(text.contains("name=\"project\"; filename=\"p.zip\""));
        assert!(text.ends_with(&format!("--{boundary}--\r\n")));
    }

    #[test]
    fn client_without_key_reports_the_problem_instead_of_calling() {
        let t = crate::config::SaasConfig {
            url: Some("https://t.example".into()),
            timeout: 5,
            ..Default::default()
        }
        .resolve();
        let c = SaasClient::new(&t);
        assert!(c.problem().unwrap().contains("no API key"));
    }
}
