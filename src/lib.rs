//! Core helpers for opening and extracting Fallen Doll / Paralogue PAK files.
//!
//! The game's 0.9.1 main paks use Unreal Engine's standard PAK v12 layout with
//! an AES-256-ECB encrypted index and AES encrypted payloads. The game-specific
//! key is supplied through [`parse_key`] (with a built-in default).

use aes::cipher::KeyInit;
use aes::Aes256;
use anyhow::{anyhow, bail, Context, Result};
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD};
use base64::Engine as _;
use glob::{MatchOptions, Pattern};
use indicatif::{ProgressBar, ProgressStyle};
use rayon::prelude::*;
use repak::{PakBuilder, PakReader};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, IsTerminal, Write};
use std::path::{Path, PathBuf};

/// The 32-byte PAK key used by Fallen Doll / Paralogue 0.9.1 (Rehost build).
pub const DEFAULT_KEY_HEX: &str =
    "12c37e2a2f212e95f731c1adbf26aac5d1485491500b6f31885759b09ec3193c";

/// Environment variable checked when `--key` is not passed.
pub const KEY_ENV: &str = "FD_UNPAK_KEY";

/// Parse an AES-256 key given as 64 hexadecimal characters or standard base64.
pub fn parse_key(raw: &str) -> Result<Aes256> {
    let raw = raw.trim();
    if raw.is_empty() {
        bail!("AES key is empty");
    }

    let plain_hex = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X"));
    let bytes = if let Some(hex_key) = plain_hex {
        hex::decode(hex_key).ok()
    } else {
        hex::decode(raw).ok()
    }
    .or_else(|| STANDARD.decode(raw).ok())
    .or_else(|| STANDARD_NO_PAD.decode(raw.trim_end_matches('=')).ok())
    .ok_or_else(|| anyhow!("AES key is neither hexadecimal nor base64"))?;

    if bytes.len() != 32 {
        bail!(
            "AES key must decode to exactly 32 bytes (got {}); pass 64 hex characters or a 44-character base64 key",
            bytes.len()
        );
    }
    Aes256::new_from_slice(&bytes).map_err(|_| anyhow!("invalid AES-256 key"))
}

/// Return the built-in v0.91 key, or an explicitly supplied key.
pub fn resolve_key(explicit: Option<&str>) -> Result<Aes256> {
    if let Some(key) = explicit {
        return parse_key(key);
    }
    if let Ok(key) = std::env::var(KEY_ENV) {
        if !key.trim().is_empty() {
            return parse_key(&key);
        }
    }
    parse_key(DEFAULT_KEY_HEX)
}

fn has_paks(dir: &Path) -> io::Result<bool> {
    Ok(fs::read_dir(dir)?.filter_map(Result::ok).any(|entry| {
        entry.path().is_file()
            && entry
                .path()
                .extension()
                .map(|ext| ext.eq_ignore_ascii_case("pak"))
                .unwrap_or(false)
    }))
}

fn is_base_pak_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("pak") else {
        return false;
    };
    let digits = rest.strip_suffix(".pak").unwrap_or(rest);
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

fn natural_cmp(a: &str, b: &str) -> Ordering {
    let a = a.to_ascii_lowercase();
    let b = b.to_ascii_lowercase();
    let (mut ai, mut bi) = (0usize, 0usize);
    while ai < a.len() && bi < b.len() {
        let ac = a[ai..].chars().next().unwrap();
        let bc = b[bi..].chars().next().unwrap();
        if ac.is_ascii_digit() && bc.is_ascii_digit() {
            let astart = ai;
            let bstart = bi;
            while ai < a.len() && a.as_bytes()[ai].is_ascii_digit() {
                ai += 1;
            }
            while bi < b.len() && b.as_bytes()[bi].is_ascii_digit() {
                bi += 1;
            }
            let an = a[astart..ai].trim_start_matches('0');
            let bn = b[bstart..bi].trim_start_matches('0');
            let ord = an
                .len()
                .cmp(&bn.len())
                .then_with(|| an.cmp(bn))
                .then_with(|| (ai - astart).cmp(&(bi - bstart)));
            if ord != Ordering::Equal {
                return ord;
            }
        } else {
            let ord = ac.cmp(&bc);
            if ord != Ordering::Equal {
                return ord;
            }
            ai += ac.len_utf8();
            bi += bc.len_utf8();
        }
    }
    (a.len() - ai).cmp(&(b.len() - bi))
}

