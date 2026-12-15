//! Storage for editable text only. Call on the persistence thread.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Mutex},
};

const MAGIC: &[u8] = b"KEA-DRAFTS\x01";
const LIMIT: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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
    // On restart the old receivers no longer exist. Their sections may
    // share one recovery surface; enforce the original aggregate budget.
    let mut remaining = crate::tabs::MAX_TERMINALS * super::workflow::MAX_SECTIONS;
    for group in groups {
        if !terminals.insert(group.terminal_id) || group.drafts.len() > remaining {
            return Err(invalid("Duplicate terminal or too many drafts"));
        }
        remaining -= group.drafts.len();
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
    lease: File,
}

impl Drop for RecoveryStore {
    fn drop(&mut self) {
        // Closing alone can leave a Unix lock held by a concurrently forked
        // child until exec. Release it before the worker acknowledges Stop.
        if let Err(error) = self.lease.unlock() {
            eprintln!("Could not release the draft recovery lock: {error}");
        }
    }
}

#[derive(Clone)]
pub struct RecoveryHandle {
    pending: Arc<Mutex<Option<Vec<DraftGroup>>>>,
    error: Arc<Mutex<Option<String>>>,
    wake: mpsc::SyncSender<Command>,
}

enum Command {
    Wake,
    Flush(mpsc::SyncSender<io::Result<()>>),
    Discard(mpsc::SyncSender<io::Result<()>>),
    Stop(mpsc::SyncSender<()>),
}

impl RecoveryHandle {
    /// Open the single-writer store, load the last complete snapshot, then
    /// move all disk work to a dedicated thread. The returned drafts are
    /// editable data only; they never carry a receiver or execution state.
    pub fn start(directory: PathBuf) -> io::Result<(Self, Option<Vec<DraftGroup>>)> {
        let store = RecoveryStore::open(&directory, true)?.expect("enabled recovery store");
        let recovered = store.load()?;
        let pending = Arc::new(Mutex::new(None::<Vec<DraftGroup>>));
        let error = Arc::new(Mutex::new(None));
        let (wake, commands) = mpsc::sync_channel(1);
        let worker_pending = pending.clone();
        let worker_error = error.clone();
        std::thread::Builder::new()
            .name("kea-draft-recovery".into())
            .spawn(move || {
                let mut failed = None;
                for command in commands {
                    match command {
                        Command::Wake => {
                            // Coalesce bursts without extending the crash-loss
                            // window indefinitely during continuous typing.
                            std::thread::sleep(std::time::Duration::from_millis(200));
                            let snapshot = worker_pending.lock().unwrap().take();
                            if let Some(snapshot) = snapshot {
                                failed = None;
                                if let Err(error) = store.save(&snapshot) {
                                    *worker_error.lock().unwrap() = Some(error.to_string());
                                    failed = Some(snapshot);
                                }
                            }
                        }
                        Command::Flush(reply) => {
                            let snapshot = worker_pending.lock().unwrap().take().or(failed.take());
                            let result = snapshot
                                .as_ref()
                                .map_or(Ok(()), |snapshot| store.save(snapshot));
                            if result.is_err() {
                                failed = snapshot;
                            }
                            let _ = reply.send(result);
                        }
                        Command::Discard(reply) => {
                            *worker_pending.lock().unwrap() = None;
                            failed = None;
                            let result = store.discard();
                            let _ = reply.send(result);
                        }
                        Command::Stop(done) => {
                            drop(store);
                            let _ = done.send(());
                            return;
                        }
                    }
                }
            })
            .map_err(io::Error::other)?;
        Ok((
            Self {
                pending,
                error,
                wake,
            },
            recovered,
        ))
    }

    pub fn save(&self, groups: Vec<DraftGroup>) {
        *self.pending.lock().unwrap() = Some(groups);
        if let Err(mpsc::TrySendError::Disconnected(_)) = self.wake.try_send(Command::Wake) {
            *self.error.lock().unwrap() = Some("Recovery worker stopped".into());
        }
    }

