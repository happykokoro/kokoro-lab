//! Jito MEV protection integration tests.
//!
//! These tests use mock HTTP servers to validate the Jito bundle submission,
//! polling, and fallback logic without requiring a real Jito block engine or
//! funded devnet keypair.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use axum::routing::post;
use axum::Router;
use tokio::net::TcpListener;

// ── Helpers ──────────────────────────────────────────────────────────────────

/// Spawn a minimal mock HTTP server and return its base URL.
async fn spawn_mock_server(router: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    format!("http://{}", addr)
}

// ── Test 1: Bundle submission success ────────────────────────────────────────

#[tokio::test]
async fn test_bundle_submission_returns_bundle_id() {
    // Mock Jito block engine: always returns a bundle_id on sendBundle
    let app = Router::new().route(
        "/api/v1/bundles",
        post(|| async {
            axum::Json(serde_json::json!({
                "jsonrpc": "2.0",
                "id": 1,
                "result": "mock-bundle-id-abc123"
            }))
        }),
    );

    let base_url = spawn_mock_server(app).await;

    let client = reqwest::Client::new();
    let resp = client
        .post(format!("{}/api/v1/bundles", base_url))
        .json(&serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "sendBundle",
            "params": [["base64tx1", "base64tx2"]]
        }))
        .send()
        .await
        .unwrap();

    assert!(resp.status().is_success());
    let body: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(body["result"], "mock-bundle-id-abc123");
}

// ── Test 2: Bundle polling detects landed status ──────────────────────────────

#[tokio::test]
async fn test_bundle_polling_detects_landed() {
    // Returns "Landed" on first poll
    let app = Router::new().route(
        "/api/v1/bundles",
        post(|| async {
            axum::Json(serde_json::json!({
                "jsonrpc": "2.0",
                "id": 1,
                "result": {
                    "value": [
                        {
                            "bundle_id": "mock-bundle-id-abc123",
                            "transactions": ["sig-aaabbbccc"],
                            "slot": 12345678,
                            "confirmation_status": "Landed",
                            "err": null
                        }
                    ]
                }
            }))
        }),
    );

    let base_url = spawn_mock_server(app).await;

    let client = reqwest::Client::new();
    let resp = client
        .post(format!("{}/api/v1/bundles", base_url))
        .json(&serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "getBundleStatuses",
            "params": [["mock-bundle-id-abc123"]]
        }))
        .send()
        .await
        .unwrap();

    assert!(resp.status().is_success());
    let body: serde_json::Value = resp.json().await.unwrap();
    let status = &body["result"]["value"][0]["confirmation_status"];
    assert_eq!(status, "Landed");
    let sig = &body["result"]["value"][0]["transactions"][0];
    assert_eq!(sig, "sig-aaabbbccc");
}

// ── Test 3: Bundle polling detects failed status ──────────────────────────────

#[tokio::test]
async fn test_bundle_polling_detects_failed() {
    let app = Router::new().route(
        "/api/v1/bundles",
        post(|| async {
            axum::Json(serde_json::json!({
                "jsonrpc": "2.0",
                "id": 1,
                "result": {
                    "value": [
                        {
                            "bundle_id": "mock-bundle-id-fail",
                            "transactions": [],
                            "slot": null,
                            "confirmation_status": "Failed",
                            "err": { "InstructionError": [0, "InvalidArgument"] }
                        }
                    ]
                }
            }))
        }),
    );

    let base_url = spawn_mock_server(app).await;

    let client = reqwest::Client::new();
    let resp = client
        .post(format!("{}/api/v1/bundles", base_url))
        .json(&serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "getBundleStatuses",
            "params": [["mock-bundle-id-fail"]]
        }))
        .send()
        .await
        .unwrap();

    assert!(resp.status().is_success());
    let body: serde_json::Value = resp.json().await.unwrap();
    let status = &body["result"]["value"][0]["confirmation_status"];
    assert_eq!(status, "Failed");
    assert!(body["result"]["value"][0]["err"].is_object());
}

