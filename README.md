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

## Semantic search

The MCP tool `search` finds goals, tasks, routines, steps and comments by meaning, in any language, using Google's EmbeddingGemma on the CPU. `get_outline` and `get_hierarchy` work without it. Search is off until you accept the [Gemma terms](https://ai.google.dev/gemma/terms):

| Variable | Default | Meaning |
|---|---|---|
| `GOALIATH_ACCEPT_GEMMA_TERMS` | unset | `true` accepts the Gemma terms and enables search. Otherwise `search` returns an error saying how to enable it. |
| `GOALIATH_MODELS_DIR` | `<database dir>/models` (`/data/models` in Docker) | Where the model is downloaded and reused. |
| `GOALIATH_EMBEDDINGS_DB` | `<database dir>/embeddings.db` | The vector cache. Deleting it is always safe, because the server rebuilds it. |
| `ORT_DYLIB_PATH` | `/app/lib/libonnxruntime.so` in Docker | The ONNX Runtime library, loaded only when search is enabled. Outside Docker, download it from [ONNX Runtime releases](https://github.com/microsoft/onnxruntime/releases) (1.24 or newer). |

The first start downloads the model, about 210 MB, from Hugging Face, so it needs network access. Later starts reuse it. The server starts right away and indexes in the background, and `search` reports "warming up (N/M documents)" until the first sync finishes. Expect about 600 MB of extra RAM and a minute or so of CPU for the first index of a few hundred items. After that, only changed items are re-embedded, a second or two after each write. `HF_HOME` and `HF_ENDPOINT` are honored; `HF_HOME` overrides `GOALIATH_MODELS_DIR`.

## CLI

Install the latest release on Linux or macOS (x86-64 or ARM) into `~/.local/bin`:

```sh
curl -fsSL https://raw.githubusercontent.com/MrModest/goaliath/refs/heads/main/apps/cli/install.sh | sh
```

The script picks the binary for your OS and CPU, checks it against `SHA256SUMS`, and installs it as `goaliath-cli`. Set `GOALIATH_VERSION=0.9.1` to pin a version, or `GOALIATH_INSTALL_DIR` to install elsewhere. To install by hand, download `goaliath-cli-<version>-<target>` from [GitHub Releases](https://github.com/MrModest/goaliath/releases) and put it on your PATH.

Run `goaliath-cli self-update` to update the installed binary. Add `--check` to see what would be installed, or `--version X.Y.Z` to choose a release. Releases before 0.24.0 lack `self-update`. If you downgrade to one, use the install script above to upgrade again.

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
