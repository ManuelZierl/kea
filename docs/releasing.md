---
title: Releasing
nav_order: 14
---

# Releasing Kea

Ordinary changes land through pull requests to **`develop`**. Pushes to `develop`
and `main`, and PRs targeting either branch, run CI and build documentation.
Maintainers promote tested changes to **`main`** for release. Only matching version
tags whose commits are reachable from `main` can publish a release.

## Regular-release gates (#58)

Local development evidence, 2026-12-15, working tree based on `e5120b3`.
These checks do not qualify a tagged candidate. Keep the release blocked
until the remaining acceptance work is recorded against an exact commit.

| Issues | Local evidence | Open gate |
| --- | --- | --- |
| #43, #45, #47, #49 | Xvfb: History/Frozen cancellation and exact PTY delivery, closed-tab recall, search, composer workflow | Repeat on release desktops |
| #44 | Linux PowerShell 7.7.1 / PSReadLine 2.4.5: five-iteration example and disposable PTY handler tests | Windows profile, console and native history |
| #48, #50, #51, #72 | Xvfb drag cancellation, detach and return with the same child PID, reorder geometry, structural undo, selection and copy tests | Real compositor drag, modifier, wrapped selection and IME behavior |
| #52 | `bash scripts/smoke-draft-recovery.sh`: opt-out, forced termination, two Unicode drafts recovered, truncated snapshot and unavailable storage, zero fixture input | Actual updater restart, full disk and Windows storage failures |
| #53 | [Short Linux workload](linux-endurance.md) | 24-hour endurance, SSH/tmux, latency and resource budgets |
| #54 | Controlled Linux upgrade fixture below; hosted Windows CI checks silent installation, registration, Start menu target, binary and notice hashes, and uninstall | Non-admin desktop launch, packaged upgrade and rollback on Windows and Linux |
| #55 | cargo-audit 0.23.0, RustSec `e38d1f95`: zero vulnerability matches; 16 unmaintained, two unsound and no yanked warnings | Review final candidate, notices and remaining dependency risks; enable private reporting |
| #56 | [Compatibility matrix](terminal-compatibility-alpha.md) | Physical Windows and Linux acceptance; macOS experimental |
| #57 | [Sample-data quickstart](quickstart-demo.md) | Independent first-run observation and fixes |

After sign-off, freeze the candidate, repeat CI and artifact checks, then
follow the version and tag procedure below. Verify the published download,
update channel and documentation against the accepted commit.

### Dependency follow-up (2026-12-15)

The lockfile refresh replaced the five yanked packages and updated rustix
and Tokio to patched versions. Both remaining unsoundness warnings concern
`git2` through `gpui_util` test support. `cargo tree --locked --target all
-p kea-app -e normal,build -i git2` showed no production path. Repeat that
check before tagging and revisit when GPUI supports git2 0.21 or later.

The maintenance warnings are transitive. Review font and SVG parsing
(`cosmic-text`, `fontdb`, `usvg`), archive and TLS dependencies
(`zed-async-tar`, `zed-reqwest`), YAML and D-Bus (`serde_yaml`, `zbus`)
with their parent libraries. The rest concern time utilities, macros and
platform helpers. No warning is suppressed or accepted as a release exception.

## First public publication

Preparation is separate from publication. Before making the repository public:

1. Review the working tree, tracked files and existing Git history/branches for
   material that must not be public. Ignoring a file does not remove old commits.
2. Finish the [compatibility matrix](terminal-compatibility-alpha.md) and record
   actual platform results. Automated checks do not replace real-desktop acceptance.
3. Commit the prepared `0.0.1-alpha.1` version and lockfile on `main`, create
   `develop` at the same commit, then push both when ready:

   ```sh
   git push origin main develop
   ```

4. Make the repository public in GitHub Settings → General → Change visibility.
   This exposes the existing history and remote branches too.
