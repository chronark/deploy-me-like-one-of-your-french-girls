use axum::{extract::State, routing::get, routing::post, Json, Router};
use serde_json::{json, Map, Value};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

// Each worker is found through the env var that an Unkey connection injects:
// a connection named `worker-a` gives `WORKER_A_HOST`. The value is a bare
// hostname, so the worker port comes from WORKER_PORT.
const WORKER_HOST_VARS: [&str; 2] = ["WORKER_A_HOST", "WORKER_B_HOST"];

#[derive(Clone)]
struct Api {
    client: reqwest::Client,
    worker_port: u16,
    hostname: String,
    region: Option<String>,
}

#[tokio::main]
async fn main() {
    let port = std::env::var("PORT").unwrap_or_else(|_| "8080".into());
    let api = Api {
        client: reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .expect("build http client"),
        worker_port: std::env::var("WORKER_PORT")
            .ok()
            .and_then(|p| p.parse().ok())
            .unwrap_or(8080),
        hostname: std::env::var("HOSTNAME").unwrap_or_else(|_| "api".into()),
        region: std::env::var("UNKEY_REGION").ok(),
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
    Json(
        api.fan_out(
            reqwest::Method::GET,
            "/workers",
            reqwest::Method::GET,
            "/health",
            String::new(),
        )
        .await,
    )
}

async fn submit_work(State(api): State<Api>, body: String) -> Json<Value> {
    Json(
        api.fan_out(
            reqwest::Method::POST,
            "/work",
            reqwest::Method::POST,
            "/work",
            body,
        )
        .await,
    )
}

impl Api {
    async fn fan_out(
        &self,
        request_method: reqwest::Method,
        request_path: &str,
        worker_method: reqwest::Method,
        worker_path: &str,
        body: String,
    ) -> Value {
        let started_at_unix_ms = unix_time_ms();
        let started = Instant::now();
        let calls = WORKER_HOST_VARS
            .map(|var| self.call(var, worker_method.clone(), worker_path, body.clone()));
        let [a, b] = calls;
        let (a, b) = tokio::join!(a, b);

        json!({
            "api": {
                "hostname": self.hostname,
                "region": self.region,
            },
            "request": {
                "method": request_method.as_str(),
                "path": request_path,
                "received_at_unix_ms": started_at_unix_ms,
                "duration_ms": elapsed_ms(started),
                "body_bytes": body.len(),
            },
            "workers": [a, b],
        })
    }

    async fn call(&self, var: &str, method: reqwest::Method, path: &str, body: String) -> Value {
        let host = match std::env::var(var) {
            Ok(host) if !host.is_empty() => host,
            _ => return json!({ "env": var, "error": format!("{var} is not set") }),
        };
        let (hostname, port) = match host.rsplit_once(':') {
            Some((hostname, port)) if port.parse::<u16>().is_ok() => {
                (hostname.to_string(), port.parse().unwrap_or(self.worker_port))
            }
            _ => (host.clone(), self.worker_port),
        };
        let url = format!("http://{hostname}:{port}{path}");
        let target = json!({
            "env": var,
            "hostname": hostname,
            "port": port,
            "url": url,
        });
        let request = json!({
            "method": method.as_str(),
            "path": path,
            "body_bytes": body.len(),
        });

        let started_at_unix_ms = unix_time_ms();
        let started = Instant::now();
        let result = self.client.request(method, &url).body(body).send().await;
        let response_headers_ms = elapsed_ms(started);

        match result {
            Ok(resp) => {
                let response = json!({
                    "status": resp.status().as_u16(),
                    "http_version": format!("{:?}", resp.version()),
                    "headers": headers_json(resp.headers()),
                });
                let body_started = Instant::now();
                match resp.text().await {
                    Ok(text) => {
                        let body_read_ms = elapsed_ms(body_started);
                        let body_json = serde_json::from_str::<Value>(&text)
                            .unwrap_or(Value::String(text.clone()));
                        println!(
                            "{url} -> {} in {:.1}ms",
                            response["status"],
                            elapsed_ms(started)
                        );
                        json!({
                            "env": var,
                            "target": target,
                            "request": request,
                            "timing": {
                                "started_at_unix_ms": started_at_unix_ms,
                                "response_headers_ms": response_headers_ms,
                                "body_read_ms": body_read_ms,
                                "total_ms": elapsed_ms(started),
                            },
                            "response": {
                                "status": response["status"],
                                "http_version": response["http_version"],
                                "headers": response["headers"],
                                "body_bytes": text.len(),
                                "body": body_json,
                            },
                        })
                    }
                    Err(err) => json!({
                        "env": var,
                        "target": target,
                        "request": request,
                        "timing": {
                            "started_at_unix_ms": started_at_unix_ms,
                            "response_headers_ms": response_headers_ms,
                            "body_read_ms": elapsed_ms(body_started),
                            "total_ms": elapsed_ms(started),
                        },
                        "response": response,
                        "error": format!("reading response body failed: {err:?}"),
                    }),
                }
            }
            Err(err) => {
                println!(
                    "{url} failed after {:.1}ms: {err:?}",
                    elapsed_ms(started)
                );
                json!({
                    "env": var,
                    "target": target,
                    "request": request,
                    "timing": {
                        "started_at_unix_ms": started_at_unix_ms,
                        "total_ms": elapsed_ms(started),
                    },
                    "error": format!("{err:?}"),
                })
            }
        }
    }
}

fn headers_json(headers: &reqwest::header::HeaderMap) -> Value {
    let mut map = Map::new();
    for (name, value) in headers {
        map.insert(
            name.as_str().to_string(),
            Value::String(String::from_utf8_lossy(value.as_bytes()).into_owned()),
        );
    }
    Value::Object(map)
}

fn unix_time_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn elapsed_ms(started: Instant) -> f64 {
    started.elapsed().as_secs_f64() * 1000.0
}
