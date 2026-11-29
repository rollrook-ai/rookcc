use clap::{Parser, Subcommand, ValueEnum};
use runa_cc::api::Api;
use runa_cc::compiler::Compiler;
use runa_cc::cookbook::{Cookbook, CookbookError, DependencyPaths};
use runa_cc::diagnostic::{Colour, HumanRenderer};
use runa_cc::modules::{Reach, Unit};
use runa_cc::source::SourceFile;
use std::collections::BTreeMap;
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
    /// Check a cookbook or a lone module and report every fault; exit 0 when nothing refuses it, 1
    /// when something does. A cookbook has every one of its modules checked.
    Check {
        /// A cookbook's directory, a lone module's `.runa` file, whose directory holds what it
        /// imports, or `-` for one module on stdin.
        path: PathBuf,
        #[command(flatten)]
        dependencies: DependencyOptions,
        #[command(flatten)]
        output: OutputOptions,
    },
    /// Check the program of a cookbook or a lone module, its entry and what it imports, and, when
    /// nothing refuses it, write its runa-bin.
    Build {
        /// A cookbook's directory, a lone module's file, or `-` for stdin.
        path: PathBuf,
        /// Where to write the runa-bin; `-` for stdout. By default, beside the entry module with the
        /// extension `.runabin`, or stdout for stdin.
        #[arg(short = 'o', long = "output")]
        out: Option<PathBuf>,
        #[command(flatten)]
        dependencies: DependencyOptions,
        #[command(flatten)]
        output: OutputOptions,
    },
    /// Print the outline of a cookbook's files, or of a lone module and what it imports, with the
    /// diagnostics as JSON, the contract a UI draws from (docs/outline.md); one module on stdin gives
    /// the outline of a lone program. Exit 0 when nothing refuses it, 1 when something does.
    Outline {
        /// A cookbook's directory, a lone module's file, or `-` for stdin.
        path: PathBuf,
        #[command(flatten)]
        dependencies: DependencyOptions,
    },
    /// Print the syntax tree of one module as JSON, for debugging the compiler.
    Ast {
        /// The module's source; `-` for stdin.
        file: PathBuf,
    },
}

