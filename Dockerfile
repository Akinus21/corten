# Multi-stage build: compile corten with the ninep feature (needed
# for the 9P server), then ship just the binary in a slim runtime
# image. Neither ninep-server nor patina need FUSE/9P kernel modules
# inside the container -- no local mount happens here. ninep-server
# just listens on a TCP port; patina reads/writes real files and the
# DB directly via std::fs and rusqlite.

FROM rust:1-bookworm AS builder
WORKDIR /build
COPY . .
RUN cargo build --release --features ninep

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
COPY --from=builder /build/target/release/corten /usr/local/bin/corten

# Both ninep-server and patina read CORTEN_DB_PATH (shared SQLite DB)
# and CORTEN_STORAGE_ROOT (real file storage, meant to be your bulk
# storage volume) from the environment -- see docker-compose.yml.
ENTRYPOINT ["corten"]
