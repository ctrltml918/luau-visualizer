use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::thread;

use serde_json::Value;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RELEASES_PAGE: &str = "https://github.com/ctrltml918/luau-visualizer/releases/latest";
const API_LATEST: &str = "https://api.github.com/repos/ctrltml918/luau-visualizer/releases/latest";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: String,
    pub tag: String,
    pub html_url: String,
    pub notes: String,
    pub asset_name: Option<String>,
    pub download_url: Option<String>,
    /// URL of a published checksum file (for example \`.sha256\`), if present.
    pub checksum_url: Option<String>,
    /// GitHub asset digest (\`sha256:<hex>\`) when the API provides one.
    pub expected_sha256: Option<String>,
}
pub fn parse_version(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next().unwrap_or(trimmed).trim();
    if core.is_empty() {
        return None;
    }
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts
        .next()
        .map(|p| p.parse::<u64>().unwrap_or(0))
        .unwrap_or(0);
    let patch = parts
        .next()
        .map(|p| p.parse::<u64>().unwrap_or(0))
        .unwrap_or(0);
    Some((major, minor, patch))
}

/// Returns true when `latest` is strictly newer than `current`.
pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

/// Parses a GitHub \`releases/latest\` JSON payload into update metadata.
pub fn parse_release_json(json: &str) -> Result<UpdateInfo, String> {
    let value: Value =
        serde_json::from_str(json).map_err(|e| format!("Invalid release JSON: {e}"))?;
    let tag = value
        .get("tag_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Release JSON has no tag_name".to_owned())?
        .to_owned();
    let version = tag.trim_start_matches(['v', 'V']).to_owned();
    if parse_version(&version).is_none() {
        return Err(format!("Unrecognized release version tag '{tag}'"));
    }
    let html_url = value
        .get("html_url")
        .and_then(Value::as_str)
        .unwrap_or(RELEASES_PAGE)
        .to_owned();
    let notes = value
        .get("body")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();

    let mut assets: Vec<(String, String, Option<String>)> = Vec::new();
    if let Some(list) = value.get("assets").and_then(Value::as_array) {
        for asset in list {
            let Some(name) = asset.get("name").and_then(Value::as_str) else {
                continue;
            };
            let Some(url) = asset.get("browser_download_url").and_then(Value::as_str) else {
                continue;
            };
            let digest = asset
                .get("digest")
                .and_then(Value::as_str)
                .and_then(|d| d.strip_prefix("sha256:"))
                .filter(|h| is_sha256_hex(h))
                .map(|h| h.to_ascii_lowercase());
            assets.push((name.to_owned(), url.to_owned(), digest));
        }
    }

    let mut best: Option<(u8, usize)> = None;
    for (idx, (name, _, _)) in assets.iter().enumerate() {
        let lower = name.to_lowercase();
        if !lower.ends_with(".exe") {
            continue;
        }
        let score = if lower.contains("setup") && lower.contains("x64") {
            3
        } else if lower.contains("setup") {
            2
        } else if lower.contains("installer") {
            1
        } else if lower.contains("x64") {
            1
        } else {
            0
        };
        if best.as_ref().is_none_or(|(b, _)| score > *b) {
            best = Some((score, idx));
        }
    }

    let (asset_name, download_url, expected_sha256, checksum_url) = match best {
        Some((_, idx)) => {
            let (name, url, digest) = &assets[idx];
            let exe_lower = name.to_lowercase();
            let exact_checksum_names = [
                format!("{exe_lower}.sha256"),
                format!("{exe_lower}.sha256.txt"),
                format!("{exe_lower}.sha256sum"),
            ];
            let checksum_url = assets
                .iter()
                .find(|(n, _, _)| exact_checksum_names.contains(&n.to_lowercase()))
                .or_else(|| {
                    assets.iter().find(|(n, _, _)| {
                        matches!(
                            n.to_lowercase().as_str(),
                            "checksums.txt"
                                | "checksums.sha256"
                                | "sha256sums.txt"
                                | "sha256sum.txt"
                        )
                    })
                })
                .map(|(_, u, _)| u.clone());
            (
                Some(name.clone()),
                Some(url.clone()),
                digest.clone(),
                checksum_url,
            )
        }
        None => (None, None, None, None),
    };

    Ok(UpdateInfo {
        version,
        tag,
        html_url,
        notes,
        asset_name,
        download_url,
        checksum_url,
        expected_sha256,
    })
}
fn quiet_command(program: &str) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn http_get(url: &str) -> Result<String, String> {
    let mut last_err = String::new();
    for curl in ["curl.exe", "curl"] {
        let output = quiet_command(curl)
            .args([
                "-fsSL",
                "--max-time",
                "20",
                "-H",
                "User-Agent: LuauVisualAnalyzer",
                "-H",
                "Accept: application/vnd.github+json",
                url,
            ])
            .output();
        match output {
            Ok(out) if out.status.success() => {
                return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
            }
            Ok(out) => {
                last_err = format!(
                    "{} failed: {}",
                    curl,
                    String::from_utf8_lossy(&out.stderr).trim()
                );
            }
            Err(e) => {
                last_err = e.to_string();
            }
        }
    }
    // PowerShell fallback when curl is unavailable.
    let script = format!(
        "$ProgressPreference='SilentlyContinue'; (Invoke-WebRequest -UseBasicParsing -Uri '{}' -Headers @{{ 'User-Agent'='LuauVisualAnalyzer'; 'Accept'='application/vnd.github+json' }}).Content",
        url.replace('\'', "''")
    );
    let out = quiet_command("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .map_err(|e| format!("Update check failed: {last_err} / PowerShell: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(format!(
            "Update check failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// Checks GitHub for the latest published release.
pub fn check_latest_release() -> Result<UpdateInfo, String> {
    let body = http_get(API_LATEST)?;
    parse_release_json(&body)
}

pub fn update_dir() -> PathBuf {
    std::env::temp_dir().join("LuauVisualAnalyzer-update")
}

fn download_file(url: &str, dest: &Path) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Could not create update folder: {e}"))?;
    }
    let dest_text = dest.to_string_lossy().into_owned();
    let mut last_err = String::new();
    for curl in ["curl.exe", "curl"] {
        let out = quiet_command(curl)
            .args(["-fsSL", "--max-time", "300", "-o", &dest_text, url])
            .output();
        match out {
            Ok(o) if o.status.success() && dest.is_file() => return Ok(()),
            Ok(o) => {
                last_err = String::from_utf8_lossy(&o.stderr).trim().to_owned();
            }
            Err(e) => last_err = e.to_string(),
        }
    }
    let script = format!(
        "$ProgressPreference='SilentlyContinue'; Invoke-WebRequest -UseBasicParsing -Uri '{}' -OutFile '{}'",
        url.replace('\'', "''"),
        dest_text.replace('\'', "''")
    );
    let out = quiet_command("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .map_err(|e| format!("Update download failed: {last_err} / PowerShell: {e}"))?;
    if out.status.success() && dest.is_file() {
        Ok(())
    } else {
        Err(format!(
            "Update download failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

fn is_sha256_hex(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in message.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    h.iter().map(|word| format!("{word:08x}")).collect()
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let data = fs::read(path).map_err(|e| format!("Could not read downloaded installer: {e}"))?;
    Ok(sha256_hex(&data))
}

fn parse_checksum_for_file(text: &str, file_name: &str) -> Option<String> {
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let tokens: Vec<&str> = line.split_whitespace().collect();
        if tokens.len() >= 4
            && tokens[0].eq_ignore_ascii_case("sha256")
            && tokens[2] == "="
            && is_sha256_hex(tokens[3])
        {
            let listed = tokens[1].trim_matches(['(', ')']);
            let base = listed.rsplit(['/', '\\']).next().unwrap_or(listed);
            if base.eq_ignore_ascii_case(file_name) {
                return Some(tokens[3].to_ascii_lowercase());
            }
            continue;
        }
        let (hash, listed) = match tokens.as_slice() {
            [hash, file, ..] => (*hash, Some(file.trim_start_matches('*'))),
            [hash] => (*hash, None),
            _ => continue,
        };
        if !is_sha256_hex(hash) {
            continue;
        }
        if let Some(file) = listed {
            let base = file.rsplit(['/', '\\']).next().unwrap_or(file);
            if !base.eq_ignore_ascii_case(file_name) {
                continue;
            }
        }
        return Some(hash.to_ascii_lowercase());
    }
    None
}

fn verify_installer_file(
    path: &Path,
    file_name: &str,
    checksum_url: Option<&str>,
    expected_sha256: Option<&str>,
) -> Result<(), String> {
    let expected = if let Some(hash) = expected_sha256.filter(|h| is_sha256_hex(h)) {
        hash.to_ascii_lowercase()
    } else if let Some(url) = checksum_url {
        let text = http_get(url)?;
        parse_checksum_for_file(&text, file_name).ok_or_else(|| {
            format!("The release checksum file does not contain a SHA-256 entry for `{file_name}`.")
        })?
    } else {
        return Err(
            "This release does not publish a SHA-256 hash for the installer; refusing to run an unverified download."
                .to_owned(),
        );
    };

    let actual = sha256_file(path)?;
    if !actual.eq_ignore_ascii_case(&expected) {
        return Err(format!(
            "Downloaded installer failed SHA-256 verification (expected {expected}, got {actual})."
        ));
    }
    Ok(())
}
/// Downloads the release's Windows installer into a temp folder.
pub fn download_installer(info: &UpdateInfo) -> Result<PathBuf, String> {
    let url = info
        .download_url
        .as_deref()
        .ok_or_else(|| "This release has no Windows installer asset.".to_owned())?;
    let checksum_url = info.checksum_url.as_deref();
    let expected_sha256 = info.expected_sha256.as_deref();
    if checksum_url.is_none() && expected_sha256.is_none() {
        return Err(
            "This release does not publish a SHA-256 hash for the installer; refusing to download an unverified executable."
                .to_owned(),
        );
    }
    let file_name = info
        .asset_name
        .as_deref()
        .filter(|n| !n.is_empty())
        .unwrap_or("LuauVisualAnalyzer-Setup.exe");
    let safe_name: String = file_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let dest = update_dir().join(&safe_name);
    if dest.is_file() {
        let _ = fs::remove_file(&dest);
    }
    download_file(url, &dest)?;
    let size = fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
    if size < 1024 {
        let _ = fs::remove_file(&dest);
        return Err("Downloaded installer looks incomplete.".to_owned());
    }
    if let Err(err) = verify_installer_file(&dest, &safe_name, checksum_url, expected_sha256) {
        let _ = fs::remove_file(&dest);
        return Err(err);
    }
    Ok(dest)
}

/// Launches the downloaded Inno Setup installer silently.
pub fn launch_installer(installer: &Path) -> Result<(), String> {
    if !installer.is_file() {
        return Err("Installer file is missing.".to_owned());
    }
    Command::new(installer)
        .args([
            "/VERYSILENT",
            "/SUPPRESSMSGBOXES",
            "/NORESTART",
            "/CLOSEAPPLICATIONS",
        ])
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not launch installer: {e}"))
}

pub fn open_url(url: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        quiet_command("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Could not open browser: {e}"))
    }
    #[cfg(not(windows))]
    {
        Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Could not open browser: {e}"))
    }
}

/// UI-facing state of the update checker/downloader.
#[derive(Clone, Debug)]
pub enum UpdateStatus {
    Idle,
    Checking,
    UpToDate,
    Available(UpdateInfo),
    Downloading(UpdateInfo),
    Ready(UpdateInfo, PathBuf),
    Failed(String),
}

/// Messages sent from updater worker threads back to the UI.
pub enum UpdateMessage {
    Checked(Result<UpdateInfo, String>),
    Downloaded(Result<(UpdateInfo, PathBuf), String>),
}

/// Starts a background check against the GitHub releases API.
pub fn start_check() -> Receiver<UpdateMessage> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(UpdateMessage::Checked(check_latest_release()));
    });
    rx
}

/// Starts a background download of the Windows installer for the given release.
pub fn start_download(info: &UpdateInfo) -> Receiver<UpdateMessage> {
    let (tx, rx) = mpsc::channel();
    let info = info.clone();
    thread::spawn(move || {
        let result = download_installer(&info).map(|path| (info, path));
        let _ = tx.send(UpdateMessage::Downloaded(result));
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::{
        is_newer, parse_checksum_for_file, parse_release_json, parse_version, sha256_hex,
        verify_installer_file,
    };

    #[test]
    fn compares_versions_semantically() {
        assert_eq!(parse_version("v0.2.0"), Some((0, 2, 0)));
        assert_eq!(parse_version("1.2.3-beta.1"), Some((1, 2, 3)));
        assert!(is_newer("0.3.0", "0.2.0"));
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(is_newer("v1.0", "0.9.9"));
        assert!(!is_newer("v0.2.0", "0.2.0"));
        assert!(!is_newer("0.1.9", "0.2.0"));
        assert!(!is_newer("garbage", "0.2.0"));
    }

    #[test]
    fn parses_release_json_and_picks_windows_installer() {
        let json = r#"{
            "tag_name": "v0.3.0",
            "html_url": "https://github.com/ctrltml918/luau-visualizer/releases/tag/v0.3.0",
            "body": "New features",
            "assets": [
                {"name": "notes.txt", "browser_download_url": "https://example.com/notes.txt"},
                {"name": "LuauVisualAnalyzer-0.3.0-Setup.exe", "browser_download_url": "https://example.com/setup.exe"},
                {"name": "luau-visual-analyzer.exe", "browser_download_url": "https://example.com/app.exe"}
            ]
        }"#;
        let info = parse_release_json(json).unwrap();
        assert_eq!(info.version, "0.3.0");
        assert_eq!(info.tag, "v0.3.0");
        assert_eq!(info.notes, "New features");
        assert_eq!(
            info.asset_name.as_deref(),
            Some("LuauVisualAnalyzer-0.3.0-Setup.exe")
        );
        assert_eq!(
            info.download_url.as_deref(),
            Some("https://example.com/setup.exe")
        );
    }

    #[test]
    fn rejects_malformed_release_json() {
        assert!(parse_release_json("not json").is_err());
        assert!(parse_release_json("{}").is_err());
    }

    #[test]
    fn computes_sha256_known_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn picks_and_verifies_published_checksum() {
        let json = r#"{
            "tag_name": "v0.3.0",
            "assets": [
                {"name": "LuauVisualAnalyzer-0.3.0-Setup.exe", "browser_download_url": "https://example.com/setup.exe"},
                {"name": "LuauVisualAnalyzer-0.3.0-Setup.exe.sha256", "browser_download_url": "https://example.com/setup.exe.sha256"}
            ]
        }"#;
        let info = parse_release_json(json).unwrap();
        assert_eq!(
            info.checksum_url.as_deref(),
            Some("https://example.com/setup.exe.sha256")
        );
        assert_eq!(info.expected_sha256, None);

        let checksum = parse_checksum_for_file(
            "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD  LuauVisualAnalyzer-0.3.0-Setup.exe\n",
            "LuauVisualAnalyzer-0.3.0-Setup.exe",
        )
        .unwrap();
        assert_eq!(
            checksum,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );

        let dir = std::env::temp_dir().join(format!("lva-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("installer.exe");
        std::fs::write(&file, b"abc").unwrap();
        assert!(verify_installer_file(&file, "installer.exe", None, Some(&checksum)).is_ok());
        assert!(
            verify_installer_file(&file, "installer.exe", None, Some(&"0".repeat(64))).is_err()
        );
        assert!(verify_installer_file(&file, "installer.exe", None, None).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_github_asset_digest() {
        let json = r#"{
            "tag_name": "v0.3.0",
            "assets": [
                {
                    "name": "LuauVisualAnalyzer-0.3.0-Setup.exe",
                    "browser_download_url": "https://example.com/setup.exe",
                    "digest": "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
                }
            ]
        }"#;
        let info = parse_release_json(json).unwrap();
        assert_eq!(
            info.expected_sha256.as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
    }
}
