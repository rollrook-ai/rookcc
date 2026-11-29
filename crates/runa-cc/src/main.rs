use clap::{Parser, Subcommand, ValueEnum};
use runa_cc::api::Api;
use runa_cc::compiler::{Analysis, Compiler};
use runa_cc::diagnostic::{Colour, HumanRenderer};
use runa_cc::source::SourceFile;
use std::io::{IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// runa-cc, the Runa compiler: checks a cookbook's program and compiles it to runa-bin.
#[derive(Debug, Parser)]
#[command(name = "runa-cc", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Check a program and report every fault; exit 0 when nothing refuses it, 1 when something does.
    Check {
        /// The program's source, the bare Runa a cookbook keeps as its `source`; `-` for stdin.
        file: PathBuf,
        #[command(flatten)]
        output: OutputOptions,
    },
    /// Check a program and, when nothing refuses it, write its runa-bin.
    Build {
        /// The program's source; `-` for stdin.
        file: PathBuf,
        /// Where to write the runa-bin; `-` for stdout. By default, beside the source with the
        /// extension `.runabin`, or stdout for stdin.
        #[arg(short = 'o', long = "output")]
        out: Option<PathBuf>,
        #[command(flatten)]
        output: OutputOptions,
    },
    /// Print a program's outline with its diagnostics as JSON, the contract a UI draws from
    /// (docs/outline.md); exit 0 when nothing refuses the program, 1 when something does.
    Outline {
        /// The program's source; `-` for stdin.
        file: PathBuf,
    },
    /// Print the syntax tree of a program as JSON, for debugging the compiler.
    Ast {
        /// The program's source; `-` for stdin.
        file: PathBuf,
    },
}

#[derive(Debug, clap::Args)]
struct OutputOptions {
    /// How to report diagnostics: for a person, or as JSON for tools.
    #[arg(long, value_enum, default_value_t = Format::Human)]
    format: Format,
    /// Whether to colour the report for a person.
    #[arg(long, value_enum, default_value_t = ColourChoice::Auto)]
    color: ColourChoice,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Format {
    Human,
    Json,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum ColourChoice {
    Auto,
    Always,
    Never,
}

/// Why a command could not run, as opposed to a program it refused.
#[derive(Debug, thiserror::Error)]
enum CliError {
    #[error("cannot read {path}: {source}")]
    Read {
        path: String,
        source: std::io::Error,
    },
    #[error("cannot write {path}: {source}")]
    Write {
        path: String,
        source: std::io::Error,
    },
    #[error("cannot write the runa-bin: {0}")]
    Encode(#[from] runa_bin::RunaBinError),
    #[error("cannot write the syntax tree: {0}")]
    Json(#[from] serde_json::Error),
}

impl Cli {
    const CLI_STDIN: &'static str = "-";
    const CLI_RUNA_BIN_EXTENSION: &'static str = "runabin";
    const CLI_EXIT_REFUSED: u8 = 1;
    const CLI_EXIT_FAILED: u8 = 2;

    fn run(self) -> Result<bool, CliError> {
        match self.command {
            Command::Check { file, output } => {
                let source = Self::read(&file)?;
                let analysis = Compiler::analyse(&source);
                match output.format {
                    Format::Json => {
                        Self::write_stdout(&(Api::report_json(&source, &analysis, None) + "\n"))?
                    }
                    Format::Human => Self::report_human(&source, &analysis, output.color)?,
                }
                Ok(!analysis.has_errors())
            }
            Command::Build { file, out, output } => {
                let source = Self::read(&file)?;
                let build = Compiler::build(&source);
                let out = out.or_else(|| Self::default_out(&file));
                let is_runa_bin_on_stdout = out
                    .as_deref()
                    .is_none_or(|path| path.as_os_str() == Self::CLI_STDIN);
                match output.format {
                    Format::Json => {
                        let report = Api::report_json(&source, &build.analysis, None) + "\n";
                        if is_runa_bin_on_stdout {
                            Self::write_stderr(&report)?;
                        } else {
                            Self::write_stdout(&report)?;
                        }
                    }
                    Format::Human => Self::report_human(&source, &build.analysis, output.color)?,
                }
                let Some(runa_bin) = build.runa_bin else {
                    return Ok(false);
                };
                let mut json = runa_bin.to_json()?;
                json.push('\n');
                match out.filter(|_| !is_runa_bin_on_stdout) {
                    Some(path) => {
                        std::fs::write(&path, json).map_err(|source| CliError::Write {
                            path: path.display().to_string(),
                            source,
                        })?
                    }
                    None => Self::write_stdout(&json)?,
                }
                Ok(true)
            }
            Command::Outline { file } => {
                let source = Self::read(&file)?;
                let json = Api::outline_json(&source);
                let report: serde_json::Value = serde_json::from_str(&json)?;
                Self::write_stdout(&(json + "\n"))?;
                Ok(report["ok"] == serde_json::Value::Bool(true))
            }
            Command::Ast { file } => {
                let source = Self::read(&file)?;
                let analysis = Compiler::analyse(&source);
                let mut json = serde_json::to_string_pretty(&analysis.program)?;
                json.push('\n');
                Self::write_stdout(&json)?;
                Self::report_human(&source, &analysis, ColourChoice::Auto)?;
                Ok(!analysis.has_errors())
            }
        }
    }

    fn read(file: &Path) -> Result<SourceFile, CliError> {
        let read_error = |source| CliError::Read {
            path: file.display().to_string(),
            source,
        };
        if file.as_os_str() == Self::CLI_STDIN {
            let mut text = String::new();
            std::io::stdin()
                .read_to_string(&mut text)
                .map_err(read_error)?;
            return Ok(SourceFile::new(None, text));
        }
        let text = std::fs::read_to_string(file).map_err(read_error)?;
        Ok(SourceFile::new(Some(file.display().to_string()), text))
    }

    fn default_out(file: &Path) -> Option<PathBuf> {
        if file.as_os_str() == Self::CLI_STDIN {
            return None;
        }
        Some(file.with_extension(Self::CLI_RUNA_BIN_EXTENSION))
    }

    fn report_human(
        source: &SourceFile,
        analysis: &Analysis,
        choice: ColourChoice,
    ) -> Result<(), CliError> {
        if analysis.list_diagnostics.is_empty() {
            return Ok(());
        }
        let is_coloured = match choice {
            ColourChoice::Always => true,
            ColourChoice::Never => false,
            ColourChoice::Auto => {
                std::io::stderr().is_terminal() && std::env::var_os("NO_COLOR").is_none()
            }
        };
        let colour = if is_coloured {
            Colour::Always
        } else {
            Colour::Never
        };
        Self::write_stderr(
            &HumanRenderer::new(source, colour).render_all(&analysis.list_diagnostics),
        )
    }

    fn write_stdout(text: &str) -> Result<(), CliError> {
        let mut stdout = std::io::stdout().lock();
        stdout
            .write_all(text.as_bytes())
            .and_then(|()| stdout.flush())
            .map_err(|source| CliError::Write {
                path: "stdout".to_string(),
                source,
            })
    }

    fn write_stderr(text: &str) -> Result<(), CliError> {
        std::io::stderr()
            .lock()
            .write_all(text.as_bytes())
            .map_err(|source| CliError::Write {
                path: "stderr".to_string(),
                source,
            })
    }
}

fn main() -> ExitCode {
    match Cli::parse().run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(Cli::CLI_EXIT_REFUSED),
        Err(error) => {
            eprintln!("runa-cc: {error}");
            ExitCode::from(Cli::CLI_EXIT_FAILED)
        }
    }
}
