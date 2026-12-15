//! A bounded worker owns disk I/O and ranking. Failure cannot delay PTY submission.
use crate::reverse_search::{MAX_ENTRIES, MAX_RETAINED_BYTES};
use crate::{
    reverse_search::store::Store,
    reverse_search::{now_ms, Entry, Hit, Library},
};
use std::{
    collections::{HashSet, VecDeque},
    path::PathBuf,
    sync::{mpsc, Arc, Mutex},
};

pub enum Request {
    Wake,
    Refresh,
    Search {
        generation: u64,
        query: String,
        directory: Option<String>,
    },
    Record(Entry),
    Save(Entry),
    Delete(Vec<String>),
}

pub enum Reply {
    Results {
        query: String,
        generation: u64,
        hits: Vec<Hit>,
        error: Option<String>,
    },
    Saved,
    Deleted,
    DeleteFailed(String),
    Warning(String),
    OperationFailed(String),
}

type Envelope = (Request, mpsc::SyncSender<Reply>);

#[derive(Default)]
struct Inbox {
    records: VecDeque<(Entry, mpsc::SyncSender<Reply>)>,
    bytes: usize,
}

impl Inbox {
    fn push(&mut self, entry: Entry, sender: mpsc::SyncSender<Reply>) -> Result<(), String> {
        entry.validate()?;
        let size = entry.retained_bytes();
        let mut lost = false;
        while self.records.len() >= MAX_ENTRIES || self.bytes + size > MAX_RETAINED_BYTES {
            let Some((old, _)) = self.records.pop_front() else {
                return Err("Submission exceeds history capacity.".into());
            };
            self.bytes -= old.retained_bytes();
            lost = true;
        }
        self.bytes += size;
        self.records.push_back((entry, sender));
        if lost {
            Err("History backlog full. Oldest queued input discarded.".into())
        } else {
            Ok(())
        }
    }
}

#[derive(Clone)]
pub struct WorkspaceHistory {
    requests: mpsc::SyncSender<Envelope>,
    inbox: Arc<Mutex<Inbox>>,
}

impl WorkspaceHistory {
    pub fn connect(&self) -> Worker {
        let (sender, replies) = mpsc::sync_channel(32);
        Worker {
            workspace: self.clone(),
            sender,
            replies,
        }
    }
}

pub struct Worker {
    pub workspace: WorkspaceHistory,
    sender: mpsc::SyncSender<Reply>,
    pub replies: mpsc::Receiver<Reply>,
}

impl Worker {
    pub fn start(directory: Option<PathBuf>, persist_history: bool) -> Result<Self, String> {
        let (requests, receiver) = mpsc::sync_channel::<Envelope>(32);
        let (sender, replies) = mpsc::sync_channel(32);
        let initial = sender.clone();
        let inbox = Arc::new(Mutex::new(Inbox::default()));
        let pending = inbox.clone();
        std::thread::Builder::new()
            .name("kea-input-memory".into())
            .spawn(move || {
                let mut worker = State {
                    store: directory.map(Store::new),
                    library: Library::default(),
                    ephemeral: HashSet::new(),
                    persist_history,
                };
                // Load existing durable records before accepting new writes so retention
                // accounting does not start from zero in each process.
                if let Some(reply) = worker.handle(Request::Refresh) {
                    let _ = initial.send(reply);
                }
                drop(initial);
                for (request, destination) in receiver {
                    // Take the batch before doing any disk work. A full request
                    // channel already guarantees a wakeup for the next batch.
                    let batch = std::mem::take(&mut *pending.lock().unwrap());
                    for (entry, origin) in batch.records {
                        if let Some(reply) = worker.handle(Request::Record(entry)) {
                            let _ = origin.send(reply);
                        }
                    }
                    let reply = worker.handle(request);
                    if let Some(reply) = reply {
                        // Closing one tab must not stop other clients.
                        let _ = destination.send(reply);
                    }
                }
            })
            .map_err(|e| format!("Input-memory worker could not start: {e}"))?;
        Ok(Self {
            workspace: WorkspaceHistory { requests, inbox },
            sender,
            replies,
        })
    }

    pub fn send(&self, request: Request) -> Result<(), String> {
        if let Request::Record(entry) = request {
            if entry.text.starts_with(' ') || entry.text.trim().is_empty() {
                return Ok(());
            }
            let mut inbox = self.workspace.inbox.lock().unwrap();
            let wake = inbox.records.is_empty();
            let result = inbox.push(entry, self.sender.clone());
            drop(inbox);
            if !wake {
                return result;
            }
            return match self
                .workspace
                .requests
                .try_send((Request::Wake, self.sender.clone()))
            {
                Err(mpsc::TrySendError::Disconnected(_)) => Err("History worker stopped.".into()),
                _ => result,
            };
        }
        self.workspace.requests.try_send((request, self.sender.clone())).map_err(|error| match error {
            mpsc::TrySendError::Full(_) => "Input-memory worker is busy; this memory operation was not queued. Terminal execution is unaffected.".into(),
            mpsc::TrySendError::Disconnected(_) => "Input-memory worker stopped. Terminal execution is unaffected.".into(),
        })
    }
}