/// Sort discovered archives in overlay order: PakNN base paks first, then
/// update paks (`zz_*`) naturally, so later updates win when merged.
fn overlay_cmp(a: &Path, b: &Path) -> Ordering {
    let an = a.file_name().unwrap_or_default().to_string_lossy();
    let bn = b.file_name().unwrap_or_default().to_string_lossy();
    let (a_base, b_base) = (is_base_pak_name(&an), is_base_pak_name(&bn));
    match (a_base, b_base) {
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
        _ => natural_cmp(&an, &bn).then_with(|| an.cmp(&bn)),
    }
}

/// Expand directories to their direct `.pak` children, keeping argument order
/// for explicitly provided files. Passing the game root also works: it looks
/// for `Paralogue/Content/Paks` when the directory has no direct paks.
pub fn discover_paks(inputs: &[PathBuf]) -> Result<Vec<PathBuf>> {
    if inputs.is_empty() {
        bail!("no input paths provided");
    }
    let mut found = Vec::new();

    for input in inputs {
        let meta = fs::metadata(input)
            .with_context(|| format!("cannot access input {}", input.display()))?;
        if meta.is_dir() {
            let mut dir = input.clone();
            if !has_paks(&dir)? {
                let nested = dir.join("Paralogue").join("Content").join("Paks");
                if nested.is_dir() && has_paks(&nested)? {
                    dir = nested;
                }
            }
            let mut local: Vec<PathBuf> = fs::read_dir(&dir)
                .with_context(|| format!("cannot read directory {}", dir.display()))?
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| {
                    path.is_file()
                        && path
                            .extension()
                            .map(|ext| ext.eq_ignore_ascii_case("pak"))
                            .unwrap_or(false)
                })
                .collect();
            local.sort_by(|a, b| overlay_cmp(a, b));
            if local.is_empty() {
                bail!("no .pak files found in {}", dir.display());
            }
            found.extend(local);
        } else if meta.is_file() {
            found.push(input.to_path_buf());
        } else {
            bail!("{} is neither a file nor a directory", input.display());
        }
    }

    // De-duplicate while preserving the first occurrence.
    let mut seen = HashSet::new();
    let mut unique = Vec::with_capacity(found.len());
    for path in found {
        let identity = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if seen.insert(identity) {
            unique.push(path);
        }
    }
    if unique.is_empty() {
        bail!("no .pak files found");
    }
    Ok(unique)
}

/// Convert a pak mount point + entry path into a safe path relative to the
/// game root. Leading `..` components from the mount point are discarded.
pub fn game_relative_path(mount_point: &str, entry_path: &str) -> Result<String> {
    let normalized_entry = entry_path.replace('\\', "/");
    if normalized_entry.starts_with('/') || normalized_entry.as_bytes().get(1) == Some(&b':') {
        bail!("unsafe absolute archive path: {entry_path}");
    }
    let joined = format!(
        "{}/{}",
        mount_point.trim(),
        normalized_entry.trim_start_matches('/')
    )
    .replace('\\', "/");
    if joined.starts_with('/') || joined.as_bytes().get(1) == Some(&b':') {
        bail!("unsafe absolute archive path: {entry_path}");
    }

    let mut stack: Vec<&str> = Vec::new();
    for part in joined.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if stack.last().is_some_and(|last| *last != "..") {
                    stack.pop();
                } else {
                    stack.push("..");
                }
            }
            _ => stack.push(part),
        }
    }
    while stack.first() == Some(&"..") {
        stack.remove(0);
    }

    if stack.is_empty() || stack.iter().any(|part| *part == "..") {
        bail!("unsafe archive path: {entry_path}");
    }
    for part in &stack {
        if part.contains(':') || part.contains('\0') {
            bail!("unsafe archive path component in {entry_path}");
        }
        let stem = part.split('.').next().unwrap_or(part).to_ascii_uppercase();
        let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || (stem.len() == 4
                && (stem.starts_with("COM") || stem.starts_with("LPT"))
                && stem.as_bytes()[3].is_ascii_digit());
        if reserved {
            bail!("reserved Windows device name in archive path: {entry_path}");
        }
    }
    Ok(stack.join("/"))
}

