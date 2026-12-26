//! Looks for newer versions of this app and fetches their installers. An
//! installer is only handed over if it was signed with the release key, so
//! someone who gets into the download page still can't reach anyone's computer.

use anyhow::{Context, Result, anyhow, bail};
use minisign_verify::{PublicKey, Signature};
use reqwest::{Client, StatusCode};
use serde::Deserialize;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
/// Far more than an installer needs.
const LARGEST: usize = 300 << 20;
/// A signature is a few lines of text.
const LARGEST_SIGNATURE: usize = 64 << 10;

/// The public half of the release key, from `release.pub`, or nothing if this copy was built
/// without one. Then updates have to be installed by hand.
pub fn release_key() -> Option<String> {
    // The second line of the file that Minisign makes.
    let key = include_str!("../release.pub").lines().nth(1)?.trim();
    PublicKey::from_base64(key).is_ok().then(|| key.to_owned())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub notes: String,
    /// The page people can download it from themselves.
    pub page: String,
    /// Addresses of the Windows installer and its signature.
    pub installer: Option<(String, String)>,
}

#[derive(Deserialize)]
struct Answer {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

fn numbers(version: &str) -> Option<[u64; 3]> {
    let mut parts = version.split('.').map(|part| part.parse().ok());
    let numbers = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(numbers)
}

fn newer(version: &str, than: &str) -> bool {
    matches!((numbers(version), numbers(than)), (Some(new), Some(old)) if new > old)
}

/// What a signature has to say, so an old installer can't be passed off as a
/// new one. `scripts/release-windows.ps1` writes it.
fn signed_text(version: &str) -> String {
    format!("hubbub {version}")
}

fn newer_release(answer: Answer, current: &str) -> Option<Release> {
    let version = answer.tag_name.trim_start_matches('v').to_owned();
    if !newer(&version, current) {
        return None;
    }
    let asset = |name: &str| {
        let found = answer.assets.iter().find(|asset| asset.name == name);
        found.map(|asset| asset.browser_download_url.clone())
    };
    let name = format!("HubbubSetup-{version}.exe");
    let installer = asset(&name).zip(asset(&format!("{name}.minisig")));
    let notes = answer.body.unwrap_or_default().trim().to_owned();
    Some(Release { version, notes, page: answer.html_url, installer })
}

/// The newest release, if it is newer than `current`.
pub async fn check(http: &Client, url: &str, current: &str) -> Result<Option<Release>> {
    let response = http.get(url).send().await.context("Could not reach GitHub")?;
    // Nothing has been released yet.
    if response.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !response.status().is_success() {
        bail!("GitHub answered with an error ({})", response.status());
    }
    let answer = response.json().await.context("GitHub's answer could not be read")?;
    Ok(newer_release(answer, current))
}

async fn fetch(
    http: &Client,
    url: &str,
    largest: usize,
    mut progress: impl FnMut(u8),
) -> Result<Vec<u8>> {
    // The usual limit is too short for a slow connection.
    let request = http.get(url).timeout(Duration::from_secs(30 * 60));
    let mut response = request.send().await?.error_for_status()?;
    let total = response.content_length().unwrap_or(0) as usize;
    let mut bytes = Vec::with_capacity(total.min(largest));
    let mut shown = 0;
    while let Some(chunk) = response.chunk().await? {
        if bytes.len() + chunk.len() > largest {
            bail!("the file is too large");
        }
        bytes.extend_from_slice(&chunk);
        let percent = (bytes.len() * 100).checked_div(total).unwrap_or(0).min(100) as u8;
        if percent > shown {
            shown = percent;
            progress(percent);
        }
    }
    Ok(bytes)
}

/// Fails unless `installer` is signed with `key` as this very version.
fn verify(installer: &[u8], signature: &str, key: &str, version: &str) -> Result<()> {
    let key = PublicKey::from_base64(key).map_err(|_| anyhow!("this copy has no release key"))?;
    let signature = Signature::decode(signature).map_err(|_| anyhow!("its signature is broken"))?;
    key.verify(installer, &signature, false)
        .map_err(|_| anyhow!("it isn't signed by Hubbub's maker"))?;
    // The check above covers this text too.
    if signature.trusted_comment() != signed_text(version) {
        bail!("it is signed as another version");
    }
    Ok(())
}

/// Downloads and checks the installer, and returns where it was saved.
pub async fn download(
    http: &Client,
    release: &Release,
    key: &str,
    folder: &Path,
    progress: impl FnMut(u8),
) -> Result<PathBuf> {
    let (installer, signature) =
        release.installer.as_ref().context("This version has no installer")?;
    let signature = fetch(http, signature, LARGEST_SIGNATURE, |_| ()).await;
    let signature = signature.context("The update could not be downloaded")?;
    let bytes = fetch(http, installer, LARGEST, progress).await;
    let bytes = bytes.context("The update could not be downloaded")?;
    let (key, version) = (key.to_owned(), release.version.clone());
    let path = folder.join(format!("HubbubSetup-{version}.exe"));
    let folder = folder.to_owned();
    tokio::task::spawn_blocking(move || {
        verify(&bytes, &String::from_utf8_lossy(&signature), &key, &version)
            .context("The update was not installed")?;
        // Also removes installers from earlier updates.
        std::fs::remove_dir_all(&folder).ok();
        std::fs::create_dir_all(&folder)?;
        std::fs::write(&path, bytes)?;
        Ok(path)
    })
    .await?
}

#[cfg(test)]
mod tests {
    use super::*;
    use minisign::{KeyAlgorithm, KeyPair};

