# Goaliath

Goaliath is a prototype.

## Run

For development, run `cargo run -- --seed-demo` in `apps/server` and `pnpm dev` at the repository root. Vite proxies `/api` and `/mcp` to port 3000.

For Docker, run `docker compose up -d` to use `ghcr.io/mrmodest/goaliath:latest`, or `docker compose up -d --build` to build locally. Set `PUID` and `PGID` to choose the container user (both default to 1000). The named volume stores the database in `/data`. To use `./data:/data` instead, create the directory and `chown` it to `PUID:PGID` on the host.

For production, use `:latest` or pin a version such as `:0.1.0` or `:0.1`. `:edge` follows main and may be broken.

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

Download the binary for your device from [GitHub Releases](https://github.com/MrModest/goaliath/releases), then put it on your PATH. Files are named `goaliath-cli-<version>-<target>`, and `SHA256SUMS` lists their checksums. For example, on x86-64 Linux:

```sh
chmod +x goaliath-cli-0.1.0-x86_64-unknown-linux-musl
mkdir -p ~/.local/bin
mv goaliath-cli-0.1.0-x86_64-unknown-linux-musl ~/.local/bin/goaliath-cli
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

## Releases & versioning

`version.txt` is the one version for the server, web app, CLI and Docker image; `goaliath --version`, `goaliath-cli --version`, `GET /api/version` and the sidebar all show it. Commit subjects and PR titles use `fix`, `feat` or `chore` (see [AGENTS.md](AGENTS.md)). On each push to main, the Release workflow reads every subject since the last `v*` tag: any `feat` releases a minor, any `fix` a patch, and `chore` nothing. It commits the bump, tags `vX.Y.Z`, builds the CLI binaries and the image (`X.Y.Z`, `X.Y`, `X` from 1.0 on, and `latest`), and publishes a GitHub Release. Run the workflow by hand to force a patch or minor release.

## License

AGPL-3.0-only; see [LICENSE](LICENSE).
