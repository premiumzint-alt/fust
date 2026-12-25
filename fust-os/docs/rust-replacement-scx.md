# `scx-scheds` & `scx-tools` Rust-to-Fust Replacement Analysis

## 1. Upstream Packages & Real Usage in `fust-os`

In `fust-os/build_files/bazzite/07-install-packages.sh`, the image installs two Rust-based `sched_ext` packages:

- **`scx-scheds`**: Collection of `sched_ext` CPU schedulers (`scx_bpfland`, `scx_lavd`, `scx_cosmos`, `scx_flash`, `scx_p2dq`, `scx_rustland`, `scx_rusty`, `scx_tickless`, etc.).
- **`scx-tools`**: Userspace management daemon (`scx_loader`) and CLI (`scxctl`).

### Actual references in `fust-os`

- `fust-os/system_files/desktop/shared/usr/lib/tuned/profiles/powersave-bazzite/script.sh`:
  ```bash
  [ "$(/usr/bin/systemctl is-enabled scx_loader.service)" = "enabled" ] && /usr/bin/scxctl switch -m powersave
  ```
- `fust-os/system_files/desktop/shared/usr/lib/tuned/profiles/throughput-performance-bazzite/script.sh`:
  ```bash
  [ "$(/usr/bin/systemctl is-enabled scx_loader.service)" = "enabled" ] && /usr/bin/scxctl switch -m gaming
  ```
- `fust-os/system_files/desktop/shared/usr/lib/tuned/profiles/balanced-bazzite/script.sh`:
  ```bash
  [ "$(/usr/bin/systemctl is-enabled scx_loader.service)" = "enabled" ] && /usr/bin/scxctl switch -m auto
  ```
- `fust-os/build_files/bazzite/12-finalize.sh`:
  ```bash
  systemctl disable scx_loader.service
  ```
- `fust-os/build_files/bazzite-deck/04-finalize.sh`:
  ```bash
  printf "[scx]\nscx_service = \"scx_loader.service\"\n" >> /usr/share/steamos-manager/platform.toml
  ```

---

## 2. What Was Replaced in Fust

The userspace CLI and scheduler process-supervision layer (`scx-tools`) can be genuinely replaced in Fust:

| Component | Fust Source | Target Binary | Status |
|---|---|---|---|
| `scxctl` CLI | `fust-os/fust-src/fust-scxctl.ft` | `fust-scxctl` (`/usr/bin/scxctl`) | Implemented & tested |
| `scx_loader` daemon | `fust-os/fust-src/fust-scx-loader.ft` | `fust-scx-loader` | Implemented & tested |

### `fust-scxctl` Capabilities
- Subcommands: `get`, `list`, `start`, `switch`, `stop`, `restart`, `help` (`-h`/`--help`), `version` (`-V`/`--version`).
- Flags: `-s` / `--sched` (and `-s=` / `--sched=`), `-m` / `--mode` (and `-m=` / `--mode=`).
- Modes: `auto`, `gaming`, `powersave`, `lowlatency`, `server` (case-insensitive).
- Supports `scxctl switch -m <mode>` without `-s` (keeps the active scheduler or falls back to `default_sched` from config / first available `scx_*` binary), matching all three `tuned` profile scripts in `fust-os/system_files/`.

### `fust-scx-loader` Capabilities
- Reads `/etc/scx_loader.toml` (or `$SCX_CONFIG_FILE`) for `default_sched` and `default_mode`, auto-starting `default_sched` if configured and executable.
- Discovers executable `scx_*` binaries in `/usr/bin` (or `$SCX_BIN_DIR`) with strict name sanitization (`scx_[A-Za-z0-9_-]+`).
- Maps scheduler + mode to per-scheduler CLI flags (e.g. `scx_bpfland`, `scx_lavd`, `scx_cosmos`, `scx_flash`, `scx_p2dq`, and generic `scx_*`).
- Supervises the active scheduler child process (`SIGTERM` with graceful wait, `SIGKILL` fallback) and tracks state in `$SCX_STATE_DIR` (default `/run/scx-loader`).

---

## 3. What Was NOT Replaced and Why (Blockers)

### 3.1 `scx-scheds` (BPF Schedulers) — Cannot Be Replaced in Fust
- **Architecture**: Each `scx_*` scheduler (`scx_bpfland`, `scx_lavd`, etc.) is a hybrid program: its scheduling policy runs in **Linux kernel space as eBPF bytecode** (`*.bpf.c` attached to `struct sched_ext_ops` via `struct_ops`), while the Rust binary is a userspace loader/ringbuf consumer built on `libbpf` / `libbpf-rs` / `bpf_skel`.
- **Blocker**: Fust compiles `.ft` programs to userspace native binaries via its C11/LLVM backends. It does not have:
  - An eBPF compiler target (`clang -target bpf`),
  - BTF / `vmlinux.h` kernel type generation, or
  - `libbpf` / `bpf_object__load` / `bpf_map__attach_struct_ops` bindings.
- **Decision**: `scx-scheds` **must remain installed** as a system package (`dnf5 install scx-scheds`). Do not attempt to stub out BPF schedulers in userspace.

### 3.2 `org.scx.Loader` D-Bus Service Interface — Partial Blocker
- **Architecture**: Upstream `scx_loader` exposes `org.scx.Loader` at `/org/scx/Loader` on the system D-Bus.
- **Blocker**: Fust does not currently have `sd-bus` (`libsystemd`) or `libdbus` FFI bindings, nor a D-Bus object-server runtime.
- **Impact**:
  - `tuned` scripts in `fust-os/system_files/` invoke `/usr/bin/scxctl switch -m ...` and **work completely** with `fust-scxctl` + `fust-scx-loader` (IPC via `$SCX_STATE_DIR`).
  - Direct D-Bus clients such as `steamos-manager` on `bazzite-deck` (`fust-os/build_files/bazzite-deck/04-finalize.sh`) communicate with `scx_loader.service` over D-Bus and will **not** see `org.scx.Loader` from `fust-scx-loader` alone until `sd-bus` bindings are added to Fust.

---

## 4. Build & Test Verification

Built with `./target/release/fust build <file> -O`:
```bash
./target/release/fust build fust-os/fust-src/fust-scx-loader.ft -O -o /tmp/fust-scx-loader
./target/release/fust build fust-os/fust-src/fust-scxctl.ft -O -o /tmp/fust-scxctl
```
Both compiled cleanly with zero errors and zero warnings.

Tested end-to-end against stub `scx_bpfland`, `scx_lavd`, and `scx_cosmos` binaries with `SCX_STATE_DIR`, `SCX_BIN_DIR`, and `SCX_CONFIG_FILE`:
- Auto-start from `scx_loader.toml` (`scx_bpfland -m all`)
- `scxctl get`, `scxctl list`, `scxctl start`, `scxctl switch` (with and without `-s`), `scxctl restart`, `scxctl stop`
- Bazzite `tuned` profile switches (`powersave`, `gaming`, `auto`)
- Error handling for invalid mode, missing `-s` on `start`, non-existent scheduler, and stopped daemon.
