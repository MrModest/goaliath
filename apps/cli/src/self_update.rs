use crate::{Result, VERSION};
use clap::{Arg, ArgAction, ArgMatches, Command};
use sha2::{Digest, Sha256};
use std::time::Duration;
use ureq::ResponseExt;

const RELEASES: &str = "https://github.com/MrModest/goaliath/releases";

pub(crate) fn command() -> Command {
    Command::new("self-update")
        .about("Update goaliath-cli from GitHub Releases")
        .arg(Arg::new("version").long("version").value_name("X.Y.Z"))
        .arg(
            Arg::new("check")
                .long("check")
                .action(ArgAction::SetTrue)
                .help("Report what would be installed"),
        )
}

fn version(value: &str) -> Result<&str> {
    let value = value.strip_prefix('v').unwrap_or(value);
    if value.matches('.').count() != 2
        || !value.split('.').all(|part| {
            !part.is_empty()
                && part.bytes().all(|byte| byte.is_ascii_digit())
                && (part.len() == 1 || !part.starts_with('0'))
        })
    {
        return Err("Expected a release version like X.Y.Z".into());
    }
    Ok(value)
}

fn redirect_version(url: &str) -> Result<&str> {
    let tag = url
        .strip_prefix(RELEASES)
        .and_then(|path| path.strip_prefix("/tag/v"))
        .ok_or("Expected GitHub to redirect to a Goaliath release tag")?;
    if tag.starts_with('v') {
        return Err("Expected GitHub to redirect to a Goaliath release tag".into());
    }
    version(tag)
}

fn asset_name(version: &str, arch: &str, os: &str) -> Result<String> {
    let platform = match (arch, os) {
        ("x86_64" | "aarch64", "linux") => "unknown-linux-musl",
        ("x86_64" | "aarch64", "macos") => "apple-darwin",
        _ => return Err(format!("No Goaliath CLI release for {arch} on {os}").into()),
    };
    Ok(format!("goaliath-cli-{version}-{arch}-{platform}"))
}

fn verify_checksum(sums: &str, name: &str, bytes: &[u8]) -> Result<()> {
    let expected = sums
        .lines()
        .filter_map(|line| line.split_once(' '))
        .find_map(|(hash, file)| {
            let file = file.strip_prefix([' ', '*'])?;
            (file == name).then_some(hash)
        })
        .ok_or_else(|| format!("No SHA256SUMS entry for {name}"))?;
    let actual: String = Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if !expected.eq_ignore_ascii_case(&actual) {
        return Err(format!("Checksum mismatch for {name}").into());
    }
    Ok(())
}

fn is_current(current: &str, requested: &str) -> bool {
    current == requested
}

pub(crate) fn run(args: &ArgMatches) -> Result<()> {
    let agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(Duration::from_secs(60)))
        .build()
        .new_agent();
    let latest;
    let requested = if let Some(pin) = args.get_one::<String>("version") {
        version(pin)?
    } else {
        latest = agent
            .head(format!("{RELEASES}/latest"))
            .call()?
            .get_uri()
            .to_string();
        redirect_version(&latest)?
    };
    if is_current(VERSION, requested) {
        println!("Already up to date ({VERSION})");
        return Ok(());
    }

    let asset = asset_name(requested, std::env::consts::ARCH, std::env::consts::OS)?;
    if args.get_flag("check") {
        println!("Would install goaliath-cli {requested} (running {VERSION})");
        return Ok(());
    }

    let base = format!("{RELEASES}/download/v{requested}");
    let sums = agent
        .get(format!("{base}/SHA256SUMS"))
        .call()?
        .body_mut()
        .read_to_string()?;
    let bytes = agent
        .get(format!("{base}/{asset}"))
        .call()?
        .body_mut()
        .read_to_vec()?;
    let path = std::env::current_exe()?.canonicalize()?;
    verify_checksum(&sums, &asset, &bytes)?;
    replace_binary(&path, &bytes)
        .map_err(|error| format!("Could not replace {}: {error}", path.display()))?;
    println!("Updated goaliath-cli {VERSION} -> {requested}");
    Ok(())
}

#[cfg(unix)]
fn replace_binary(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;

    let dir = path
        .parent()
        .expect("absolute executable path has a parent");
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(bytes)?;
    file.as_file()
        .set_permissions(std::fs::Permissions::from_mode(0o755))?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

#[cfg(not(unix))]
fn replace_binary(_: &std::path::Path, _: &[u8]) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_assets_match_the_build_matrix() {
        for arch in ["x86_64", "aarch64"] {
            for (os, platform) in [("linux", "unknown-linux-musl"), ("macos", "apple-darwin")] {
                assert_eq!(
                    asset_name("1.2.3", arch, os).unwrap(),
                    format!("goaliath-cli-1.2.3-{arch}-{platform}")
                );
            }
        }
        assert!(asset_name("x86", "i686", "linux").is_err());
    }

    #[test]
    fn parses_only_goaliath_release_tags() {
        assert_eq!(
            redirect_version(&format!("{RELEASES}/tag/v1.2.3")).unwrap(),
            "1.2.3"
        );
        assert!(redirect_version(&format!("{RELEASES}/latest")).is_err());
        assert!(redirect_version(&format!("{RELEASES}/tag/v1.2.3/extra")).is_err());
        assert!(redirect_version("https://example.com/releases/tag/v1.2.3").is_err());
    }

    #[test]
    fn verifies_the_exact_asset_entry() {
        let hash = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
        let sums = format!("wrong  asset-other\n{hash} *asset\n");
        assert!(verify_checksum(&sums, "asset", b"hello").is_ok());
        assert!(verify_checksum(&sums, "asset", b"changed").is_err());
        assert!(verify_checksum(&sums, "missing", b"hello").is_err());
    }

    #[test]
    fn compares_normalized_versions_and_allows_downgrades() {
        assert!(is_current("1.2.3", version("v1.2.3").unwrap()));
        assert!(!is_current("1.2.3", version("1.2.2").unwrap()));
        assert!(!is_current("1.2.3", version("1.2.4").unwrap()));
        assert!(version("1.2.3?x").is_err());
        assert!(version("1.2.").is_err());
    }
}
