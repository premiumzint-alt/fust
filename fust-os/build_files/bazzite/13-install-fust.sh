#!/usr/bin/env bash
#
# Install Fust compiler and Fust OS system binaries.
#
set -xeuo pipefail

echo "::group::Install Fust OS components"
trap 'echo "::endgroup::"' EXIT

echo "==> Installing Fust compiler and system binaries..."
for bin in \
    fust \
    fust-edit \
    fust-just \
    fust-cli \
    fust-cardwire \
    fust-input-ignorelist \
    fust-scxctl \
    fust-scx-loader; do
    install -Dm755 "/ctx/fust-bin/${bin}" "/usr/bin/${bin}"
done
