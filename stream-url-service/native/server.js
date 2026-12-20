"use strict";

const http = require("node:http");
const crypto = require("node:crypto");
const { Readable } = require("node:stream");
const { URL } = require("node:url");

const PORT = Number(process.env.PORT || process.env.SERVER_PORT || 8080);
const REQUEST_TIMEOUT_MS = 20_000;
const USER_AGENT = process.env.USER_AGENT ||
  "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/136.0.0.0 Safari/537.36";
const REFERER = "https://stripchat.com/";
const CDN_TLDS = ["doppiocdn.com", "doppiocdn.org", "doppiocdn.live", "doppiocdn.net"];
const DEFAULT_KEYS = { Ook7quaiNgiyuhai: "EQueeGh2kaewa3ch" };

let MOUFLON_KEYS = { ...DEFAULT_KEYS };
if (process.env.MOUFLON_KEYS_JSON) {
  try {
    const configured = JSON.parse(process.env.MOUFLON_KEYS_JSON);
    if (configured && typeof configured === "object") MOUFLON_KEYS = { ...MOUFLON_KEYS, ...configured };
  } catch (error) {
    console.warn("Ignoring invalid MOUFLON_KEYS_JSON:", error.message);
  }
}

function headers(referer = REFERER, accept = "*/*") {
  return {
    "User-Agent": USER_AGENT,
    "Referer": referer,
    "Origin": "https://stripchat.com",
    "Accept": accept,
    "Accept-Language": "en-US,en;q=0.8"
  };
}

async function upstream(url, options = {}) {
  const response = await fetch(url, {
    redirect: "follow",
    signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
    ...options,
    headers: { ...headers(), ...(options.headers || {}) }
  });
  if (!response.ok) throw new Error(`Upstream HTTP ${response.status} for ${new URL(url).hostname}`);
  return response;
}

async function json(url, referer) {
  const response = await upstream(url, {
    headers: headers(referer, "application/json, text/plain, */*")
  });
  return response.json();
}

async function text(url) {
  const response = await upstream(url);
  return response.text();
}

function validUsername(value) {
  return /^[A-Za-z0-9_-]{1,80}$/.test(value);
}

async function modelInfo(username) {
  const broadcasts = await json(
    `https://stripchat.com/api/front/v1/broadcasts/${encodeURIComponent(username)}`,
    `${REFERER}${username}`
  );
  const modelId = broadcasts?.item?.streamName;
  if (!modelId) throw new Error(`Could not resolve stream name for ${username}`);

  const cam = await json(
    `https://stripchat.com/api/front/v2/models/${encodeURIComponent(modelId)}/cam`,
    `${REFERER}${username}`
  );
  const user = cam?.user?.user || {};
  const live = Boolean(user.isLive);
  const status = String(user.status || "unknown");
  return {
    username,
    modelId: String(modelId),
    online: live,
    public: status === "public",
    status,
    viewers: Number(user.viewersCount || 0),
    thumbnail: user.previewUrl || null,
    cam
  };
}

async function fetchMaster(modelId) {
  const attempts = CDN_TLDS.map(async (tld) => {
    const url = `https://edge-hls.${tld}/hls/${encodeURIComponent(modelId)}/master/${encodeURIComponent(modelId)}_auto.m3u8`;
    const body = await text(url);
    if (!body.includes("#EXT")) throw new Error("Invalid master playlist");
    return { url, body };
  });
  return Promise.any(attempts);
}

function attr(attrs, name) {
  const match = attrs.match(new RegExp(`(?:^|,)${name}=([^,]+)`));
  return match ? match[1].replace(/^"|"$/g, "") : null;
}

