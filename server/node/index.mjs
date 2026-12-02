#!/usr/bin/env node
/**
 * ACB Market local server.
 *
 * Serves the static frontend, proxies the public marketseasy.in API (the
 * upstream does not send CORS headers), and mounts the local paper-trading
 * API backed by node:sqlite.
 *
 *   node server/node/index.mjs [port]
 *
 * Environment:
 *   PORT             listen port (default 5173)
 *   HOST             bind address (default 127.0.0.1; use 0.0.0.0 for LAN)
 *   ACB_UPSTREAM     upstream API origin (default https://marketseasy.in)
 *   ACB_DATA_DIR     runtime data directory (default <repo>/data)
 */
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { createPaper } from "./paper/engine.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, "..", "..");
const PUBLIC = path.join(ROOT, "public");
const DATA_DIR = path.resolve(process.env.ACB_DATA_DIR || path.join(ROOT, "data"));
const UPSTREAM = (process.env.ACB_UPSTREAM || "https://marketseasy.in").replace(/\/+$/, "");
const PORT = Number(process.argv[2] ?? process.env.PORT ?? 5173);
const HOST = process.env.HOST || "127.0.0.1";
const UA =
  "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 " +
  "(KHTML, like Gecko) Chrome/158.0.0.0 Safari/537.36";

const MIME = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".jpg": "image/jpeg",
  ".webp": "image/webp",
  ".json": "application/json; charset=utf-8",
  ".ico": "image/x-icon",
  ".txt": "text/plain; charset=utf-8",
  ".map": "application/json; charset=utf-8",
  ".woff2": "font/woff2",
};

async function upstreamQuotes(ids) {
  try {
    const target = `${UPSTREAM}/api/charts/quotes?ids=${encodeURIComponent(ids.join(","))}`;
    const up = await fetch(target, {
      headers: {
        "user-agent": UA,
        accept: "application/json",
        "accept-language": "en-IN,en;q=0.9",
        referer: `${UPSTREAM}/`,
      },
      signal: AbortSignal.timeout(6000),
    });
    if (!up.ok) return [];
    const body = await up.json();
    return Array.isArray(body.quotes) ? body.quotes : [];
  } catch {
    return [];
  }
}

const paper = createPaper({
  dbPath: path.join(DATA_DIR, "paper.db"),
  quoteSource: upstreamQuotes,
});

function sendJson(res, status, body) {
  const payload = JSON.stringify(body);
  res.writeHead(status, {
    "content-type": "application/json; charset=utf-8",
    "cache-control": "no-store",
    "content-length": Buffer.byteLength(payload),
    "x-content-type-options": "nosniff",
  });
  res.end(payload);
}

function staticFile(pathname) {
  const requested = pathname === "/" ? "/index.html" : pathname;
  const normalized = requested === "/dashboard" ? "/dashboard.html" : requested;
  const file = path.resolve(PUBLIC, `.${normalized}`);
  if (file !== PUBLIC && !file.startsWith(`${PUBLIC}${path.sep}`)) return null;
  try {
    const stat = fs.statSync(file);
    if (stat.isDirectory()) {
      const index = path.join(file, "index.html");
      return fs.statSync(index).isFile() ? index : null;
    }
    return stat.isFile() ? file : null;
  } catch {
    return null;
  }
}

