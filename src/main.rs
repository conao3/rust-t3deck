mod cli;
#[cfg(feature = "desktop")]
mod desktop;

use clap::Parser;
use cli::{Cli, Command, Output, SchemaCommand, ServerCommand};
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
    let output = cli.output;
    let (args, run): (_, fn(Options, Output) -> Outcome) = match cli.command {
        Some(Command::Schema(SchemaCommand::GetGraphqlSchema)) => {
            return finish(print(output, &[("Sdl", t3deck::graph::sdl())]));
        }
        Some(Command::Server(ServerCommand::StartServer(args))) => (args, start_server),
        #[cfg(feature = "desktop")]
        Some(Command::Desktop(DesktopCommand::StartApp(args))) => (args, start_app),
        #[cfg(feature = "desktop")]
        None => (StartArgs::default(), start_app),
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
    finish(run(options, output))
}

fn finish(outcome: Outcome) -> ExitCode {
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("t3deck: {error}");
            EXIT_OTHER.into()
        }
    }
}

/// Prints one record: a JSON line, the values alone, or one row per value. A reader that stopped
/// early is not an error.
fn print(output: Output, record: &[(&str, String)]) -> Outcome {
    let text = match output {
        Output::Json => {
            let fields = record.iter().map(|(name, value)| (*name, value.as_str()));
            let fields: std::collections::BTreeMap<_, _> = fields.collect();
            serde_json::to_string(&fields)?
        }
        Output::Text => {
            let values: Vec<_> = record.iter().map(|(_, value)| value.as_str()).collect();
            values.join("\t").trim_end().to_string()
        }
        Output::Table => {
            let width = record.iter().map(|(name, _)| name.len()).max().unwrap_or(0);
            let rows = record.iter().flat_map(|(name, value)| {
                let names = std::iter::once(*name).chain(std::iter::repeat(""));
                names
                    .zip(value.lines())
                    .map(|(name, line)| format!("| {name:width$} | {line}"))
                    .collect::<Vec<_>>()
            });
            rows.collect::<Vec<_>>().join("\n")
        }
    };
    let mut stdout = std::io::stdout().lock();
    match writeln!(stdout, "{text}").and_then(|()| stdout.flush()) {
        Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
        result => Ok(result?),
    }
}

#[cfg(feature = "desktop")]
fn start_app(options: Options, _: Output) -> Outcome {
    desktop::run(options)
}

fn start_server(options: Options, output: Output) -> Outcome {
    tokio::runtime::Runtime::new()?.block_on(async {
        let running = app::start(options).await?;
        print(
            output,
            &[
                ("DeckUrl", format!("{}/", running.deck_origin)),
                ("ProxyUrl", format!("{}/", running.proxy_origin)),
            ],
        )?;
        let mut terminate =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
        tokio::select! {
            result = tokio::signal::ctrl_c() => result?,
            _ = terminate.recv() => {}
        }
        Ok(())
    })
}