/// Glob filter applied to forward-slash paths relative to the game root.
#[derive(Debug, Clone, Default)]
pub struct PathFilter {
    patterns: Vec<(Pattern, bool)>,
}

impl PathFilter {
    pub fn new(globs: &[String]) -> Result<Self> {
        let mut patterns = Vec::with_capacity(globs.len());
        for glob in globs {
            let normalized = glob.trim().replace('\\', "/");
            patterns.push((
                Pattern::new(&normalized)
                    .with_context(|| format!("invalid --only glob: {glob}"))?,
                !normalized.contains('/'),
            ));
        }
        Ok(Self { patterns })
    }

    pub fn matches(&self, relative_path: &str) -> bool {
        if self.patterns.is_empty() {
            return true;
        }
        let options = MatchOptions {
            case_sensitive: false,
            require_literal_separator: true,
            require_literal_leading_dot: false,
        };
        self.patterns.iter().any(|(pattern, basename_only)| {
            let haystack = if *basename_only {
                relative_path.rsplit('/').next().unwrap_or(relative_path)
            } else {
                relative_path
            };
            pattern.matches_with(haystack, options)
        })
    }
}

/// An opened archive kept alive while a multi-pak plan is processed.
pub struct OpenedPak {
    pub path: PathBuf,
    pub reader: PakReader,
}

/// Open one archive using an explicit FD key.
pub fn open_pak(path: &Path, key: &Aes256) -> Result<PakReader> {
    let file = File::open(path).with_context(|| format!("cannot open {}", path.display()))?;
    PakBuilder::new()
        .key(key.clone())
        .reader(&mut BufReader::new(file))
        .map_err(|error| match error {
            repak::Error::UnsupportedOrEncrypted(_) => anyhow!(
                "cannot read {}: wrong AES key or unsupported PAK layout",
                path.display()
            ),
            other => anyhow!("cannot read {}: {other}", path.display()),
        })
}

pub fn open_paks(paths: &[PathBuf], key: &Aes256) -> Result<Vec<OpenedPak>> {
    paths
        .iter()
        .map(|path| {
            Ok(OpenedPak {
                path: path.clone(),
                reader: open_pak(path, key)?,
            })
        })
        .collect()
}

#[derive(Debug, Clone)]
pub struct PakSummary {
    pub path: PathBuf,
    pub mount_point: String,
    pub version: String,
    pub version_major: String,
    pub encrypted_index: bool,
    pub file_count: usize,
    pub encrypted_files: usize,
    pub total_uncompressed: u64,
    pub compression: String,
}

pub fn summarize(pak: &OpenedPak) -> PakSummary {
    let files = pak.reader.files();
    let mut encrypted_files = 0usize;
    let mut total_uncompressed = 0u64;
    for entry in &files {
        if let Some(info) = pak.reader.file_info(entry) {
            encrypted_files += usize::from(info.encrypted);
            total_uncompressed = total_uncompressed.saturating_add(info.uncompressed_size);
        }
    }
    let compression = pak
        .reader
        .used_compression()
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    PakSummary {
        path: pak.path.clone(),
        mount_point: pak.reader.mount_point().to_string(),
        version: pak.reader.version().to_string(),
        version_major: pak.reader.version().version_major().to_string(),
        encrypted_index: pak.reader.encrypted_index(),
        file_count: files.len(),
        encrypted_files,
        total_uncompressed,
        compression,
    }
}

