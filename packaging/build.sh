#!/bin/sh
# Builds the Linux (.deb, .rpm) and Windows (setup .exe) packages into dist/. Needs podman or docker.
# The container's old Ubuntu keeps the Linux packages working on older systems.
set -eu
cd "$(dirname "$0")/.."
engine=$(command -v podman || command -v docker)
"$engine" build -t soundcore-desktop-build -f packaging/Containerfile packaging
"$engine" run --rm --security-opt label=disable -v "$PWD:/src" -v soundcore-desktop-cargo:/root/.cargo/registry \
    -w /src -e CARGO_TARGET_DIR=/src/target/package soundcore-desktop-build sh -euc '
        mkdir -p dist
        cargo build --release --locked
        cargo build --release --locked --target x86_64-pc-windows-gnu
        cargo deb --no-build -o dist/
        cargo generate-rpm --target-dir "$CARGO_TARGET_DIR" --auto-req builtin -o dist/
        version=$(sed -n "s/^version = \"\(.*\)\"/\1/p" Cargo.toml | head -1)
        makensis -V2 -DVERSION="$version" packaging/windows.nsi
    '
ls -l dist
