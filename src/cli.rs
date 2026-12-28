use clap::builder::{NonEmptyStringValueParser, TypedValueParser};
use clap::error::ErrorKind;
use clap::{Args, CommandFactory, Parser, Subcommand};
use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "acme",
    version,
    about,
    disable_help_subcommand = true,
    after_help = "Help requires no repository, config or external tools."
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: CliCommand,
}

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum MapFormat {
    Text,
    Mermaid,
}

#[derive(Subcommand)]
pub enum CliCommand {
    #[command(
        about = "Show configured modules and their main inputs and outputs",
        after_help = "Example:\n  acme map --module build_cloud\n  acme map --format mermaid"
    )]
    Map {
        #[command(flatten)]
        config: ConfigArgs,
        #[arg(long, value_enum, default_value = "text", help = "Output format")]
        format: MapFormat,
        #[arg(long, help = "Include disabled and omitted modules")]
        all: bool,
        #[arg(long, help = "Show triggers and gates, plus dependencies in text")]
        details: bool,
        #[arg(long, value_name = "NAME", help = "Inspect one module by config name")]
        module: Option<String>,
    },
    #[command(
        about = "Prepare local factory files from an approved config",
        after_help = "Example:\n  acme init --config approved.toml"
    )]
    Init(ConfigArgs),
    #[command(
        about = "Render managed files into a new or empty directory",
        after_help = "Example:\n  acme render --output /tmp/acme-render"
    )]
    Render {
        #[command(flatten)]
        inputs: CompiledArgs,
        #[arg(long, value_name = "DIR", help = "Required output directory",
            value_parser = NonEmptyStringValueParser::new().map(PathBuf::from))]
        output: PathBuf,
    },
    #[command(
        about = "Apply or check managed files in the current checkout",
        after_help = "Example:\n  acme sync --check"
    )]
    Sync {
        #[command(flatten)]
        inputs: CompiledArgs,
        #[arg(long, help = "Report drift without writing; fail if drift is present")]
        check: bool,
    },
    #[command(
        about = "Validate release preparation and record the external snapshot",
        after_help = "Example:\n  acme prepare-release --check"
    )]
    PrepareRelease {
        #[command(flatten)]
        config: ConfigArgs,
        #[arg(long, help = "Validate without recording the external snapshot")]
        check: bool,
    },
    #[command(
        about = "Compile agent workflows into an isolated review directory",
        after_help = "Example:\n  acme compile --output /tmp/acme-review"
    )]
    Compile {
        #[command(flatten)]
        config: ConfigArgs,
        #[arg(long, value_name = "DIR", help = "Required output directory",
            value_parser = NonEmptyStringValueParser::new().map(PathBuf::from))]
        output: PathBuf,
    },
    #[command(
        about = "Check local assets and GitHub repository settings",
        after_help = "Example:\n  acme doctor"
    )]
    Doctor {
        #[command(flatten)]
        inputs: CompiledArgs,
        #[arg(
            long,
            overrides_with = "fix",
            help = "Repair supported remote drift; requires owner approval"
        )]
        fix: bool,
    },
}

#[derive(Args)]
pub struct ConfigArgs {
    #[arg(long = "config", value_name = "PATH", default_value = "factory/factory.toml",
        help = "Approved config",
        value_parser = NonEmptyStringValueParser::new().map(PathBuf::from))]
    pub path: PathBuf,
}

#[derive(Args)]
pub struct CompiledArgs {
    #[command(flatten)]
    pub config: ConfigArgs,
    #[arg(long, value_name = "DIR", help = "Reviewed compiled agent workflows",
        value_parser = NonEmptyStringValueParser::new().map(PathBuf::from))]
    pub compiled_inputs: Option<PathBuf>,
}

pub fn parse() -> Cli {
    let arguments: Vec<_> = std::env::args_os().collect();
    Cli::try_parse_from(&arguments).unwrap_or_else(|error| {
        // Keep information flags standalone so they do not hide invalid arguments.
        if matches!(
            error.kind(),
            ErrorKind::DisplayHelp | ErrorKind::DisplayVersion
        ) && !standalone_information(&arguments)
        {
            Cli::command()
                .error(
                    ErrorKind::ArgumentConflict,
                    "help or version does not accept additional arguments.",
                )
                .exit();
        }
        error.exit()
    })
}

fn standalone_information(arguments: &[OsString]) -> bool {
    match arguments {
        [_, flag] => matches!(flag.to_str(), Some("--help" | "-h" | "--version" | "-V")),
        [_, command, flag] => {
            matches!(flag.to_str(), Some("--help" | "-h"))
                && command
                    .to_str()
                    .is_some_and(|name| Cli::command().find_subcommand(name).is_some())
        }
        _ => false,
    }
}
