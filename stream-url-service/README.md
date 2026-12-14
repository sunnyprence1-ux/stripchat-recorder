# Signal Room Stream URL Service

Small, stateless service that resolves a live model to a playable HLS `.m3u8` URL. It does not record, download, merge, post-process, or upload video.

## Run locally

```sh
cargo run --manifest-path stream-url-service/Cargo.toml
curl http://localhost:8080/api/stream/model_username
```

Use the MPEG-TS relay URL in VLC, mpv, or another player:

```text
https://your-railway-domain.up.railway.app/stream/model_username
```

The relay starts on demand, refreshes the upstream playlist, decrypts Mouflon segment names,
downloads fMP4 segments, converts them to MPEG-TS with FFmpeg, and streams bytes without saving video.

Optional environment variables: `PORT`, `API_PROXY`, `CDN_PROXY`, `STRIPCHAT_MIRROR`, and `MOUFLON_KEYS_JSON`.

## Railway

Deploy this directory from GitHub using its Dockerfile. Railway supplies `PORT` automatically; the container listens on it. Set optional proxy/key variables in the service Variables panel. The service has no persistent data and needs no volume.

## GHCR / Pterodactyl

Every push to `main` also publishes an image through GitHub Actions:

```text
ghcr.io/sunnyprence1-ux/stripchat-recorder-stream-url:latest
```

Use that image in a custom Pterodactyl Egg. Allocate one TCP port and start it with:

```text
PORT={{SERVER_PORT}} /usr/local/bin/stream-url-service
```

The package may be private by default; make it public in GitHub Packages or authenticate the node to GHCR with a token that has `read:packages`.

