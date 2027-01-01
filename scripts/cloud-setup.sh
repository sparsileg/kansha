#!/usr/bin/env bash
# Installs what `just test-all` and /release need in a Claude cloud
# session (Ubuntu, root, open network access). Safe to run again.
# Not for a desktop: it installs system packages.
set -euo pipefail
cd "$(dirname "$0")/.."

[ "$(uname -s)" = Linux ] || { echo "cloud-setup: Linux only" >&2; exit 1; }
sudo=""
[ "$(id -u)" = 0 ] || sudo=sudo
bin=$HOME/.cargo/bin
mkdir -p "$bin"
export PATH="$bin:$PATH"

echo "== System packages"
$sudo apt-get update
$sudo env DEBIAN_FRONTEND=noninteractive apt-get install -y \
    build-essential curl file jq perl nasm pkg-config xz-utils \
    libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev \
    libayatana-appindicator3-dev libssl-dev libxdo-dev \
    xvfb xauth dbus-x11 fonts-noto-core fonts-dejavu-core

echo "== Rust"
rustup toolchain install                  # rust-toolchain.toml
rustup toolchain install stable --profile minimal   # for `just outdated`

echo "== just"
npm install -g rust-just

# The versions and checksums the release workflow builds the guide with.
echo "== pandoc and typst"
pin() { sed -n "s/^ *$1: *\"\{0,1\}\([^\" ]*\)\"\{0,1\} *$/\1/p" .github/workflows/release.yml | head -n1; }
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
pandoc=$(pin PANDOC) typst=$(pin TYPST)
curl -fsSL -o "$tmp/pandoc.tgz" "https://github.com/jgm/pandoc/releases/download/$pandoc/pandoc-$pandoc-linux-amd64.tar.gz"
curl -fsSL -o "$tmp/typst.txz" "https://github.com/typst/typst/releases/download/v$typst/typst-x86_64-unknown-linux-musl.tar.xz"
echo "$(pin PANDOC_SHA256)  $tmp/pandoc.tgz" | sha256sum -c -
echo "$(pin TYPST_SHA256)  $tmp/typst.txz" | sha256sum -c -
tar xzf "$tmp/pandoc.tgz" -C "$tmp"
tar xJf "$tmp/typst.txz" -C "$tmp"
install -m755 "$tmp/pandoc-$pandoc/bin/pandoc" "$tmp/typst-x86_64-unknown-linux-musl/typst" "$bin/"

echo "== npm packages"
npm ci

# Where the justfile looks for Playwright.
echo "== Playwright"
pw=$HOME/.local/share/astryx-playwright
mkdir -p "$pw"
(cd "$pw" && { [ -f package.json ] || npm init -y >/dev/null; } && npm install playwright@latest \
    && npx playwright install --with-deps chromium)

echo "== cargo-audit"
command -v cargo-audit >/dev/null || cargo install cargo-audit --locked

echo "== Ready"
just --version; pandoc --version | head -n1; typst --version; rustc --version; node --version
df -h . | tail -n1
