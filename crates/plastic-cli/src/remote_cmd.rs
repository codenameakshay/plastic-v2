//! `plastic remote`: let an iPhone control Plastic on this Mac.
use anyhow::{Context, Result, ensure};
use clap::Subcommand;
use plastic_remote::{agent, devices::Devices, pairing, server, settings::Settings, state_dir};
use serde_json::json;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Subcommand)]
pub enum RemoteCmd {
    /// Start the remote service now and at every login.
    On,
    /// Stop the service. Paired phones stay paired but cannot connect.
    Off,
    /// Show a code to scan with Plastic Remote on an iPhone. It works once, for 5 minutes.
    Pair,
    /// Say whether the service runs, where phones can reach it, and which phones are paired.
    Status,
    /// Remove a phone. Its open connections end within a second.
    Revoke {
        /// The phone's ID or name from `plastic remote status`.
        device: String,
    },
    /// Add or remove your own address for this Mac, such as a port forward. Paired phones learn it when they next connect.
    Address {
        /// Host name or IP address, optionally with a port.
        address: String,
        #[arg(long)]
        remove: bool,
    },
    /// Keep this Mac awake while it has power, so a phone can always connect.
    StayAwake { #[arg(value_parser = clap::builder::BoolishValueParser::new(), action = clap::ArgAction::Set)] on: bool },
    /// Let paired phones look through this Mac's media folders and drives to add footage. Off by default.
    Browse { #[arg(value_parser = clap::builder::BoolishValueParser::new(), action = clap::ArgAction::Set)] on: bool },
    /// Run the service in this terminal until Control-C.
    Serve {
        #[arg(long, default_value_t = plastic_remote::PORT)]
        port: u16,
    },
}

fn editor() -> Result<PathBuf> {
    let editor = std::env::current_exe()?.canonicalize()?.with_file_name("plastic-preview");
    ensure!(editor.is_file(), "The Plastic app is not next to this command: {}", editor.display());
    Ok(editor)
}

pub fn run(cmd: RemoteCmd, as_json: bool) -> Result<()> {
    let dir = state_dir()?;
    let say = |text: &str, value: serde_json::Value| if as_json { println!("{value}") } else { println!("{text}") };
    match cmd {
        RemoteCmd::On => {
            agent::turn_on(&editor()?)?;
            let started = (0..50).any(|_| { std::thread::sleep(Duration::from_millis(100)); server::running(&dir).is_some() });
            ensure!(started, "The service did not start. Run `plastic remote serve` to see why.");
            let blocked = server::running(&dir).is_some_and(|running| plastic_remote::address::blocked(running.port));
            say("The remote service is on. Run `plastic remote pair` to add an iPhone.", json!({"on": true, "blocked": blocked}));
            if blocked && !as_json { println!("\n{}", plastic_remote::address::BLOCKED); }
        }
        RemoteCmd::Off => {
            agent::turn_off()?;
            say("The remote service is off.", json!({"on": false}));
        }
        RemoteCmd::Pair => {
            let running = server::running(&dir).context("The remote service is off. Run `plastic remote on` first.")?;
            let before = Devices::new(&dir).list()?;
            let invitation = pairing::invite(&dir, running.port)?;
            if as_json {
                println!("{}", json!({"link": invitation.link, "expires_at": invitation.expires_at, "blocked": plastic_remote::address::blocked(running.port)}));
                return Ok(());
            }
            print_qr(&invitation.qr()?);
            println!("Scan this with Plastic Remote on your iPhone. The code works once and closes in 5 minutes.\nOr open this link on the phone:\n{}", invitation.link);
            let mut blocked = plastic_remote::address::blocked(running.port);
            if blocked { println!("\n{}\nThe code works as soon as that is done.", plastic_remote::address::BLOCKED); }
            while pairing::is_open(&dir) {
                std::thread::sleep(Duration::from_millis(300));
                if blocked && !plastic_remote::address::blocked(running.port) {
                    blocked = false;
                    println!("iPhones can reach this Mac now. Scan the code.");
                }
            }
            match Devices::new(&dir).list()?.into_iter().find(|device| !before.contains(device)) {
                Some(device) => println!("Paired with {}. If that is not your phone, run: plastic remote revoke {}", device.name, device.id),
                None => println!("No phone was paired. Run the command again for a new code."),
            }
        }
        RemoteCmd::Status => {
            let (running, settings, devices) = (server::running(&dir), Settings::read(&dir)?, Devices::new(&dir).list()?);
            let addresses = plastic_remote::address::reachable(&settings.addresses);
            let blocked = running.as_ref().is_some_and(|running| plastic_remote::address::blocked(running.port));
            if as_json {
                println!("{}", json!({"running": running, "at_login": agent::is_on(), "program": agent::program(),
                    "addresses": addresses, "stay_awake": settings.stay_awake, "browse": settings.browse, "blocked": blocked, "devices": devices}));
                return Ok(());
            }
            match running {
                Some(running) => println!("Running on port {}. Phones can reach it at {}.", running.port, addresses.join(", ")),
                None => println!("Off."),
            }
            if blocked { println!("{}", plastic_remote::address::BLOCKED); }
            for device in devices { println!("{}  {}  {}", device.id, device.name, device.model); }
        }
        RemoteCmd::Revoke { device } => {
            let devices = Devices::new(&dir);
            let matches: Vec<_> = devices.list()?.into_iter().filter(|other| other.id == device || other.name == device).collect();
            ensure!(matches.len() < 2, "Several phones have that name. Use the ID from `plastic remote status`.");
            let found = matches.first().context("No paired phone has that ID or name.")?;
            devices.revoke(&found.id)?;
            say(&format!("Removed {}.", found.name), json!({"revoked": found.id}));
        }
        RemoteCmd::Address { address, remove } => {
            let settings = Settings::change(&dir, |settings| {
                settings.addresses.retain(|other| *other != address);
                if !remove { settings.addresses.push(address.clone()); }
            })?;
            say(&format!("Your own addresses: {}", if settings.addresses.is_empty() { "none".into() } else { settings.addresses.join(", ") }),
                json!({"addresses": settings.addresses}));
        }
        RemoteCmd::StayAwake { on } => {
            Settings::change(&dir, |settings| settings.stay_awake = on)?;
            say(if on { "This Mac stays awake while it has power." } else { "This Mac may sleep." }, json!({"stay_awake": on}));
        }
        RemoteCmd::Browse { on } => {
            Settings::change(&dir, |settings| settings.browse = on)?;
            say(if on { "Paired phones can look through this Mac's media folders and drives." } else { "Paired phones see only your projects and their media." }, json!({"browse": on}));
        }
        RemoteCmd::Serve { port } => {
            use std::os::unix::process::CommandExt;
            return Err(std::process::Command::new(editor()?).args(["--remote-service", "--port", &port.to_string()]).exec().into());
        }
    }
    Ok(())
}

/// Two rows of modules per line, dark on light so any terminal theme scans.
fn print_qr(rows: &[Vec<bool>]) {
    let width = rows.len() + 4;
    let dark = |y: usize, x: usize| y >= 2 && x >= 2 && rows.get(y - 2).and_then(|row| row.get(x - 2)) == Some(&true);
    for y in (0..width).step_by(2) {
        let line: String = (0..width).map(|x| match (dark(y, x), dark(y + 1, x)) {
            (true, true) => '█', (true, false) => '▀', (false, true) => '▄', (false, false) => ' ',
        }).collect();
        println!("\x1b[30;107m{line}\x1b[0m");
    }
}