#[derive(Debug, Clone)]
pub struct PlannedFile {
    pub relative_path: String,
    pub source_index: usize,
    pub entry_path: String,
    pub uncompressed_size: u64,
    pub encrypted: bool,
}

#[derive(Debug, Default)]
pub struct Plan {
    /// Final output files in deterministic lexical order.
    pub files: Vec<PlannedFile>,
    /// Number of archive entries that passed the filter before overrides.
    pub input_entries: usize,
    /// Number of entries replaced by a later archive in overlay order.
    pub overridden: usize,
    pub total_uncompressed: u64,
}

/// Build the merged, filter-applied file map. Later archives replace earlier
/// entries for the same relative output path.
pub fn build_plan(paks: &[OpenedPak], filter: &PathFilter) -> Result<Plan> {
    let mut merged: BTreeMap<String, PlannedFile> = BTreeMap::new();
    let mut input_entries = 0usize;
    let mut overridden = 0usize;

    for (source_index, pak) in paks.iter().enumerate() {
        for entry_path in pak.reader.files() {
            let relative_path = game_relative_path(pak.reader.mount_point(), &entry_path)
                .with_context(|| format!("bad entry in {}", pak.path.display()))?;
            if !filter.matches(&relative_path) {
                continue;
            }
            let info = pak
                .reader
                .file_info(&entry_path)
                .ok_or_else(|| anyhow!("missing index metadata for {entry_path}"))?;
            input_entries += 1;
            let was_present = merged
                .insert(
                    relative_path.clone(),
                    PlannedFile {
                        relative_path,
                        source_index,
                        entry_path,
                        uncompressed_size: info.uncompressed_size,
                        encrypted: info.encrypted,
                    },
                )
                .is_some();
            if was_present {
                overridden += 1;
            }
        }
    }

    let total_uncompressed = merged
        .values()
        .fold(0u64, |sum, file| sum.saturating_add(file.uncompressed_size));
    Ok(Plan {
        files: merged.into_values().collect(),
        input_entries,
        overridden,
        total_uncompressed,
    })
}

