use std::io::Write;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use flate2::{Compression, write::GzEncoder};
use serde_json::{Value, json};
use tower::ServiceExt;
use xian_linter::server::router;

const VALID: &str = "@export\ndef f():\n    return 1\n";

#[tokio::test]
async fn every_source_transport_rejects_invalid_utf8() {
    let app = router(None).unwrap();
    let source = b"@export\ndef f():\n    return '\xff'\n";
    for (path, body) in [
        ("/lint", source.to_vec()),
        ("/lint_base64", STANDARD.encode(source).into_bytes()),
        ("/lint_gzip", gzip(source)),
    ] {
        assert_eq!(
            post(app.clone(), path, body).await,
            (
                StatusCode::BAD_REQUEST,
                json!({"detail": "Source must be valid UTF-8"})
            ),
        );
    }
    let mut over_limit = vec![b' '; xian_compiler_core::MAX_SOURCE_BYTES];
    over_limit.extend_from_slice("雪".as_bytes());
    let (_, body) = post(app, "/lint", over_limit).await;
    assert_eq!(body["errors"][0]["code"], "xian.limit.source_bytes");
}

fn gzip(source: &[u8]) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(source).unwrap();
    encoder.finish().unwrap()
}

async fn post(app: Router, path: &str, data: impl Into<Body>) -> (StatusCode, Value) {
    let response = app
        .oneshot(Request::post(path).body(data.into()).unwrap())
        .await
        .unwrap();
    let (parts, body) = response.into_parts();
    let body = to_bytes(body, 1_000_000).await.unwrap();
    (parts.status, serde_json::from_slice(&body).unwrap())
}

#[tokio::test]
async fn all_transports_return_the_same_json() {
    let app = router(None).unwrap();
    let source = "@export\ndef f():\n    return missing_name";
    let (status, raw) = post(app.clone(), "/lint", source).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        raw,
        json!({
            "success": false,
            "errors": [{
                "code": "W001",
                "severity": "warning",
                "message": "undefined name 'missing_name'",
                "position": { "line": 3, "col": 11, "end_line": 3, "end_col": 11 }
            }]
        })
    );
    assert_eq!(
        post(app.clone(), "/lint_base64", STANDARD.encode(source)).await,
        (status, raw.clone()),
    );
    assert_eq!(
        post(app, "/lint_gzip", gzip(source.as_bytes())).await,
        (status, raw)
    );
}

#[tokio::test]
async fn gzip_lints_source_across_members() {
    let app = router(None).unwrap();
    let body = [gzip(b"@export\ndef f():\n"), gzip(b"    return 1\n")].concat();
    assert_eq!(
        post(app, "/lint_gzip", body).await,
        (StatusCode::OK, json!({"success": true, "errors": []}))
    );
}

