use acme::{
    FactoryConfig, GitHubError, GitHubMethod, GitHubTransport, checkout_repository,
    run_doctor_fix_with_compiled_inputs, run_doctor_with_compiled_inputs, supports_doctor_fix,
};
use cli::CliCommand;
use serde_json::Value;
use std::env;
use std::io::Write;
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};

mod cli;
mod map;

fn main() -> ExitCode {
    match run(&cli::parse().command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn run(command: &CliCommand) -> Result<(), String> {
    match command {
        CliCommand::Map {
            config,
            format,
            all,
            details,
            module,
        } => map::run(&config.path, *format, *all, *details, module.as_deref()),
        CliCommand::Init(config) => init(&config.path),
        CliCommand::Render { inputs, output } => render(
            &inputs.config.path,
            output,
            inputs.compiled_inputs.as_deref(),
        ),
        CliCommand::Sync { inputs, check } => sync(
            &inputs.config.path,
            inputs.compiled_inputs.as_deref(),
            *check,
        ),
        CliCommand::PrepareRelease { config, check } => prepare_release(&config.path, *check),
        CliCommand::Compile { config, output } => compile(&config.path, output),
        CliCommand::Doctor { inputs, fix } => {
            doctor(&inputs.config.path, inputs.compiled_inputs.as_deref(), *fix)
        }
    }
}

fn doctor(config_path: &Path, compiled_inputs: Option<&Path>, fix: bool) -> Result<(), String> {
    let config = FactoryConfig::load(config_path).map_err(|error| error.to_string())?;
    let root =
        env::current_dir().map_err(|error| format!("failed to get current directory: {error}"))?;
    let report = if fix {
        let checkout = if supports_doctor_fix(&config, &root) {
            checkout_repository(&root)?
        } else {
            None
        };
        run_doctor_fix_with_compiled_inputs(
            &config,
            &root,
            &GhTransport,
            checkout.as_deref(),
            compiled_inputs,
        )
    } else {
        run_doctor_with_compiled_inputs(&config, &root, &GhTransport, compiled_inputs)
    };
    println!("{report}");
    if report.is_success() {
        Ok(())
    } else {
        Err("doctor found drift or could not complete all checks.".to_owned())
    }
}

fn init(config_path: &Path) -> Result<(), String> {
    let root =
        env::current_dir().map_err(|error| format!("failed to get current directory: {error}"))?;
    let report =
        acme::render::init_repository(&root, config_path).map_err(|error| error.to_string())?;
    print!("{report}");
    let mut paths: Vec<_> = report
        .outputs
        .iter()
        .map(String::as_str)
        .chain(["factory/factory.toml", "factory/managed-files.json"])
        .collect();
    paths.sort_unstable();
    paths.dedup();
    let stage_paths = paths
        .into_iter()
        .map(|path| {
            if path
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_./".contains(&b))
            {
                path.to_owned()
            } else {
                format!("'{}'", path.replace('\'', "'\\''"))
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    println!(
        "Init prepared local files only. Review before publishing:\n\
         git diff\n\
         git ls-files --others --exclude-standard\n\
         git switch -c factory-init\n\
         git add -- {stage_paths}\n\
         git diff --cached\n\
         git commit -m \"chore: initialize factory\"\n\
         gh pr create --draft\n\
         No provisioning or agent activation was performed."
    );
    Ok(())
}

fn prepare_release(config_path: &Path, check: bool) -> Result<(), String> {
    let root =
        env::current_dir().map_err(|error| format!("failed to get current directory: {error}"))?;
    acme::preparation::prepare_release(&root, config_path, check)
        .map_err(|error| error.to_string())?;
    println!(
        "{}",
        if check {
            "Release preparation baseline is valid."
        } else {
            "Release preparation validated and external snapshot recorded."
        }
    );
    Ok(())
}

fn sync(config_path: &Path, compiled_inputs: Option<&Path>, check: bool) -> Result<(), String> {
    let upgrade =
        acme::upgrades::ConfigUpgrade::load(config_path).map_err(|error| error.to_string())?;
    print!("{upgrade}");
    let config = upgrade.apply(check).map_err(|error| error.to_string())?;
    let root =
        env::current_dir().map_err(|error| format!("failed to get current directory: {error}"))?;
    let report =
        acme::render::sync_repository_with_compiled_inputs(&config, &root, check, compiled_inputs)
            .map_err(|error| error.to_string())?;
    print!("{report}");
    if check && !report.is_clean() {
        return Err("sync drift detected; run acme sync after review.".to_owned());
    }
    if report.is_clean() {
        println!("Sync is clean.");
    }
    Ok(())
}

fn compile(config_path: &Path, destination: &Path) -> Result<(), String> {
    let config = FactoryConfig::load(config_path).map_err(|error| error.to_string())?;
    let repository =
        env::current_dir().map_err(|error| format!("failed to get current directory: {error}"))?;
    acme::render::compile_agent_workflows(&config, &repository, destination)
        .map_err(|error| error.to_string())?;
    println!(
        "Compiled approved agent workflows to {}. No checkout synchronization or activation performed.",
        destination.display()
    );
    Ok(())
}

fn render(
    config_path: &Path,
    destination: &Path,
    compiled_inputs: Option<&Path>,
) -> Result<(), String> {
    let config = FactoryConfig::load(config_path).map_err(|error| error.to_string())?;
    let repository =
        env::current_dir().map_err(|error| format!("failed to get current directory: {error}"))?;
    acme::render::render_to_directory_with_compiled_inputs(
        &config,
        &repository,
        destination,
        compiled_inputs,
    )
    .map_err(|error| error.to_string())?;
    println!("Rendered approved config to {}.", destination.display());
    Ok(())
}

struct GhTransport;

impl GitHubTransport for GhTransport {
    fn write(&self, method: GitHubMethod, endpoint: &str, body: &Value) -> Result<(), GitHubError> {
        let mut child = Command::new("gh")
            .args([
                "api",
                "--hostname",
                "github.com",
                "--method",
                method.as_str(),
                "--input",
                "-",
                endpoint,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|_| GitHubError::ApiFailure)?;
        let input = child.stdin.take().ok_or(GitHubError::ApiFailure);
        let sent = input.and_then(|mut input| {
            input
                .write_all(body.to_string().as_bytes())
                .map_err(|_| GitHubError::ApiFailure)
        });
        let output = child
            .wait_with_output()
            .map_err(|_| GitHubError::ApiFailure)?;
        sent?;
        if output.status.success() {
            Ok(())
        } else {
            Err(github_error(&output.stderr))
        }
    }

    fn get(&self, endpoint: &str) -> Result<Vec<Value>, GitHubError> {
        let output = Command::new("gh")
            .args([
                "api",
                "--paginate",
                "--slurp",
                "--hostname",
                "github.com",
                endpoint,
            ])
            .output()
            .map_err(|_| GitHubError::ApiFailure)?;
        if !output.status.success() {
            return Err(github_error(&output.stderr));
        }

        let pages: Vec<Value> =
            serde_json::from_slice(&output.stdout).map_err(|_| GitHubError::ApiFailure)?;
        Ok(pages)
    }
}

fn github_error(stderr: &[u8]) -> GitHubError {
    let error = String::from_utf8_lossy(stderr).to_ascii_lowercase();
    if error.contains("http 401") || error.contains("not logged in") {
        GitHubError::AuthenticationRequired
    } else if error.contains("http 403") || error.contains("resource not accessible") {
        GitHubError::PermissionDenied
    } else {
        GitHubError::ApiFailure
    }
}
