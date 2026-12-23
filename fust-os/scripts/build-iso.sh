#!/usr/bin/env bash
set -euo pipefail

# Fust OS Production ISO Builder (Debian Minimal + Fust DE + Native Linux Apps)
ROOT_DIR="$(cd "$(dirname "$0")/../.." && pwd)"
FUST_BIN="$ROOT_DIR/target/release/fust"
OS_DIR="$ROOT_DIR/fust-os"
BUILD_DIR="$OS_DIR/build"
CHROOT_DIR="$BUILD_DIR/debian-rootfs"
ISO_DIR="$BUILD_DIR/iso"
OUT_ISO="$BUILD_DIR/fust-os-debian.iso"

echo "[1/6] Checking host build dependencies..."
MISSING_PKGS=()
for cmd in debootstrap mksquashfs xorriso grub-mkrescue; do
  if ! command -v "$cmd" >/dev/null 2>&1; then
    case "$cmd" in
      debootstrap) MISSING_PKGS+=(debootstrap) ;;
      mksquashfs)  MISSING_PKGS+=(squashfs-tools) ;;
      xorriso)     MISSING_PKGS+=(xorriso) ;;
      grub-mkrescue) MISSING_PKGS+=(grub-pc-bin grub-efi-amd64-bin mtools) ;;
    esac
  fi
done
if [ "${#MISSING_PKGS[@]}" -gt 0 ]; then
  echo "Installing missing build tools: ${MISSING_PKGS[*]}"
  sudo apt-get update && sudo apt-get install -y "${MISSING_PKGS[@]}"
fi

echo "[2/6] Compiling Fust User-Space DE & System Tools..."
if [ ! -x "$FUST_BIN" ]; then
  echo "Fust compiler not found at $FUST_BIN — building via cargo..."
  (cd "$ROOT_DIR" && cargo build --release)
fi
mkdir -p "$BUILD_DIR/fust-bin"
for bin in fust-wm fust-shell fust-launch fust-settings fust-oobe fust-update; do
  "$FUST_BIN" build "$OS_DIR/src/${bin}.ft" -O -o "$BUILD_DIR/fust-bin/${bin}"
done
chmod +x "$BUILD_DIR/fust-bin/"*

if [ "${1:-}" = "--compile-only" ]; then
  echo "Compile-only mode finished successfully."
  exit 0
fi

if [ "$(id -u)" -ne 0 ]; then
  echo "Root privileges required for debootstrap chroot. Re-running with sudo..."
  exec sudo "$0" "$@"
fi

echo "[3/6] Bootstrapping Debian Minimal (bookworm) rootfs..."
rm -rf "$CHROOT_DIR" "$ISO_DIR"
mkdir -p "$CHROOT_DIR" "$ISO_DIR/live" "$ISO_DIR/boot/grub"
debootstrap --arch=amd64 --variant=minbase bookworm "$CHROOT_DIR" http://deb.debian.org/debian

echo "[4/6] Installing Debian Kernel, systemd, Linux services & Native App Suite..."
mount --bind /dev "$CHROOT_DIR/dev"
mount --bind /proc "$CHROOT_DIR/proc"
mount --bind /sys "$CHROOT_DIR/sys"
trap 'umount -lf "$CHROOT_DIR/dev" "$CHROOT_DIR/proc" "$CHROOT_DIR/sys" 2>/dev/null || true' EXIT

chroot "$CHROOT_DIR" /bin/bash -euo pipefail -c "
  export DEBIAN_FRONTEND=noninteractive
  cat > /etc/apt/sources.list << 'APT_EOF'
deb http://deb.debian.org/debian bookworm main contrib non-free non-free-firmware
deb http://deb.debian.org/debian bookworm-updates main contrib non-free non-free-firmware
APT_EOF
  apt-get update
  apt-get install -y --no-install-recommends \
    linux-image-amd64 live-boot systemd-sysv dbus sudo locales \
    firmware-linux-free firmware-iwlwifi firmware-realtek \
    network-manager pipewire pipewire-pulse wireplumber bluez upower power-profiles-daemon \
    xdg-utils libnotify-bin policykit-1 yad python3-gi gir1.2-gtk-3.0 gir1.2-gtklayershell-0.1 wlr-randr \
    calamares calamares-settings-debian grub-pc-bin grub-efi-amd64-bin dosfstools \
    sway waybar mako-notifier wofi swaylock fonts-noto-core fonts-noto-cjk \
    alacritty bash-completion chromium thunar mousepad vlc \
    gnome-system-monitor gnome-calculator xfce4-screenshooter gnome-calendar file-roller
  sed -i 's/# th_TH.UTF-8 UTF-8/th_TH.UTF-8 UTF-8/' /etc/locale.gen
  sed -i 's/# en_US.UTF-8 UTF-8/en_US.UTF-8 UTF-8/' /etc/locale.gen
  locale-gen
  apt-get clean
"

