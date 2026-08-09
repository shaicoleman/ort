//! art: Open Router Agent
//! Part of the `ort` project
//! https://github.com/grahamking/ort
//!
//! MIT License
//! Copyright (c) 2026 Graham King

use ort_openrouter_cli::{ErrorKind, OrtResult, StdoutWriter, args, cli, config, ort_error};

mod agent;
mod output;
mod system_prompt;
mod tools;

fn main() -> std::process::ExitCode {
    let env = build_env();
    let cli_args: Vec<String> = std::env::args().collect();
    let args::Cmd::Prompt(cli_opts) = args::parse_prompt_args(&cli_args, None /*stdin*/).unwrap()
    else {
        panic!("not prompt cmd");
    };
    let config_file = cli_opts.config_file.as_deref();
    // TODO: Have it read `ort.cfg` if `art.cfg` does not exist
    let mut cfg = config::Cfg::load(&env, config_file.unwrap_or("art.cfg")).unwrap();

    cli::override_config_from_cli(&mut cfg, cli_opts.clone());
    cfg.setup(&env).unwrap();

    let api_key = get_api_key(&env, &cfg).unwrap();

    // The default system prompt is nearly always what you want
    if cfg.system_prompt.is_none() {
        cfg.system_prompt = Some(system_prompt::DEFAULT.to_string());
    }

    // Agent mode always includes server-side web tools
    cfg.include_web_tools = true;

    // We display stats in a different way so silent the normal way
    cfg.quiet = true;

    let messages = cfg.messages().unwrap();
    agent::run(&api_key, &cfg, &env, messages, &mut StdoutWriter {}).unwrap();

    0.into()
}

fn build_env() -> cli::Env {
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

fn get_api_key(env: &cli::Env, cfg: &config::Cfg) -> OrtResult<String> {
    // Fail fast if key missing
    let api_key_ref = env.OPENROUTER_API_KEY.unwrap_or_default();
    let api_key = api_key_ref.to_string();
    if !api_key.is_empty() {
        return Ok(api_key);
    }
    match cfg.get_api_key() {
        Some(k) => Ok(k.to_string()),
        None => Err(ort_error(
            ErrorKind::MissingApiKey,
            "api_key not in ort.cfg and OPENROUTER_API_KEY is not set.",
        )),
    }
}
