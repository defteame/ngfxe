// SPDX-License-Identifier: MPL-2.0

//! `ngfxe-gateway [serve]` reads its configuration from the environment (`contract.json`) and serves;
//! `ngfxe-gateway health` asks the admin port's `/readyz`, the image's health check (distroless has no shell).

#![allow(clippy::print_stderr, clippy::print_stdout)]

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::process::ExitCode;
use std::sync::Arc;

use ngfxe_gateway::{
    API_V1, Config, Days, Fetching, Gateway, HostedClient, Server, Source, Stdout, SystemClock, admin_default, health,
};
use ngfxe_host_fetch::{Canned, Hosted, Internet, LIMITS};

const USAGE: &str = "ngfxe-gateway [serve | health | --version]

  serve    the gateway (the default), configured by the environment's variables
           (src/hosting/apps/ngfxe-gateway/contract.json)
  health   exit 0 when the admin port's /readyz answers ready";

fn var(k: &str) -> Option<String> {
    std::env::var(k).ok()
}

fn serve() -> ExitCode {
    let cfg = match Config::from_vars(&var) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("ngfxe-gateway: not started: {e}");
            return ExitCode::from(2);
        }
    };
    let internet: Fetching = match &cfg.source {
        // the hosted fetches run on their own runtime (`client`)
        Source::Network => {
            let refuse: Vec<&str> = cfg.refuse.iter().map(String::as_str).collect();
            match HostedClient::new(LIMITS, Hosted::new(cfg.guard()).refusing(&refuse)) {
                Ok(c) => c.into(),
                Err(e) => {
                    eprintln!("ngfxe-gateway: not started: the fetches' runtime: {e}");
                    return ExitCode::from(2);
                }
            }
        }
        Source::Canned(dir) => match Canned::from_dir(dir) {
            Ok(c) => (Arc::new(c) as Arc<dyn Internet>).into(),
            Err(e) => {
                eprintln!("ngfxe-gateway: not started: {}: {e}", dir.display());
                return ExitCode::from(2);
            }
        },
    };
    let words = format!(
        "env={} origin={} build={} gate={} relay={} internet={}",
        cfg.env.name(),
        cfg.origin,
        cfg.build,
        cfg.gate.fingerprint(),
        if cfg.relay { "on" } else { "off" },
        match &cfg.source {
            Source::Network if cfg.allow_loopback => String::from("network, loopback allowed"),
            Source::Network => String::from("network"),
            Source::Canned(d) => format!("canned {}", d.display()),
        }
    );
    // the log: standard output, or a file a day kept seven days
    let sink: Box<dyn ngfxe_gateway::Sink> = match &cfg.log_dir {
        Some(dir) => Box::new(Days::new(dir).with_max(cfg.log_max)),
        None => Box::new(Stdout),
    };
    let log_words = cfg.log_dir.as_ref().map_or_else(
        || String::from("standard output"),
        |d| format!("{}, seven days", d.display()),
    );
    let workers = cfg.workers();
    let block_words = format!(
        "{} blocks kept, ids {}; the abuse store {}",
        cfg.blocks.len(),
        if cfg.block_key.is_some() {
            "of NGFXE_GW_BLOCK_KEY"
        } else {
            "good until a restart (no NGFXE_GW_BLOCK_KEY)"
        },
        cfg.abuse_dir
            .as_ref()
            .map_or_else(|| String::from("in memory"), |d| d.display().to_string()),
    );
    let gw = Gateway::new(cfg, internet, Arc::new(SystemClock), sink);
    let server = match Server::bind(gw) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("ngfxe-gateway: not started: cannot bind: {e}");
            return ExitCode::from(2);
        }
    };
    let (api, admin, metrics) = (server.api_addr(), server.admin_addr(), server.metrics_addr());
    let at = |a: std::io::Result<SocketAddr>| a.map_or_else(|e| e.to_string(), |a| a.to_string());
    eprintln!(
        "ngfxe-gateway {}: {words}; {API_V1} on {}, health on {}, metrics on {}, {workers} workers; the log {log_words}; \
         {block_words}",
        env!("CARGO_PKG_VERSION"),
        at(api),
        at(admin),
        at(metrics),
    );
    server.run();
    ExitCode::SUCCESS
}

/// The admin address `health` asks: `NGFXE_GW_ADMIN`, else the environment's default (an unspecified address is asked
/// on loopback).
fn admin_addr() -> Result<SocketAddr, String> {
    let local = var("NGFXE_GW_ENV").as_deref() == Some("local");
    let v = var("NGFXE_GW_ADMIN").unwrap_or_else(|| String::from(admin_default(local)));
    let mut a: SocketAddr = v
        .parse()
        .map_err(|_| format!("NGFXE_GW_ADMIN={v:?}: an address and a port"))?;
    if a.ip().is_unspecified() {
        a.set_ip(IpAddr::V4(Ipv4Addr::LOCALHOST));
    }
    Ok(a)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("serve") => serve(),
        Some("health") => match admin_addr().and_then(health) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("ngfxe-gateway: not ready: {e}");
                ExitCode::FAILURE
            }
        },
        Some("--version" | "version") => {
            println!("ngfxe-gateway {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("--help" | "-h" | "help") => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Some(o) => {
            eprintln!("ngfxe-gateway: {o:?}?\n{USAGE}");
            ExitCode::from(2)
        }
    }
}
