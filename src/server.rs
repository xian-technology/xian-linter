//! HTTP transport for the native linter.

use std::{env, io::Read};

use axum::{
    Json, Router,
    body::{Body, to_bytes},
    extract::Query,
    http::{HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use flate2::bufread::MultiGzDecoder;
use serde::Deserialize;
use tower_http::cors::{AllowOrigin, Any, CorsLayer};
use xian_compiler_core::CompilerDiagnostic;

use crate::{
    ContractName, Diagnostic, InvalidContractName, LintMode, LintResponse, lint,
    source_size_diagnostic,
};

const LIMIT: usize = 1_000_000;
const MAX_GZIP_RATIO: usize = 100;

#[derive(Clone, Copy)]
enum Encoding {
    Plain,
    Base64,
    Gzip,
}

#[derive(Deserialize)]
struct LintQuery {
    mode: Option<String>,
    lint_mode: Option<String>,
    whitelist_patterns: Option<String>,
    contract_name: Option<String>,
}

impl LintQuery {
    fn mode(&self) -> Result<LintMode, BadRequest> {
        self.mode
            .as_deref()
            .filter(|mode| !mode.is_empty())
            .or(self.lint_mode.as_deref())
            .unwrap_or_default()
            .parse::<LintMode>()
            .map_err(|error| BadRequest(error.to_string()))
    }

    fn contract(&self) -> Result<Option<ContractName>, BadRequest> {
        self.contract_name
            .as_deref()
            .filter(|name| !name.is_empty())
            .map(str::parse)
            .transpose()
            .map_err(|error: InvalidContractName| BadRequest(error.to_string()))
    }

    fn whitelist(&self) -> Option<Vec<&str>> {
        self.whitelist_patterns
            .as_deref()
            .filter(|value| !value.is_empty())
            .map(|value| value.split(',').collect())
    }
}

struct BadRequest(String);

impl IntoResponse for BadRequest {
    fn into_response(self) -> Response {
        (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "detail": self.0 })),
        )
            .into_response()
    }
}

fn bad_request(message: &str) -> BadRequest {
    BadRequest(message.to_owned())
}

fn decode_gzip(body: &[u8]) -> Result<Vec<u8>, BadRequest> {
    let mut decompressor = MultiGzDecoder::new(body).take(LIMIT as u64 + 1);
    let mut output = Vec::new();
    decompressor
        .read_to_end(&mut output)
        .map_err(|_| bad_request("Invalid gzip data"))?;
    if output.len() > LIMIT {
        return Err(bad_request("Code size too large"));
    }
    if output.len() > body.len() * MAX_GZIP_RATIO {
        return Err(bad_request("Gzip compression ratio too high"));
    }
    Ok(output)
}

fn decode_base64(body: &[u8]) -> Result<Vec<u8>, base64::DecodeError> {
    let input: Vec<_> = body
        .iter()
        .copied()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    STANDARD.decode(input)
}

fn processing_error(error: impl std::fmt::Display) -> Json<LintResponse> {
    let diagnostic = CompilerDiagnostic::error("E000", format!("Processing error: {error}"));
    Json(vec![Diagnostic::from(diagnostic)].into())
}

async fn lint_request(
    query: LintQuery,
    body: Body,
    encoding: Encoding,
) -> Result<Json<LintResponse>, BadRequest> {
    let mode = query.mode()?;
    let contract = query.contract()?;
    let body = to_bytes(body, LIMIT)
        .await
        .map_err(|_| bad_request("Code size too large"))?;
    if body.is_empty() {
        return Err(bad_request("Empty request body"));
    }
    tokio::task::spawn_blocking(move || lint_body(query, mode, contract, &body, encoding))
        .await
        .unwrap_or_else(|error| Ok(processing_error(error)))
}

