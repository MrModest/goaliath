# Goaliath

Goaliath is a prototype.

## Run

For development, run `cargo run -- --seed-demo` in `apps/server` and `pnpm dev` at the repository root. Vite proxies `/api` and `/mcp` to port 3000.

For Docker, run `docker compose up -d` to use `ghcr.io/mrmodest/goaliath:edge`, or `docker compose up -d --build` to build locally. Set `PUID` and `PGID` to choose the container user (both default to 1000). The named volume stores the database in `/data`. To use `./data:/data` instead, create the directory and `chown` it to `PUID:PGID` on the host.

## MCP server

Goaliath serves an MCP server at `/mcp` over streamable HTTP. It's stateless, has no auth and speaks only MCP protocol `2026-07-28`, so your client must support that version. Replace the URL with your instance's.

Claude Code:

```sh
claude mcp add --transport http --scope user goaliath https://goaliath.example.com/mcp
```

Drop `--scope user` to add it to the current project only. This repo already ships a `.mcp.json` that points at `http://localhost:3000/mcp`.

Other clients that take a JSON config:

```json
{
  "mcpServers": {
    "goaliath": { "type": "http", "url": "https://goaliath.example.com/mcp" }
  }
}
```

Check it with `/mcp` in Claude Code, or ask the client to call `get_focus`.

## CLI

Download the binary for your device from [GitHub Releases](https://github.com/MrModest/goaliath/releases), then put it on your PATH. For example, on x86-64 Linux:

```sh
chmod +x goaliath-cli-x86_64-unknown-linux-musl
mkdir -p ~/.local/bin
mv goaliath-cli-x86_64-unknown-linux-musl ~/.local/bin/goaliath-cli
```

You can also install from source with `cargo install --locked --git https://github.com/MrModest/goaliath goaliath-cli` or `cargo install --locked --path apps/cli` from this checkout.

```sh
goaliath-cli config set-url https://goaliath.example.com
```

`--url` overrides `GOALIATH_URL`, which overrides the saved URL. On Linux and macOS the CLI saves the URL in `$XDG_CONFIG_HOME/goaliath/config.yml` or `~/.config/goaliath/config.yml`. Use `goaliath-cli config show` to see the saved URL.

```sh
goaliath-cli tools
goaliath-cli get-focus --show-done true
goaliath-cli create-task --json '{"name":"Plan the week","pinned":true}'
```

## License

AGPL-3.0-only; see [LICENSE](LICENSE).
