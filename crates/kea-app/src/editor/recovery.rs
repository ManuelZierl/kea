//! Storage for editable text only. Call on the persistence thread.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

const MAGIC: &[u8] = b"KEA-DRAFTS\x01";
const LIMIT: usize = 8 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftGroup {
    pub terminal_id: u64,
    pub drafts: Vec<(u64, String)>,
}

fn invalid(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

fn validate(groups: &[DraftGroup]) -> io::Result<()> {
    let mut terminals = HashSet::new();
    let mut bytes = 0usize;
    if groups.len() > crate::tabs::MAX_TERMINALS {
        return Err(invalid("Too many terminal groups"));
    }
    for group in groups {
        if !terminals.insert(group.terminal_id)
            || group.drafts.len() > super::workflow::MAX_SECTIONS
        {
            return Err(invalid("Duplicate terminal or too many drafts"));
        }
        let mut ids = HashSet::new();
        for (id, text) in &group.drafts {
            bytes = bytes.saturating_add(text.len());
            if !ids.insert(id) || bytes > LIMIT {
                return Err(invalid("Duplicate draft or recovery size limit exceeded"));
            }
        }
    }
    Ok(())
}

pub struct RecoveryStore {
    path: PathBuf,
    _lease: File,
}

impl RecoveryStore {
    /// The caller must handle a previous snapshot before replacing it.
    pub fn open(directory: &Path, enabled: bool) -> io::Result<Option<Self>> {
        if !enabled {
            return Ok(None);
        }
        fs::create_dir_all(directory)?;
        let lease = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(directory.join("recovery.lock"))?;
        lease.try_lock().map_err(io::Error::from)?;
        Ok(Some(Self {
            path: directory.join("unsent.kea"),
            _lease: lease,
        }))
    }

    pub fn save(&self, groups: &[DraftGroup]) -> io::Result<()> {
        validate(groups)?;
        let payload = serde_json::to_vec(groups)?;
        if payload.len() + MAGIC.len() + 32 > LIMIT {
            return Err(invalid("Encoded drafts exceed 8 MiB"));
        }
        let mut bytes = MAGIC.to_vec();
        bytes.extend_from_slice(&Sha256::digest(&payload));
        bytes.extend_from_slice(&payload);
        super::history::write_private(&self.path, &bytes)
    }

    pub fn load(&self) -> io::Result<Option<Vec<DraftGroup>>> {
        let metadata = match self.path.symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            result => result?,
        };
        if !metadata.is_file() || metadata.len() > LIMIT as u64 {
            return Err(invalid("Invalid recovery file"));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if metadata.permissions().mode() & 0o077 != 0 {
                return Err(invalid("Recovery file is not private"));
            }
        }
        let mut bytes = Vec::new();
        File::open(&self.path)?
            .take(LIMIT as u64 + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() > LIMIT || !bytes.starts_with(MAGIC) || bytes.len() < MAGIC.len() + 32 {
            return Err(invalid("Unknown or truncated recovery format"));
        }
        let (digest, payload) = bytes[MAGIC.len()..].split_at(32);
        if digest != &Sha256::digest(payload)[..] {
            return Err(invalid("Recovery checksum mismatch"));
        }
        let groups: Vec<DraftGroup> = serde_json::from_slice(payload)?;
        validate(&groups)?;
        Ok(Some(groups))
    }

    pub fn discard(&self) -> io::Result<()> {
        match fs::remove_file(&self.path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disabled_creates_nothing_and_only_one_writer_can_open() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("drafts");
        assert!(RecoveryStore::open(&dir, false).unwrap().is_none());
        assert!(!dir.exists());
        let store = RecoveryStore::open(&dir, true).unwrap().unwrap();
        assert!(RecoveryStore::open(&dir, true).is_err());
        assert_eq!(store.load().unwrap(), None);
    }

    #[test]
    fn reopen_keeps_order_and_rejects_bad_replacements() {
        let tmp = tempfile::tempdir().unwrap();
        let open = || RecoveryStore::open(tmp.path(), true).unwrap().unwrap();
        let groups = vec![
            DraftGroup {
                terminal_id: 3,
                drafts: vec![(7, "🍐\r\nα".into()), (4, "".into())],
            },
            DraftGroup {
                terminal_id: 1,
                drafts: vec![(9, "tail\n".into())],
            },
        ];
        open().save(&groups).unwrap();
        let store = open();
        assert!(store
            .save(&[DraftGroup {
                terminal_id: 4,
                drafts: vec![(0, "x".repeat(LIMIT))]
            }])
            .is_err());
        assert_eq!(store.load().unwrap().unwrap(), groups);
        let mut bytes = fs::read(&store.path).unwrap();
        bytes.pop();
        fs::write(&store.path, bytes).unwrap();
        assert!(store.load().is_err());
        store.discard().unwrap();
        assert_eq!(store.load().unwrap(), None);
    }
}
