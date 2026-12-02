# Rust server (optional)

This is a static-file and API-proxy implementation of the ACB Market server,
written with Axum. It is useful when you want a small, dependency-light binary
instead of the Node server.

It does **not** mount the paper-trading API. Use `server/node/index.mjs` for the
full application (charts, dashboard, and paper trading).

## Run

From the repository root:

```bash
cargo run --release --manifest-path server/rust/Cargo.toml
```

The server looks for `public/` next to the repository root, the current working
directory, or the compiled binary. You can override it explicitly:

```bash
ACB_PUBLIC_DIR="$PWD/public" \
  cargo run --release --manifest-path server/rust/Cargo.toml
```

Default address: http://127.0.0.1:5173/ (or pass a port argument).

The upstream is `https://marketseasy.in`. Build output stays under
`server/rust/target/`, which is gitignored.