const server = http.createServer(async (req, res) => {
  const url = new URL(req.url || "/", `http://127.0.0.1:${PORT}`);

  if (url.pathname === "/api/health") {
    sendJson(res, 200, {
      ok: true,
      upstream: UPSTREAM,
      paper: true,
      port: PORT,
    });
    return;
  }
  if (url.pathname.startsWith("/api/paper/")) {
    await paper.handle(req, res, url);
    return;
  }
  if (url.pathname.startsWith("/api/")) {
    await proxy(req, res, url);
    return;
  }

  const file = staticFile(url.pathname);
  if (!file) {
    res.writeHead(404, {
      "content-type": "text/plain; charset=utf-8",
      "x-content-type-options": "nosniff",
    });
    res.end("Not found\n");
    return;
  }

  try {
    const body = fs.readFileSync(file);
    const isVendor = file.includes(`${path.sep}vendor${path.sep}`);
    res.writeHead(200, {
      "content-type": MIME[path.extname(file)] ?? "application/octet-stream",
      "cache-control": isVendor ? "public, max-age=31536000, immutable" : "no-cache",
      "content-length": body.length,
      "x-content-type-options": "nosniff",
      "referrer-policy": "same-origin",
    });
    res.end(body);
  } catch {
    res.writeHead(404, { "content-type": "text/plain; charset=utf-8" });
    res.end("Not found\n");
  }
});

async function proxy(req, res, url) {
  const target = UPSTREAM + url.pathname + url.search;
  const controller = new AbortController();
  res.on("close", () => controller.abort());

  const headers = {
    "user-agent": UA,
    accept: req.headers.accept ?? "*/*",
    "accept-language": "en-IN,en;q=0.9",
    referer: `${UPSTREAM}/`,
  };
  if (req.headers["last-event-id"]) {
    headers["last-event-id"] = req.headers["last-event-id"];
  }

  const started = Date.now();
  try {
    const up = await fetch(target, { headers, signal: controller.signal });
    const contentType = up.headers.get("content-type") ?? "application/octet-stream";

    if (contentType.includes("text/event-stream")) {
      res.writeHead(200, {
        "content-type": "text/event-stream; charset=utf-8",
        "cache-control": "no-cache, no-transform",
        "x-accel-buffering": "no",
      });
      res.flushHeaders?.();
      const reader = up.body.getReader();
      const pump = async () => {
        try {
          for (;;) {
            const { value, done } = await reader.read();
            if (done) break;
            if (!res.write(Buffer.from(value))) {
              await new Promise((resolve) => res.once("drain", resolve));
            }
          }
        } catch {
          // The browser closed the stream.
        }
        res.end();
      };
      pump();
      return;
    }

    const body = Buffer.from(await up.arrayBuffer());
    res.writeHead(up.status, {
      "content-type": contentType,
      "cache-control": "no-store",
      "x-upstream-cache": up.headers.get("x-cache") ?? "",
      "x-upstream-ms": String(Date.now() - started),
      "content-length": body.length,
      "x-content-type-options": "nosniff",
    });
    res.end(body);
  } catch (error) {
    if (res.headersSent) {
      res.end();
      return;
    }
    sendJson(res, 502, {
      error: "upstream_unreachable",
      message: error instanceof Error ? error.message : String(error),
    });
  }
}

server.on("error", (error) => {
  if (error.code === "EADDRINUSE") {
    console.error(`Port ${PORT} is already in use. Run with PORT=<port>.`);
    process.exit(1);
  }
  throw error;
});

server.listen(PORT, HOST, () => {
  const shownHost = HOST === "0.0.0.0" ? "127.0.0.1" : HOST;
  console.log("");
  console.log("  ACB Market");
  console.log(`  Local:    http://${shownHost}:${PORT}`);
  if (HOST === "0.0.0.0") {
    console.log(`  Network:  http://<this-machine-ip>:${PORT}`);
  }
  console.log(`  Upstream: ${UPSTREAM}/api/*`);
  console.log(`  Paper:    /api/paper/*  (data: ${DATA_DIR})`);
  console.log("");
  paper.tick().catch((error) => console.error("paper tick failed:", error));
  setInterval(() => {
    paper.tick().catch((error) => console.error("paper tick failed:", error));
  }, 1500);
  console.log("  Ctrl+C to stop.");
  console.log("");
});

for (const signal of ["SIGINT", "SIGTERM"]) {
  process.on(signal, () => {
    server.close(() => process.exit(0));
    setTimeout(() => process.exit(0), 1500).unref();
  });
}