#[derive(Debug, clap::Args)]
struct DependencyOptions {
    /// A dependency already fetched, as `<name>=<dir>`; may be given again. Without it, a
    /// dependency is looked for in `.cookbooks/<name>` under the cookbook, then `~/.cookbooks/<name>`.
    #[arg(long = "dep", value_name = "NAME=DIR", value_parser = Cli::parse_dependency)]
    list_dependencies: Vec<(String, PathBuf)>,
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
    #[error("{0}")]
    Cookbook(#[from] CookbookError),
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

/// What the command line was pointed at: a cookbook or a lone module read from disk, or one module
/// on stdin, and the directory its files are shown under.
struct Input {
    cookbook: Cookbook,
    root: String,
    reach: Reach,
    entry_path: Option<PathBuf>,
}

impl Cli {
    const CLI_STDIN: &'static str = "-";
    const CLI_RUNA_BIN_EXTENSION: &'static str = "runabin";
    const CLI_HOME_COOKBOOKS: &'static str = ".cookbooks";
    const CLI_EXIT_REFUSED: u8 = 1;
    const CLI_EXIT_FAILED: u8 = 2;

    fn run(self) -> Result<bool, CliError> {
        match self.command {
            Command::Check {
                path,
                dependencies,
                output,
            } => {
                let input = Self::input(&path, &dependencies)?;
                let unit = Compiler::analyse_cookbook(&input.cookbook, input.reach);
                match output.format {
                    Format::Json => {
                        Self::write_stdout(&(Api::unit_report_json(&unit, None) + "\n"))?
                    }
                    Format::Human => Self::report_human(&unit, &input.root, output.color)?,
                }
                Ok(!unit.has_errors())
            }
            Command::Build {
                path,
                out,
                dependencies,
                output,
            } => {
                let input = Self::input(&path, &dependencies)?;
                let build = Compiler::build_cookbook(&input.cookbook);
                let out = out.or_else(|| {
                    input
                        .entry_path
                        .as_ref()
                        .map(|entry| entry.with_extension(Self::CLI_RUNA_BIN_EXTENSION))
                });
                let is_runa_bin_on_stdout = out
                    .as_deref()
                    .is_none_or(|path| path.as_os_str() == Self::CLI_STDIN);
                match output.format {
                    Format::Json => {
                        let report = Api::unit_report_json(&build.unit, None) + "\n";
                        if is_runa_bin_on_stdout {
                            Self::write_stderr(&report)?;
                        } else {
                            Self::write_stdout(&report)?;
                        }
                    }
                    Format::Human => Self::report_human(&build.unit, &input.root, output.color)?,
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
            Command::Outline { path, dependencies } => {
                let json = if path.as_os_str() == Self::CLI_STDIN {
                    Api::outline_json(&Self::read(&path)?)
                } else {
                    Api::outline_cookbook(&Self::input(&path, &dependencies)?.cookbook)
                };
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
                if !analysis.list_diagnostics.is_empty() {
                    let colour = Self::colour(ColourChoice::Auto);
                    Self::write_stderr(
                        &HumanRenderer::new(&source, colour).render_all(&analysis.list_diagnostics),
                    )?;
                }
                Ok(!analysis.has_errors())
            }
        }
    }

    /// Parse `<name>=<dir>`.
    fn parse_dependency(text: &str) -> Result<(String, PathBuf), String> {
        match text.split_once('=') {
            Some((name, directory)) if !name.is_empty() && !directory.is_empty() => {
                Ok((name.to_string(), PathBuf::from(directory)))
            }
            _ => Err(format!("expected <name>=<dir>, found {text}")),
        }
    }

    /// What a path names: `-` one module on stdin, a directory a cookbook, a file a lone module.
    fn input(path: &Path, options: &DependencyOptions) -> Result<Input, CliError> {
        if path.as_os_str() == Self::CLI_STDIN {
            return Ok(Input {
                cookbook: Cookbook::from_source(&Self::read(path)?),
                root: String::new(),
                reach: Reach::Program,
                entry_path: None,
            });
        }
        let map_given: BTreeMap<String, PathBuf> = options
            .list_dependencies
            .iter()
            .map(|(name, directory)| (Cookbook::import_name(name), directory.clone()))
            .collect();
        let paths = DependencyPaths {
            map_given,
            home: std::env::var_os("HOME")
                .map(|home| PathBuf::from(home).join(Self::CLI_HOME_COOKBOOKS)),
        };
        if path.is_dir() {
            let cookbook = Cookbook::from_directory(path, &paths)?;
            let entry_path = cookbook.entry().map(|entry| path.join(entry));
            return Ok(Input {
                cookbook,
                root: path.display().to_string(),
                reach: Reach::Cookbook,
                entry_path,
            });
        }
        let cookbook = Cookbook::from_lone_file(path, &paths)?;
        let root = path
            .parent()
            .map(|parent| parent.display().to_string())
            .unwrap_or_default();
        Ok(Input {
            cookbook,
            root,
            reach: Reach::Program,
            entry_path: Some(path.to_path_buf()),
        })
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

    fn colour(choice: ColourChoice) -> Colour {
        let is_coloured = match choice {
            ColourChoice::Always => true,
            ColourChoice::Never => false,
            ColourChoice::Auto => {
                std::io::stderr().is_terminal() && std::env::var_os("NO_COLOR").is_none()
            }
        };
        if is_coloured {
            Colour::Always
        } else {
            Colour::Never
        }
    }

    fn report_human(unit: &Unit, root: &str, choice: ColourChoice) -> Result<(), CliError> {
        if unit.list_diagnostics.is_empty() {
            return Ok(());
        }
        Self::write_stderr(
            &HumanRenderer::for_unit(unit, Self::colour(choice))
                .under(root)
                .render_all(&unit.list_diagnostics),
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
