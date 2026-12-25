mod lsp;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{self, Command};

use fust_diagnostics::Diagnostic;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() >= 2 && (args[1] == "--version" || args[1] == "-V" || args[1] == "version") {
        println!("fust {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if args.len() >= 2 && args[1] == "lsp" {
        lsp::run_lsp();
        return;
    }
    if args.len() < 3 {
        print_usage();
        process::exit(1);
    }

    let cmd = args[1].as_str();
    let raw_target = &args[2];
    let release = args.iter().any(|a| a == "-O" || a == "--release");
    let use_llvm = args.iter().any(|a| a == "--llvm");
    let is_static = args.iter().any(|a| a == "--static");
    let out_override: Option<PathBuf> = args
        .windows(2)
        .find(|w| w[0] == "-o")
        .map(|w| PathBuf::from(&w[1]));

    if cmd == "new" {
        cmd_new(raw_target);
        return;
    }

    if cmd == "test" {
        cmd_test(raw_target, release);
        return;
    }

    if cmd == "fmt" {
        cmd_fmt(raw_target);
        return;
    }

    let resolved_target = resolve_entry_target(raw_target);
    let target = resolved_target.as_str();

    if !target.ends_with(".ft") {
        eprintln!("warning: Fust source files normally use the `.ft` extension");
    }

    let source = match fs::read_to_string(target) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: failed to read `{target}`: {e}");
            process::exit(1);
        }
    };

    if cmd == "emit-llvm" {
        match compile_to_llvm(target, &source) {
            Ok(ir) => {
                print!("{ir}");
                return;
            }
            Err(diags) => {
                for d in &diags {
                    eprint!("{}", d.render(target, &source));
                }
                eprintln!("error: aborting due to {} previous error(s)", diags.len());
                process::exit(1);
            }
        }
    }

    let code_res = if use_llvm {
        compile_to_llvm(target, &source)
    } else {
        compile_to_c(target, &source)
    };
    let code = match code_res {
        Ok(c) => c,
        Err(diags) => {
            for d in &diags {
                eprint!("{}", d.render(target, &source));
            }
            eprintln!("error: aborting due to {} previous error(s)", diags.len());
            process::exit(1);
        }
    };

    match cmd {
        "check" => {
            println!("OK: `{target}` passed all checks.");
        }
        "emit-c" => {
            print!("{code}");
        }
        "build" => {
            let out_bin = out_override.unwrap_or_else(|| default_bin_path(target));
            if let Some(parent) = out_bin.parent() {
                if !parent.as_os_str().is_empty() {
                    let _ = fs::create_dir_all(parent);
                }
            }
            if use_llvm {
                compile_llvm_binary(&code, &out_bin, release, is_static);
            } else {
                compile_c_binary(&code, &out_bin, release, is_static);
            }
            println!("Built `{}`", out_bin.display());
        }
        "run" => {
            let out_bin = default_bin_path(target);
            if use_llvm {
                compile_llvm_binary(&code, &out_bin, release, is_static);
            } else {
                compile_c_binary(&code, &out_bin, release, is_static);
            }
            let status = Command::new(&out_bin)
                .status()
                .unwrap_or_else(|e| {
                    eprintln!("error: failed to execute `{}`: {e}", out_bin.display());
                    process::exit(1);
                });
            let _ = fs::remove_file(&out_bin);
            process::exit(status.code().unwrap_or(0));
        }
        _ => {
            eprintln!("error: unknown subcommand `{cmd}`");
            print_usage();
            process::exit(1);
        }
    }
}

fn resolve_entry_target(raw: &str) -> String {
    let p = Path::new(raw);
    let manifest_path = if p.is_dir() {
        p.join("fust.toml")
    } else if p.file_name().and_then(|s| s.to_str()) == Some("fust.toml") {
        p.to_path_buf()
    } else {
        return raw.to_string();
    };
    if let Ok(toml) = fs::read_to_string(&manifest_path) {
        for line in toml.lines() {
            let t = line.trim();
            if let Some(rest) = t.strip_prefix("entry") {
                if let Some(val) = rest.trim().strip_prefix('=') {
                    let entry = val.trim().trim_matches('"');
                    let base = manifest_path.parent().unwrap_or_else(|| Path::new("."));
                    return base.join(entry).to_string_lossy().into_owned();
                }
            }
        }
    }
    if p.is_dir() {
        p.join("src/main.ft").to_string_lossy().into_owned()
    } else {
        raw.to_string()
    }
}

