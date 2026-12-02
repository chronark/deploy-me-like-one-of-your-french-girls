use axum::{extract::State, routing::get, routing::post, Json, Router};
use serde_json::{json, Value};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Clone)]
struct Worker {
    name: String,
}

#[tokio::main]
async fn main() {
    let port = std::env::var("PORT").unwrap_or_else(|_| "8080".into());
    let name = std::env::var("WORKER_NAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "worker".into());

    let app = Router::new()
        .route("/", get(health))
        .route("/health", get(health))
        .route("/work", post(work))
        .with_state(Worker { name: name.clone() });

    let listener = tokio::net::TcpListener::bind(format!("0.0.0.0:{port}"))
        .await
        .expect("bind listener");
    println!("worker {name} listening on :{port}");
    axum::serve(listener, app).await.expect("serve");
}

async fn health(State(worker): State<Worker>) -> Json<Value> {
    Json(json!({ "worker": worker.name, "ok": true }))
}

async fn work(State(worker): State<Worker>, body: String) -> Json<Value> {
    println!("worker {} received {} bytes", worker.name, body.len());
    tokio::time::sleep(Duration::from_millis(50)).await;
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    Json(json!({
        "worker": worker.name,
        "received_bytes": body.len(),
        "echo": body,
        "processed_at_ms": now_ms,
    }))
}
