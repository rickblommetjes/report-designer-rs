#!/usr/bin/env bash
# Builds rdrs for this machine and puts it, with the license texts a binary must carry, where
# the extension looks for it: bin/<platform>-<arch>/.
set -euo pipefail
cd "$(dirname "$0")/.."

platform=$(node -p 'process.platform + "-" + process.arch')
name=rdrs; [[ $platform == win32-* ]] && name=rdrs.exe
cargo build --release --manifest-path ../Cargo.toml
target=$(cargo metadata --manifest-path ../Cargo.toml --format-version 1 --no-deps | node -p 'JSON.parse(require("fs").readFileSync(0)).target_directory')

rm -rf bin
mkdir -p "bin/$platform" bin/licenses
cp "$target/release/$name" "bin/$platform/$name"
strip "bin/$platform/$name" 2>/dev/null || true

# rdrs contains WordCraft code and the fonts WordCraft compiles in.
wordcraft=$(ls -d "${CARGO_HOME:-$HOME/.cargo}"/git/checkouts/wordcraft-*/8edd3f0 | head -1)
cp "$wordcraft"/LICENSE-MIT "$wordcraft"/LICENSE-APACHE "$wordcraft"/NOTICE bin/licenses/
cp "$wordcraft"/assets/fonts/OFL-*.txt bin/licenses/
cp ../LICENSE LICENSE
cp ../NOTICE NOTICE
ls -la "bin/$platform" bin/licenses
