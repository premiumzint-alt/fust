#!/usr/bin/env bash
#
# Install ujust-picker from the latest GitHub release for the Bazzite image.
#
set -xeuo pipefail

echo "::group::Install ujust picker"
trap 'echo "::endgroup::"' EXIT

# -- Install Fust ujust-picker --
echo "==> Installing Fust ujust-picker..."
install -Dm755 /ctx/fust-bin/ujust-picker /usr/bin/ujust-picker

# -- Set permissions and component attribute --
echo "==> Configuring ujust-picker..."
chmod +x /usr/bin/ujust-picker
setfattr \
    -n user.component \
    -v "ujust-picker" \
    /usr/bin/ujust-picker