#[tokio::test]
async fn base64_accepts_wrapped_source_but_reports_corrupted_encoding() {
    let app = router(None).unwrap();
    let encoded = STANDARD.encode(VALID);
    let (prefix, suffix) = encoded.split_at(8);
    let (status, success) = post(
        app.clone(),
        "/lint_base64",
        format!("{prefix}\r\n{suffix}\n"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(success, json!({"success": true, "errors": []}));

    for misplaced in ["!", "é"] {
        let (status, report) = post(
            app.clone(),
            "/lint_base64",
            format!("{prefix}{misplaced}{suffix}"),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(report["success"], false);
        assert_eq!(report["errors"][0]["code"], "E000");
    }
}

#[tokio::test]
async fn limits_and_invalid_transports_return_structured_errors() {
    let app = router(None).unwrap();
    let cases = [
        ("/lint", vec![], "Empty request body"),
        ("/lint", b"   ".to_vec(), "Empty code"),
        ("/lint", vec![b' '; 1_000_001], "Code size too large"),
        ("/lint_base64", vec![b'A'; 1_000_001], "Code size too large"),
        ("/lint_gzip", vec![b'A'; 1_000_001], "Code size too large"),
        (
            "/lint_gzip",
            gzip(&vec![b' '; 1_000_001]),
            "Code size too large",
        ),
        (
            "/lint_gzip",
            gzip(&vec![b' '; 64_000]),
            "Gzip compression ratio too high",
        ),
        ("/lint_gzip", b"not gzip".to_vec(), "Invalid gzip data"),
        (
            "/lint_gzip",
            [gzip(VALID.as_bytes()), vec![0]].concat(),
            "Invalid gzip data",
        ),
        (
            "/lint_gzip",
            gzip(VALID.as_bytes())[..24].to_vec(),
            "Invalid gzip data",
        ),
    ];
    for (path, body, detail) in cases {
        assert_eq!(
            post(app.clone(), path, body).await,
            (StatusCode::BAD_REQUEST, json!({ "detail": detail }))
        );
    }
    let (status, result) = post(app.clone(), "/lint_base64", "A").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(result["errors"][0]["code"], "E000");
    let (status, result) = post(
        app,
        "/lint",
        vec![b' '; 999_999]
            .into_iter()
            .chain(*b"x")
            .collect::<Vec<_>>(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(result["errors"][0]["code"], "xian.limit.source_bytes");
}

#[tokio::test]
async fn profiles_and_whitelists_are_selected_at_the_boundary() {
    let app = router(None).unwrap();
    let source = "@export\ndef f(x: float):\n    return x";
    let (_, current) = post(app.clone(), "/lint", source).await;
    assert_eq!(current["success"], false);
    for query in ["mode=xian_vm_v1", "lint_mode=xian_vm_v1", "mode=python"] {
        assert_eq!(
            post(app.clone(), &format!("/lint?{query}"), source).await.1["success"],
            true
        );
    }
    let (status, payload) = post(app.clone(), "/lint?mode=invalid", source).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        payload["detail"]
            .as_str()
            .unwrap()
            .contains("Unsupported lint mode 'invalid'")
    );
    let (_, result) = post(
        app,
        "/lint?whitelist_patterns=my_helper",
        "@export\ndef f():\n    return my_helper",
    )
    .await;
    assert_eq!(result["errors"].as_array().unwrap().len(), 1);
    assert_eq!(result["errors"][0]["message"], "undefined name 'export'");
}

#[tokio::test]
async fn a_contract_name_reports_a_self_import_on_every_transport() {
    let app = router(None).unwrap();
    let source = "import con_self\n\n@export\ndef f():\n    return con_self.f()\n";
    for (path, body) in [
        ("/lint", source.as_bytes().to_vec()),
        ("/lint_base64", STANDARD.encode(source).into_bytes()),
        ("/lint_gzip", gzip(source.as_bytes())),
    ] {
        for (query, reported) in [
            ("?contract_name=con_self", true),
            ("?contract_name=con_other", false),
            ("?contract_name=", false),
            ("", false),
        ] {
            let (status, result) = post(app.clone(), &format!("{path}{query}"), body.clone()).await;
            assert_eq!(status, StatusCode::OK);
            let codes: Vec<_> = result["errors"]
                .as_array()
                .unwrap()
                .iter()
                .map(|error| error["code"].as_str().unwrap())
                .collect();
            assert_eq!(codes.contains(&"xian.lint.E027"), reported, "{path}{query}");
        }
    }
    let (status, result) = post(app, "/lint?contract_name=Con_Self", source).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        result["detail"]
            .as_str()
            .unwrap()
            .contains("Invalid contract name 'Con_Self'")
    );
}

#[tokio::test]
async fn cors_allows_only_loopback_or_the_configured_origins() {
    let cases = [
        (None, "http://localhost:5173", true),
        (None, "http://127.0.0.1:8000", true),
        (None, "http://[::1]:5173", true),
        (None, "https://[::1]", true),
        (None, "https://localhost:00080", true),
        (None, "https://public.example", false),
        (None, "http://localhost:", false),
        (None, "http://localhost:8x", false),
        (None, "http://localhost:8/path", false),
        (None, "http://localhost.example:80", false),
        (None, "http://localhost@public.example", false),
        (None, "http://[::1]example:80", false),
        (None, "http://::1", false),
        (None, "ftp://localhost", false),
        (None, "localhost:80", false),
        (
            Some(" https://ide.example , https://other.example "),
            "https://ide.example",
            true,
        ),
        (Some("https://ide.example"), "http://localhost:5173", false),
        (Some(""), "http://localhost:5173", false),
        (Some("*"), "https://public.example", true),
    ];
    for (config, origin, allowed) in cases {
        let response = router(config)
            .unwrap()
            .oneshot(
                Request::builder()
                    .method("OPTIONS")
                    .uri("/lint")
                    .header("origin", origin)
                    .header("access-control-request-method", "POST")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            response
                .headers()
                .contains_key("access-control-allow-origin"),
            allowed,
            "{config:?} {origin}"
        );
    }
}

#[tokio::test]
async fn gzip_accepts_exactly_the_maximum_ratio() {
    let mut source = VALID.as_bytes().to_vec();
    source.resize(64_000, b' ');
    // The optional gzip comment pads the compressed size to exactly 640 bytes.
    let comment = "x".repeat(640 - gzip(&source).len() - 1);
    let mut encoder = flate2::GzBuilder::new()
        .comment(comment)
        .write(Vec::new(), Compression::default());
    encoder.write_all(&source).unwrap();
    let compressed = encoder.finish().unwrap();
    assert_eq!(compressed.len(), 640);
    assert_eq!(
        post(router(None).unwrap(), "/lint_gzip", compressed).await,
        (StatusCode::OK, json!({"success": true, "errors": []}))
    );
}
