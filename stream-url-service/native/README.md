# Native aaPanel m3u8 deployment

The low-resource deployment is a prebuilt native Rust binary. It does not run
Docker, Rust/Cargo, FFmpeg, the recorder, a database, Telegram, or Google Drive.

The binary uses the existing browser-compatible HTTP client to avoid the HTTP
403 that plain Node.js requests can receive from Stripchat. It only keeps the
current playlist in memory and proxies HLS media segments on demand.

## Endpoints

- `GET /health`
- `GET /api/stream/<username>`
- `GET /stream/<username>` — local HLS `.m3u8` playlist
- `GET /segment?url=...` — CDN segment proxy

## aaPanel

Download the native binary from the GitHub Actions artifact or the tagged GitHub
release, upload it to a directory such as `/www/wwwroot/signal-room-m3u8`, and
run it with PM2 or aaPanel's process manager:

```sh
chmod 755 signal-room-stream-url
PORT=8080 pm2 start ./signal-room-stream-url --name signal-room-m3u8
pm2 save
```

The service listens on `0.0.0.0:${PORT}`. Create an aaPanel reverse proxy to
`http://127.0.0.1:8080` and use `/stream/<username>` as the m3u8 URL.

