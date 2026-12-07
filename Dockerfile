# SixM Dedicated Server — Multi-Stage Linux Image (Debian Bookworm Slim)
# Zero external Rust crates: compila em segundos e consome < 5 MB de RAM.

FROM rust:1.85-bookworm AS builder
WORKDIR /src

# Copia apenas os crates cross-platform do servidor (protocol + server)
COPY protocol ./protocol
COPY server ./server
RUN printf '[workspace]\nresolver = "2"\nmembers = ["protocol", "server"]\n' > Cargo.toml

RUN cargo build --release -p sixm-server --offline || cargo build --release -p sixm-server

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd -m -u 1000 sixm \
    && mkdir -p /data \
    && chown -R sixm:sixm /data

COPY --from=builder /src/target/release/sixm-server /usr/local/bin/sixm-server

USER sixm
WORKDIR /data

EXPOSE 30120/udp

ENTRYPOINT ["/usr/local/bin/sixm-server"]
