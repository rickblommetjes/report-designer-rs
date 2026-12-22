#!/usr/bin/env bash
# Builds the rdrs WebAssembly module and puts it, with the license texts it must carry, where
# the extension looks for it: bin/rdrs.wasm. The module is the same for every platform.
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build --lib --release --target wasm32-wasip1 --manifest-path ../Cargo.toml
target=$(cargo metadata --manifest-path ../Cargo.toml --format-version 1 --no-deps | node -p 'JSON.parse(require("fs").readFileSync(0)).target_directory')

rm -rf bin
mkdir -p bin/licenses
cp "$target/wasm32-wasip1/release/report_designer_rs.wasm" bin/rdrs.wasm

# The module contains WordCraft code and the fonts WordCraft compiles in.
wordcraft=$(ls -d "${CARGO_HOME:-$HOME/.cargo}"/git/checkouts/wordcraft-*/8edd3f0 | head -1)
cp "$wordcraft"/LICENSE-MIT "$wordcraft"/LICENSE-APACHE "$wordcraft"/NOTICE bin/licenses/
cp "$wordcraft"/assets/fonts/OFL-*.txt bin/licenses/
cp ../LICENSE LICENSE
cp ../NOTICE NOTICE
ls -la bin bin/licenses
