# Goaliath

Goaliath is a prototype.

## Run

For development, run `cargo run -- --seed-demo` in `apps/server` and `pnpm dev` at the repository root. Vite proxies `/api` and `/mcp` to port 3000.

For Docker, run `docker compose up -d` to use `ghcr.io/mrmodest/goaliath:edge`, or `docker compose up -d --build` to build locally. Set `PUID` and `PGID` to choose the container user (both default to 1000). The named volume stores the database in `/data`. To use `./data:/data` instead, create the directory and `chown` it to `PUID:PGID` on the host.

MCP URL: http://host:3000/mcp

## License

AGPL-3.0-only; see [LICENSE](LICENSE).
