use anyhow::{bail, Result};
use clap::{Parser, Subcommand};
use fd_unpak::{
    build_plan, discover_paks, extract_plan, game_relative_path, open_paks, resolve_key, summarize,
    verify_paks, ExtractOptions, PathFilter,
};
use std::io::{self, BufWriter, Write};
use std::path::PathBuf;
use std::time::Instant;

#[derive(Parser, Debug)]
#[command(
    name = "fd-unpak",
    version,
    about = "Inspect and extract Fallen Doll / Paralogue PAK archives",
    long_about = "Inspect and extract Fallen Doll / Paralogue PAK archives.\n\nThe 0.9.1 main paks (PAK v12, encrypted index + payloads) and the zz_* update paks (v7) are supported. The v0.91 key is built in; pass --key for other builds."
)]
struct Cli {
    /// AES-256 key as 64 hex characters or base64 (default: built-in v0.91 key)
    #[arg(long, global = true, value_name = "KEY")]
    key: Option<String>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Show archive version, mount point, encryption, compression and file counts
    Info {
        /// One or more .pak files or directories containing .pak files
        #[arg(required = true, value_name = "INPUT")]
        input: Vec<PathBuf>,
    },
    /// List archive paths relative to the game root (one path per line)
    List {
        #[arg(required = true, value_name = "INPUT")]
        input: Vec<PathBuf>,
        /// Only paths matching this glob (repeatable, case-insensitive)
        #[arg(long, value_name = "GLOB")]
        only: Vec<String>,
    },
    /// Extract one or more archives, overlaying them into one directory
    Extract {
        #[arg(required = true, value_name = "INPUT")]
        input: Vec<PathBuf>,
        /// Output directory (default: ./fd-unpak-out)
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Only paths matching this glob (repeatable, case-insensitive)
        #[arg(long, value_name = "GLOB")]
        only: Vec<String>,
        /// Allow writing into an existing non-empty output directory
        #[arg(long)]
        force: bool,
        /// Show the plan without creating files or directories
        #[arg(long)]
        dry_run: bool,
        /// Do not print the summary or progress bar
        #[arg(short, long)]
        quiet: bool,
    },
    /// Decode every file in each archive to check the key and payload integrity
    Verify {
        #[arg(required = true, value_name = "INPUT")]
        input: Vec<PathBuf>,
        /// Only paths matching this glob (repeatable, case-insensitive)
        #[arg(long, value_name = "GLOB")]
        only: Vec<String>,
        /// Do not print the summary or progress bar
        #[arg(short, long)]
        quiet: bool,
    },
}

fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0usize;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.2} {}", UNITS[unit])
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    let key = resolve_key(cli.key.as_deref())?;

    match cli.command {
        Command::Info { input } => {
            let paks = open_paks(&discover_paks(&input)?, &key)?;
            for (index, pak) in paks.iter().enumerate() {
                let s = summarize(pak);
                if index > 0 {
                    println!();
                }
                println!("{}", s.path.display());
                println!("  version:        {} ({})", s.version, s.version_major);
                println!("  mount point:    {}", s.mount_point);
                println!(
                    "  encrypted index: {}",
                    if s.encrypted_index { "yes" } else { "no" }
                );
                println!(
                    "  encrypted files: {} / {}",
                    s.encrypted_files, s.file_count
                );
                println!(
                    "  compression:    {}",
                    if s.compression.is_empty() {
                        "none"
                    } else {
                        &s.compression
                    }
                );
                println!(
                    "  files:          {} ({} uncompressed)",
                    s.file_count,
                    human_bytes(s.total_uncompressed)
                );
            }
        }
        Command::List { input, only } => {
            let filter = PathFilter::new(&only)?;
            let paks = open_paks(&discover_paks(&input)?, &key)?;
            let stdout = io::stdout();
            let mut out = BufWriter::new(stdout.lock());
            for pak in &paks {
                for entry in pak.reader.files() {
                    let relative = game_relative_path(pak.reader.mount_point(), &entry)?;
                    if filter.matches(&relative) {
                        writeln!(out, "{relative}")?;
                    }
                }
            }
            out.flush()?;
        }
        Command::Extract {
            input,
            output,
            only,
            force,
            dry_run,
            quiet,
        } => {
            let started = Instant::now();
            let filter = PathFilter::new(&only)?;
            let paths = discover_paks(&input)?;
            let paks = open_paks(&paths, &key)?;
            let plan = build_plan(&paks, &filter)?;
            if plan.files.is_empty() {
                bail!("no archive entries match the selected filter");
            }
            let output = output.unwrap_or_else(|| PathBuf::from("fd-unpak-out"));
            if !quiet {
                println!("Opened {} archive(s):", paks.len());
                for pak in &paks {
                    let s = summarize(pak);
                    println!(
                        "  {}  [{}; {} files{}]",
                        pak.path.file_name().unwrap_or_default().to_string_lossy(),
                        s.version,
                        s.file_count,
                        if s.encrypted_index {
                            ", encrypted index"
                        } else {
                            ""
                        }
                    );
                }
                println!(
                    "Plan: {} matched entries -> {} unique files{}; {} uncompressed",
                    plan.input_entries,
                    plan.files.len(),
                    if plan.overridden > 0 {
                        format!(" ({} overridden by later archives)", plan.overridden)
                    } else {
                        String::new()
                    },
                    human_bytes(plan.total_uncompressed)
                );
                println!("Output: {}", output.display());
                if dry_run {
                    println!("Dry run: no files written.");
                }
            }
            if dry_run {
                return Ok(());
            }
            let report = extract_plan(
                &paks,
                &plan,
                &ExtractOptions {
                    output,
                    force,
                    quiet,
                },
            )?;
            if !quiet {
                println!(
                    "Extracted {} files ({} uncompressed) in {:.1}s.",
                    report.written_files,
                    human_bytes(report.written_bytes),
                    started.elapsed().as_secs_f64()
                );
            }
        }
        Command::Verify { input, only, quiet } => {
            let started = Instant::now();
            let filter = PathFilter::new(&only)?;
            let paks = open_paks(&discover_paks(&input)?, &key)?;
            let report = verify_paks(&paks, &filter, quiet)?;
            if !quiet {
                println!(
                    "Verified {} files ({} uncompressed) across {} archive(s) in {:.1}s: all decoded successfully.",
                    report.files,
                    human_bytes(report.total_uncompressed),
                    report.archives,
                    started.elapsed().as_secs_f64()
                );
            }
        }
    }
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("error: {error:#}");
        std::process::exit(1);
    }
}
