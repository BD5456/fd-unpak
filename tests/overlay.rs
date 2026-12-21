use fd_unpak::{
    build_plan, discover_paks, extract_plan, open_paks, parse_key, ExtractOptions, PathFilter,
    DEFAULT_KEY_HEX,
};
use repak::{PakBuilder, Version};
use std::fs;
use std::io::Cursor;
use std::path::PathBuf;

fn write_test_pak(path: &std::path::Path, files: &[(&str, &[u8])]) {
    let mut writer = PakBuilder::new().writer(
        Cursor::new(Vec::new()),
        Version::V12,
        "../../../".to_string(),
        Some(0x1234),
    );
    for (name, data) in files {
        writer.write_file(name, false, data).unwrap();
    }
    let bytes = writer.write_index().unwrap().into_inner();
    fs::write(path, bytes).unwrap();
}

#[test]
fn v12_directory_discovery_overlay_and_extract() {
    // Keep test scratch files under the repository's target directory. Some
    // locked-down Windows profiles deny create-file access in %TEMP%.
    let scratch = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("fd-unpak-test-tmp");
    fs::create_dir_all(&scratch).unwrap();
    let dir = tempfile::Builder::new()
        .prefix("overlay-")
        .tempdir_in(&scratch)
        .unwrap();
    let paks_dir = dir.path().join("Paks");
    fs::create_dir(&paks_dir).unwrap();

    write_test_pak(
        &paks_dir.join("Pak01.pak"),
        &[
            ("Paralogue/Content/shared.txt", b"base"),
            ("Paralogue/Content/base-only.txt", b"base-only"),
        ],
    );
    write_test_pak(
        &paks_dir.join("zz_Updates91_Assets_P.pak"),
        &[
            ("Paralogue/Content/shared.txt", b"update"),
            ("Paralogue/Content/new.txt", b"new"),
        ],
    );

    let paths = discover_paks(&[paks_dir]).unwrap();
    let names: Vec<_> = paths
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["Pak01.pak", "zz_Updates91_Assets_P.pak"]);

    let key = parse_key(DEFAULT_KEY_HEX).unwrap();
    let paks = open_paks(&paths, &key).unwrap();
    let plan = build_plan(&paks, &PathFilter::default()).unwrap();
    assert_eq!(plan.files.len(), 3);
    assert_eq!(plan.input_entries, 4);
    assert_eq!(plan.overridden, 1);

    let out = dir.path().join("out");
    let report = extract_plan(
        &paks,
        &plan,
        &ExtractOptions {
            output: out.clone(),
            force: false,
            quiet: true,
        },
    )
    .unwrap();
    assert_eq!(report.written_files, 3);
    assert_eq!(
        fs::read(out.join("Paralogue/Content/shared.txt")).unwrap(),
        b"update"
    );
    assert_eq!(
        fs::read(out.join("Paralogue/Content/base-only.txt")).unwrap(),
        b"base-only"
    );
    assert_eq!(
        fs::read(out.join("Paralogue/Content/new.txt")).unwrap(),
        b"new"
    );

    // A second extraction into the now non-empty directory requires --force.
    assert!(extract_plan(
        &paks,
        &plan,
        &ExtractOptions {
            output: out.clone(),
            force: false,
            quiet: true,
        },
    )
    .is_err());

    let filter = PathFilter::new(&["shared.txt".into()]).unwrap();
    let filtered = build_plan(&paks, &filter).unwrap();
    assert_eq!(filtered.files.len(), 1);
    assert_eq!(
        filtered.files[0].relative_path,
        "Paralogue/Content/shared.txt"
    );
}
