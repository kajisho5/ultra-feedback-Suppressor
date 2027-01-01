#!/bin/bash
# 署名・公証するmacOS版を作る。runwayの mac-notarize の中で動く。
# 環境変数 RUST・VOLUND は build.yml の値
set -euo pipefail

rustup toolchain install "$RUST" --profile minimal
rustup default "$RUST"
rustup target add x86_64-apple-darwin aarch64-apple-darwin

source="$RUNNER_TEMP/volund-source"
git init -q "$source"
git -C "$source" fetch -q --depth 1 https://github.com/kajisho5/volund "$VOLUND"
git -C "$source" checkout -q FETCH_HEAD
cargo install --locked --path "$source" --root "$RUNNER_TEMP/volund"

"$RUNNER_TEMP/volund/bin/volund" forge --target macos --lang ja
.github/readme.sh "$source" > build/README.txt
