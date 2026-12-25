# Fust Replacements for Just, ujust-picker, msedit, and CLI Tools

This document summarizes the Fust replacements for Rust-written CLI/editor tools in `fust-os`:
- `ujust-picker` (`fust-os/fust-src/fust-ujust-picker.ft` -> `/usr/bin/ujust-picker`, replacing `ublue-os/bazzite-ujust-picker`)
- `fust-just` (`fust-os/fust-src/fust-just.ft` -> `/usr/bin/fust-just`, drop-in for the Bazzite subset of `casey/just`)
- `fust-edit` (`fust-os/fust-src/fust-edit.ft` -> `/usr/bin/fust-edit`, replacing Microsoft `msedit` for `EDITOR=/usr/bin/fust-edit`)
- `fust-cli` (`fust-os/fust-src/fust-cli-tools.ft` -> `/usr/bin/fust-cli`, multi-call `ls`/`cat`/`find`/`grep`/`df`)

---

## 1. `ujust-picker` (GUI Picker Fix)

### Bug Fixed
Previously `fust-ujust-picker.ft` checked `WAYLAND_DISPLAY` and `/usr/bin/wofi`, calling `wofi --dmenu`. Bazzite KDE/GNOME images do not ship `wofi`.

### New Behavior
When `WAYLAND_DISPLAY` or `DISPLAY` is set (and `FUST_PICKER_NO_GUI` is unset):
1. Checks `command -v kdialog` (standard on Bazzite KDE): runs `kdialog --title 'ujust-picker' --menu 'Select a ujust recipe:' <tag> <item> ...`.
2. Else checks `command -v zenity` (standard on Bazzite GNOME / Deck): runs `zenity --list --title='ujust-picker' --text='Select a ujust recipe:' --column='Recipe' ...`.
3. If neither GUI picker is installed, or if launching the GUI tool fails (exit > 1), it **never fails** — it falls back cleanly to the built-in numbered terminal menu.
4. Cancelling `kdialog`/`zenity` (exit 1) exits `0` without running `ujust`.
5. Running `ujust-picker <recipe>` executes `ujust <recipe>` (or `$UJUST_BIN`) and propagates its exit code.
6. `--list` / `-l` discovers public recipes from `/usr/share/ublue-os/just/*.just` (or `$FUST_JUST_DIR`) and `~/.justfile`, skipping `[private]` and `_`-prefixed recipes and ignoring indented recipe body lines.

---

## 2. `fust-just` (Bazzite Justfile Subset & Unsupported Features)

