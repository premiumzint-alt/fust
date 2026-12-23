#!/usr/bin/env bash
set -euo pipefail

# Fust OS Automated QEMU/KVM Virtual Machine Runner
ROOT_DIR="$(cd "$(dirname "$0")/../.." && pwd)"
ISO_PATH="${1:-$ROOT_DIR/fust-os/build/fust-os-debian.iso}"

if ! command -v qemu-system-x86_64 >/dev/null 2>&1; then
  echo "Installing QEMU/KVM & OVMF..."
  sudo apt-get update && sudo apt-get install -y qemu-system-x86 ovmf
fi

if [ ! -f "$ISO_PATH" ]; then
  echo "ISO not found at $ISO_PATH. Run fust-os/scripts/build-iso.sh first."
  exit 1
fi

ACCEL_FLAGS=(-accel tcg)
CPU_FLAGS=(-cpu qemu64)
if [ -r /dev/kvm ] && [ -w /dev/kvm ]; then
  ACCEL_FLAGS=(-enable-kvm)
  CPU_FLAGS=(-cpu host)
fi

echo "Launching Fust OS in QEMU (${ACCEL_FLAGS[*]})..."
exec qemu-system-x86_64 \
  "${ACCEL_FLAGS[@]}" \
  "${CPU_FLAGS[@]}" \
  -m 4096 \
  -smp 4 \
  -vga virtio \
  -display gtk,gl=on \
  -audiodev pa,id=snd0 \
  -device intel-hda -device hda-duplex,audiodev=snd0 \
  -netdev user,id=net0 \
  -device virtio-net-pci,netdev=net0 \
  -cdrom "$ISO_PATH" \
  -boot d
