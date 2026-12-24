use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

use cargo_metadata::MetadataCommand;

fn main() {
    println!("cargo:rerun-if-changed=src/luau_bridge.rs");
    println!("cargo:rerun-if-changed=src/luau_bridge.h");
    println!("cargo:rerun-if-changed=src/luau_bridge.cc");

    let metadata = MetadataCommand::new()
        .exec()
        .expect("failed to read Cargo dependency metadata");
    let luau_manifest = metadata
        .packages
        .iter()
        .find(|package| package.name == "luau0-src")
        .expect("luau0-src must be a build dependency")
        .manifest_path
        .clone();
    let luau_root = luau_manifest
        .parent()
        .expect("luau0-src manifest must have a parent")
        .join("luau");

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR is set by Cargo"));
    let artifacts = luau0_src::Build::new()
        .out_dir(out_dir.join("luau-native"))
        .build();
    artifacts.print_cargo_metadata();

    cxx_build::bridge("src/luau_bridge.rs")
        .file("src/luau_bridge.cc")
        .include(luau_root.join("Ast/include"))
        .include(luau_root.join("Common/include"))
        .std("c++17")
        .compile("luau_parser_bridge");

    embed_windows_resources();
}

fn embed_windows_resources() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
    {
        return;
    }

    let manifest_dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let icon_path = manifest_dir.join("assets").join("icon.ico");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if !icon_path.is_file() {
        return;
    }

    let Some(rc_exe) = find_rc_exe() else {
        println!("cargo:warning=rc.exe not found; building without the embedded app icon");
        return;
    };

    let version = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".to_owned());
    let mut parts: Vec<u16> = version
        .split('.')
        .map(|part| part.parse::<u16>().unwrap_or(0))
        .collect();
    parts.resize(4, 0);
    let icon_rc = icon_path.display().to_string().replace('\\', "\\\\");
    let rc_source = format!(
        r#"1 ICON "{icon_rc}"
1 VERSIONINFO
FILEVERSION {},{},{},{}
PRODUCTVERSION {},{},{},{}
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "FileDescription", "Luau Visual Analyzer"
            VALUE "FileVersion", "{version}"
            VALUE "InternalName", "luau-visual-analyzer"
            VALUE "OriginalFilename", "luau-visual-analyzer.exe"
            VALUE "ProductName", "Luau Visual Analyzer"
            VALUE "ProductVersion", "{version}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END
"#,
        parts[0], parts[1], parts[2], parts[3], parts[0], parts[1], parts[2], parts[3]
    );

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR is set by Cargo"));
    let rc_path = out_dir.join("app.rc");
    let res_path = out_dir.join("app.res");
    if fs::write(&rc_path, rc_source).is_err() {
        return;
    }
    match Command::new(&rc_exe)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_path)
        .arg(&rc_path)
        .output()
    {
        Ok(output) if output.status.success() => {
            println!("cargo:rustc-link-arg-bins={}", res_path.display());
        }
        Ok(output) => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            println!("cargo:warning=rc.exe failed; building without the embedded app icon: {stderr}");
        }
        Err(err) => {
            println!("cargo:warning=could not run rc.exe; building without the embedded app icon: {err}");
        }
    }
}

fn find_rc_exe() -> Option<PathBuf> {
    if let Some(path) = env::var_os("RC_EXE") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    if let Some(paths) = env::var_os("PATH") {
        for dir in env::split_paths(&paths) {
            let candidate = dir.join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    let kits_root = PathBuf::from(env::var_os("ProgramFiles(x86)")?)
        .join("Windows Kits")
        .join("10")
        .join("bin");
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86") => "x86",
        _ => "x64",
    };
    let mut versions: Vec<PathBuf> = fs::read_dir(kits_root)
        .ok()?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| path.is_dir())
        .collect();
    versions.sort();
    for version in versions.iter().rev() {
        for candidate_arch in [arch, "x64"] {
            let candidate = version.join(candidate_arch).join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}
