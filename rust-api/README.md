# rust-api

Fans requests out to two `rust-worker` deployments over HTTP.

- `GET /workers` calls `GET /health` on each worker.
- `POST /work` sends the request body to `POST /work` on each worker.

Each response lists the URL, status, latency, and body or error for every worker.

## Environment

- `WORKER_A_HOST`, `WORKER_B_HOST`: worker hostnames. Unkey sets these for connections named `worker-a` and `worker-b`. A value with `host:port` is used as-is.
- `WORKER_PORT`: worker port when the hostname has no port. Default `8080`.
- `PORT`: listen port. Default `8080`.

`rust-worker` reads `PORT` (default `8080`) and an optional `WORKER_NAME` (default `$HOSTNAME`).
