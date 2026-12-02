use axum::{extract::State, routing::get, routing::post, Json, Router};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

// Each worker is found through the env var that an Unkey connection injects:
// a connection named `worker-a` gives `WORKER_A_HOST`. The value is a bare
// hostname, so the worker port comes from WORKER_PORT.
const WORKER_HOST_VARS: [&str; 2] = ["WORKER_A_HOST", "WORKER_B_HOST"];

#[derive(Clone)]
struct Api {
    client: reqwest::Client,
    worker_port: String,
}

#[tokio::main]
async fn main() {
    let port = std::env::var("PORT").unwrap_or_else(|_| "8080".into());
    let api = Api {
        client: reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .expect("build http client"),
        worker_port: std::env::var("WORKER_PORT").unwrap_or_else(|_| "8080".into()),
    };

    for var in WORKER_HOST_VARS {
        println!("{var}={:?}", std::env::var(var).ok());
    }

    let app = Router::new()
        .route("/", get(index))
        .route("/health", get(|| async { "ok" }))
        .route("/workers", get(check_workers))
        .route("/work", post(submit_work))
        .with_state(api);

    let listener = tokio::net::TcpListener::bind(format!("0.0.0.0:{port}"))
        .await
        .expect("bind listener");
    println!("api listening on :{port}");
    axum::serve(listener, app).await.expect("serve");
}

async fn index() -> &'static str {
    "rust-api\n\nGET  /workers  calls GET /health on every worker\nPOST /work     sends the request body to every worker\n"
}

async fn check_workers(State(api): State<Api>) -> Json<Value> {
    Json(api.fan_out(reqwest::Method::GET, "/health", String::new()).await)
}

async fn submit_work(State(api): State<Api>, body: String) -> Json<Value> {
    Json(api.fan_out(reqwest::Method::POST, "/work", body).await)
}

impl Api {
    async fn fan_out(&self, method: reqwest::Method, path: &str, body: String) -> Value {
        let calls = WORKER_HOST_VARS.map(|var| self.call(var, method.clone(), path, body.clone()));
        let [a, b] = calls;
        let (a, b) = tokio::join!(a, b);
        json!({ "workers": [a, b] })
    }

    async fn call(&self, var: &str, method: reqwest::Method, path: &str, body: String) -> Value {
        let host = match std::env::var(var) {
            Ok(host) if !host.is_empty() => host,
            _ => return json!({ "env": var, "error": format!("{var} is not set") }),
        };
        let authority = if host.contains(':') {
            host.clone()
        } else {
            format!("{host}:{}", self.worker_port)
        };
        let url = format!("http://{authority}{path}");

        let started = Instant::now();
        let result = self.client.request(method, &url).body(body).send().await;
        let latency_ms = started.elapsed().as_secs_f64() * 1000.0;

        match result {
            Ok(resp) => {
                let status = resp.status().as_u16();
                let text = resp.text().await.unwrap_or_default();
                let body = serde_json::from_str::<Value>(&text).unwrap_or(Value::String(text));
                println!("{url} -> {status} in {latency_ms:.1}ms");
                json!({ "env": var, "url": url, "status": status, "latency_ms": latency_ms, "body": body })
            }
            Err(err) => {
                println!("{url} failed after {latency_ms:.1}ms: {err:?}");
                json!({ "env": var, "url": url, "latency_ms": latency_ms, "error": format!("{err:?}") })
            }
        }
    }
}
