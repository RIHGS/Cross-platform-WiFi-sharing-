mod cli;
mod config;
mod ipc;
mod pairing;
mod state;
mod web;
mod wifi;

use clap::Parser;
use cli::{Cli, Command};
use config::Config;
use state::DaemonState;
use std::error::Error;
use std::net::SocketAddr;
use std::process::ExitCode;

type DaemonResult = Result<(), Box<dyn Error + Send + Sync>>;

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();

    let result = match cli.command {
        None | Some(Command::Run) => run_daemon(cli.ipc_addr, cli.http_addr).await,
        Some(Command::Status) => cli::status(cli.ipc_addr, cli.http_addr).await,
        Some(Command::Pair) => cli::pair(cli.ipc_addr, cli.http_addr).await,
        Some(Command::Forget) => cli::forget(cli.ipc_addr).await,
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn run_daemon(ipc_addr: SocketAddr, http_addr: SocketAddr) -> DaemonResult {
    ensure_loopback_ipc(ipc_addr)?;

    let config_path = Config::path();
    let config = match Config::load() {
        Ok(config) => config,
        Err(error) => {
            eprintln!("warning: {error}; starting with default configuration");
            Config::default()
        }
    };

    println!("hotspotlinkd v{}", env!("CARGO_PKG_VERSION"));
    println!("config: {}", config_path.display());
    println!("paired: {}", if config.paired { "yes" } else { "no" });
    println!("phone URL: {}", cli::web_url(http_addr));
    println!("PC URL: {} (QR scanner)", cli::pc_url(http_addr));

    let state = DaemonState::with_path(config, config_path);

    let web_state = state.clone();
    tokio::spawn(async move {
        if let Err(error) = web::serve(http_addr, web_state).await {
            eprintln!("warning: phone web UI failed to start on {http_addr}: {error}");
        }
    });

    tokio::select! {
        result = ipc::serve(ipc_addr, state) => result?,
        _ = tokio::signal::ctrl_c() => println!("shutting down"),
    }

    Ok(())
}

fn ensure_loopback_ipc(addr: SocketAddr) -> Result<(), String> {
    if addr.ip().is_loopback() {
        Ok(())
    } else {
        Err("IPC address must be a loopback address".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipc_must_bind_to_loopback() {
        assert!(ensure_loopback_ipc("127.0.0.1:45678".parse().unwrap()).is_ok());
        assert!(ensure_loopback_ipc("[::1]:45678".parse().unwrap()).is_ok());
        assert!(ensure_loopback_ipc("0.0.0.0:45678".parse().unwrap()).is_err());
        assert!(ensure_loopback_ipc("192.168.1.20:45678".parse().unwrap()).is_err());
    }
}
