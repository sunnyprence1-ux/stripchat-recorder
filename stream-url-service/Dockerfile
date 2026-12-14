# Use the current stable toolchain because the browser-emulation dependency
# requires a newer compiler than the older pinned image provides.
FROM rust:bookworm AS build
WORKDIR /src
RUN apt-get update && apt-get install -y --no-install-recommends \
    cmake clang libclang-dev pkg-config \
    && rm -rf /var/lib/apt/lists/*
COPY . .
RUN cargo build --release --manifest-path stream-url-service/Cargo.toml

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates ffmpeg && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/stream-url-service/target/release/signal-room-stream-url /usr/local/bin/stream-url-service
COPY stream-url-service/start-pterodactyl.sh /usr/local/bin/start-pterodactyl.sh
RUN chmod 755 /usr/local/bin/start-pterodactyl.sh
ENV PORT=8080
EXPOSE 8080
CMD ["/usr/local/bin/stream-url-service"]

