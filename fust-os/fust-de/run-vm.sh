#!/usr/bin/env bash
set -euo pipefail

# Fust OS Automated QEMU/KVM Virtual Machine Runner (Bazzite)
ROOT_DIR="$(cd "$(dirname "$0")/../.." && pwd)"
ISO_PATH="${1:-$ROOT_DIR/fust-os/build/fust-os-bazzite.iso}"

if ! command -v qemu-system-x86_64 >/dev/null 2>&1; then
  echo "qemu-system-x86_64 not found. Install QEMU/KVM & OVMF (e.g., sudo dnf install -y qemu-system-x86 edk2-ovmf)."
  exit 1
fi

if [ ! -f "$ISO_PATH" ]; then
  echo "ISO not found at $ISO_PATH. Run fust-os/scripts/build-fust-bazzite.sh first."
  exit 1
fi

ACCEL_FLAGS=(-accel tcg)
CPU_FLAGS=(-cpu qemu64)
if [ -r /dev/kvm ] && [ -w /dev/kvm ]; then
  ACCEL_FLAGS=(-enable-kvm)
  CPU_FLAGS=(-cpu host)
fi

HOST_CORES="$(nproc 2>/dev/null || echo 2)"
VM_CORES="$HOST_CORES"
if [ "$VM_CORES" -lt 2 ]; then
  VM_CORES=2
elif [ "$VM_CORES" -gt 4 ]; then
  VM_CORES=4
fi

TOTAL_MEM_KB="$(awk '/^MemTotal:/ {print $2; exit}' /proc/meminfo 2>/dev/null || echo 0)"
TOTAL_MEM_MB=$(( TOTAL_MEM_KB / 1024 ))
VM_MEM_MB=$(( TOTAL_MEM_MB * 38 / 100 ))
if [ "$VM_MEM_MB" -lt 2048 ]; then
  VM_MEM_MB=2048
elif [ "$VM_MEM_MB" -gt 4096 ]; then
  VM_MEM_MB=4096
fi

GFX_FLAGS=(-vga virtio -display gtk)
if [ -e /dev/dri/renderD128 ] || { command -v glxinfo >/dev/null 2>&1 && glxinfo -B >/dev/null 2>&1; }; then
  GFX_FLAGS=(-device virtio-vga-gl -display gtk,gl=on)
fi

echo "Launching Fust OS in QEMU (${ACCEL_FLAGS[*]}, ${VM_CORES} vCPUs, ${VM_MEM_MB}MB RAM, ${GFX_FLAGS[*]})..."
exec qemu-system-x86_64 \
  "${ACCEL_FLAGS[@]}" \
  "${CPU_FLAGS[@]}" \
  -m "$VM_MEM_MB" \
  -smp "$VM_CORES" \
  "${GFX_FLAGS[@]}" \
  -audiodev pa,id=snd0 \
  -device intel-hda -device hda-duplex,audiodev=snd0 \
  -netdev user,id=net0 \
  -device virtio-net-pci,netdev=net0 \
  -cdrom "$ISO_PATH" \
  -boot d