5. Set the default branch to `develop` so ordinary PRs target it. Add branch
   protection/rulesets for `develop` and `main`: require PRs, disallow force pushes
   and deletion, and select CI checks after their first successful runs.
   Expected checks are `engine (ubuntu-latest)`, `engine (macos-latest)`,
   `engine (windows-latest)`, `desktop-linux`, `desktop-windows`, and Documentation's
   `build`. Keep release promotion to `main` possible for maintainers.
6. Enable Actions, GitHub Pages (source **GitHub Actions**) and private vulnerability
   reporting. Set the repository description and website to
   `https://manuelzierl.github.io/kea/`.
7. Run CI and Documentation on `main` and CI on `develop` from the Actions tab.
   Wait for successful runs, inspect the deployed site, and verify CI with a real
   PR targeting `develop` before pushing the release tag.

## Local validation

Use the checks in the
[contributor guide](https://github.com/ManuelZierl/kea/blob/main/CONTRIBUTING.md).
On Ubuntu, install the source-build dependencies plus:

```sh
sudo apt-get install -y xvfb xdotool xclip imagemagick mesa-vulkan-drivers dbus-x11 fonts-ubuntu
```

After `cargo build --locked -p kea-app`, run the same isolated graphical test as CI:

```bash
lvp_icds=(/usr/share/vulkan/icd.d/lvp_icd*.json)
test -e "${lvp_icds[0]}"
env -u WAYLAND_DISPLAY -u DISPLAY \
  MESA_VK_WSI_FORCE_SW=1 VK_ICD_FILENAMES="${lvp_icds[0]}" \
  LIBGL_ALWAYS_SOFTWARE=1 \
  timeout 180s xvfb-run -a -s '-screen 0 1280x900x24 +extension DRI3' \
  dbus-run-session -- bash scripts/smoke-linux.sh
```

The coordinate-based fixture requires Ubuntu font metrics; the script checks
that prerequisite instead of clicking fields laid out with a different fallback
font. It writes diagnostic output to the ignored `smoke-artifacts/` directory.
Use the [manual checklist](manual-testing.md) for real keyboard, clipboard, IME,
accessibility and shell/TUI acceptance on release platforms.

With Openbox also installed, `bash scripts/smoke-maximized-clicks.sh` creates its
own isolated X11 display and checks maximized Add terminal, Save session,
Settings and shortcut Record/Save using real mouse input. `OPENBOX_BIN` and
`OPENBOX_RC` can point to a locally extracted Openbox package. This supplements
the main smoke test; it does not certify GNOME/Mutter or Wayland input/scaling.

## Tag and publish

Update `[workspace.package].version` in `Cargo.toml` and refresh `Cargo.lock` with
`cargo check --offline -p kea-core`. Review the lockfile diff;
only intended version/dependency changes should be present. Update release notes
in `CHANGELOG.md` (replace the prepared heading with the release date) and remove
the README's planned-release wording, commit, validate, and promote to `main`
before tagging.

For the first alpha, after hosted CI and acceptance pass:

```sh
git switch main
git pull --ff-only origin main
git tag -a v0.0.1-alpha.1 -m "Kea v0.0.1-alpha.1"
git push origin v0.0.1-alpha.1
```

The tag push runs the complete CI matrix, builds unsigned archives for Linux
x86_64, macOS (the hosted runner's architecture, included in the filename) and
Windows x86_64, plus a no-elevation Windows current-user NSIS installer. It
publishes a GitHub release only if all required jobs pass. Version and `main`
ancestry are checked before publication. Versions containing a hyphen are marked
**prerelease** and do not become Latest.

The Windows installer is named `kea-v<version>-windows-x86_64-setup.exe`, installs
to `%LOCALAPPDATA%\\Programs\\Kea`, and is also the artifact consumed by Kea's
in-app updater. The updater requires GitHub's release-asset `sha256:` digest and
verifies the downloaded installer before handing it to the silent current-user
installer. This is integrity checking, not Authenticode signing. Archives include
the executable, README, license and release notes. `SHA256SUMS` uses artifact
basenames so it can be verified from the download directory:

```sh
sha256sum -c SHA256SUMS
```

All archives must be downloaded for that command to check the complete manifest.
Inspect the release assets and test extracted binaries on their target platforms.
The binaries and installer are unsigned for Authenticode purposes; the Windows
installer is native but is not a cross-platform certification.
Never move a published release tag; fix problems in a new version. Re-running a
failed publication can replace assets for the same tag, so avoid rerunning a
successful published release without a specific reason.

## Documentation site

The site uses Just the Docs, pinned in `docs/_config.yml`, and GitHub's
`actions/jekyll-build-pages` build environment. Markdown links are converted by
`jekyll-relative-links`. Every page supplies its navigation title/order; the
landing page is `docs/index.md`. No custom JavaScript or stylesheet is required.

The Documentation workflow builds both branches and their PRs. Only `main` deploys
to Pages. Build jobs do not need Pages to be enabled; deployment does. After enabling
Pages, rerun Documentation on `main` if its initial deployment failed.

To preview with Docker from the repository root using the same builder as CI:

```sh
docker run --rm --entrypoint /bin/bash \
  -v "$PWD:/github/workspace" -w /github/workspace \
  ghcr.io/actions/jekyll-build-pages:latest \
  -c 'jekyll build --source docs --destination docs/_site --trace'
python3 -m http.server 4000 --directory docs/_site
```

The generated site uses the `/kea` project prefix. For a root-path local preview,
append `--baseurl ""` to the Jekyll command. Generated output stays ignored.

## Verify published downloads and record upgrade evidence

Download every asset, including SHA256SUMS, into an empty directory. With
Python 3.11 or newer, run the following from the checkout using the exact tag.

```sh
python3 scripts/verify-release-assets.py /path/to/downloads v0.0.1-alpha.3
```

This checks the expected manifest entries, hashes, executable names and bundled
notices without extracting or launching the downloads. Checksums from the same
source cannot establish publisher identity. The Windows setup executable still
requires a real installation test.

### Baseline on 2026-12-14

| Check | Result | Evidence |
| --- | --- | --- |
| Published alpha.3 downloads | PASS | All three archives from GitHub Releases matched SHA256SUMS and passed inventory checks |
| Production upgrade to alpha.4 | BLOCKED | No published alpha.4 assets and no alpha.3 setup installer |
| Windows current-user installer | NOT RUN | Requires a disposable Windows desktop |
| Linux in-place replacement | NOT RUN | Requires an eligible installation and newer candidate |

### Controlled local updater validation

Run the updater's non-destructive, offline regression gate from the checkout:

```sh
scripts/validate-local-updater.sh
```

It exercises production updater tests for release URL provenance,
version/channel selection, digest parsing, staged-file mutation, archive
validation, executable probing and replacement guards. On Linux x86_64 it
also stages, replaces and launches a synthetic executable in a temporary
directory, checking the new version's startup marker. It does not contact
GitHub, execute a downloaded artifact or modify an installed copy of Kea.
Optionally inspect downloaded assets (hashes and archive inventories only):

```sh
scripts/validate-local-updater.sh /path/to/downloads v0.0.1-alpha.3
```

This is controlled evidence, not a substitute for real Windows installer or
Linux in-place upgrade acceptance.

For each upgrade record the OS, architecture, old and new asset names and
digests, install path, pre-update version and running version after restart.
Save synthetic settings and history first. Check cancellation, offline and
corrupt downloads, permission failures and restart failure before testing a
successful upgrade. Confirm the old executable remains usable on failure.
Verify settings and history after restart and check for duplicate processes.

For manual recovery, save unsent text separately before quitting. Keep the
last verified working package. After closing Kea, reinstall the previous
current-user Windows package or restore the Linux executable from its verified
archive in a user-owned location. Leave user data in place and verify the
running version before resuming work.
