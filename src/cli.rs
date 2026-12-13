use std::path::PathBuf;

use clap::{Parser, ValueEnum};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum Color {
    #[default]
    Auto,
    Always,
    Never,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum OutputFormat {
    #[default]
    Text,
    Json,
}

#[derive(Debug, Parser)]
#[command(
    version,
    about = "Conservative Verse formatter (community-built, not an Epic compiler)"
)]
pub struct Cli {
    /// Files or directories; use '-' alone to read UTF-8 from stdin.
    pub paths: Vec<PathBuf>,
    /// Write validated formatting changes to files.
    #[arg(long, group = "mode")]
    pub write: bool,
    /// Check formatting without modifying files; exit 1 if changes are needed.
    #[arg(long, group = "mode")]
    pub check: bool,
    /// Print a unified diff without modifying files.
    #[arg(long, group = "mode")]
    pub diff: bool,
    /// Virtual filename for stdin configuration and diagnostics, never a write target.
    #[arg(long)]
    pub stdin_filepath: Option<PathBuf>,
    /// Explicit verse.toml configuration file.
    #[arg(long)]
    pub config: Option<PathBuf>,
    /// Print the resolved configuration without processing source files.
    #[arg(long, conflicts_with_all = ["paths", "write", "check", "diff"])]
    pub show_config: bool,
    /// Explain file exclusions on stderr.
    #[arg(long)]
    pub verbose: bool,
    /// Print the executed stage order and the full failure chain for each refusal.
    #[arg(long)]
    pub explain: bool,
    #[arg(long, value_enum, default_value_t = Color::Auto)]
    pub color: Color,
    /// stdout report format; `json` emits one versioned envelope and no other text.
    #[arg(long, value_enum, default_value_t = OutputFormat::Text)]
    pub output_format: OutputFormat,
}

impl Cli {
    pub fn validate(&self) -> Result<(), String> {
        let stdin = self.paths.iter().any(|p| p.as_os_str() == "-");
        if stdin && self.paths.len() != 1 {
            return Err("stdin '-' cannot be combined with other paths".into());
        }
        if stdin && self.write {
            return Err("--write cannot be used with stdin".into());
        }
        if self.stdin_filepath.is_some() && !stdin && !self.show_config {
            return Err("--stdin-filepath requires stdin '-'".into());
        }
        if self.output_format == OutputFormat::Json && self.diff {
            return Err(
                "--output-format json cannot be combined with --diff; the diff is human text"
                    .into(),
            );
        }
        if self.output_format == OutputFormat::Json && self.show_config {
            return Err(
                "--output-format json cannot be combined with --show-config; it prints TOML".into(),
            );
        }
        if self.output_format == OutputFormat::Json && self.explain {
            return Err(
                "--explain is text only and cannot be combined with --output-format json; the envelope already reports reason.stage and reason.underlying"
                    .into(),
            );
        }
        if self.explain && self.show_config {
            return Err(
                "--explain cannot be combined with --show-config; --show-config prints TOML and --explain describes refusals, so only one may be used"
                    .into(),
            );
        }
        if self.paths.is_empty() && !self.show_config {
            return Err(
                "no input; use verse-fmt <file>, or verse-fmt . --check (see --help)".into(),
            );
        }
        if !self.write
            && !self.check
            && !self.diff
            && !self.show_config
            && (self.paths.len() != 1 || self.paths[0].is_dir())
        {
            return Err(
                "directories and multiple files require --write, --check, or --diff".into(),
            );
        }
        Ok(())
    }
}
