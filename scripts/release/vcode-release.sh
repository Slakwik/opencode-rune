#!/usr/bin/env bash
# Builds, packages and publishes a vcode release on Linux: the Linux packages of one version,
# the update feed (`vcode-feed.mjs`), and a GitFlic release with both (`.gitflic/gf`).
#
#   scripts/release/vcode-release.sh 0.1.0 [--channel dev|stable] [--sequence N] [--service URL]
#
# Needs rpm's tools on Debian-style hosts: `apt install rpm squashfs-tools`, and once
# `rpmdb --initdb --dbpath ~/.rpmdb` with `%_dbpath $HOME/.rpmdb` in ~/.rpmmacros, or rpmbuild
# logs "cannot open Packages database" (the .rpm is still built).
#
# Environment: VCODE_UPDATE_SERVICE_URL (the feed's origin; the build checks for updates only when
# it is set), GF_TOKEN or a GitFlic credential for `gf`. Windows and macOS packages are built by
# their own hosts (`.github/workflows/release.yml` of upstream shows the steps); publish them
# under the same names and regenerate the feed, which picks up every package it finds.
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
version=${1:?usage: vcode-release.sh version [--channel dev] [--sequence N] [--service URL] [--dir dist]}
channel=dev sequence=1 service=${VCODE_UPDATE_SERVICE_URL:-} dir=dist
shift
while [ $# -gt 0 ]; do
  case $1 in
    --channel) channel=$2; shift 2 ;;
    --sequence) sequence=$2; shift 2 ;;
    --service) service=$2; shift 2 ;;
    --dir) dir=$2; shift 2 ;;
    *) echo "unknown argument $1" >&2; exit 2 ;;
  esac
done
export PATH="$HOME/.cargo/bin:$PATH"
export VCODE_VERSION="$version" VCODE_BUILD_CHANNEL="$channel"
export VCODE_UPDATE_SERVICE_URL="$service"
export VCODE_URL_SCHEME=${VCODE_URL_SCHEME:-vcode}
export VCODE_BUNDLE_ID=${VCODE_BUNDLE_ID:-ru.itbg.velis.vcode}
export VCODE_WINDOW_TITLE=${VCODE_WINDOW_TITLE:-vcode}

echo "==> building release-quick (vcode $version, channel $channel)"
cargo build --profile release-quick -p vcode-desktop

echo "==> packaging Linux"
rm -rf "$dir"; mkdir -p "$dir"
bash apps/desktop/scripts/package-linux.sh target/release-quick/vcode-desktop "$dir"

if [ -n "$service" ]; then
  echo "==> feed at $service/vcode/vcode/$channel.json"
  node scripts/release/vcode-feed.mjs --service "$service" --channel "$channel" --version "$version" --sequence "$sequence" --dir "$dir" --out "$dir/$channel.json"
else
  echo "==> no VCODE_UPDATE_SERVICE_URL: the feed is not written (this build never checks for updates)"
fi

if [ "${VCODE_RELEASE_PUBLISH:-0}" = "1" ]; then
  echo "==> GitFlic release v$version"
  git tag -f "v$version" && git push -f gf "v$version"
  .gitflic/gf release create "v$version" -t "vcode $version" -F "${VCODE_RELEASE_NOTES:-docs/releasing-vcode.md}" --prerelease "$dir"/*
fi
echo "==> done: $dir"