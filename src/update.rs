//! Downloading the Ludusavi manifest.

use std::fs::{self, File};
use std::io;
use std::path::Path;

use anyhow::{Context, Result};

use crate::manifest;

pub const MANIFEST_URL: &str =
    "https://raw.githubusercontent.com/mtkennerly/ludusavi-manifest/data/data/manifest.yaml";

/// Download the manifest to `dest`. The file is validated before it replaces
/// any existing copy, so a failed or corrupt download never clobbers a good
/// manifest. Returns the number of games in the new manifest.
pub fn download(url: &str, dest: &Path) -> Result<usize> {
    let dir = dest.parent().context("manifest path has no parent directory")?;
    fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;

    let tmp = dest.with_extension("yaml.part");
    let result = fetch_and_validate(url, &tmp);
    match result {
        Ok(count) => {
            fs::rename(&tmp, dest)
                .with_context(|| format!("cannot move manifest into {}", dest.display()))?;
            Ok(count)
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

fn fetch_and_validate(url: &str, tmp: &Path) -> Result<usize> {
    let response = ureq::get(url)
        .call()
        .with_context(|| format!("request to {url} failed"))?;
    let mut reader = response.into_body().into_reader();
    let mut file = File::create(tmp).with_context(|| format!("cannot write {}", tmp.display()))?;
    io::copy(&mut reader, &mut file).context("download interrupted")?;
    drop(file);

    let games = manifest::load(tmp).context("downloaded manifest is not valid")?;
    Ok(games.len())
}
