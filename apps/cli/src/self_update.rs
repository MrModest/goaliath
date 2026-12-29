use crate::{Result, VERSION};
use clap::{Arg, ArgAction, ArgMatches, Command};
use sha2::{Digest, Sha256};
use std::time::Duration;
use ureq::ResponseExt;

// The first release planned to include this command.
const FIRST_SELF_UPDATE: &str = "0.24.0";
const RELEASES: &str = "https://github.com/MrModest/goaliath/releases";

pub(crate) fn command() -> Command {
    Command::new("self-update")
        .about("Update goaliath-cli from GitHub Releases")
        .arg(
            Arg::new("version")
                .long("version")
                .value_name("X.Y.Z")
                .help("Choose a release, including an older version"),
        )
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
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(600)))
        .build()
        .new_agent();
    let latest;
    let requested = if let Some(pin) = args.get_one::<String>("version") {
        version(pin)?
    } else {
        latest = agent
            .head(format!("{RELEASES}/latest"))
            .call()
            .map_err(|error| format!("Could not find the latest Goaliath release: {error}"))?
            .get_uri()
            .to_string();
        redirect_version(&latest)?
    };
    if is_current(VERSION, requested) {
        println!("Already up to date ({VERSION})");
        return Ok(());
    }

    let asset = asset_name(requested, std::env::consts::ARCH, std::env::consts::OS)?;
    let base = format!("{RELEASES}/download/v{requested}");
    let check = args.get_flag("check");
    let fetch = |name| {
        let url = format!("{base}/{name}");
        let request = if check {
            agent.head(url)
        } else {
            agent.get(url)
        };
        request.call().map_err(|error| match error {
            ureq::Error::StatusCode(404) => format!(
                "Release v{requested} has no {name} (if this release just appeared, try again in a few minutes)"
            ),
            _ => format!("Could not fetch {name} for release v{requested}: {error}"),
        })
    };
    let mut binary = fetch(asset.as_str())?;
    let mut checksums = fetch("SHA256SUMS")?;
    if check {
        println!("Would install goaliath-cli {requested} (running {VERSION})");
        return Ok(());
    }

    let sums = checksums
        .body_mut()
        .read_to_string()
        .map_err(|error| format!("Could not read SHA256SUMS for release v{requested}: {error}"))?;
    let bytes = binary
        .body_mut()
        .with_config()
        .limit(64 << 20)
        .read_to_vec()
        .map_err(|error| format!("Could not read {asset} for release v{requested}: {error}"))?;
    let path = std::env::current_exe()
        .and_then(|path| path.canonicalize())
        .map_err(|error| format!("Could not locate the running goaliath-cli binary: {error}"))?;
    verify_checksum(&sums, &asset, &bytes)?;
    replace_binary(&path, &bytes)
        .map_err(|error| format!("Could not replace {}: {error}", path.display()))?;
    println!("Updated goaliath-cli {VERSION} -> {requested}");
    if predates_self_update(requested) {
        println!("This release predates self-update. Run the install.sh script to upgrade again.");
    }
    Ok(())
}

fn predates_self_update(requested: &str) -> bool {
    let components = |version: &str| {
        let mut numbers = version
            .split('.')
            .map(|part| part.parse::<u64>().unwrap_or(u64::MAX));
        [numbers.next(), numbers.next(), numbers.next()]
    };
    components(requested) < components(FIRST_SELF_UPDATE)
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
    fn detects_releases_without_self_update() {
        assert!(predates_self_update("0.23.9"));
        assert!(!predates_self_update(FIRST_SELF_UPDATE));
        assert!(!predates_self_update("0.100.0"));
        assert!(!predates_self_update("1.0.0"));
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
