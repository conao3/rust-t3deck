mod cli;
#[cfg(feature = "desktop")]
mod desktop;

use clap::Parser;
use cli::{Cli, Command, ServerCommand};
#[cfg(feature = "desktop")]
use cli::{DesktopCommand, StartArgs};
use std::io::Write;
use std::process::ExitCode;
use t3deck::app::{self, Options};

const EXIT_USAGE: u8 = 252;
const EXIT_OTHER: u8 = 255;

type Outcome = Result<(), Box<dyn std::error::Error>>;

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => {
            let _ = error.print();
            return if error.use_stderr() {
                EXIT_USAGE.into()
            } else {
                ExitCode::SUCCESS
            };
        }
    };
    let (args, run): (_, fn(Options) -> Outcome) = match cli.command {
        Some(Command::Server(ServerCommand::StartServer(args))) => (args, start_server),
        #[cfg(feature = "desktop")]
        Some(Command::Desktop(DesktopCommand::StartApp(args))) => (args, desktop::run),
        #[cfg(feature = "desktop")]
        None => (StartArgs::default(), desktop::run),
        #[cfg(not(feature = "desktop"))]
        None => {
            eprintln!("t3deck: this build has no desktop window; run t3deck server start-server");
            return EXIT_USAGE.into();
        }
    };
    let options = match args.options() {
        Ok(options) => options,
        Err(message) => {
            eprintln!("t3deck: {message}");
            return EXIT_USAGE.into();
        }
    };
    match run(options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("t3deck: {error}");
            EXIT_OTHER.into()
        }
    }
}

fn start_server(options: Options) -> Outcome {
    tokio::runtime::Runtime::new()?.block_on(async {
        let running = app::start(options).await?;
        let line = serde_json::json!({
            "DeckUrl": format!("{}/", running.deck_origin),
            "ProxyUrl": format!("{}/", running.proxy_origin),
        });
        writeln!(std::io::stdout(), "{line}")?;
        let mut terminate =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
        tokio::select! {
            result = tokio::signal::ctrl_c() => result?,
            _ = terminate.recv() => {}
        }
        Ok(())
    })
}