echo "[5/6] Installing Fust DE binaries, Dark Teal Wayland configs, UI apps, Calamares & autologin..."
cp "$BUILD_DIR/fust-bin/"* "$CHROOT_DIR/usr/local/bin/"
cp "$OS_DIR/ui/fust-desktop-icons.py" "$CHROOT_DIR/usr/local/bin/fust-desktop-icons"
cp "$OS_DIR/ui/fust-control-center.py" "$CHROOT_DIR/usr/local/bin/fust-control-center"
cp "$OS_DIR/ui/fust-oobe-ui.py" "$CHROOT_DIR/usr/local/bin/fust-oobe-ui"
chmod +x "$CHROOT_DIR/usr/local/bin/fust-"*

mkdir -p "$CHROOT_DIR/usr/share/fust-os"
cp "$OS_DIR/assets/wallpaper.png" "$CHROOT_DIR/usr/share/fust-os/wallpaper.png"
echo "fust-os" > "$CHROOT_DIR/etc/hostname"

# Install Dark Teal Wayland & GTK configs to /etc/skel and /home/fust
mkdir -p "$CHROOT_DIR/etc/skel/.config"/{sway,waybar,wofi,alacritty,gtk-3.0}
cp "$OS_DIR/config/sway/config" "$CHROOT_DIR/etc/skel/.config/sway/config"
cp "$OS_DIR/config/waybar/config" "$CHROOT_DIR/etc/skel/.config/waybar/config"
cp "$OS_DIR/config/waybar/style.css" "$CHROOT_DIR/etc/skel/.config/waybar/style.css"
cp "$OS_DIR/config/waybar/dock.jsonc" "$CHROOT_DIR/etc/skel/.config/waybar/dock.jsonc"
cp "$OS_DIR/config/waybar/dock.css" "$CHROOT_DIR/etc/skel/.config/waybar/dock.css"
cp "$OS_DIR/config/wofi/style.css" "$CHROOT_DIR/etc/skel/.config/wofi/style.css"
cp "$OS_DIR/config/alacritty/alacritty.toml" "$CHROOT_DIR/etc/skel/.config/alacritty/alacritty.toml"
cp "$OS_DIR/config/gtk-3.0/settings.ini" "$CHROOT_DIR/etc/skel/.config/gtk-3.0/settings.ini"

cat > "$CHROOT_DIR/etc/skel/.bash_profile" << 'PROF_EOF'
if [ -z "${DISPLAY:-}" ] && [ -z "${WAYLAND_DISPLAY:-}" ] && [ "$(tty 2>/dev/null)" = "/dev/tty1" ]; then
  exec /usr/local/bin/fust-wm
fi
PROF_EOF

mkdir -p "$CHROOT_DIR/etc/systemd/system/getty@tty1.service.d"
cat > "$CHROOT_DIR/etc/systemd/system/getty@tty1.service.d/autologin.conf" << 'AUTO_EOF'
[Service]
ExecStart=
ExecStart=-/sbin/agetty --autologin fust --noclear %I $TERM
AUTO_EOF

cat > "$CHROOT_DIR/usr/share/applications/install-fust-os.desktop" << 'CAL_EOF'
[Desktop Entry]
Name=Install Fust OS
Comment=Install Fust Linux OS to Disk
Exec=sudo calamares
Icon=system-software-install
Type=Application
Categories=System;
CAL_EOF

chroot "$CHROOT_DIR" /bin/bash -c "
  id -u fust >/dev/null 2>&1 || useradd -m -s /bin/bash -G sudo,audio,video,netdev,bluetooth,tty,render fust
  echo 'fust:fust' | chpasswd
  echo 'fust ALL=(ALL) NOPASSWD:ALL' > /etc/sudoers.d/fust
  cp -r /etc/skel/. /home/fust/
  chown -R fust:fust /home/fust
  systemctl enable NetworkManager || true
  systemctl set-default graphical.target
"

umount -lf "$CHROOT_DIR/dev" "$CHROOT_DIR/proc" "$CHROOT_DIR/sys" 2>/dev/null || true

echo "[6/6] Packing SquashFS & generating bootable GRUB ISO..."
cp "$CHROOT_DIR"/boot/vmlinuz-* "$ISO_DIR/live/vmlinuz"
cp "$CHROOT_DIR"/boot/initrd.img-* "$ISO_DIR/live/initrd.img"
cp "$OS_DIR/config/grub/grub.cfg" "$ISO_DIR/boot/grub/grub.cfg"
mksquashfs "$CHROOT_DIR" "$ISO_DIR/live/filesystem.squashfs" -comp zstd -wildcards -e "boot/*" "proc/*" "sys/*" "dev/*" "run/*" "tmp/*"
grub-mkrescue -o "$OUT_ISO" "$ISO_DIR"
chown "${SUDO_USER:-root}:${SUDO_USER:-root}" "$OUT_ISO" 2>/dev/null || true
ls -lh "$OUT_ISO"
