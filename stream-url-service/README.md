# Signal Room Stream URL Service

Small, stateless service that resolves a live model to a playable HLS `.m3u8` URL. It does not record, download, merge, post-process, or upload video.

## Run locally

```sh
cargo run --manifest-path stream-url-service/Cargo.toml
curl http://localhost:8080/api/stream/model_username
```

Optional environment variables: `PORT`, `API_PROXY`, `CDN_PROXY`, `STRIPCHAT_MIRROR`, and `MOUFLON_KEYS_JSON`.

## Railway

Deploy this directory from GitHub using its Dockerfile. Railway supplies `PORT` automatically; the container listens on it. Set optional proxy/key variables in the service Variables panel. The service has no persistent data and needs no volume.

