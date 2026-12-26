//! Completes the list of licenses that cargo-about made. Where it didn't
//! recognize a library's license file, it wrote a standard text without anyone's
//! name. This adds the files themselves, and any notices, which have to come along.
//! The bundle scripts run it:
//!   cargo run -p chat_core --example licenses -- target/LICENSES-OTHERS.txt

use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{collections::BTreeMap, fs, path::Path, process::Command};

const LINE: &str = "==============================================================================";

fn main() -> Result<()> {
    let path = std::env::args().nth(1).context("which file?")?;
    let mut list = fs::read_to_string(&path)?;
    let answer = Command::new(env!("CARGO"))
        .args(["metadata", "--locked", "--format-version", "1"])
        .output()?;
    ensure!(answer.status.success(), "{}", String::from_utf8_lossy(&answer.stderr));
    let metadata: Value = serde_json::from_slice(&answer.stdout)?;

    // Each different text once, with the libraries it came with.
    let mut texts: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for package in metadata["packages"].as_array().context("no packages")? {
        let text = |key: &str| package[key].as_str().unwrap_or_default();
        let name = format!("{} {}", text("name"), text("version"));
        let used = |part: &str| {
            part.lines().any(|line| {
                let line = line.strip_prefix("  ").unwrap_or_default();
                line.strip_prefix(&name)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with(','))
            })
        };
        let parts = || list.split(LINE).filter(|part| used(part));
        if parts().next().is_none() {
            continue;
        }
        let unnamed = parts().any(|part| part.contains("<year>"));
        let folder = Path::new(text("manifest_path")).parent().context("no folder")?;
        for file in fs::read_dir(folder)? {
            let file = file?;
            let title = file.file_name().to_string_lossy().to_lowercase();
            let license = ["license", "licence", "copying"].iter().any(|n| title.starts_with(n));
            if file.path().is_file() && (title.starts_with("notice") || (unnamed && license)) {
                let text = String::from_utf8_lossy(&fs::read(file.path())?).replace("\r\n", "\n");
                texts.entry(text.trim().to_owned()).or_default().push(name.clone());
            }
        }
    }
    ensure!(!texts.is_empty(), "no license files were found");
    for (text, names) in texts {
        list += &format!("\n{LINE}\nLicense file of:\n  {}\n\n{text}\n", names.join("\n  "));
    }
    fs::write(path, list)?;
    Ok(())
}