### Investigation of Bazzite `.just` Files
Scanning all 32 `.just` files under `fust-os/system_files/**/just/*.just` and `fust-os/Justfile` showed the following features are actually used:
- `import "..."` (used by `/usr/share/ublue-os/justfile` in `12-finalize.sh`)
- `alias a := b` (20 occurrences)
- `export VAR := ...` and `VAR := ...` (including backtick `` `cmd` ``)
- Attributes: `[group("...")]`, `[private]`, `[positional-arguments]`, `[no-exit-message]`
- Parameters with defaults (`ACTION=""`, `ACTION="prompt"`, `ACTION="" VALUE=""`) and `$ENV_PARAM` exported parameters
- Bare and parameterized recipe dependencies: `global-fsr4-rdna3 ACTION="": (global-fsr4 "legacy-rdna3" ACTION)`
- Shebang recipes (`#!/bin/bash`, `#!/usr/bin/bash`, `#!/usr/bin/env bash`, `#!/usr/bin/pkexec /usr/bin/bash`, `#!/usr/bin/pkexec bash`)
- Line-by-line recipes with `@` (quiet) and `-` (ignore error) prefixes
- `{{ ... }}` interpolation: variables, parameters, `+` string concatenation (`{{ BLUE + BOLD }}`), backticks (`{{ \`id -un\` }}`), `quote(...)`, `cache_directory()`
- Line continuations (`\`)

### Supported in `fust-just`
- CLI: `-h`/`--help`, `-V`/`--version`, `-f`/`--justfile`, `-d`/`--working-directory`, `-l`/`--list`, `--summary`, `-s`/`--show`, `--dump`, `--check`, `-n`/`--dry-run`, `-q`/`--quiet`, `<recipe> [args...]`
- All 32 Bazzite `.just` files + `fust-os/Justfile` parse cleanly with `fust-just --check` (0 errors).
- Full execution of shebang recipes (via dedented temp script + `chmod 0700` + positional args), line-by-line recipes (`@`/`-`), variables, `export`, backticks, `{{ }}` interpolation, `quote()`, `cache_directory()`, `home_directory()`, `os()`, `arch()`, `env_var()`/`env_var_or_default()`, parameters with defaults, `$PARAM` env export, bare & parameterized dependencies, `alias`, `import`/`import?`, and `set` options (`quiet`, `positional-arguments`, `export`).

### Unsupported `just` Features (Honest List)
The following upstream `casey/just` features remain unsupported in `fust-just`:
- **`mod` / submodules** (`mod foo`, `foo::bar` namespaced recipes)
- **Conditional expressions** (`if a == b { ... } else { ... }`, `=~` regex match, `!=`)
- **Variadic parameters** (`*args`, `+args`)
- **Interactive chooser** (`--choose` / `fzf` integration — handled by `ujust-picker` instead)
- **Formatter** (`--fmt` / `--fmt --check` formatting diffing)
- **`.env` file loading** (`set dotenv-load` parses without error, does not load `.env`)
- **Windows / PowerShell / non-Unix shells** (`set shell := [...]` parses without error; commands execute via `/bin/sh` or recipe shebang)
- **Many built-in `just` functions** beyond `quote`, `cache_directory`, `home_directory`, `os`, `arch`, `env_var`, `env_var_or_default` (e.g. `sha256`, `blake3`, `canonicalize`, `semver_matches`, `replace_regex`, `uuid`)
- **Confirm prompts** (`[confirm]` / `[confirm("...")]` attributes are parsed and ignored rather than prompting)
- **Multi-line / triple-quoted strings** (`"""..."""`, `'''...'''`) and `x"..."` indented strings
- **Recipe-level `[doc("...")]` custom docstrings** and `[script(...)]` attribute

---

## 3. `fust-edit` vs Microsoft `msedit` (`EDITOR=/usr/bin/fust-edit`)

Bazzite sets `EDITOR=/usr/bin/fust-edit` in `fust-os/system_files/desktop/shared/etc/environment` (previously `msedit`).

| Aspect | Microsoft `msedit` (Rust) | `fust-edit` (Fust) |
|---|---|---|
| **UI Model** | Full-screen terminal UI (TUI) with menu bar, status bar, mouse support, and scrollbar | **Not a TUI**: hands off to `/usr/bin/nano` or `/usr/bin/vi` when stdin/stdout are a TTY (`isatty`); falls back to an `ed`-style line prompt (`p`, `a`, `s`, `d`, `w`, `wq`, `q`) when non-TTY or `--line` is passed |
| **Multi-file / Buffers** | Multiple open files, tabs, file picker | Single file per invocation |
| **Editing Features** | Visual selection, Ctrl+C/V/X, Find/Replace, word wrap, undo/redo | Delegated to `nano`/`vi` on TTY; basic line append/set/delete in `--line` mode (no undo, no search/replace) |
| **Non-interactive / Scripting** | Not designed for piped/scripted edits | Supports `--set <file> <text>` and `--append <file> <text>` directly via `fs_read`/`fs_write` |
| **External Dependencies** | Self-contained binary | Requires `nano` or `vi` on the image for full-screen TTY editing |
| **Binary Size** | ~2–4 MB | ~26 KB |

**Honest assessment:** `fust-edit` is suitable as `EDITOR` for `git commit`, `crontab -e`, `sudoedit`, and scripted edits as long as `nano` or `vi` is installed on the image; it is **not** a standalone full-screen TUI replacement for `msedit` on its own.

---

## 4. Functional Test Results (`fust-os/tests/fust-tools.sh`)

Run via:
```bash
bash fust-os/tests/fust-tools.sh fust-os/fust-bin
```
Result: **97 passed, 0 failed** (covers `ujust-picker`, `fust-just` including all 32 Bazzite `.just` files, `fust-edit`, and `fust-cli` success/error paths, exit codes, and stderr).
