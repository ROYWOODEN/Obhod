fn main() {
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // The updater integration test links Tauri's native dialogs (TaskDialogIndirect).
        println!("cargo:rustc-link-arg-tests=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-tests=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_startup_bundle();
    }
    tauri_build::build()
}

fn embed_startup_bundle() {
    use std::{fs, path::PathBuf};

    let root = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap())
        .join("resources/zapret/flowseal-1.10.4");
    println!("cargo:rerun-if-changed={}", root.display());

    let mut entries = Vec::new();
    for (folder, extensions) in [
        ("", &["bat"][..]),
        ("bin", &["exe", "dll", "sys", "bin"][..]),
        ("lists", &["txt"][..]),
    ] {
        for entry in fs::read_dir(root.join(folder)).expect("read bundled zapret files") {
            let entry = entry.expect("read bundled zapret entry");
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            let matches = name
                .rsplit_once('.')
                .is_some_and(|(_, ext)| extensions.contains(&ext));
            if matches
                && entry
                    .file_type()
                    .expect("read bundled entry type")
                    .is_file()
            {
                let key = if folder.is_empty() {
                    name
                } else {
                    format!("{folder}/{name}")
                };
                entries.push(format!(
                    "    ({key:?}, include_bytes!({:?})),\n",
                    entry.path()
                ));
            }
        }
    }
    entries.sort_unstable();
    let source = format!("&[\n{}]\n", entries.concat());
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("zapret_startup_bundle.rs"), source).expect("embed zapret startup bundle");
}
