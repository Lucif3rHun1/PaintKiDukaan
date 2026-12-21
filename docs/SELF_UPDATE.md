# Self-Update Pipeline

Unlock the app, then choose when to update. The app never requires an update
to open and does not download a package until you authorize an install.
Use **Settings → System → Updates** to check again or return to an offer.

## Why

Since v0.1.38 the app uses the Tauri updater plugin instead of the old
hand-rolled Ed25519 verifier. The plugin still checks the feed, verifies the
Minisign package signature, and installs the bundle. The app controls when
to check, download, and install. The custom updater in the
[roadmap](../AGENTS.md#roadmap) is a proposal, not this implementation.

## Architecture

The [shell banner](../src/components/ui/UpdateBanner.tsx) and
[Updates settings](../src/shell/settings/Updates.tsx) share one
[controller](../src/shell/hooks/useUpdater.ts) in [`App.tsx`](../src/App.tsx).
The [Rust commands](../src-tauri/src/commands/updater.rs) own the cached
offer, transfer, and install authorization. The [CI signing](#ci-signing)
pipeline supplies the signed platform bundles and feed.

## Keypair Ceremony

The release pipeline uses a **Minisign** keypair. Minisign wraps a 32-byte
Ed25519 seed in a keybox file (similar to PGP keyring format) with a
trusted-comment header. The same keypair signs every release artifact.

### First-time setup

1. Install the `minisign` CLI:
   ```bash
   brew install minisign   # macOS
   apt install minisign    # Debian/Ubuntu
   ```
2. Generate the keypair outside the worktree. Plain `minisign -G` prompts
   twice for a password and refuses an empty one:
   ```bash
   cd "$(mktemp -d)"   # never generate inside the repo
   minisign -G -p minisign.pub -s minisign.key
   ```
   Do **NOT** pass `-W`: that flag means "do not encrypt the secret key with
   a password". It suppresses the prompt entirely and writes a bare Ed25519
   seed, so the GitHub secret would be the signing key itself with no second
   factor. CI rejects such a key (see [CI Signing](#ci-signing)).
   `minisign.key` is the scrypt-encrypted private key (base64 + comment
   header); `minisign.pub` is the public key (also base64 + comment header).
3. Set two GitHub repository secrets (Settings → Secrets and variables → Actions):
    - `TAURI_SIGNING_PRIVATE_KEY` — base64 of the **entire** `minisign.key`
      keybox file, including the comment header, without line wrapping.
      Transfer it through the approved secrets workflow without printing it.
   - `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` — the password you typed at the
     `minisign -G` prompt.
4. Set the CI secret `TAURI_UPDATER_PUBKEY` to the matching public key.
   See [Trust anchor](#trust-anchor) for how CI embeds it in the binary.
5. Use disposable test keys and a disposable checkout for development
   signing checks. Never use production credentials in development.

### Rotation

When rotating (suspected compromise, periodic hygiene):

1. Generate a new password-encrypted keypair as above. Confirm which anchor
   installed clients actually trust before planning the transition.
2. Coordinate the transition before replacing the three CI inputs. An existing
   binary still trusts its embedded key. A release signed only with the new key
   does not rotate existing clients. Use an authorized transition signed by the
   trusted old key if it is still safe, or use a verified manual installer.
3. With release approval, update the signing inputs and build with the matching
   public key. Bump the version for an in-app update. Record the verified public
   key fingerprint and transition in the [Key Rotation Log](#key-rotation-log).

### Trust anchor

The build injects one runtime public key. [`build.rs`](../src-tauri/build.rs)
reads `TAURI_UPDATER_PUBKEY`; [`lib.rs`](../src-tauri/src/lib.rs) passes it
to the plugin builder. CI also supplies that public key to the CLI bundler
through the generated config from
[`write-updater-config.cjs`](../scripts/write-updater-config.cjs). The empty
`plugins.updater.pubkey` in the checked-in
[Tauri config](../src-tauri/tauri.conf.json) is not the runtime anchor.
A build without an embedded key reports updates unavailable before checking
the feed. Config and static key presence do not prove which key installed
clients actually use.

### Backup

Back up the encrypted private key in the approved secrets manager outside the
worktree. Losing access to the active signing key breaks the in-app update path
for clients that still trust its public key.

## CI Signing

[Tag CI](../.github/workflows/ci.yml) is the sole GitHub Release publisher.
Manual `v*` tags keep working as before. Additionally, a master push whose
package version changed across the push (push-event before SHA -> pushed
SHA) is tagged (`v<package version>`) at that exact commit after all check
gates pass, and the same run builds and publishes it — no second trigger,
and GITHUB_TOKEN pushes start no new runs, so there is no recursion. A
missing or all-zero before SHA never releases, an unchanged version never
releases even when its tag is absent, and an existing tag is never moved.
This auto-tag is opt-in via the `AUTO_RELEASE_ENABLED=1` repo variable
(Settings > Variables, not a secret). No new secrets: signing still uses
the existing `TAURI_SIGNING_PRIVATE_KEY`,
`TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, and `TAURI_UPDATER_PUBKEY` secrets.
Its non-Windows preflight checks that the signing key is encrypted and
matches the public key. Pinned Tauri CLI 2.11.2 signs the bundles.
Its `.sig` files already contain base64-encoded Minisign boxes: the
[manifest writer](../scripts/write-updater-manifest.cjs) validates that shape
and copies the text into `platforms.<target>.signature`, trimming surrounding
whitespace only. Encoding the `.sig` again breaks plugin verification.

The writer requires exactly one bundle and matching `.sig` for each
Windows and macOS x86_64 and arm64 target. It rejects asset-name collisions
and a tag that differs from `v<package version>`. Windows builds use NSIS
executables; macOS builds use architecture-specific `.app.tar.gz` assets.
The manifest's size and SHA-256 fields do not replace signature verification.

The [manual Windows workflow](../.github/workflows/release.yml) uses
`contents: read` and uploads a build artifact from the workspace `target/`
directory. It uses the same config writer but does not publish a release or
write a live feed.

## Update Flow (in-app)

After authorized unlock with USB admission open, the controller checks in
the background. A newer version produces a nonmodal offer; a failed check
does not block work. While unlocked with USB admission open, the controller
repeats the check every hour (`UPDATE_CHECK_INTERVAL_MS` in `useUpdater.ts`).
A plain `cmd_update_check` discards the cached offer before it contacts the
feed, so hourly checks never run against a shown, armed, or applying offer.
They run when no offer is held (a failed check shows **Check failed**; the next
hour retries). After **Later**, the hourly refresh passes `preserve_offer_id`
with the dismissed offer. The backend keeps that offer usable and returns it, or
a non-offer or failure on no newer release; the UI then changes nothing. A newer
`updateAvailable` replaces it, clears **Later**, and shows the banner again.
The result is dropped if the user armed, started, or otherwise changed the
choice, or the session changed, while the refresh ran; an armed offer is never
substituted. A manual check waits for a running refresh, then runs normally.
Hourly checks stop on lock, session change, or USB suspension.

| Choice | What happens |
| --- | --- |
| **Update now** | Resolve unsaved changes before any transfer. **Save as Draft** is offered only where the current page supports it; **Discard** and **Cancel** are the other choices. Then the app unmounts the workspace, shows progress, and requests relaunch on success. |
| **Update on exit** | Arm that exact offer in memory for this session. Nothing downloads yet. On an acknowledged normal quit (window close or tray Quit), resolve unsaved changes, then download and install without relaunching. |
| **Later** | Dismiss the offer and leave it unarmed. Settings still shows the current offer. |

Save failure or **Cancel** at the unsaved-changes prompt stops the transition.
An update error leaves the app open with **Retry**. An on-exit error also offers
**Quit without updating**. Maintenance quit and native fallback after a missing
acknowledgement are plain exits; neither can consume the arm. Lock, session
change, or USB suspension invalidates the offer and aborts stale work before
install commit. Nothing is staged across restarts.

### Command and install boundaries

- `cmd_update_check` returns `unavailable`, `upToDate`, `checkFailed`, or
  `updateAvailable` with an `offerId`. `cmd_update_apply` uses that exact cached
  Tauri `Update`, not a second check. `restartNow` has no quit generation;
  `installOnExit` needs the same acknowledged user `quit_generation`.
- Apply sends download, verification, and installation progress on its IPC
  channel. Only the matching operation can cancel before commit. The backend
  rechecks session generation, active role, USB admission, and the held quit
  generation where applicable. Cancel cannot interrupt an installer after
  commit.
- Checks use HTTPS and a 15-second timeout. Package transfer uses HTTPS,
  a 60-second stall timeout for the initial request and each chunk read,
  and a 256 MiB cap on compressed package bytes. The cap
  is not a heap or expanded archive limit. The pinned Tauri plugin verifies
  and installs the bytes; an unverified package does not reach install.
- On Windows the app clears the Job Object's kill-on-close flag for installer
  launch and restores it on launch failure. The plugin launches NSIS with
  `/UPDATE` and requests its relaunch only for **Update now**. The pre-exit
  callback is deliberately a no-op: do not call `cleanup_before_exit` or stop
  the scanner irreversibly before the fallible launch. On other platforms the
  app restarts or exits after the plugin returns install success.

## First-Install Flow (NSIS)

First install uses a separately verified `PaintKiDukaan_*_setup.exe` from
the intended GitHub Release. An updater Minisign signature is not Windows
Authenticode provenance or a reason to bypass SmartScreen. Certificate
provenance and SmartScreen behavior for the current pipeline are unverified.
SignPath remains a future option, not a current signing claim.

## 0.1.37 → 0.1.38 Upgrade

The v0.1.37 raw-Ed25519 verifier has been removed in v0.1.38. v0.1.37
binaries will refuse to install v0.1.38 because the v0.1.38 latest.json
uses Minisign-format signatures, not raw-Ed25519 signatures.

Users on v0.1.37 must:

1. Open https://github.com/tinyhumansai/paintkiduakan/releases/tag/v0.1.38
2. Download `PaintKiDukaan_0.1.38_<arch>-setup.exe` (Windows) or
   `PaintKiDukaan.app.tar.gz` (macOS) manually.
3. Verify the installer independently before running it, or extract the
   verified `.app` to Applications on macOS.
4. Later releases can use the in-app updater. This historical transition
   does not validate today's artifacts or trust anchor.

## Threat Model

| Threat | Boundary |
| --- | --- |
| Feed and bundle transfer | HTTPS only. The feed itself is not signed. |
| Tampered bundle payload | Minisign package signature verified against the embedded public key. |
| Version or replay claims | The plugin compares the advertised version. Pinned CLI 2.11.2 signs a trusted comment with timestamp and filename, not release version. `requireSignedVersion` is unchanged; do not claim signed version binding. |
| Installer side effects | Verification precedes install; cancellation stops at commit. Packaged upgrade, recovery from installer failure, and Windows trust prompts need native validation. |

## Troubleshooting

- **Updates unavailable:** The build has no updater public key. Do not
  install a different key to make the check pass.
- **Update check failed:** Retry in Settings. An up-to-date result means
  no newer compatible release was offered; it does not mean a check error
  has passed.
- **Update signature verification failed:** Check the exact platform pair,
  one-layer `.sig` encoding, and client trust anchor. Do not bypass verification.
- **Could not install the update:** Retry or leave the app open. If this
  was an on-exit update, **Quit without updating** exits without retrying.

Independent offline verification accepted the release writer. See the
[manifest regression tests](../tests/updater-manifest.test.ts). Compilation and
offline checks do not replace integrated runtime verification. No installer
launch, live feed/release check, or publication was performed here. The live
signing provenance, installed anchor, real published artifact, Authenticode,
and SmartScreen remain unverified.

## Key Rotation Log

- v0.1.35 — initial raw-Ed25519 keypair generated for development.
  Used by `sign-ed25519.py` + `commands/updater.rs` verifier.
  **Retired at v0.1.38.**
- v0.1.38 — historical notes record a Minisign key generated without password
  encryption. That does not meet the current release requirement. It does not
  establish that a private key was disclosed or that this anchor is still live.
- v0.4.0 — the unused public key was cleared from checked-in Tauri config.
  This was not a recorded rotation. **Live fingerprint: unrecorded.**
