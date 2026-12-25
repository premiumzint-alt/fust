# Rust Replacement Assessment: `inputplumber`, `cardwire`, and `extest`

This document records the feasibility assessment, Fust implementations, and exact blockers for the three Rust-written input/GPU/XTEST packages used in Bazzite (`fust-os`).

---

## 1. `inputplumber` / `inputplumber-nightly`

### How Bazzite Uses It
- **Package installation**: [fust-os/build_files/bazzite-deck/02-install-packages.sh](file:///home/antigravity/premiumzint-alt/fust/fust-os/build_files/bazzite-deck/02-install-packages.sh) installs `inputplumber` (or `inputplumber-nightly` on `unstable`) and sets `LOG_LEVEL=debug` in `/usr/lib/systemd/system/inputplumber.service`.
- **Systemd unit**: [fust-os/build_files/bazzite-deck/04-finalize.sh](file:///home/antigravity/premiumzint-alt/fust/fust-os/build_files/bazzite-deck/04-finalize.sh) runs `systemctl enable inputplumber.service`. [fust-os/system_files/desktop/shared/usr/libexec/bazzite-hardware-setup](file:///home/antigravity/premiumzint-alt/fust/fust-os/system_files/desktop/shared/usr/libexec/bazzite-hardware-setup) masks/stops it on Valve Steam Deck hardware and unmasks/enables it on other handhelds/HTPCs.
- **D-Bus & CLI**: [fust-os/system_files/deck/shared/usr/libexec/bazzite-inputplumber-ignorelist](file:///home/antigravity/premiumzint-alt/fust/fust-os/system_files/deck/shared/usr/libexec/bazzite-inputplumber-ignorelist) (called by `ujust generate-inputplumber-ignorelist` in `85-bazzite-image.just`) calls `inputplumber devices list` and `inputplumber device "$id" info`, which query the `org.shadowblip.InputPlumber` system D-Bus service.
- **Configs**: `fust-os/system_files/deck/shared/etc/inputplumber/devices.d/{60-cec.yaml,70-acer_atlas8.yaml}` and `capability_maps.d/acer_atlas8_hid_type{1,2}.yaml` define `CompositeDevice` v1 rules mapping `evdev`/`hidraw`/`udev` sources to virtual `gamepad`/`xbox-elite`/`mouse`/`keyboard` targets.

### Feasibility & What Was Replaced
- **NOT feasible to replace the daemon**: `inputplumber.service` cannot be replaced in Fust without:
  1. **System D-Bus bindings** (`org.shadowblip.InputPlumber` server/client, object manager, method dispatch).
  2. **Linux `evdev` / `hidraw` / `uinput` `ioctl`s & C struct ABI** (`input_event`, `uinput_setup`, `EVIOCG*`, `UI_DEV_CREATE`, `HIDIOCG*`) and non-blocking `epoll` device loops.
  3. **udev hotplug monitoring** (`libudev` / netlink `KOBJECT_UEVENT`).
- **Feasible companion utility implemented**: [fust-input-ignorelist.ft](file:///home/antigravity/premiumzint-alt/fust/fust-os/fust-src/fust-input-ignorelist.ft) implements the non-D-Bus sysfs/YAML workflow:
  - `list`: enumerates `/sys/class/input/event*` (overridable via `FUST_INPUT_SYSFS`) and prints `eventN vendor product name`.
  - `ignore <eventN> [dir]`: writes `19-custom-<vid>_<pid>.yaml` with the exact `CompositeDevice` v1 `ignore: true` schema.
  - `validate [dir]`: validates `*.yaml` files in `/etc/inputplumber/devices.d` (verified against `60-cec.yaml` and `70-acer_atlas8.yaml`).
- **Package impact**: Keep `inputplumber` / `inputplumber-nightly` installed. Do NOT remove it.

---

## 2. `cardwire` / `cardwire-gui`

### How Bazzite Uses It
- **Package installation**: [fust-os/build_files/bazzite/07-install-packages.sh](file:///home/antigravity/premiumzint-alt/fust/fust-os/build_files/bazzite/07-install-packages.sh) runs `dnf5 -y swap --repo terra switcheroo-control cardwire` and `dnf5 -y install cardwire-gui`. [fust-os/build_files/bazzite-nvidia/01-remove-nvidia-conflicts.sh](file:///home/antigravity/premiumzint-alt/fust/fust-os/build_files/bazzite-nvidia/01-remove-nvidia-conflicts.sh) swaps it back to `switcheroo-control` on `nvidia-lts`.
- **CLI calls**:
  - [fust-os/system_files/desktop/shared/usr/bin/bazzite-steam](file:///home/antigravity/premiumzint-alt/fust/fust-os/system_files/desktop/shared/usr/bin/bazzite-steam) runs `cardwire list --json` and parses `jq 'length'` and `jq '[.[].nvidia] | any'`.
  - [fust-os/system_files/overrides/usr/bin/switcherooctl](file:///home/antigravity/premiumzint-alt/fust/fust-os/system_files/overrides/usr/bin/switcherooctl) runs `exec /usr/bin/cardwire launch "$@"`, `cardwire list`, and `/usr/bin/cardwire-gui &`.
- **Daemon & GUI**: `cardwired.service` provides D-Bus `net.hadess.SwitcherooControl` compatibility for desktop launchers (`PrefersNonDefaultGPU=true`); `cardwire-gui` is a desktop GUI (explicitly out of scope).

### Feasibility & What Was Replaced
- **CLI replaced in Fust**: [fust-cardwire.ft](file:///home/antigravity/premiumzint-alt/fust/fust-os/fust-src/fust-cardwire.ft) genuinely replaces the `cardwire` CLI without needing D-Bus by reading Linux DRM sysfs (`/sys/class/drm/card*`, overridable via `CARDWIRE_SYSFS_DRM`):
  - `cardwire list` and `cardwire list --json`: enumerates DRM GPUs (`vendor`, `device`, `boot_vga`, `DRIVER`, `PCI_SLOT_NAME`, `nvidia` boolean) with the exact JSON schema expected by `bazzite-steam`.
  - `cardwire launch [--gpu N] [--] <cmd...>`: selects the target GPU (defaulting to the first non-`boot_vga` GPU), sets `__NV_PRIME_RENDER_OFFLOAD=1` / `__GLX_VENDOR_LIBRARY_NAME=nvidia` / `__VK_LAYER_NV_optimus=NVIDIA_only` for NVIDIA or `DRI_PRIME=1` for AMD/Intel dGPUs via `setenv`, and executes `<cmd...>` preserving its exit code.
- **NOT replaced (blockers)**:
  - `cardwired.service` (system D-Bus `net.hadess.SwitcherooControl` service) — blocked on lack of D-Bus bindings in Fust.
  - `cardwire-gui` — GUI is out of scope.
- **Package impact**: Keep `cardwire` / `cardwire-gui` packages until `cardwired.service` D-Bus support is available, or install `fust-cardwire` alongside/as the CLI binary.

---

## 3. `extest` (`libextest.so` / `libextest64.so`)

### How Bazzite Uses It
- **Package installation**: [fust-os/build_files/bazzite/07-install-packages.sh](file:///home/antigravity/premiumzint-alt/fust/fust-os/build_files/bazzite/07-install-packages.sh) downloads prebuilt `libextest.so` (32-bit) to `/usr/lib/extest/libextest.so` and `libextest64.so` (64-bit) to `/usr/lib64/extest/libextest.so` from `ublue-os/extest`.
- **Runtime usage**: [fust-os/system_files/desktop/shared/usr/bin/bazzite-steam](file:///home/antigravity/premiumzint-alt/fust/fust-os/system_files/desktop/shared/usr/bin/bazzite-steam) launches Steam on Wayland with `env LD_PRELOAD='/usr/$LIB/extest/libextest.so' /usr/bin/steam ...` so `$LIB` resolves to `lib` (32-bit Steam client) or `lib64` (64-bit helpers).

### Feasibility & Exact Blockers
- **NOT feasible in Fust** (no stub `.so` written):
  1. **No shared library build mode in `fust`**: `fust-cli` (`compile_c_binary`) has no `--shared` / `-fPIC -shared` flag, and `fust-codegen-c` unconditionally expects/emits `int main(int argc, char** argv)`.
  2. **No raw C pointers or `dlsym` function-pointer casts**: An `LD_PRELOAD` XTEST interposer must export exact C ABI signatures (`XOpenDisplay`, `XCloseDisplay`, `XQueryExtension`, `XTestQueryExtension`, `XTestFakeKeyEvent`, `XTestFakeButtonEvent`, `XTestFakeMotionEvent`, `XTestFakeRelativeMotionEvent`) and forward non-XTEST calls via `dlsym(RTLD_NEXT, ...)`. Fust has no `*const T` / `*mut T` raw pointers or function pointer types.
  3. **No `uinput` `ioctl` / C struct layout**: `extest` creates a virtual keyboard/mouse via `/dev/uinput` (`UI_SET_EVBIT`, `UI_SET_KEYBIT`, `UI_SET_RELBIT`, `UI_DEV_SETUP`, `UI_DEV_CREATE`) and writes `struct input_event` frames, plus maps X11 KeySyms (`libX11`) to Linux `KEY_*` codes.
  4. **32-bit (`i686`) target requirement**: The Steam client itself is 32-bit (`i686`), requiring `/usr/lib/extest/libextest.so` compiled for 32-bit (`-m32`), which Fust's C backend does not target.
- **Package impact**: Keep upstream prebuilt `libextest.so` / `libextest64.so` in `07-install-packages.sh`.

---

## 4. Verification Results

Compiled with `./target/release/fust build -O` and tested against fake sysfs trees (since the VM has no physical DRM/input hardware):

- `fust-cardwire`:
  - `list` & `list --json` against fake `card0` (Intel `0x8086`, `boot_vga=1`) + `card1` (AMD `0x1002`, `boot_vga=0`): `jq 'length'` = `2`, `jq '[.[].nvidia] | any'` = `false`.
  - `launch` on AMD dGPU: sets `DRI_PRIME=1`.
  - `launch --gpu 2` on fake NVIDIA `card2` (`0x10de`): sets `__NV_PRIME_RENDER_OFFLOAD=1`, `__GLX_VENDOR_LIBRARY_NAME=nvidia`, `__VK_LAYER_NV_optimus=NVIDIA_only`.
  - Error exits: invalid `--gpu 99` exits `1`; unknown subcommand exits `2`.
- `fust-input-ignorelist`:
  - `list` against fake `event0` (`045e:028e` `Microsoft X-Box 360 pad`) + non-event `mice` (ignored).
  - `ignore event0 <out>` generates `19-custom-045e_028e.yaml` with `CompositeDevice` v1 `ignore: true`.
  - `validate` passes on both the generated YAML and `fust-os/system_files/deck/shared/etc/inputplumber/devices.d/{60-cec,70-acer_atlas8}.yaml` (`2 valid, 0 invalid`).
