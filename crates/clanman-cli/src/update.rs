//! `clanman update`: install the latest GitHub release of the command-line
//! binaries (clanman, clanmand, clanman-sync, clanman-desktop) in place.

use anyhow::{Context, Result, anyhow, bail};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

const REPO: &str = "temidaradev/clanman";
const BINARIES: &[&str] = &["clanman", "clanmand", "clanman-sync", "clanman-desktop"];

/// Release target triple for this build, matching the release asset names.
fn target_triple() -> Option<&'static str> {
    match (std::env::consts::ARCH, std::env::consts::OS) {
        ("x86_64", "linux") => Some("x86_64-unknown-linux-gnu"),
        ("aarch64", "linux") => Some("aarch64-unknown-linux-gnu"),
        ("riscv64", "linux") => Some("riscv64gc-unknown-linux-gnu"),
        ("x86_64", "macos") => Some("x86_64-apple-darwin"),
        ("aarch64", "macos") => Some("aarch64-apple-darwin"),
        _ => None,
    }
}

/// `1.2.3` → ((1, 2, 3), true) for stable, ((1, 2, 3), false) for pre-release.
fn parse_version(v: &str) -> ((u64, u64, u64), bool) {
    let trimmed = v.trim_start_matches('v').split('+').next().unwrap_or("");
    let (core, is_stable) = match trimmed.split_once('-') {
        Some((c, _)) => (c, false),
        None => (trimmed, true),
    };
    let mut parts = core.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
    (
        (
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
        ),
        is_stable,
    )
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    parse_version(latest) > parse_version(current)
}

pub async fn run(check_only: bool) -> Result<()> {
    let current = env!("CARGO_PKG_VERSION");
    let http = reqwest::Client::builder()
        .user_agent(format!("clanman-cli/{current}"))
        .build()?;
    let release: serde_json::Value = http
        .get(format!(
            "https://api.github.com/repos/{REPO}/releases/latest"
        ))
        .send()
        .await?
        .error_for_status()
        .context("couldn't fetch the latest release")?
        .json()
        .await?;
    let tag = release["tag_name"].as_str().unwrap_or_default();
    let latest = tag.trim_start_matches('v');
    if !is_newer(latest, current) {
        println!("Clanman {current} is up to date (latest release: {latest}).");
        return Ok(());
    }
    println!("Update available: {current} → {latest}");
    if check_only {
        println!("Run `clanman update` to install it.");
        return Ok(());
    }

    let exe = std::env::current_exe()?.canonicalize()?;
    let dir = exe
        .parent()
        .ok_or_else(|| anyhow!("can't locate the install directory"))?
        .to_path_buf();
    if dir.starts_with("/nix/store") {
        bail!(
            "This Clanman was installed with Nix; update it through Nix (e.g. `nix profile upgrade`)."
        );
    }
    // Release binaries are linked for a standard FHS loader, which NixOS doesn't have
    // (without nix-ld): installing them would replace working binaries with ones that
    // can't start.
    if Path::new("/etc/NIXOS").exists() {
        bail!(
            "Release binaries don't run on NixOS. Update by building {latest} instead:\n  \
             nix profile install github:{REPO}/v{latest}\n\
             or, in a checkout: git pull && nix develop -c cargo build --release"
        );
    }
    let target = target_triple().ok_or_else(|| anyhow!("no release build for this platform"))?;
    let name = format!("clanman-{latest}-{target}.tar.gz");
    let asset_url = |n: &str| {
        release["assets"]
            .as_array()
            .and_then(|a| a.iter().find(|x| x["name"] == n))
            .and_then(|x| x["browser_download_url"].as_str())
            .map(str::to_string)
    };
    let url = asset_url(&name).ok_or_else(|| anyhow!("release {tag} has no {name}"))?;
    let sum_url = asset_url(&format!("{name}.sha256"))
        .ok_or_else(|| anyhow!("release {tag} is missing required checksum asset {name}.sha256"))?;

    println!("Downloading {name}…");
    let bytes = http
        .get(&url)
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?;
    let expected = http
        .get(&sum_url)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    let expected = expected
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_lowercase();
    let actual = format!("{:x}", Sha256::digest(&bytes));
    if expected.len() != 64 || expected != actual {
        bail!("checksum mismatch for {name} (expected {expected}, got {actual})");
    }

    let installed = install_from_tarball(&bytes, &dir)?;
    println!(
        "Installed {latest} in {}: {}",
        dir.display(),
        installed.join(", ")
    );
    println!(
        "Restart the daemon to use the new version (e.g. `systemctl --user restart clanmand`)."
    );
    Ok(())
}