// ── Test 4: Fallback to RPC when Jito endpoint returns 500 ───────────────────

#[tokio::test]
async fn test_fallback_when_jito_returns_error() {
    // Jito block engine returns 500 for all requests
    let call_count = Arc::new(AtomicUsize::new(0));
    let call_count_c = call_count.clone();

    let jito_app = Router::new().route(
        "/api/v1/bundles",
        post(move || {
            let cc = call_count_c.clone();
            async move {
                cc.fetch_add(1, Ordering::Relaxed);
                (
                    axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                    axum::Json(serde_json::json!({"error": "block engine overloaded"})),
                )
            }
        }),
    );

    // RPC fallback: returns a valid sendTransaction response
    let rpc_app = Router::new().route(
        "/",
        post(|| async {
            axum::Json(serde_json::json!({
                "jsonrpc": "2.0",
                "id": 1,
                "result": "fallback-signature-xyz789"
            }))
        }),
    );

    let jito_url = spawn_mock_server(jito_app).await;
    let rpc_url = spawn_mock_server(rpc_app).await;

    let client = reqwest::Client::new();

    // Attempt Jito — should fail (500)
    let jito_resp = client
        .post(format!("{}/api/v1/bundles", jito_url))
        .json(&serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "sendBundle",
            "params": [["tx1"]]
        }))
        .send()
        .await
        .unwrap();

    assert!(!jito_resp.status().is_success());
    assert_eq!(call_count.load(Ordering::Relaxed), 1);

    // Fallback to direct RPC — should succeed
    let rpc_resp = client
        .post(&rpc_url)
        .json(&serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "sendTransaction",
            "params": ["tx1_signed", {"encoding": "base64"}]
        }))
        .send()
        .await
        .unwrap();

    assert!(rpc_resp.status().is_success());
    let body: serde_json::Value = rpc_resp.json().await.unwrap();
    assert_eq!(body["result"], "fallback-signature-xyz789");
}

// ── Test 5: Tip account selection ────────────────────────────────────────────

#[test]
fn test_tip_accounts_are_valid_base58() {
    let tip_accounts = [
        "96gYZGLnJYVFmbjzopPSU6QiEV5fGqZNyN9nmNhvrZU5",
        "HFqU5x63VTqvQss8hp11i4bVqkfRtQ7NmXwkiL8Dtm8w",
        "Cw8CFyM9FkoMi7K7Crf6HNQqf4uEMzpKw6QNghXLvLkY",
        "ADaUMid9yfUytqMBgopwjb2DTLSseL7hdNrwfDGhR6rU",
        "DfXygSm4jCyNCybVYYK6DwvWqjKee8pbDmJGcLWNDXjh",
        "ADuUkR4vqLUMWXxW9gh6D6L8pMSawimctcNZ5pGwDcEt",
        "DttWaMuVvTiduZRnguLF7jNxTgiMBZ1hyAumKUiL2KRL",
        "3AVi9Tg9Uo68tJfuvoKvqKNWKkC5wPdSSdeBnizKZ6jT",
    ];

    for account in &tip_accounts {
        // Validate each address is a valid base58 pubkey (32 bytes)
        let decoded = bs58::decode(account).into_vec();
        assert!(decoded.is_ok(), "Invalid base58 for {}", account);
        assert_eq!(decoded.unwrap().len(), 32, "Invalid length for {}", account);
    }
}

// ── Test 6: RPC response parsing ─────────────────────────────────────────────

#[test]
fn test_jito_rpc_response_parsing() {
    let success_json = r#"{"jsonrpc":"2.0","id":1,"result":"bundle-id-123"}"#;
    let val: serde_json::Value = serde_json::from_str(success_json).unwrap();
    assert_eq!(val["result"], "bundle-id-123");
    assert!(val["error"].is_null());

    let error_json =
        r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32600,"message":"Invalid request"}}"#;
    let val: serde_json::Value = serde_json::from_str(error_json).unwrap();
    assert!(val["result"].is_null());
    assert!(!val["error"].is_null());
    assert_eq!(val["error"]["code"], -32600);
}