fn lint_body(
    query: LintQuery,
    mode: LintMode,
    contract: Option<ContractName>,
    body: &[u8],
    encoding: Encoding,
) -> Result<Json<LintResponse>, BadRequest> {
    let decoded;
    let bytes = match encoding {
        Encoding::Plain => body,
        Encoding::Gzip => {
            decoded = decode_gzip(body)?;
            &decoded
        }
        Encoding::Base64 => {
            decoded = match decode_base64(body) {
                Ok(decoded) => decoded,
                Err(error) => return Ok(processing_error(error)),
            };
            &decoded
        }
    };
    if let Some(diagnostic) = source_size_diagnostic(bytes.len()) {
        return Ok(Json(vec![diagnostic].into()));
    }
    let source =
        std::str::from_utf8(bytes).map_err(|_| bad_request("Source must be valid UTF-8"))?;
    if source.trim().is_empty() {
        return Err(bad_request("Empty code"));
    }
    Ok(Json(
        lint(
            source,
            mode,
            query.whitelist().as_deref(),
            contract.as_ref(),
        )
        .into(),
    ))
}

fn is_local_origin(origin: &str) -> bool {
    let Some((scheme, authority)) = origin.split_once("://") else {
        return false;
    };
    matches!(scheme, "http" | "https")
        && matches!(origin_host(authority), "localhost" | "127.0.0.1" | "[::1]")
}

fn origin_host(authority: &str) -> &str {
    // Strip a numeric port while leaving the colons in a bare IPv6 host intact.
    authority
        .rsplit_once(':')
        .filter(|(_, port)| !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit()))
        .map_or(authority, |(host, _)| host)
}

fn origin_policy(
    origins: Option<&str>,
) -> Result<AllowOrigin, axum::http::header::InvalidHeaderValue> {
    if let Some(origins) = origins {
        let values = origins
            .split(',')
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(HeaderValue::from_str)
            .collect::<Result<Vec<_>, _>>()?;
        // A wildcard enables all origins, as in the original server.
        return Ok(if values.iter().any(|value| value == "*") {
            AllowOrigin::any()
        } else {
            AllowOrigin::list(values)
        });
    }
    Ok(AllowOrigin::predicate(|origin, _| {
        origin.to_str().is_ok_and(is_local_origin)
    }))
}

/// Build the service. An explicit comma-separated CORS allowlist replaces loopback origins.
pub fn router(origins: Option<&str>) -> Result<Router, axum::http::header::InvalidHeaderValue> {
    Ok(Router::new()
        .route(
            "/lint",
            post(|Query(query), body| lint_request(query, body, Encoding::Plain)),
        )
        .route(
            "/lint_base64",
            post(|Query(query), body| lint_request(query, body, Encoding::Base64)),
        )
        .route(
            "/lint_gzip",
            post(|Query(query), body| lint_request(query, body, Encoding::Gzip)),
        )
        .layer(
            CorsLayer::new()
                .allow_origin(origin_policy(origins)?)
                .allow_methods(Any)
                .allow_headers(Any),
        ))
}

fn setting(name: &str, default: &str) -> String {
    env::var(name)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| default.to_owned())
}

/// Start the service using the XIAN_LINTER_* environment variables.
pub fn run() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let host = setting("XIAN_LINTER_HOST", "127.0.0.1");
    let port = setting("XIAN_LINTER_PORT", "8000").parse::<u16>()?;
    let origins = env::var("XIAN_LINTER_CORS_ORIGINS").ok();
    let app = router(origins.as_deref())?;
    let runtime = tokio::runtime::Runtime::new()?;
    runtime.block_on(async {
        let listener = tokio::net::TcpListener::bind((host.as_str(), port)).await?;
        eprintln!("Xian linter listening on http://{}", listener.local_addr()?);
        axum::serve(listener, app)
            .with_graceful_shutdown(shutdown())
            .await
    })?;
    Ok(())
}

async fn shutdown() {
    if let Err(error) = wait_for_shutdown().await {
        eprintln!("Cannot listen for shutdown signal: {error}");
        std::future::pending::<()>().await;
    }
}

#[cfg(unix)]
async fn wait_for_shutdown() -> std::io::Result<()> {
    use tokio::signal::unix::{SignalKind, signal};

    let mut terminate = signal(SignalKind::terminate())?;
    tokio::select! {
        result = tokio::signal::ctrl_c() => result,
        _ = terminate.recv() => Ok(()),
    }
}

#[cfg(not(unix))]
use tokio::signal::ctrl_c as wait_for_shutdown;