/// Replace each Clanman binary that's already installed in `dir` (plus the CLI
/// itself) with the one from the release tarball. Each file is written next to
/// its target and renamed over it, so a running binary is never half-written.
fn install_from_tarball(tarball: &[u8], dir: &Path) -> Result<Vec<String>> {
    const MAX_BINARY_BYTES: u64 = 256 * 1024 * 1024;
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(tarball));
    let mut installed = Vec::new();
    for entry in archive.entries()? {
        let entry = entry?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let path = entry.path()?.into_owned();
        let Some(file) = path
            .file_name()
            .and_then(|f| f.to_str())
            .map(str::to_string)
        else {
            continue;
        };
        if !BINARIES.contains(&file.as_str()) {
            continue;
        }
        let dest: PathBuf = dir.join(&file);
        if file != "clanman" && !dest.exists() {
            continue; // only update what's installed here
        }
        let mut data = Vec::new();
        entry.take(MAX_BINARY_BYTES + 1).read_to_end(&mut data)?;
        if data.is_empty() || data.len() as u64 > MAX_BINARY_BYTES {
            bail!("invalid size for {file} in release archive");
        }
        let tmp = dir.join(format!(".{file}.update"));
        std::fs::write(&tmp, &data).with_context(|| format!("writing {}", tmp.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))?;
        }
        std::fs::rename(&tmp, &dest).with_context(|| format!("replacing {}", dest.display()))?;
        installed.push(file);
    }
    if installed.is_empty() {
        bail!("the release archive had no binaries to install");
    }
    Ok(installed)
}

#[cfg(test)]
mod tests {
    use super::{install_from_tarball, is_newer};

    fn tarball(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut builder = tar::Builder::new(flate2::write::GzEncoder::new(
            Vec::new(),
            flate2::Compression::fast(),
        ));
        for (path, data) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            builder.append_data(&mut header, path, *data).unwrap();
        }
        builder.into_inner().unwrap().finish().unwrap()
    }

    #[test]
    fn installs_only_present_binaries() {
        let dir = std::env::temp_dir().join(format!("clanman-upd-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("clanmand"), b"old").unwrap();
        let tgz = tarball(&[
            ("clanman-9.9.9-x/clanman", b"new-cli"),
            ("clanman-9.9.9-x/clanmand", b"new-daemon"),
            ("clanman-9.9.9-x/clanman-sync", b"new-sync"),
            ("clanman-9.9.9-x/README.md", b"docs"),
        ]);
        let mut installed = install_from_tarball(&tgz, &dir).unwrap();
        installed.sort();
        assert_eq!(installed, vec!["clanman", "clanmand"]);
        assert_eq!(std::fs::read(dir.join("clanmand")).unwrap(), b"new-daemon");
        assert!(
            !dir.join("clanman-sync").exists(),
            "not installed here, so not added"
        );
        assert!(!dir.join("README.md").exists());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn compares_versions() {
        assert!(is_newer("0.1.3", "0.1.2"));
        assert!(is_newer("v1.0.0", "0.9.9"));
        assert!(!is_newer("0.1.2", "0.1.2"));
        assert!(!is_newer("0.1.1", "0.1.2"));
        assert!(is_newer("0.2.0", "0.1.10"));
    }
}
