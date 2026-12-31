//! The command line.

use clap::{Args, Parser, Subcommand, ValueEnum};
use std::path::PathBuf;
use t3deck::app::Options;
use url::Url;

#[derive(Debug, Parser)]
#[command(
    name = "t3deck",
    version,
    about = "Multi-tier nested sidebar deck for T3 Code"
)]
pub struct Cli {
    /// Output format
    #[arg(long, global = true, value_enum, default_value_t = Output::Json)]
    pub output: Output,
    /// Without a command, the desktop window opens
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Output {
    Json,
    Text,
    Table,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Tauri desktop window
    #[cfg(feature = "desktop")]
    #[command(subcommand)]
    Desktop(DesktopCommand),
    /// Local server for a regular browser
    #[command(subcommand)]
    Server(ServerCommand),
    /// GraphQL schema of the deck server
    #[command(subcommand)]
    Schema(SchemaCommand),
}

#[cfg(feature = "desktop")]
#[derive(Debug, Subcommand)]
pub enum DesktopCommand {
    /// Open the desktop window
    StartApp(StartArgs),
}

#[derive(Debug, Subcommand)]
pub enum ServerCommand {
    /// Serve the deck without a window and print its addresses
    StartServer(StartArgs),
}

#[derive(Debug, Subcommand)]
pub enum SchemaCommand {
    /// Print the GraphQL schema definition
    GetGraphqlSchema,
}

#[derive(Debug, Default, Args)]
pub struct StartArgs {
    /// Origin of the T3 Code server (default: the running server of --base-dir)
    #[arg(long, value_name = "URL", value_parser = parse_server_url)]
    pub server_url: Option<Url>,
    /// T3 Code data directory (default: T3CODE_HOME, otherwise ~/.t3)
    #[arg(long, value_name = "PATH")]
    pub base_dir: Option<PathBuf>,
    /// Loopback port of the deck (0 picks a free port)
    #[arg(long, value_name = "INTEGER", default_value_t = 0)]
    pub port: u16,
    /// Loopback port of the embedded T3 Code (0 picks a free port). The default is the port of the
    /// settings file, 4774 at first, or a free port while another program uses it. The browser keeps
    /// the T3 Code settings per port
    #[arg(long, value_name = "INTEGER")]
    pub proxy_port: Option<u16>,
    /// Settings file (default: $XDG_CONFIG_HOME/t3deck/config.toml, otherwise
    /// ~/.config/t3deck/config.toml)
    #[arg(long, value_name = "PATH")]
    pub config: Option<PathBuf>,
    /// Show settled threads in this run (default: the settings file)
    #[arg(long, overrides_with = "no_show_settled")]
    pub show_settled: bool,
    /// Hide settled threads in this run
    #[arg(long, overrides_with = "show_settled")]
    pub no_show_settled: bool,
    /// Pair with a local server at once when the page has no session
    #[arg(long, overrides_with = "no_auto_pair")]
    pub auto_pair: bool,
    /// Wait for the pairing button (default)
    #[arg(long, overrides_with = "auto_pair")]
    pub no_auto_pair: bool,
}

fn parse_server_url(text: &str) -> Result<Url, String> {
    t3wire::server::parse_server_url(text).map_err(|e| e.to_string())
}

impl StartArgs {
    pub fn options(self) -> Result<Options, String> {
        Ok(Options {
            server_url: self.server_url,
            base_dir: t3wire::server::base_dir(self.base_dir).map_err(|e| e.to_string())?,
            port: self.port,
            proxy_port: self.proxy_port,
            auto_pair: self.auto_pair,
            config: match self.config {
                Some(path) => path,
                None => t3deck::config::default_path()?,
            },
            show_settled: (self.show_settled || self.no_show_settled).then_some(self.show_settled),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn the_definition_is_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn server_options_are_read() {
        let cli = Cli::try_parse_from([
            "t3deck",
            "server",
            "start-server",
            "--server-url",
            "http://127.0.0.1:3774",
            "--proxy-port",
            "4001",
            "--auto-pair",
            "--show-settled",
            "--config",
            "/c.toml",
        ])
        .unwrap();
        let Some(Command::Server(ServerCommand::StartServer(args))) = cli.command else {
            panic!("another command");
        };
        assert_eq!(
            args.server_url.as_ref().unwrap().as_str(),
            "http://127.0.0.1:3774/"
        );
        assert_eq!((args.port, args.proxy_port), (0, Some(4001)));
        let options = args.options().unwrap();
        assert!(options.auto_pair);
        assert_eq!(options.show_settled, Some(true));
        assert_eq!(options.config, PathBuf::from("/c.toml"));
    }

    #[test]
    fn no_command_is_allowed() {
        assert!(Cli::try_parse_from(["t3deck"]).unwrap().command.is_none());
    }
}
