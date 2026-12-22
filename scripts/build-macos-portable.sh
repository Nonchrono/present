#!/usr/bin/env bash
set -euo pipefail

# Build a portable macOS Universal (.app) bundle (Apple Silicon + Intel)
# Run this script on a MacBook with Xcode Command Line Tools, Node.js, and Rust installed.

rustup target add aarch64-apple-darwin x86_64-apple-darwin
npm install
npx tauri build --target universal-apple-darwin --bundles app

mkdir -p release
APP_PATH="src-tauri/target/universal-apple-darwin/release/bundle/macos/present.app"
ditto -c -k --sequesterRsrc --keepParent "$APP_PATH" "release/present-macos-universal-portable.zip"

echo "Done! Portable macOS app created at:"
echo "  $APP_PATH"
echo "  release/present-macos-universal-portable.zip"
