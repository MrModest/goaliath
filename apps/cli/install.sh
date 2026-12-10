#!/bin/sh
# Installs goaliath-cli from the latest GitHub release.
#   curl -fsSL https://raw.githubusercontent.com/MrModest/goaliath/refs/heads/main/apps/cli/install.sh | sh
# Env: GOALIATH_VERSION=0.9.1 pins a version; GOALIATH_INSTALL_DIR overrides ~/.local/bin.
set -eu

repo=MrModest/goaliath
dir=${GOALIATH_INSTALL_DIR:-$HOME/.local/bin}

case "$(uname -s)" in
  Linux) os=unknown-linux-musl ;;
  Darwin) os=apple-darwin ;;
  *) echo "Unsupported OS: $(uname -s)" >&2; exit 1 ;;
esac
case "$(uname -m)" in
  x86_64 | amd64) arch=x86_64 ;;
  aarch64 | arm64) arch=aarch64 ;;
  *) echo "Unsupported architecture: $(uname -m)" >&2; exit 1 ;;
esac

version=${GOALIATH_VERSION:-}
if [ -z "$version" ]; then
  # The /releases/latest page redirects to /releases/tag/vX.Y.Z; no API token or jq needed.
  url=$(curl -fsSLI -o /dev/null -w '%{url_effective}' "https://github.com/$repo/releases/latest")
  version=${url##*/v}
fi
version=${version#v}

asset=goaliath-cli-$version-$arch-$os
base=https://github.com/$repo/releases/download/v$version
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

echo "Downloading $asset"
curl -fsSL -o "$tmp/$asset" "$base/$asset"
curl -fsSL -o "$tmp/SHA256SUMS" "$base/SHA256SUMS"

(
  cd "$tmp"
  grep " $asset\$" SHA256SUMS > expected
  if command -v sha256sum >/dev/null; then sha256sum -c expected >/dev/null; else shasum -a 256 -c expected >/dev/null; fi
) || { echo "Checksum mismatch for $asset" >&2; exit 1; }

mkdir -p "$dir"
install -m 755 "$tmp/$asset" "$dir/goaliath-cli"
echo "Installed $("$dir/goaliath-cli" --version) to $dir/goaliath-cli"

case ":$PATH:" in
  *":$dir:"*) ;;
  *) echo "Note: $dir is not on your PATH. Add it, e.g.: export PATH=\"$dir:\$PATH\"" ;;
esac
if ! "$dir/goaliath-cli" config show >/dev/null 2>&1; then
  echo "Next: goaliath-cli config set-url https://your-goaliath-host"
fi
