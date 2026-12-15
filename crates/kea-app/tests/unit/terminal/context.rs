use super::*;

#[test]
fn native_insertion_requires_a_live_local_prompt_and_matching_reply_epoch() {
    let session = kea_core::MarkerToken::from_bytes([3; 16]);
    let nonce = "a".repeat(32);
    let marker = |body: &str| format!("\x1b]779;kea;{};{body}\x07", session.as_str());
    let ready = marker("input;1;local;powershell;ready");
    let offer = marker(&format!("native;1;local;ready;{nonce}"));
    let ack = marker(&format!("native;1;local;accepted;{nonce}"));
    let mut context = InputContext::default();
    context.ingest(format!("{ready}{offer}").as_bytes());
    assert!(context.native_nonce().is_none(), "replay");
    context.set_auth(MarkerAuth::Live {
        session,
        remote: None,
    });
    context.invalidate();
    context.ingest(offer.as_bytes());
    assert!(context.native_nonce().is_none(), "offer alone");
    for byte in format!("{ready}{offer}").bytes() {
        context.ingest(&[byte]);
    }
    assert_eq!(context.native_nonce(), Some(nonce.as_str()));
    context.invalidate();
    assert!(context.native_nonce().is_none());
    let epoch = context.generation();
    context.ingest(format!("{ack}{ready}").as_bytes());
    assert_eq!(context.take_native_reply(epoch, &nonce), Some(true));
    assert_eq!(context.take_native_reply(epoch, &nonce), None);
    context.ingest(ack.as_bytes());
    assert_eq!(context.take_native_reply(epoch, &nonce), None);
}

#[test]
fn local_remote_and_apps_use_the_same_protocol() {
    for (id, kind, expected) in [
        ("local", "posix", ReceiverKind::Posix),
        ("remote-42", "powershell", ReceiverKind::PowerShell),
        ("application-1", "app", ReceiverKind::Application),
    ] {
        let mut context = InputContext::default();
        let report = format!("\x1b]779;kea;input;1;{id};{kind};ready\x07");
        for byte in report.bytes() {
            context.ingest(&[byte]);
        }
        assert!(context.ready());
        assert_eq!(context.kind(), expected);
        assert_eq!(context.id(), id);
        assert_eq!(context.local_shell_ready(), id == "local");
        let epoch = context.generation();
        context.ingest(report.as_bytes());
        assert_ne!(
            epoch,
            context.generation(),
            "identical prompt is a new epoch"
        );
        context.invalidate();
        assert!(!context.ready());
    }
}

#[test]
fn prompt_text_and_legacy_metadata_never_grant_readiness() {
    let mut context = InputContext::default();
    context.ingest(b"PS C:\\> $ # ssh bash opencode\x1b]777;kea;prompt;L3RtcA==\x07");
    assert!(!context.ready());
    assert_eq!(context.kind(), ReceiverKind::Unknown);
}

#[test]
fn malformed_oversized_and_nonempty_reports_fail_closed() {
    let mut context = InputContext::default();
    context.ingest(b"\x1b]779;kea;input;1;local;posix;ready\x07");
    context.ingest(b"\x1b]779;kea;input;1;local;posix;nonempty\x1b\\");
    assert_eq!(context.readiness(), Readiness::Nonempty);
    context.ingest(b"\x1b]779;kea;input;1;local;posix;ready;extra\x07");
    assert!(!context.ready());
    context.ingest(PREFIX);
    context.ingest(&vec![b'x'; MAX_MARKER * 4]);
    assert!(context.pending.len() < MAX_MARKER);
    assert!(!context.ready());
}

#[test]
fn live_contexts_need_the_session_token_and_remote_cannot_claim_local() {
    use kea_core::{MarkerAuth, MarkerToken};
    let session = MarkerToken::from_bytes([1; 16]);
    let remote = MarkerToken::from_bytes([2; 16]);
    let mut context = InputContext::default();
    context.set_auth(MarkerAuth::Live {
        session: session.clone(),
        remote: Some(remote.clone()),
    });
    // Output such as `cat crafted.txt` cannot make Submit skip confirmation.
    context.ingest(b"\x1b]779;kea;input;1;local;posix;ready\x07");
    assert!(!context.ready());
    let marker = |token: &MarkerToken, id: &str| {
        format!(
            "\x1b]779;kea;{};input;1;{id};posix;ready\x07",
            token.as_str()
        )
    };
    context.ingest(marker(&remote, "local").as_bytes());
    assert!(!context.ready());
    context.ingest(marker(&remote, "build-host").as_bytes());
    assert!(context.ready() && !context.local_shell_ready());
    context.ingest(marker(&session, "local").as_bytes());
    assert!(context.local_shell_ready());
}
