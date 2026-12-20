# Native aaPanel m3u8 service

This is the low-resource deployment for aaPanel. It is a standalone Node.js service with no Docker, Rust build, FFmpeg, recorder, database, Telegram module, or Google Drive module.

It provides:

- `GET /health`
- `GET /api/stream/<username>` — status and a local stream URL
- `GET /stream/<username>` — a fresh, locally rewritten HLS `.m3u8` playlist
- `GET /segment?url=...` — streamed HLS segment proxy

The service keeps only small playlist text in memory and streams each media segment directly to the player. It includes the backup Mouflon key and accepts additional keys through `MOUFLON_KEYS_JSON`.

## aaPanel Node.js deployment

Upload this `native` directory as a Node.js project. Use Node 18 or newer, set the start command to `npm start`, and set `PORT` to an unused local port such as `8080`. Run it behind an aaPanel reverse proxy; the process listens on `127.0.0.1` by design.

Example PM2 command:

```sh
cd /www/wwwroot/signal-room-m3u8
PORT=8080 pm2 start server.js --name signal-room-m3u8
pm2 save
```

Then create an aaPanel site and reverse proxy it to `http://127.0.0.1:8080`.
