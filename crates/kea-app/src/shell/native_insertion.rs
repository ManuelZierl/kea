use anyhow::{ensure, Result};
use std::{io::Write, path::Path};

/// One private inbox per local PowerShell process. The receiver consumes a
/// request before inserting text; no payload appears in argv or PTY input.
pub struct PowerShellNativeInsertion {
    directory: tempfile::TempDir,
}

impl PowerShellNativeInsertion {
    pub fn new(parent: &Path) -> Result<Self> {
        let directory = tempfile::Builder::new()
            .prefix("kea-ps-")
            .tempdir_in(parent)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o700))?;
        }
        Ok(Self { directory })
    }

    pub fn startup_script(&self) -> Result<String> {
        let path = self
            .directory
            .path()
            .to_str()
            .ok_or_else(|| anyhow::anyhow!("Invalid PowerShell inbox path"))?;
        Ok(format!(
            "\n{}\n{}",
            include_str!("native-multiline.ps1"),
            include_str!("native-handler.ps1").replace("@INBOX@", &path.replace('\'', "''"))
        ))
    }

    pub fn write_request(&self, nonce: &str, text: &str) -> Result<tempfile::TempPath> {
        ensure!(
            nonce.len() == 32 && nonce.bytes().all(|b| b.is_ascii_hexdigit()),
            "Invalid prompt nonce"
        );
        ensure!(text.len() <= 65536 && text.contains('\n')
            && !text.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\t')),
            "PowerShell multiline input must be at most 64 KiB with no control characters except LF and Tab.");
        let mut file = tempfile::NamedTempFile::new_in(self.directory.path())?;
        file.write_all(text.as_bytes())?;
        let target = self.directory.path().join(nonce);
        file.into_temp_path().persist_noclobber(&target)?;
        Ok(tempfile::TempPath::try_from_path(target)?)
    }
}
