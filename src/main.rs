mod ast;
mod audio;
mod codegen;
mod codegen32;
mod lexer;
mod parser;
mod pe;
mod x64;
mod x86;

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

use codegen::Codegen;
use codegen32::Codegen32;
use lexer::tokenize;
use parser::Parser;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TargetArch {
    X64,
    X86,
}

fn host_is_64() -> bool {
    cfg!(target_pointer_width = "64")
}

fn parse_arch(s: &str) -> Option<TargetArch> {
    match s.to_ascii_lowercase().as_str() {
        "x64" | "x86_64" | "x86-64" | "amd64" | "win64" | "64" => Some(TargetArch::X64),
        "x86" | "x86_32" | "x86-32" | "i686" | "i386" | "win32" | "32" => Some(TargetArch::X86),
        _ => None,
    }
}

fn main() {
    let default_arch = if host_is_64() {
        TargetArch::X64
    } else {
        TargetArch::X86
    };
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        let edition = if host_is_64() {
            "x64 host (targets: x64, x86)"
        } else {
            "x86 host (targets: x86)"
        };
        let arch_hint = if host_is_64() {
            "[--arch x64|x86]"
        } else {
            "[--arch x86]"
        };
        eprintln!(
            "grape-win 0.2.0 [{}] — GrapeLang (.manda) -> Native Windows PE (.exe) Compiler\n\
             Usage:\n  \
               grape-win build <input.manda> [-o <out.exe>] {} [--gui] [--verbose]\n  \
               grape-win run   <input.manda> {} [--gui] [--verbose]\n  \
               grape-win check <input.manda>",
            edition, arch_hint, arch_hint
        );
        std::process::exit(1);
    }

    let cmd = args[1].as_str();
    let input_path = PathBuf::from(&args[2]);
    let mut out_path: Option<PathBuf> = None;
    let mut verbose = false;
    let mut gui = false;
    let mut arch = default_arch;
    let mut i = 3usize;
    while i < args.len() {
        match args[i].as_str() {
            "-o" | "--output" => {
                if i + 1 >= args.len() {
                    eprintln!("error: missing path after -o");
                    std::process::exit(1);
                }
                out_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--arch" | "--target" => {
                if i + 1 >= args.len() {
                    eprintln!("error: missing arch after {}", args[i]);
                    std::process::exit(1);
                }
                arch = match parse_arch(&args[i + 1]) {
                    Some(a) => a,
                    None => {
                        eprintln!("error: unknown arch '{}' (use x64 or x86)", args[i + 1]);
                        std::process::exit(1);
                    }
                };
                i += 2;
            }
            "--verbose" | "-v" => {
                verbose = true;
                i += 1;
            }
            "--gui" => {
                gui = true;
                i += 1;
            }
            other => {
                eprintln!("error: unknown flag '{}'", other);
                std::process::exit(1);
            }
        }
    }

    if !host_is_64() && arch == TargetArch::X64 {
        eprintln!("error: 32-bit grape-win build only targets x86 (32-bit). Use grape-win-x64.exe for x64.");
        std::process::exit(1);
    }

    let src = match fs::read_to_string(&input_path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: cannot read '{}': {}", input_path.display(), e);
            std::process::exit(1);
        }
    };

    let t0 = Instant::now();
    let tokens = match tokenize(&src) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("lexer error: {}", e);
            std::process::exit(1);
        }
    };
    let mut parser = Parser::new(tokens);
    let prog = match parser.parse_program() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("parser error: {}", e);
            std::process::exit(1);
        }
    };

    if cmd == "check" {
        println!(
            "OK: {} ({} fn, {} global, {:.2} ms)",
            input_path.display(),
            prog.functions.len(),
            prog.globals.len(),
            t0.elapsed().as_secs_f64() * 1000.0
        );
        return;
    }

    let (exe_bytes, stats, pe_label) = match arch {
        TargetArch::X64 => match Codegen::compile(&prog, gui) {
            Ok((b, s)) => (b, s, "PE32+ x86-64"),
            Err(e) => {
                eprintln!("codegen error: {}", e);
                std::process::exit(1);
            }
        },
        TargetArch::X86 => match Codegen32::compile(&prog, gui) {
            Ok((b, s)) => (b, s, "PE32 x86-32"),
            Err(e) => {
                eprintln!("codegen error: {}", e);
                std::process::exit(1);
            }
        },
    };

    let final_out = match cmd {
        "build" => out_path.unwrap_or_else(|| input_path.with_extension("exe")),
        "run" => out_path.unwrap_or_else(|| std::env::temp_dir().join("grape_win_run.exe")),
        other => {
            eprintln!("error: unknown command '{}'", other);
            std::process::exit(1);
        }
    };

    if let Err(e) = fs::write(&final_out, &exe_bytes) {
        eprintln!("error: cannot write '{}': {}", final_out.display(), e);
        std::process::exit(1);
    }

    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    if verbose || cmd == "build" {
        println!(
            "Built {} ({} bytes, {}, zero-CRT) in {:.2} ms",
            final_out.display(),
            exe_bytes.len(),
            pe_label,
            ms
        );
        if verbose {
            println!(
                "  .text={}B  .rdata={}B  .data={}B  fns={}  globals={}",
                stats.text_bytes, stats.rdata_bytes, stats.data_bytes, stats.functions, stats.globals
            );
        }
    }

    if cmd == "run" {
        let status = match Command::new(&final_out).status() {
            Ok(s) => s,
            Err(e) => {
                eprintln!("error: failed launching '{}': {}", final_out.display(), e);
                std::process::exit(1);
            }
        };
        std::process::exit(status.code().unwrap_or(1));
    }
}