    pub fn flush(&self) -> io::Result<()> {
        let (reply, result) = mpsc::sync_channel(1);
        self.wake
            .send(Command::Flush(reply))
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "recovery worker stopped"))?;
        result
            .recv()
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "recovery worker stopped"))?
    }

    pub fn discard(&self) -> io::Result<()> {
        let (reply, result) = mpsc::sync_channel(1);
        self.wake
            .send(Command::Discard(reply))
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "recovery worker stopped"))?;
        result
            .recv()
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "recovery worker stopped"))?
    }

    pub fn stop(&self) {
        let (done, released) = mpsc::sync_channel(1);
        if self.wake.send(Command::Stop(done)).is_ok() {
            let _ = released.recv();
        }
    }

    pub fn take_error(&self) -> Option<String> {
        self.error.lock().unwrap().take()
    }
}

impl RecoveryStore {
    /// The caller must handle a previous snapshot before replacing it.
    pub fn open(directory: &Path, enabled: bool) -> io::Result<Option<Self>> {
        if !enabled {
            return Ok(None);
        }
        fs::create_dir_all(directory)?;
        let mut options = File::options();
        options.create(true).truncate(false).read(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        let lease = options.open(directory.join("recovery.lock"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            lease.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        lease.try_lock().map_err(io::Error::from)?;
        Ok(Some(Self {
            path: directory.join("unsent.kea"),
            lease,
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
    #[cfg(unix)]
    fn shutdown_releases_lease_even_with_an_inherited_descriptor() {
        let tmp = tempfile::tempdir().unwrap();
        let store = RecoveryStore::open(tmp.path(), true).unwrap().unwrap();
        // Model the duplicate descriptor held between fork and exec.
        let inherited = store.lease.try_clone().unwrap();
        assert!(RecoveryStore::open(tmp.path(), true).is_err());
        drop(store);
        let next = RecoveryStore::open(tmp.path(), true).unwrap().unwrap();
        drop(inherited);
        assert!(RecoveryStore::open(tmp.path(), true).is_err());
        drop(next);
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

    #[test]
    fn replacement_is_restart_safe_when_a_stale_partial_file_exists() {
        let tmp = tempfile::tempdir().unwrap();
        let store = RecoveryStore::open(tmp.path(), true).unwrap().unwrap();
        let groups = vec![DraftGroup {
            terminal_id: 9,
            drafts: vec![(3, "survives restart".into())],
        }];
        store.save(&groups).unwrap();

        // A terminated writer may leave an unrelated partial sibling behind.
        // Recovery must continue to use the last published complete snapshot.
        fs::write(tmp.path().join(".unsent.kea.partial"), b"truncated").unwrap();
        drop(store);
        let reopened = RecoveryStore::open(tmp.path(), true).unwrap().unwrap();
        assert_eq!(reopened.load().unwrap(), Some(groups));
    }

    #[test]
    fn restart_flush_does_not_hide_a_failed_background_save() {
        let tmp = tempfile::tempdir().unwrap();
        let (handle, _) = RecoveryHandle::start(tmp.path().to_owned()).unwrap();
        handle.save(vec![DraftGroup {
            terminal_id: 1,
            drafts: vec![(1, "x".repeat(LIMIT + 1))],
        }]);
        assert!(handle.flush().is_err());
        assert!(handle.flush().is_err());
        handle.save(vec![]);
        handle.flush().unwrap();
        handle.stop();
        assert!(RecoveryStore::open(tmp.path(), true).is_ok());
    }

    #[test]
    fn background_save_flushes_the_latest_snapshot() {
        let tmp = tempfile::tempdir().unwrap();
        let (handle, recovered) = RecoveryHandle::start(tmp.path().to_owned()).unwrap();
        assert_eq!(recovered, None);
        let groups = vec![DraftGroup {
            terminal_id: 4,
            drafts: vec![(8, "latest 🍐 draft".into())],
        }];
        handle.save(groups.clone());
        handle.flush().unwrap();
        let bytes = fs::read(tmp.path().join("unsent.kea")).unwrap();
        assert!(bytes
            .windows("latest 🍐 draft".len())
            .any(|window| { window == "latest 🍐 draft".as_bytes() }));
        handle.discard().unwrap();
        handle.stop();
    }
}