struct State {
    store: Option<Store>,
    library: Library,
    ephemeral: HashSet<String>,
    persist_history: bool,
}

impl State {
    fn refresh(&mut self) -> Result<Vec<String>, String> {
        let Some(store) = &self.store else {
            return Ok(vec![]);
        };
        let (mut loaded, mut warnings) = store.load()?;
        // History persistence governs new writes, not access to earlier
        // records. Preserve recent unsaved input even when disk is full.
        for entry in self
            .library
            .entries()
            .iter()
            .filter(|entry| self.ephemeral.contains(&entry.id))
        {
            if let Err(error) = loaded.insert_recent(entry.clone()) {
                warnings.push(error);
            }
        }
        self.library = loaded;
        let retained: HashSet<_> = self.library.entries().iter().map(|e| &e.id).collect();
        self.ephemeral.retain(|id| retained.contains(id));
        Ok(warnings)
    }

    fn handle(&mut self, request: Request) -> Option<Reply> {
        match request {
            Request::Wake => None,
            Request::Refresh => match self.refresh() {
                Ok(warnings) if warnings.is_empty() => None,
                Ok(warnings) => Some(Reply::Warning(warnings.join(" "))),
                Err(error) => Some(Reply::Warning(error)),
            },
            Request::Search {
                generation,
                query,
                directory,
            } => {
                let (hits, error) =
                    match self.library.search(&query, directory.as_deref(), now_ms()) {
                        Ok(hits) => (hits, None),
                        Err(error) => (vec![], Some(error)),
                    };
                Some(Reply::Results {
                    query,
                    generation,
                    hits,
                    error,
                })
            }
            Request::Record(entry) => {
                // Leading-space input is deliberately excluded from automatic memory.
                // Explicit Save is still allowed. This is not a secret scanner.
                if entry.text.starts_with(' ') || entry.text.trim().is_empty() {
                    return None;
                }
                let evicted = match self.library.insert_recent(entry.clone()) {
                    Ok(ids) => ids,
                    Err(error) => return Some(Reply::Warning(error)),
                };
                for id in &evicted {
                    self.ephemeral.remove(id);
                }
                self.ephemeral.insert(entry.id.clone());
                if self.persist_history {
                    if !evicted.is_empty() {
                        return Some(Reply::Warning("Input memory full. Latest input retained for this session only. Forget older records to resume saving.".into()));
                    }
                    match self
                        .store
                        .as_ref()
                        .ok_or_else(|| "No input-memory data directory is available.".to_string())
                        .and_then(|store| store.write(&entry))
                    {
                        Ok(()) => {
                            self.ephemeral.remove(&entry.id);
                        }
                        Err(error) => return Some(Reply::Warning(error)),
                    }
                }
                None
            }
            Request::Save(entry) => {
                if entry.name.is_none() {
                    return Some(Reply::OperationFailed(
                        "Saved memories require a name.".into(),
                    ));
                }
                if self.library.entries().iter().any(|old| {
                    old.id != entry.id
                        && old.name == entry.name
                        && old.scope == entry.scope
                        && old.kind == entry.kind
                }) {
                    return Some(Reply::OperationFailed("A memory with that name and scope already exists. Choose a different name or rename the existing memory.".into()));
                }
                // Save is explicit and infrequent. Validate the complete prospective
                // state before touching disk; a failed write leaves both copies intact.
                let mut prospective = self.library.clone();
                let result = prospective.insert(entry.clone()).and_then(|()| {
                    self.store
                        .as_ref()
                        .ok_or_else(|| "No input-memory data directory is available.".to_string())?
                        .write(&entry)
                });
                match result {
                    Ok(()) => {
                        self.library = prospective;
                        self.ephemeral.remove(&entry.id);
                        Some(Reply::Saved)
                    }
                    Err(error) => Some(Reply::OperationFailed(error)),
                }
            }
            Request::Delete(ids) => {
                let total = ids.len();
                for (forgotten, id) in ids.into_iter().enumerate() {
                    // Do not claim to forget a durable entry if disk deletion failed.
                    if !self.ephemeral.contains(&id) {
                        if let Some(store) = &self.store {
                            if let Err(error) = store.remove(&id) {
                                return Some(Reply::DeleteFailed(format!(
                                    "Forgot {forgotten} of {total} records. {error}"
                                )));
                            }
                        }
                    }
                    self.library.remove(&id);
                    self.ephemeral.remove(&id);
                }
                Some(Reply::Deleted)
            }
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/reverse_search/worker.rs"]
mod tests;