pub struct ExtractOptions {
    pub output: PathBuf,
    pub force: bool,
    pub quiet: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct ExtractReport {
    pub written_files: usize,
    pub written_bytes: u64,
}

fn progress_bar(len: u64, quiet: bool) -> ProgressBar {
    if quiet || !io::stderr().is_terminal() {
        return ProgressBar::hidden();
    }
    let bar = ProgressBar::new(len);
    if let Ok(style) = ProgressStyle::with_template(
        "{spinner:.green} [{elapsed_precise}] [{wide_bar:.cyan/blue}] {pos}/{len} files ({eta})",
    ) {
        bar.set_style(style.progress_chars("=>-"));
    }
    bar
}

/// Extract a pre-computed plan. Refuses a non-empty output directory unless
/// `options.force` is set, so an accidental broad path cannot be overwritten.
pub fn extract_plan(
    paks: &[OpenedPak],
    plan: &Plan,
    options: &ExtractOptions,
) -> Result<ExtractReport> {
    if plan.files.is_empty() {
        bail!("no archive entries match the selected filter");
    }
    match fs::metadata(&options.output) {
        Ok(meta) if !meta.is_dir() => {
            bail!(
                "output path is not a directory: {}",
                options.output.display()
            )
        }
        Ok(_) if !options.force && fs::read_dir(&options.output)?.next().is_some() => {
            bail!(
                "output directory is not empty: {} (pass --force to overwrite existing files)",
                options.output.display()
            )
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            fs::create_dir_all(&options.output).with_context(|| {
                format!(
                    "cannot create output directory {}",
                    options.output.display()
                )
            })?;
        }
        Err(error) => {
            return Err(error)
                .with_context(|| format!("cannot inspect output {}", options.output.display()));
        }
    }

    let bar = progress_bar(plan.files.len() as u64, options.quiet);
    let result = plan.files.par_iter().try_for_each_init(
        HashMap::<usize, BufReader<File>>::new,
        |handles, file| {
            let out_path = options.output.join(&file.relative_path);
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)
                    .with_context(|| format!("cannot create {}", parent.display()))?;
            }
            if !handles.contains_key(&file.source_index) {
                let source = &paks[file.source_index].path;
                let input = File::open(source)
                    .with_context(|| format!("cannot reopen {}", source.display()))?;
                handles.insert(file.source_index, BufReader::new(input));
            }
            let input = handles.get_mut(&file.source_index).expect("just inserted");
            let output = File::create(&out_path)
                .with_context(|| format!("cannot create {}", out_path.display()))?;
            let mut writer = BufWriter::with_capacity(1 << 20, output);
            paks[file.source_index]
                .reader
                .read_file(&file.entry_path, input, &mut writer)
                .with_context(|| format!("failed to extract {}", file.relative_path))?;
            writer
                .flush()
                .with_context(|| format!("failed to flush {}", out_path.display()))?;
            bar.inc(1);
            Ok(())
        },
    );
    match result {
        Ok(()) => bar.finish_and_clear(),
        Err(error) => {
            bar.abandon_with_message("extraction failed");
            return Err(error);
        }
    }
    Ok(ExtractReport {
        written_files: plan.files.len(),
        written_bytes: plan.total_uncompressed,
    })
}

#[derive(Debug, Clone, Copy)]
pub struct VerifyReport {
    pub archives: usize,
    pub files: usize,
    pub total_uncompressed: u64,
}

