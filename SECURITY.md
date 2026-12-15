# Security policy

Kea is early-alpha software. Security fixes target the latest development version;
older alpha releases do not have a separate maintenance commitment.

## Report a vulnerability

GitHub private vulnerability reporting was disabled when checked on 2026-12-14.
If [private reporting](https://github.com/ManuelZierl/kea/security/advisories/new)
is still unavailable, open an issue asking @ManuelZierl for a private channel,
without including vulnerability details.
Do not open a public issue containing exploit details or secrets.

Include the affected version, platform, reproduction steps, expected security
boundary and likely impact. Use synthetic credentials and sample recordings.

## Data boundaries

Kea runs commands with the user's permissions; it is not a sandbox. Saved sessions,
persisted drafts and memories are unencrypted and can contain sensitive text.
Shell metadata is interoperability data, not authenticated provenance. Historical
replay must never execute commands or emit terminal side effects.

## Release review

For regular 0.x releases, review the exact candidate lockfile before tagging
and document the supported release line in the release notes. The alpha support
policy above remains in effect until a regular release ships.

Run `cargo audit --file Cargo.lock` with cargo-audit 0.23.0 and the latest
RustSec database. Keep the full report private. The dependency audit workflow
publishes counts and the advisory database revision and preserves the tool's
exit status. An advisory match requires review of the dependency path, target
platforms, enabled features and patched versions. Track any exception with its
owner, justification and expiry. Review yanked, unmaintained and unsound
warnings separately. Do not blanket-ignore an advisory class.

The lockfile check cannot assess local changes to vendored GPUI or verify the
license notices shipped in installers. Compare vendored changes to upstream
and inspect each final archive and installer separately.
