use crate::Result;
use clap::{Arg, ArgMatches, Command};
use std::{env, fs, io, path::PathBuf};

const MISSING_URL: &str =
    "No server URL. Use --url, set GOALIATH_URL, or run goaliath-cli config set-url <url>.";

fn path() -> Result<PathBuf> {
    let dir = env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .ok_or("Set XDG_CONFIG_HOME or HOME to locate the Goaliath config file.")?;
    Ok(dir.join("goaliath/config.yml"))
}

fn read_url() -> Result<String> {
    let path = path()?;
    let contents = match fs::read_to_string(&path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Err(MISSING_URL.into()),
        Err(error) => return Err(format!("{}: {error}", path.display()).into()),
    };
    let mut lines = contents
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'));
    if let Some(("url", url)) = lines.next().and_then(|line| line.split_once(':'))
        && lines.next().is_none()
    {
        validate(url.trim())?;
        return Ok(url.trim().to_owned());
    }
    Err(format!(
        "Expected a single 'url: https://...' entry in {}.",
        path.display()
    )
    .into())
}

fn validate(url: &str) -> Result<()> {
    let parsed = url.parse::<ureq::http::Uri>();
    if let Ok(uri) = parsed
        && matches!(uri.scheme_str(), Some("http" | "https"))
        && uri.host().is_some_and(|host| !host.is_empty())
        && uri.query().is_none()
        && !url.contains(['#', '@'])
    {
        return Ok(());
    }
    Err("Expected an HTTP or HTTPS base URL, such as https://goaliath.example.com.".into())
}

pub fn endpoint(override_url: Option<&String>) -> Result<String> {
    let url = match override_url {
        Some(url) => url.clone(),
        None => read_url()?,
    };
    validate(&url)?;
    Ok(format!("{}/mcp", url.trim_end_matches('/')))
}

pub fn command() -> Command {
    Command::new("config")
        .about("Manage the local Goaliath config")
        .subcommand_required(true)
        .subcommand(
            Command::new("set-url")
                .about("Save a server URL")
                .arg(Arg::new("server-url").value_name("URL").required(true)),
        )
        .subcommand(Command::new("show").about("Print the saved server URL"))
}

pub fn run(args: &ArgMatches) -> Result<()> {
    if let Some(args) = args.subcommand_matches("set-url") {
        let url = args
            .get_one::<String>("server-url")
            .expect("URL is required");
        validate(url)?;
        let path = path()?;
        fs::create_dir_all(path.parent().expect("config directory"))?;
        let pending = path.with_extension(format!("yml.{}.tmp", std::process::id()));
        if let Err(error) =
            fs::write(&pending, format!("url: {url}\n")).and_then(|()| fs::rename(&pending, &path))
        {
            let _ = fs::remove_file(pending);
            return Err(format!("{}: {error}", path.display()).into());
        }
    } else {
        println!("url: {}", read_url()?);
    }
    Ok(())
}
