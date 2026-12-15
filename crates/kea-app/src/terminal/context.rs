//! Explicit, live input ownership. Never infer readiness from screen contents,
//! process names, idleness, or the optional command-block document.
use kea_core::{MarkerAuth, MarkerOrigin};

const PREFIX: &[u8] = b"\x1b]779;kea;";
const MAX_MARKER: usize = 512;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ReceiverKind {
    Posix,
    PowerShell,
    Application,
    #[default]
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Readiness {
    Ready,
    Nonempty,
    Busy,
    #[default]
    Unknown,
}

#[derive(Debug, Default)]
pub struct InputContext {
    pending: Vec<u8>,
    id: String,
    kind: ReceiverKind,
    readiness: Readiness,
    generation: u64,
    auth: MarkerAuth,
    native_nonce: Option<String>,
    native_reply: Option<(u64, String, bool)>,
}

impl InputContext {
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn kind(&self) -> ReceiverKind {
        self.kind
    }
    pub fn readiness(&self) -> Readiness {
        self.readiness
    }
    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub fn ready(&self) -> bool {
        self.readiness == Readiness::Ready
    }
    pub fn local_shell_ready(&self) -> bool {
        self.ready()
            && self.id == "local"
            && matches!(self.kind, ReceiverKind::Posix | ReceiverKind::PowerShell)
    }
    pub fn shell_ready(&self) -> bool {
        self.ready() && matches!(self.kind, ReceiverKind::Posix | ReceiverKind::PowerShell)
    }
    /// Live terminals require their session token; see `kea_core::MarkerAuth`.
    pub fn set_auth(&mut self, auth: MarkerAuth) {
        self.auth = auth;
    }
    pub fn invalidate(&mut self) {
        self.native_nonce = None;
        self.generation = self.generation.wrapping_add(1);
        self.readiness = Readiness::Unknown;
    }

    pub fn native_nonce(&self) -> Option<&str> {
        self.native_nonce.as_deref()
    }

    pub fn take_native_reply(&mut self, generation: u64, nonce: &str) -> Option<bool> {
        self.native_reply
            .take()
            .filter(|(epoch, id, _)| *epoch == generation && id == nonce)
            .map(|(_, _, accepted)| accepted)
    }

    /// Bounded streaming parser; a fresh marker is an epoch even if its fields
    /// match the previous one. Output is only observed, never removed or trusted
    /// as authentication. All normal input paths must invalidate readiness.
    pub fn ingest(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            if self.pending.is_empty() && byte != PREFIX[0] {
                continue;
            }
            self.pending.push(byte);
            if self.pending.len() <= PREFIX.len() {
                if !PREFIX.starts_with(&self.pending) {
                    self.pending.clear();
                    if byte == PREFIX[0] {
                        self.pending.push(byte);
                    }
                }
                continue;
            }
            if byte == 7 || self.pending.ends_with(b"\x1b\\") {
                let end = self.pending.len() - if byte == 7 { 1 } else { 2 };
                let body = std::str::from_utf8(&self.pending[PREFIX.len()..end]).ok();
                let parsed = body.and_then(|body| parse(body, &self.auth));
                let native = body
                    .and_then(|body| self.auth.check(body))
                    .filter(|(origin, _)| *origin == MarkerOrigin::Session)
                    .and_then(|(_, body)| body.strip_prefix("native;1;local;"))
                    .and_then(|body| body.split_once(';'))
                    .filter(|(_, nonce)| {
                        nonce.len() == 32 && nonce.bytes().all(|b| b.is_ascii_hexdigit())
                    })
                    .map(|(status, nonce)| (status.to_owned(), nonce.to_owned()));
                let local_ps = self.local_shell_ready() && self.kind == ReceiverKind::PowerShell;
                let previous = self.generation;
                self.invalidate();
                if let Some((status, nonce)) = native {
                    match status.as_str() {
                        "ready" if local_ps => {
                            self.native_nonce = Some(nonce);
                            self.readiness = Readiness::Ready;
                        }
                        "accepted" | "rejected" => {
                            self.native_reply = Some((previous, nonce, status == "accepted"));
                        }
                        _ => {}
                    }
                }
                if let Some((id, kind, readiness)) = parsed {
                    self.id = id;
                    self.kind = kind;
                    self.readiness = readiness;
                }
                self.pending.clear();
            } else if self.pending.len() >= MAX_MARKER {
                self.invalidate();
                self.pending.clear();
            }
        }
    }
}

fn parse(body: &str, auth: &MarkerAuth) -> Option<(String, ReceiverKind, Readiness)> {
    let (origin, body) = auth.check(body)?;
    let mut parts = body.strip_prefix("input;1;")?.split(';');
    let id = parts.next()?;
    // Only the shell Kea integrated may speak for the local receiver.
    if origin == MarkerOrigin::Remote && id == "local" {
        return None;
    }
    if id.is_empty()
        || id.len() > 128
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    {
        return None;
    }
    let kind = match parts.next()? {
        "posix" => ReceiverKind::Posix,
        "powershell" => ReceiverKind::PowerShell,
        "app" => ReceiverKind::Application,
        _ => return None,
    };
    let readiness = match parts.next()? {
        "ready" => Readiness::Ready,
        "nonempty" => Readiness::Nonempty,
        "busy" => Readiness::Busy,
        "unknown" => Readiness::Unknown,
        _ => return None,
    };
    parts
        .next()
        .is_none()
        .then(|| (id.to_owned(), kind, readiness))
}

#[cfg(test)]
#[path = "../../tests/unit/terminal/context.rs"]
mod tests;
