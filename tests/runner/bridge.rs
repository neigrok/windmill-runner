use axum::http::{HeaderMap, StatusCode};
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use windmill_runner::bridge::Bridge;
use windmill_runner::windmill::AgentKey;

async fn answer(headers: HeaderMap, Json(message): Json<Value>) -> (StatusCode, Json<Value>) {
    if headers.get("Authorization").is_none_or(|key| key != "Bearer synthetic-key") {
        return (StatusCode::UNAUTHORIZED, Json(json!({})));
    }

    let reply = json!({"jsonrpc": "2.0", "id": message["id"], "result": message["method"]});
    (StatusCode::OK, Json(reply))
}

async fn pass_through(key: &str, input: &str) -> Vec<Value> {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}/mcp", listener.local_addr().unwrap());
    let app = Router::new().route("/mcp", post(answer));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let bridge = Bridge::new(reqwest::Client::new(), &endpoint, AgentKey::new(key));
    let mut output = Vec::new();
    bridge.run(input.as_bytes(), &mut output).await.unwrap();

    let output = String::from_utf8(output).unwrap();
    output.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

#[tokio::test]
async fn each_request_is_answered_and_a_notification_is_not() {
    let input = r#"{"jsonrpc":"2.0","id":0,"method":"initialize"}
{"jsonrpc":"2.0","method":"notifications/initialized"}
not a message
{"jsonrpc":"2.0","id":"one","method":"tools/list"}
"#;

    let replies = pass_through("synthetic-key", input).await;

    assert_eq!(
        replies,
        [
            json!({"jsonrpc": "2.0", "id": 0, "result": "initialize"}),
            json!({"jsonrpc": "2.0", "id": "one", "result": "tools/list"}),
        ]
    );
}

#[tokio::test]
async fn a_refused_key_comes_back_as_the_requests_own_error() {
    let input = r#"{"jsonrpc":"2.0","id":7,"method":"tools/list"}"#;

    let replies = pass_through("another-key", input).await;

    let error = json!({
        "code": -32000,
        "message": "Windmill gave no answer: it said 401 Unauthorized",
    });
    assert_eq!(
        replies,
        [json!({"jsonrpc": "2.0", "id": 7, "error": error})]
    );
}