    fn sign(pair: &KeyPair, bytes: &[u8], text: &str) -> String {
        minisign::sign(Some(&pair.pk), &pair.sk, bytes, Some(text), None).unwrap().into_string()
    }

    #[test]
    fn only_newer_versions_count() {
        for (new, old) in [("0.0.2", "0.0.1"), ("0.1.0", "0.0.9"), ("1.0.0", "0.9.9")] {
            assert!(newer(new, old) && !newer(old, new));
        }
        assert!(newer("0.0.10", "0.0.9"), "compared as numbers");
        for bad in ["0.0.1", "", "2", "2.0", "2.0.0.0", "2.0.0-beta", "../9.9.9"] {
            assert!(!newer(bad, "0.0.1"), "{bad}");
        }
        assert!(numbers(CURRENT).is_some());
    }

    #[test]
    fn reads_githubs_answer() {
        let answer = |tag: &str| {
            let asset =
                |name: &str| serde_json::json!({"name": name, "browser_download_url": name});
            serde_json::from_value::<Answer>(serde_json::json!({
                "tag_name": tag, "html_url": "page", "body": " New things\n",
                "assets": [asset("HubbubSetup-0.2.0.exe"), asset("HubbubSetup-0.2.0.exe.minisig")],
            }))
            .unwrap()
        };
        let found = newer_release(answer("v0.2.0"), "0.1.0").unwrap();
        assert_eq!((found.version.as_str(), found.notes.as_str()), ("0.2.0", "New things"));
        assert_eq!(found.installer.unwrap().1, "HubbubSetup-0.2.0.exe.minisig");
        assert!(newer_release(answer("v0.2.0"), "0.2.0").is_none());
        // Files for another version don't count.
        assert!(newer_release(answer("v0.3.0"), "0.2.0").unwrap().installer.is_none());
    }

    #[test]
    fn only_takes_what_the_release_key_signed() {
        let pair = |kind| KeyPair::generate_unencrypted_keypair(kind).unwrap();
        let ours = pair(KeyAlgorithm::Ed25519);
        let key = ours.pk.to_base64();
        let signature = sign(&ours, b"installer", "hubbub 0.2.0");
        let check = |bytes: &[u8], signature: &str, version: &str| {
            verify(bytes, signature, &key, version).map_err(|e| e.to_string())
        };
        assert_eq!(check(b"installer", &signature, "0.2.0"), Ok(()));
        assert!(check(b"Installer", &signature, "0.2.0").unwrap_err().contains("maker"));
        assert!(check(b"installer", &signature, "0.3.0").unwrap_err().contains("another"));
        let relabelled = signature.replace("hubbub 0.2.0", "hubbub 0.3.0");
        assert!(check(b"installer", &relabelled, "0.3.0").unwrap_err().contains("maker"));
        let forged = sign(&pair(KeyAlgorithm::Ed25519), b"installer", "hubbub 0.2.0");
        assert!(check(b"installer", &forged, "0.2.0").unwrap_err().contains("maker"));
        assert!(check(b"installer", "nonsense", "0.2.0").unwrap_err().contains("broken"));
        assert!(verify(b"installer", &signature, "", "0.2.0").is_err(), "no key, no update");
    }

    #[test]
    fn has_a_release_key() {
        assert!(release_key().is_some(), "without one, nobody gets updates");
    }

    /// The kind that Minisign makes unless told otherwise. Slow to sign with.
    #[test]
    fn takes_minisigns_usual_signatures() {
        let pair = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::SlhDsa).unwrap();
        let signature = sign(&pair, b"installer", "hubbub 0.2.0");
        let check = |bytes| verify(bytes, &signature, &pair.pk.to_base64(), "0.2.0");
        assert!(check(b"installer").is_ok() && check(b"Installer").is_err());
    }
}
