#!/usr/bin/env bash
#
# Install Fust compiler, Fust OS system binaries, and Fust DE assets.
#
set -xeuo pipefail

echo "::group::Install Fust OS components"
trap 'echo "::endgroup::"' EXIT

echo "==> Installing Fust compiler and system binaries..."
for bin in \
    fust \
    fust-wm \
    fust-shell \
    fust-launch \
    fust-settings \
    fust-oobe \
    fust-update \
    fust-edit \
    fust-just \
    fust-cli; do
    install -Dm755 "/ctx/fust-bin/${bin}" "/usr/bin/${bin}"
done

echo "==> Installing Fust DE Python tools..."
install -Dm755 /ctx/fust-de/fust-control-center.py /usr/bin/fust-control-center
install -Dm755 /ctx/fust-de/fust-desktop-icons.py /usr/bin/fust-desktop-icons
install -Dm755 /ctx/fust-de/fust-oobe-ui.py /usr/bin/fust-oobe-ui

echo "==> Installing Fust DE wallpaper and session entry..."
install -Dm644 /ctx/fust-de/wallpaper.png /usr/share/fust-os/wallpaper.png
install -Dm644 /ctx/fust-de/fust-wm.desktop /usr/share/wayland-sessions/fust.desktop

echo "==> Installing Fust DE skeleton configs to /etc/skel/.config..."
mkdir -p /etc/skel/.config
for cfg_dir in sway waybar wofi alacritty gtk-3.0; do
    cp -a "/ctx/fust-de/${cfg_dir}" /etc/skel/.config/
done