function chooseVariant(master, masterUrl) {
  const lines = master.replace(/\r/g, "").split("\n");
  const pairs = [];
  const variants = [];
  let pending = null;
  for (const line of lines) {
    const trimmed = line.trim();
    if (trimmed.startsWith("#EXT-X-MOUFLON:PSCH:")) {
      const parts = trimmed.split(":");
      if (parts.length >= 4) pairs.push({ psch: parts[2], pkey: parts[3] });
      continue;
    }
    if (trimmed.startsWith("#EXT-X-STREAM-INF:")) {
      const attrs = trimmed.slice("#EXT-X-STREAM-INF:".length);
      pending = {
        bandwidth: Number(attr(attrs, "BANDWIDTH") || 0),
        height: Number((attr(attrs, "RESOLUTION") || "0x0").split("x")[1] || 0)
      };
      continue;
    }
    if (pending && trimmed && !trimmed.startsWith("#")) {
      variants.push({ ...pending, url: new URL(trimmed, masterUrl).href });
      pending = null;
    }
  }
  if (!variants.length) return { url: masterUrl, pairs, media: master };
  const selected = variants.sort((a, b) => b.bandwidth - a.bandwidth || b.height - a.height)[0];
  const pair = pairs.find((candidate) => Object.hasOwn(MOUFLON_KEYS, candidate.pkey)) || pairs[0];
  if (pair) {
    const selectedUrl = new URL(selected.url);
    selectedUrl.searchParams.set("psch", pair.psch);
    selectedUrl.searchParams.set("pkey", pair.pkey);
    selected.url = selectedUrl.href;
  }
  return { url: selected.url, pairs };
}

async function resolvePlaylist(username) {
  const info = await modelInfo(username);
  if (!info.online || !info.public) throw new Error(`${username} is offline or has no public stream`);
  const master = await fetchMaster(info.modelId);
  const selected = chooseVariant(master.body, master.url);
  const media = selected.media || await text(selected.url);
  return { info, url: selected.url, playlist: media };
}