fn cmd_new(name: &str) {
    let dir = Path::new(name);
    let src_dir = dir.join("src");
    if let Err(e) = fs::create_dir_all(&src_dir) {
        eprintln!("error: failed to create `{}`: {e}", src_dir.display());
        process::exit(1);
    }
    let proj_name = dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(name);
    let manifest = format!(
        "[package]\nname = \"{proj_name}\"\nversion = \"0.1.0\"\nentry = \"src/main.ft\"\n"
    );
    let manifest_path = dir.join("fust.toml");
    if let Err(e) = fs::write(&manifest_path, manifest) {
        eprintln!("error: failed to write `{}`: {e}", manifest_path.display());
        process::exit(1);
    }
    let main_ft = src_dir.join("main.ft");
    let template = "fn main() {\n    println(\"Hello from Fust!\");\n}\n";
    if let Err(e) = fs::write(&main_ft, template) {
        eprintln!("error: failed to write `{}`: {e}", main_ft.display());
        process::exit(1);
    }
    println!("Created Fust project `{name}` with `fust.toml` and `src/main.ft`");
}

fn cmd_test(target: &str, release: bool) {
    let p = Path::new(target);
    let mut files = Vec::new();
    if p.is_dir() {
        if let Ok(entries) = fs::read_dir(p) {
            for e in entries.flatten() {
                let ep = e.path();
                if ep.extension().and_then(|s| s.to_str()) == Some("ft") {
                    files.push(ep);
                }
            }
        }
        files.sort();
    } else {
        files.push(p.to_path_buf());
    }

    if files.is_empty() {
        eprintln!("error: no `.ft` files found in `{target}`");
        process::exit(1);
    }

    let mut passed = 0usize;
    let total = files.len();
    for f in &files {
        let path_str = f.to_string_lossy();
        let source = match fs::read_to_string(f) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("FAIL `{path_str}`: {e}");
                continue;
            }
        };
        let c_code = match compile_to_c(&path_str, &source) {
            Ok(c) => c,
            Err(diags) => {
                eprintln!("FAIL `{path_str}`:");
                for d in &diags {
                    eprint!("{}", d.render(&path_str, &source));
                }
                continue;
            }
        };
        let out_bin = default_bin_path(&path_str);
        compile_c_binary(&c_code, &out_bin, release, false);
        let res = Command::new(&out_bin).output();
        let _ = fs::remove_file(&out_bin);
        match res {
            Ok(out) if out.status.success() => {
                println!("PASS `{path_str}`");
                passed += 1;
            }
            Ok(out) => {
                eprintln!("FAIL `{path_str}` (exit {:?})", out.status.code());
            }
            Err(e) => {
                eprintln!("FAIL `{path_str}`: {e}");
            }
        }
    }
    println!("\nTest summary: {passed}/{total} passed");
    if passed != total {
        process::exit(1);
    }
}

fn compile_to_c(filename: &str, source: &str) -> Result<String, Vec<Diagnostic>> {
    let mut visited = std::collections::HashSet::new();
    let base_path = Path::new(filename);
    if let Ok(canon) = fs::canonicalize(base_path) {
        visited.insert(canon);
    }
    let tokens = fust_lexer::tokenize(source)?;
    let mut ast = fust_parser::parse(&tokens)?;
    resolve_mods(base_path, &mut ast, &mut visited)?;
    let checked = fust_typeck::check(&ast)?;
    Ok(fust_codegen_c::emit_c(&ast, &checked))
}

fn compile_to_llvm(filename: &str, source: &str) -> Result<String, Vec<Diagnostic>> {
    let mut visited = std::collections::HashSet::new();
    let base_path = Path::new(filename);
    if let Ok(canon) = fs::canonicalize(base_path) {
        visited.insert(canon);
    }
    let tokens = fust_lexer::tokenize(source)?;
    let mut ast = fust_parser::parse(&tokens)?;
    resolve_mods(base_path, &mut ast, &mut visited)?;
    let checked = fust_typeck::check(&ast)?;
    Ok(fust_codegen_llvm::emit_llvm(&ast, &checked))
}

fn compile_llvm_binary(ir_code: &str, out_bin: &Path, release: bool, is_static: bool) {
    let ll_path = out_bin.with_extension("ll");
    if let Err(e) = fs::write(&ll_path, ir_code) {
        eprintln!("error: failed to write temporary LLVM IR file: {e}");
        process::exit(1);
    }
    let opt = if release { "-O3" } else { "-O0" };
    let mut cmd = Command::new("clang");
    cmd.arg(opt)
        .arg("-Wno-override-module");
    if is_static {
        cmd.arg("-static");
    }
    let status = cmd
        .arg(&ll_path)
        .arg("-lm")
        .arg("-lpthread")
        .arg("-o")
        .arg(out_bin)
        .status()
        .unwrap_or_else(|e| {
            eprintln!("error: failed to invoke `clang` for LLVM IR: {e}");
            process::exit(1);
        });
    let _ = fs::remove_file(&ll_path);
    if !status.success() {
        eprintln!("error: LLVM IR backend compilation failed");
        process::exit(1);
    }
}

