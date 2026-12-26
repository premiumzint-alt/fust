# Fust (`.ft`)

**Fust** is a fast, memory-safe, Rust-inspired systems programming language designed for **minimal binary footprint (~16 KB)**, **fast compilation**, **memory & thread safety**, and **predictable high performance** via both a **C23 (`restrict` + `musttail`)** backend and a **Direct LLVM 18 IR (`--llvm`)** backend.

> **Note:** This repository now contains only the **Fust programming language compiler**.
> The previous Fedora/Bazzite-based `fust-os/` directory has been removed from `main` and archived at tag [`archive/fedora-fust-os`](https://github.com/premiumzint-alt/fust/tree/archive/fedora-fust-os).
> The new Debian-based OS project lives in [`premiumzint-alt/fustos`](https://github.com/premiumzint-alt/fustos).

---

## Key Features

- **Rust-Inspired Syntax & Algebraic Types**: `fn`, `struct`, `enum`, exhaustive `match`, `trait`, `impl`, `Generics` (monomorphization), `copy` modifier.
- **Memory Safety without GC**:
  - **Move Safety Checker**: catches use-after-move at compile time.
  - **Automatic Scope `Drop` (RAII)**: deterministic cleanup for `String`, `Vec<T>`, `HashMap<K, V>`, `TcpListener`, `TcpStream`, `Mutex<T>`, and `Channel<T>` (verified 0 leaks with ASan/LSan).
  - **Law of Exclusivity (`inout`)**: prevents aliasing mutable `inout` arguments at compile time (`noalias` / `restrict` sound).
- **Performance Differentiators**:
  - **Compile-Time Bounds-Check Elimination**: proves `0..N` loop indices safe and elides runtime bounds checks.
  - **Guaranteed Tail-Call Optimization (`become`)**: lowers to `musttail` in C23/LLVM IR for $O(1)$ stack state machines & VMs.
  - **Scoped `arena` Regions**: deterministic bump-pointer memory regions.
- **Fearless Concurrency (`Send` Check)**:
  - Compile-time `Send` enforcement on `thread_spawn(fn, arg)` and `Channel<T>::send`.
  - Refcounted `Mutex<T>` (`pthread_mutex_t`) and `Channel<T>` (`pthread_cond_t`).
- **Standard Types & Interop**:
  - `Vec<T>`, `Slice<T>`, `String`, `HashMap<K, V>`, `fs_read`/`fs_write`, `TcpListener`/`TcpStream`.
  - `extern "C"` FFI and recursive multi-file `mod` support.
- **Tooling**:
  - `fust new <name>` (`fust.toml` + `src/main.ft`)
  - `fust check`, `fust build`, `fust run`, `fust test`, `fust fmt`, `fust emit-c`, `fust emit-llvm`, `fust lsp` (JSON-RPC Language Server).

---

## Quick Start

```bash
# Build the Fust compiler
cargo build --release

# Run all 16 example & safety tests
./target/release/fust test examples -O

# Create and run a new Fust project
./target/release/fust new my_app
./target/release/fust run my_app -O

# Compile using the Direct LLVM IR backend
./target/release/fust run examples/tailcall.ft --llvm -O
```

---

## Workspace Layout

```text
fust/
├── crates/
│   ├── fust-diagnostics/   # Span & rustc-style error rendering
│   ├── fust-lexer/         # Tokenizer for .ft
│   ├── fust-ast/           # AST definitions
│   ├── fust-parser/        # Recursive-descent + Pratt parser
│   ├── fust-typeck/        # Type inference, Generics, Traits, Move/Exclusivity/Send/Bounds checks
│   ├── fust-codegen-c/     # C11/C23 backend (restrict, musttail, RAII, POSIX runtime)
│   ├── fust-codegen-llvm/  # Direct LLVM 18 opaque-pointer IR backend
│   └── fust-cli/           # CLI driver, fust.toml resolver, formatter, and JSON-RPC LSP
└── examples/               # 16+ tested examples (Bytecode VM, HTTP server, Threads, RAII, etc.)
```
