use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};

use anyhow::{Context, Result, ensure};

use super::{ASSET, Update, download_verified};

const BUNDLE_ID: &str = "com.github.catennacio.tw3k-faction-creator";
const BUNDLE_NAME: &str = "TW3K Faction Creator.app";
const EXECUTABLE: &str = "Contents/MacOS/tw3k-faction-creator";

pub(in crate::desktop) fn stage(update: &Update) -> Result<()> {
    let executable = env::current_exe()?.canonicalize()?;
    let bundle = executable
        .ancestors()
        .nth(3)
        .filter(|path| path.extension().is_some_and(|ext| ext == "app"))
        .filter(|path| path.join(EXECUTABLE) == executable)
        .context("Open TW3K Faction Creator from its published .app bundle to install updates.")?;
    ensure!(
        plist_value(bundle, "CFBundleIdentifier")? == BUNDLE_ID,
        "This app bundle has an unexpected identifier. Download TW3K Faction Creator from GitHub Releases."
    );
    let parent = bundle.parent().context("The app folder is unavailable.")?;
    let staging = tempfile::Builder::new()
        .prefix(".tw3kfc-update-")
        .tempdir_in(parent)
        .context("Move TW3K Faction Creator to a writable Applications folder before updating.")?;
    unpack_release(update, staging.path())?;
    start_installer(bundle, staging.path(), std::process::id())?;
    let _ = staging.keep();
    Ok(())
}

fn unpack_release(update: &Update, staging: &Path) -> Result<PathBuf> {
    let archive = staging.join(ASSET);
    download_verified(update, &archive)?;
    let extracted = staging.join("release");
    let status = Command::new("/usr/bin/ditto")
        .args(["-x", "-k"])
        .arg(&archive)
        .arg(&extracted)
        .status()
        .context("Extract the TW3K Faction Creator release archive")?;
    ensure!(
        status.success(),
        "The TW3K Faction Creator release archive could not be opened."
    );
    let bundle = extracted.join(BUNDLE_NAME);
    validate_bundle(&bundle, &update.version)?;
    fs::remove_file(archive)?;
    Ok(bundle)
}

fn plist_value(bundle: &Path, key: &str) -> Result<String> {
    let value = Command::new("/usr/libexec/PlistBuddy")
        .args(["-c", &format!("Print :{key}")])
        .arg(bundle.join("Contents/Info.plist"))
        .output()
        .context("Read the TW3K Faction Creator app metadata")?;
    ensure!(value.status.success(), "App metadata is missing {key}.");
    Ok(String::from_utf8(value.stdout)?.trim().to_owned())
}

fn validate_bundle(bundle: &Path, version: &str) -> Result<()> {
    ensure!(
        plist_value(bundle, "CFBundleIdentifier")? == BUNDLE_ID
            && plist_value(bundle, "CFBundleShortVersionString")? == version
            && plist_value(bundle, "CFBundleExecutable")? == "tw3k-faction-creator"
            && bundle.join(EXECUTABLE).is_file(),
        "The downloaded app bundle does not match the TW3K Faction Creator release."
    );
    let output = Command::new("/usr/bin/codesign")
        .args(["--verify", "--strict"])
        .arg(bundle)
        .output()
        .context("Verify the integrity of the downloaded app bundle")?;
    ensure!(
        output.status.success(),
        "The downloaded app bundle failed signature verification."
    );
    Ok(())
}

fn start_installer(bundle: &Path, staging: &Path, pid: u32) -> Result<Child> {
    let mut command = Command::new("/bin/sh");
    command
        .arg("-c")
        .arg(include_str!("apply_update_macos.sh"))
        .arg("tw3k-faction-creator-update")
        .arg(bundle)
        .arg(staging)
        .arg(pid.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    let directory = crate::config::app_dir();
    if fs::create_dir_all(&directory).is_ok()
        && let Ok(log) = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(directory.join("update.log"))
    {
        command.stderr(log);
    }
    command.spawn().context("Start the macOS update installer")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        thread,
        time::{Duration, Instant},
    };

    #[test]
    #[ignore = "downloads the latest public Mac release and replaces a disposable copy"]
    fn public_macos_release_download_and_install() -> Result<()> {
        let update = super::super::check_for("0.0.0")?.context("No public Mac release")?;
        println!("Installing public macOS asset v{}", update.version);
        let folder = tempfile::Builder::new()
            .prefix("TW3K Faction Creator & ")
            .tempdir()?;
        let current = folder.path().join("Renamed TW3K Faction Creator.app");
        let staging = folder.path().join("staging");
        fs::create_dir(&current)?;
        fs::create_dir(&staging)?;
        fs::write(current.join("old copy"), b"before update")?;
        unpack_release(&update, &staging)?;

        let mut running = Command::new("/bin/sleep").arg("60").spawn()?;
        let mut installer = start_installer(&current, &staging, running.id())?;
        thread::sleep(Duration::from_millis(300));
        let waiting = installer.try_wait()?.is_none() && current.join("old copy").is_file();
        running.kill()?;
        running.wait()?;
        let deadline = Instant::now() + Duration::from_secs(10);
        let status = loop {
            if let Some(status) = installer.try_wait()? {
                break status;
            }
            if Instant::now() >= deadline {
                installer.kill()?;
                installer.wait()?;
                anyhow::bail!("The Mac installer did not finish in the temporary folder.");
            }
            thread::sleep(Duration::from_millis(50));
        };
        assert!(waiting, "The installer must wait for the app to quit.");
        assert!(status.success());
        validate_bundle(&current, &update.version)?;
        assert!(!current.join("old copy").exists());
        assert!(!staging.exists());
        Ok(())
    }
}