/// Decode every selected entry from every archive. This exercises both index
/// decryption and payload decryption/decompression for each entry.
pub fn verify_paks(paks: &[OpenedPak], filter: &PathFilter, quiet: bool) -> Result<VerifyReport> {
    struct CheckItem {
        source_index: usize,
        entry_path: String,
        relative_path: String,
        bytes: u64,
    }

    let mut items = Vec::new();
    let mut total_uncompressed = 0u64;
    for (source_index, pak) in paks.iter().enumerate() {
        for entry_path in pak.reader.files() {
            let relative_path = game_relative_path(pak.reader.mount_point(), &entry_path)
                .with_context(|| format!("bad entry in {}", pak.path.display()))?;
            if !filter.matches(&relative_path) {
                continue;
            }
            let info = pak
                .reader
                .file_info(&entry_path)
                .ok_or_else(|| anyhow!("missing index metadata for {entry_path}"))?;
            total_uncompressed = total_uncompressed.saturating_add(info.uncompressed_size);
            items.push(CheckItem {
                source_index,
                entry_path,
                relative_path,
                bytes: info.uncompressed_size,
            });
        }
    }
    if items.is_empty() {
        bail!("no archive entries match the selected filter");
    }

    let bar = progress_bar(items.len() as u64, quiet);
    let result = items.par_iter().try_for_each_init(
        HashMap::<usize, BufReader<File>>::new,
        |handles, item| {
            if !handles.contains_key(&item.source_index) {
                let source = &paks[item.source_index].path;
                let input = File::open(source)
                    .with_context(|| format!("cannot reopen {}", source.display()))?;
                handles.insert(item.source_index, BufReader::new(input));
            }
            let input = handles.get_mut(&item.source_index).expect("just inserted");
            let mut sink = io::sink();
            paks[item.source_index]
                .reader
                .read_file(&item.entry_path, input, &mut sink)
                .with_context(|| {
                    format!(
                        "failed to decode {} from {} ({} bytes expected)",
                        item.relative_path,
                        paks[item.source_index].path.display(),
                        item.bytes
                    )
                })?;
            bar.inc(1);
            Ok(())
        },
    );
    match result {
        Ok(()) => bar.finish_and_clear(),
        Err(error) => {
            bar.abandon_with_message("verification failed");
            return Err(error);
        }
    }

    Ok(VerifyReport {
        archives: paks.len(),
        files: items.len(),
        total_uncompressed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_and_base64_key_forms_match() {
        let from_hex = parse_key(DEFAULT_KEY_HEX).unwrap();
        let b64 = STANDARD.encode(hex::decode(DEFAULT_KEY_HEX).unwrap());
        let from_b64 = parse_key(&b64).unwrap();
        assert_eq!(format!("{from_hex:?}"), format!("{from_b64:?}"));
        assert!(parse_key("abcd").is_err());
        assert!(parse_key("").is_err());
    }

    #[test]
    fn natural_order_is_numeric_and_puts_updates_last() {
        let mut names = vec![
            "zz_Updates91c_Materials_P.pak",
            "Pak10.pak",
            "zz_Updates91b_Assets_P.pak",
            "Pak2.pak",
            "zz_Cards91b_Assets_P.pak",
            "Pak01.pak",
            "zz_Cards91_Assets_P.pak",
            "zz_Updates91_Assets_P.pak",
        ]
        .into_iter()
        .map(PathBuf::from)
        .collect::<Vec<_>>();
        names.sort_by(|a, b| overlay_cmp(a, b));
        assert_eq!(
            names,
            [
                "Pak01.pak",
                "Pak2.pak",
                "Pak10.pak",
                "zz_Cards91_Assets_P.pak",
                "zz_Cards91b_Assets_P.pak",
                "zz_Updates91_Assets_P.pak",
                "zz_Updates91b_Assets_P.pak",
                "zz_Updates91c_Materials_P.pak",
            ]
            .into_iter()
            .map(PathBuf::from)
            .collect::<Vec<_>>()
        );
    }

    #[test]
    fn mount_points_are_mapped_to_game_relative_paths() {
        assert_eq!(
            game_relative_path("../../../Paralogue/", "Config/DefaultGame.ini").unwrap(),
            "Paralogue/Config/DefaultGame.ini"
        );
        assert_eq!(
            game_relative_path("../../../Engine/", "Content/Slate/x.png").unwrap(),
            "Engine/Content/Slate/x.png"
        );
        assert_eq!(
            game_relative_path("../../../", "Paralogue/Content/a.uasset").unwrap(),
            "Paralogue/Content/a.uasset"
        );
        assert!(game_relative_path("../../../", "/etc/passwd").is_err());
        assert!(game_relative_path("../../../", "C:/Windows/win.ini").is_err());
        assert!(game_relative_path("../../../", "CON.txt").is_err());
    }

    #[test]
    fn glob_filter_is_case_insensitive_and_separator_aware() {
        let filter =
            PathFilter::new(&["Paralogue/Content/Characters/ADA/*.uasset".into()]).unwrap();
        assert!(filter.matches("Paralogue/Content/Characters/ADA/MESH_ADABody.uasset"));
        assert!(!filter.matches("Paralogue/Content/Characters/ADA/MESH_ADA_Body.uasset.bak"));
        assert!(!filter.matches("Paralogue/Content/Characters/ADA/sub/MESH.uasset"));
        let by_name = PathFilter::new(&["*.uasset".into()]).unwrap();
        assert!(by_name.matches("Paralogue/Content/Characters/ADA/sub/MESH.uasset"));
        assert!(!by_name.matches("Paralogue/Content/Characters/ADA/sub/MESH.uexp"));
        assert!(PathFilter::default().matches("anything"));
        assert!(PathFilter::new(&["[broken".into()]).is_err());
    }
}