function decryptMouflonUrl(value, pdkey) {
  const match = value.match(/_([^_]+)_(\d+(?:_part\d+)?)\.mp4(?:[?#].*)?/);
  if (!match || !pdkey) return value;
  const encrypted = match[1];
  const reversed = encrypted.split("").reverse().join("").padEnd(Math.ceil(encrypted.length / 4) * 4, "=");
  let decoded;
  try { decoded = Buffer.from(reversed, "base64"); } catch { return value; }
  const key = crypto.createHash("sha256").update(pdkey).digest();
  for (let i = 0; i < decoded.length; i += 1) decoded[i] ^= key[i % key.length];
  return value.replace(encrypted, decoded.toString("utf8"));
}

function absoluteUri(raw, baseUrl) {
  if (raw.startsWith("//")) return `https:${raw}`;
  return new URL(raw, baseUrl).href;
}

function localSegmentUrl(uri) {
  return `/segment?url=${encodeURIComponent(uri)}`;
}

function rewriteUriAttribute(line, baseUrl) {
  return line.replace(/URI="([^"]+)"/, (_full, raw) => `URI="${localSegmentUrl(absoluteUri(raw, baseUrl))}"`);
}

function rewritePlaylist(playlist, baseUrl) {
  let pdkey = null;
  let pendingMouflonUri = null;
  const output = [];
  for (const original of playlist.replace(/\r/g, "").split("\n")) {
    const line = original.trim();
    if (line.startsWith("#EXT-X-MOUFLON:PSCH:")) {
      const parts = line.split(":");
      pdkey = parts.length >= 4 ? MOUFLON_KEYS[parts[3]] || null : null;
      continue;
    }
    if (line.startsWith("#EXT-X-MOUFLON:URI:")) {
      pendingMouflonUri = line.slice("#EXT-X-MOUFLON:URI:".length).trim();
      continue;
    }
    if (line.includes("URI=\"")) {
      output.push(rewriteUriAttribute(original, baseUrl));
      continue;
    }
    if (!line || line.startsWith("#")) {
      output.push(original);
      continue;
    }
    const raw = pendingMouflonUri || line;
    pendingMouflonUri = null;
    const uri = decryptMouflonUrl(absoluteUri(raw, baseUrl), pdkey);
    output.push(localSegmentUrl(uri));
  }
  return `${output.join("\n")}\n`;
}

function isAllowedUpstream(value) {
  let parsed;
  try { parsed = new URL(value); } catch { return false; }
  if (parsed.protocol !== "https:") return false;
  const host = parsed.hostname.toLowerCase();
  return host === "stripchat.com" || host.endsWith(".stripchat.com") || host.endsWith(".doppiocdn.com") || host.endsWith(".doppiocdn.org") || host.endsWith(".doppiocdn.live") || host.endsWith(".doppiocdn.net");
}

function publicBase(req) {
  const forwarded = req.headers["x-forwarded-proto"] || "http";
  return `${forwarded === "https" ? "https" : "http"}://${req.headers.host}`;
}

function sendJson(res, status, body) {
  const data = JSON.stringify(body);
  res.writeHead(status, { "Content-Type": "application/json; charset=utf-8", "Content-Length": Buffer.byteLength(data), "Cache-Control": "no-store", "Access-Control-Allow-Origin": "*" });
  res.end(data);
}

async function handle(req, res) {
  const requestUrl = new URL(req.url, `http://${req.headers.host || "localhost"}`);
  const path = requestUrl.pathname;
  if (req.method === "OPTIONS") { res.writeHead(204, { "Access-Control-Allow-Origin": "*", "Access-Control-Allow-Methods": "GET,OPTIONS", "Access-Control-Allow-Headers": "*" }); res.end(); return; }
  if (req.method !== "GET") { sendJson(res, 405, { error: "GET only" }); return; }
  if (path === "/health") { sendJson(res, 200, { ok: true, service: "signal-room-m3u8" }); return; }
  if (path === "/") {
    res.writeHead(200, { "Content-Type": "text/html; charset=utf-8", "Cache-Control": "no-store" });
    res.end("<!doctype html><meta name=viewport content=width=device-width><title>Stream URL</title><h1>Stream URL</h1><p>Use <code>/api/stream/&lt;username&gt;</code> or <code>/stream/&lt;username&gt;</code>.</p>");
    return;
  }
  const streamMatch = path.match(/^\/stream\/([^/]+)$/);
  if (streamMatch) {
    const username = decodeURIComponent(streamMatch[1]);
    if (!validUsername(username)) { sendJson(res, 400, { error: "Invalid username" }); return; }
    const result = await resolvePlaylist(username);
    const body = rewritePlaylist(result.playlist, result.url);
    res.writeHead(200, { "Content-Type": "application/vnd.apple.mpegurl", "Cache-Control": "no-store", "Access-Control-Allow-Origin": "*" });
    res.end(body);
    return;
  }
  if (path === "/segment") {
    const target = requestUrl.searchParams.get("url");
    if (!target || !isAllowedUpstream(target)) { sendJson(res, 400, { error: "Invalid upstream URL" }); return; }
    const response = await upstream(target);
    const contentType = response.headers.get("content-type") || "video/mp4";
    res.writeHead(200, { "Content-Type": contentType, "Cache-Control": "no-store", "Access-Control-Allow-Origin": "*" });
    if (response.body) Readable.fromWeb(response.body).pipe(res); else res.end(Buffer.from(await response.arrayBuffer()));
    return;
  }
  const apiMatch = path.match(/^\/api\/stream\/([^/]+)$/);
  if (apiMatch) {
    const username = decodeURIComponent(apiMatch[1]);
    if (!validUsername(username)) { sendJson(res, 400, { error: "Invalid username" }); return; }
    const info = await modelInfo(username);
    sendJson(res, 200, { username, online: info.online, status: info.status, viewers: info.viewers, thumbnail: info.thumbnail, stream_url: info.online && info.public ? `${publicBase(req)}/stream/${encodeURIComponent(username)}` : null });
    return;
  }
  sendJson(res, 404, { error: "Not found" });
}

const server = http.createServer((req, res) => {
  handle(req, res).catch((error) => {
    console.error(error.message);
    if (!res.headersSent) sendJson(res, 502, { error: error.message }); else res.destroy();
  });
});

server.listen(PORT, "127.0.0.1", () => console.log(`Signal Room m3u8 service listening on 127.0.0.1:${PORT}`));

