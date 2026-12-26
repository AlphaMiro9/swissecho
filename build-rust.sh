#!/usr/bin/env bash
# Baut libswissecho.so für Android und erzeugt die Kotlin-Anbindung.
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"
if [ -z "${ANDROID_NDK_HOME:-}" ]; then
  ANDROID_NDK_HOME="$(ls -d "${ANDROID_HOME:-$HOME/Android/Sdk}"/ndk/* | sort -V | tail -1)"
  export ANDROID_NDK_HOME
fi
cargo build --release -p swissecho-ffi
cargo run -q -p swissecho-ffi --features bindgen --bin uniffi-bindgen -- generate \
  target/release/libswissecho.so --language kotlin --no-format --out-dir android/app/src/main/java
cargo ndk -t arm64-v8a -t x86_64 -P 26 -o android/app/src/main/jniLibs build --profile android -p swissecho-ffi
# cargo-ndk legt auch Bibliotheken fremder Bausteine dazu; die App braucht sie nicht, sie stecken schon in unserer.
rm -f android/app/src/main/jniLibs/*/libiroh*.so
