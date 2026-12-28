# Development

- Read the [prototype spec and post-prototype direction](SPEC.md) for product decisions and the [API reference](API.md) for the REST and MCP contracts.
- Follow the [frozen migration policy](SPEC.md#decisions-2026-12-08). If a new migration rebuilds `tickets`, keep each ticket's `id` and `number`, and leave `key_sequences` alone so numbers are never reused. Give new rows ids from Rust (`Uuid::now_v7()`); the schema has no id defaults. Before [migration 0011](../apps/server/migrations/0011_tickets.sql), Rust fills a temporary map with UUIDv7 ids that preserve the order of the old ids. Its test in `db.rs` loads a fixture into the 0010 schema and checks every row and relationship after the migration; a migration that moves data needs the same kind of test. Migration [0013](../apps/server/migrations/0013_realms.sql) works the same way: Rust puts the new Life realm's UUIDv7 in a temporary table first, and its fixture test starts from the 0012 schema. Keep each ticket's realm and number, each realm's sequence high-water mark, and `retired_prefixes`, so no key is ever handed out twice.

## Run locally

- Use the [README's development setup](../README.md#run) for Vite. Over a remote tunnel, prefer serving the built web app on port 3000 for faster UI checks. From the repo root, after installing the workspace dependencies, run:

  ```sh
  pnpm --filter web build &&
  dev_db_dir=$(mktemp -d) &&
  (
    cd apps/server &&
    GOALIATH_ADDR=localhost:3000 GOALIATH_DB="$dev_db_dir/goaliath.db" GOALIATH_STATIC_DIR=../web/dist cargo run -- --seed-demo
  )
  ```

- A fresh `GOALIATH_DB` starts with default task environments. Include `--seed-demo` when the check needs sample items. For code changes, rebuild the web app after web edits and restart the server after server edits.
- Use `pkill -x goaliath` to stop a detached server when it is the only `goaliath` process. Matching the full command line can also kill the calling shell.
- For local semantic-search setup, see the [README's environment variables](../README.md#semantic-search). Docker supplies the ONNX Runtime library path. See the [API reference](API.md#semantic-search) for search behavior.

## CLI and browser checks

- The installed CLI may point at the owner's production instance. Pass `--url http://localhost:3000` on every local CLI check. In zsh, single-quote JSON arguments such as `--spaces '["x"]'`.
- Run headless Playwright against the local server with a throwaway database. Keep browser checks off the owner's production instance. Install `playwright-core` in a temporary directory outside the repo and use an available Chromium executable. Mark a check **not verified** if the automation could not perform the action.

## Screen recordings

- The owner may leave `.mov` recordings in the repo root to show UI behavior. Keep the recordings and extracted frames out of commits. Recordings are [gitignored](../.gitignore).
- Extract one frame per second to a temporary directory. Replace `recording.mov` with the recording's filename.

  ```sh
  frames_dir=$(mktemp -d)
  ffmpeg -i "recording.mov" -vf fps=1,scale=1000:-1 "$frames_dir/f%02d.png"
  ```

## Android app

- Build, lint and test the widget app from `apps/android` with `./gradlew lint test assembleDebug`. It needs JDK 21 and the Android SDK through `ANDROID_HOME` or a gitignored `local.properties` with `sdk.dir`. See the [Android README](../apps/android/README.md).
- An emulator reaches a local server on the host at `10.0.2.2`. Use a throwaway database and a port other than 3000. Never install builds on the owner's phone.
- On Android 17, grant the Nearby devices permission when testing a local server with **Test and save**.
- The release workflow builds, signs, and verifies `goaliath-android-<tag>.apk` and attaches it to the GitHub release alongside the CLI binaries and their shared `SHA256SUMS` file. The signing credentials are stored in `apps/android/secrets.sops.yml`. Follow the [Android release instructions](../apps/android/README.md#release-apks) to upload them before merging a change that triggers a release.

## UI conventions

- Use the Atlassian dark palette in the [shared theme](../packages/ui/src/styles/globals.css). The page is `#1f1f21`, sunken surfaces `#18191a`, cards `#242528`, and menus `#2b2c2f`. Keep the low-chroma lavender accent `oklch(0.74 0.09 295)` and avoid pure black surfaces and saturated violet.
- Use compact 32px controls and [uppercase status lozenges](../apps/web/src/shared.css). Prefer separators to box borders. On [Focus](../apps/web/src/components/focus/focus.css), groups get a single top rule and the active environment filter gets a bottom underline.

## Pull requests

Open the PR from a branch for the owner to merge. Follow the [PR and title rules](../AGENTS.md#commit-and-pr-titles).
