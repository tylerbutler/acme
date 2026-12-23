pub const OVERVIEW: &str = "\
Deterministic configuration for a software factory.

Usage: acme <COMMAND>
       acme [OPTIONS]

Commands:
  init             Prepare local factory files from an approved config
  render           Render managed files into a new or empty directory
  sync             Apply or check managed files in the current checkout
  prepare-release  Validate release preparation and record the external snapshot
  compile          Compile agent workflows into an isolated review directory
  doctor           Check local assets and GitHub repository settings

Options:
  -h, --help       Show help
  -V, --version    Show the Acme version

Run acme <COMMAND> --help for command options and an example.
Help requires no repository, config or external tools.
";

pub fn for_command(command: &str) -> Option<&'static str> {
    match command {
        "init" => Some(
            "\
Prepare local factory files from an approved config.
This command does not provision GitHub settings or activate agents.

Usage: acme init [--config PATH]

Options:
  --config PATH    Approved config (default: factory/factory.toml)
  -h, --help       Show help

Example:
  acme init --config approved.toml
",
        ),
        "render" => Some(
            "\
Render managed files into a new or empty directory without changing the checkout.

Usage: acme render --output DIR [--config PATH] [--compiled-inputs DIR]

Options:
  --output DIR           Required output directory
  --config PATH          Approved config (default: factory/factory.toml)
  --compiled-inputs DIR  Reviewed compiled agent workflows
  -h, --help             Show help

Example:
  acme render --output /tmp/acme-render
",
        ),
        "sync" => Some(
            "\
Apply or check managed files in the current checkout.

Usage: acme sync [--check] [--config PATH] [--compiled-inputs DIR]

Options:
  --check                Report drift without writing; fail if drift is present
  --config PATH          Approved config (default: factory/factory.toml)
  --compiled-inputs DIR  Reviewed compiled agent workflows
  -h, --help             Show help

Example:
  acme sync --check
",
        ),
        "prepare-release" => Some(
            "\
Validate Changie/cargo-dist release preparation and record the external snapshot.
This command does not publish a release.

Usage: acme prepare-release [--check] [--config PATH]

Options:
  --check          Validate without recording the external snapshot
  --config PATH    Approved config (default: factory/factory.toml)
  -h, --help       Show help

Example:
  acme prepare-release --check
",
        ),
        "compile" => Some(
            "\
Compile enabled agent workflows into an isolated review directory.
This command does not synchronize the checkout or activate workflows.

Usage: acme compile --output DIR [--config PATH]

Options:
  --output DIR     Required output directory
  --config PATH    Approved config (default: factory/factory.toml)
  -h, --help       Show help

Example:
  acme compile --output /tmp/acme-review
",
        ),
        "doctor" => Some(
            "\
Check local assets and GitHub repository settings using authenticated gh.
Checks are read-only unless --fix is specified.

Usage: acme doctor [--fix] [--config PATH] [--compiled-inputs DIR]

Options:
  --fix                  Repair supported remote drift; requires owner approval
  --config PATH          Approved config (default: factory/factory.toml)
  --compiled-inputs DIR  Reviewed compiled agent workflows
  -h, --help             Show help

Example:
  acme doctor
",
        ),
        _ => None,
    }
}