fn resolve_mods(
    current_file: &Path,
    program: &mut fust_ast::Program,
    visited: &mut std::collections::HashSet<PathBuf>,
) -> Result<(), Vec<Diagnostic>> {
    let dir = current_file.parent().unwrap_or_else(|| Path::new("."));
    let mut expanded = Vec::new();
    for item in program.items.drain(..) {
        match item {
            fust_ast::Item::Mod { name, span } => {
                let candidate1 = dir.join(format!("{name}.ft"));
                let candidate2 = dir.join(&name).join("mod.ft");
                let mod_path = if candidate1.exists() {
                    candidate1
                } else if candidate2.exists() {
                    candidate2
                } else {
                    return Err(vec![Diagnostic::error(
                        format!("cannot find module `{name}` (`{}` or `{}`)", candidate1.display(), candidate2.display()),
                        span,
                    )]);
                };
                let canon = fs::canonicalize(&mod_path).unwrap_or_else(|_| mod_path.clone());
                if visited.contains(&canon) {
                    continue;
                }
                visited.insert(canon);
                let src = fs::read_to_string(&mod_path).map_err(|e| {
                    vec![Diagnostic::error(format!("failed to read module `{name}`: {e}"), span)]
                })?;
                let toks = fust_lexer::tokenize(&src)?;
                let mut sub = fust_parser::parse(&toks)?;
                resolve_mods(&mod_path, &mut sub, visited)?;
                expanded.extend(sub.items);
            }
            other => expanded.push(other),
        }
    }
    program.items = expanded;
    Ok(())
}

fn default_bin_path(file_path: &str) -> PathBuf {
    let p = Path::new(file_path);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("fust_out");
    env::temp_dir().join(format!("fust_bin_{stem}_{}", process::id()))
}

fn compile_c_binary(c_code: &str, out_bin: &Path, release: bool, is_static: bool) {
    let c_path = out_bin.with_extension("c");
    if let Err(e) = fs::write(&c_path, c_code) {
        eprintln!("error: failed to write temporary C file: {e}");
        process::exit(1);
    }

    let cc = if Command::new("clang").arg("--version").output().is_ok() {
        "clang"
    } else {
        "gcc"
    };

    let opt = if release { "-O3" } else { "-O0" };
    let mut cmd = Command::new(cc);
    cmd.arg("-std=c11")
        .arg(opt)
        .arg("-Wall")
        .arg("-Wno-unused-variable")
        .arg("-Wno-unused-function");
    if cc == "clang" {
        cmd.arg("-Wno-parentheses-equality");
    }
    if is_static {
        cmd.arg("-static");
    }
    let status = cmd
        .arg(&c_path)
        .arg("-lm")
        .arg("-lpthread")
        .arg("-o")
        .arg(out_bin)
        .status()
        .unwrap_or_else(|e| {
            eprintln!("error: failed to invoke `{cc}`: {e}");
            process::exit(1);
        });

    let _ = fs::remove_file(&c_path);
    if !status.success() {
        eprintln!("error: C backend compilation failed");
        process::exit(1);
    }
}

fn cmd_fmt(target: &str) {
    let source = match fs::read_to_string(target) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: failed to read `{target}`: {e}");
            process::exit(1);
        }
    };
    let mut formatted = String::new();
    let mut indent: usize = 0;
    for raw_line in source.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            if !formatted.ends_with("\n\n") && !formatted.is_empty() {
                formatted.push('\n');
            }
            continue;
        }
        let leading_closes = trimmed.chars().take_while(|&c| c == '}').count();
        indent = indent.saturating_sub(leading_closes);
        for _ in 0..indent {
            formatted.push_str("    ");
        }
        formatted.push_str(trimmed);
        formatted.push('\n');

        let mut opens = 0usize;
        let mut closes = 0usize;
        let mut in_str = false;
        let mut prev_esc = false;
        for ch in trimmed.chars() {
            if in_str {
                if prev_esc {
                    prev_esc = false;
                } else if ch == '\\' {
                    prev_esc = true;
                } else if ch == '"' {
                    in_str = false;
                }
                continue;
            }
            if ch == '"' {
                in_str = true;
            } else if ch == '{' {
                opens += 1;
            } else if ch == '}' {
                closes += 1;
            }
        }
        let net_closes = closes.saturating_sub(leading_closes);
        indent = (indent + opens).saturating_sub(net_closes);
    }
    if let Err(e) = fs::write(target, &formatted) {
        eprintln!("error: failed to write `{target}`: {e}");
        process::exit(1);
    }
    println!("Formatted `{target}`");
}

fn print_usage() {
    eprintln!(
        "Fust Compiler v0.4.0\n\
         Usage:\n\
           fust new <project_name>       Create a new Fust project\n\
           fust check <file.ft>          Type-check a Fust file\n\
           fust emit-c <file.ft>         Emit generated C code\n\
           fust build <file.ft> [-O]     Compile to native binary\n\
           fust run <file.ft> [-O]       Compile and run\n\
           fust test <dir_or_file> [-O]  Run Fust tests\n\
           fust fmt <file.ft>            Format a Fust source file"
    );
}
