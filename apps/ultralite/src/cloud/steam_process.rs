#[cfg(windows)]
pub fn running() -> std::io::Result<bool> {
    use std::os::windows::process::CommandExt;
    let root = std::env::var_os("SystemRoot")
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "SystemRoot is missing"))?;
    let tool = std::path::PathBuf::from(root).join("System32").join("tasklist.exe");
    let output = std::process::Command::new(tool)
        .args(["/FO", "CSV", "/NH", "/FI", "IMAGENAME eq steam.exe"])
        .creation_flags(0x08000000)
        .output()?;
    if !output.status.success() {
        return Err(std::io::Error::other("Could not inspect running Steam processes"));
    }
    Ok(String::from_utf8_lossy(&output.stdout).lines().any(|line|
        line.split(',').next().is_some_and(|name| name.trim_matches('"').eq_ignore_ascii_case("steam.exe"))))
}

#[cfg(not(windows))]
pub fn running() -> std::io::Result<bool> { Ok(false) }

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn system_process_listing_is_available() {
        assert!(super::running().is_ok());
    }
}
