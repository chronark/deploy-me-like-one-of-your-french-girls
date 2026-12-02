FROM rust:1-slim AS builder
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --release --locked

FROM debian:bookworm-slim
COPY --from=builder /app/target/release/rust-worker /usr/local/bin/rust-worker
EXPOSE 8080
CMD ["rust-worker"]
