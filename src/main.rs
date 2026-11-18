use clap::{Args, Parser, Subcommand};
use sdd_coverage::{ScanPaths, api, scan};
use std::{
    io::{self, Write},
    net::SocketAddr,
    path::{Path, PathBuf},
    process::ExitCode,
};

#[derive(Parser)]
#[command(version, about = "Scan a project's requirement coverage")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand)]
enum Command {
    /// Write the coverage report to stdout as JSON.
    Scan {
        #[command(flatten)]
        project: Project,
        /// Exit 1 for incomplete coverage, orphan references or scan errors.
        #[arg(long)]
        strict: bool,
    },
    /// Serve the single-project REST API.
    Serve {
        #[command(flatten)]
        project: Project,
        #[arg(long, default_value = "127.0.0.1:4010")]
        bind: SocketAddr,
    },
}

#[derive(Args)]
struct Project {
    #[arg(long, default_value = "requirements.yaml")]
    requirements: PathBuf,
    #[arg(long)]
    tasks: Option<PathBuf>,
    #[arg(long)]
    source: Option<PathBuf>,
    #[arg(long)]
    tests: Option<PathBuf>,
}
impl Project {
    fn paths(self) -> ScanPaths {
        let root = self.requirements.parent().unwrap_or(Path::new("."));
        ScanPaths {
            tasks: self.tasks.unwrap_or_else(|| root.join("tasks.yaml")),
            source: self.source.unwrap_or_else(|| root.join("src")),
            tests: self.tests.unwrap_or_else(|| root.join("tests")),
            requirements: self.requirements,
        }
    }
}

// @req SCS-API-008
async fn serve(paths: ScanPaths, bind: SocketAddr) -> Result<ExitCode, String> {
    let app = api::router(paths).await?;
    let listener = tokio::net::TcpListener::bind(bind)
        .await
        .map_err(|e| format!("{bind}: {e}"))?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    eprintln!("Listening on http://{addr}");
    axum::serve(listener, app)
        .await
        .map_err(|e| e.to_string())?;
    Ok(ExitCode::SUCCESS)
}

// @req SCS-CLI-001
// @req SCS-ERR-002
// @req SCS-SELF-001
fn run_scan(paths: ScanPaths, strict: bool) -> Result<ExitCode, String> {
    let report = scan(&paths)?;
    for message in report.warnings.iter().chain(&report.errors) {
        eprintln!("warning: {message}");
    }
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    serde_json::to_writer_pretty(&mut stdout, &report).map_err(|e| e.to_string())?;
    writeln!(stdout)
        .and_then(|()| stdout.flush())
        .map_err(|e| e.to_string())?;
    if strict && !report.passes_strict() {
        eprintln!("strict check failed");
        return Ok(ExitCode::FAILURE);
    }
    Ok(ExitCode::SUCCESS)
}
fn main() -> ExitCode {
    let result = match Cli::parse().command {
        Command::Scan { project, strict } => run_scan(project.paths(), strict),
        Command::Serve { project, bind } => tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())
            .and_then(|rt| rt.block_on(serve(project.paths(), bind))),
    };
    match result {
        Ok(code) => code,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}
