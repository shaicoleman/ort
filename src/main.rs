//! ort: Open Router CLI

use std::io::{self, IsTerminal, Write as _};
use std::process::ExitCode;

use ort_openrouter_cli::{StdoutWriter, cli};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if is_version_flag(&args) {
        return ExitCode::SUCCESS;
    }

    let env = collect_env();
    let is_terminal = io::stdout().is_terminal();

    match cli::main(&args, env, is_terminal, &mut StdoutWriter {}) {
        Ok(exit_code) => (exit_code as u8).into(),
        Err(err) => {
            let _ = writeln!(io::stderr(), "ERROR: {}", err.as_string());
            ExitCode::FAILURE
        }
    }
}

fn is_version_flag(args: &[String]) -> bool {
    if args.iter().any(|arg| arg == "--version") {
        println!("{} {}", env!("CARGO_BIN_NAME"), env!("CARGO_PKG_VERSION"));
        true
    } else {
        false
    }
}

fn collect_env() -> cli::Env {
    cli::Env {
        HOME: env_value(&["HOME", "USERPROFILE"]),
        PWD: env_value(&["PWD"]).or_else(current_dir),
        TMUX_PANE: env_value(&["TMUX_PANE"]),
        XDG_CONFIG_HOME: env_value(&["XDG_CONFIG_HOME", "APPDATA"]),
        XDG_CACHE_HOME: env_value(&["XDG_CACHE_HOME", "LOCALAPPDATA"]),
        OPENROUTER_API_KEY: env_value(&["OPENROUTER_API_KEY"]),
        NVIDIA_API_KEY: env_value(&["NVIDIA_API_KEY"]),
    }
}

fn env_value(names: &[&str]) -> Option<&'static str> {
    names
        .iter()
        .find_map(|name| std::env::var(name).ok())
        .map(|value| value.leak() as &'static str)
}

fn current_dir() -> Option<&'static str> {
    std::env::current_dir()
        .ok()?
        .into_os_string()
        .into_string()
        .ok()
        .map(|value| value.leak() as &'static str)
}
