# Changelog

This file is not maintained. It stalled at 0.1.35 while the app shipped through
0.3.3, and the entries it did contain described files that no longer exist
(`.github/workflows/release.yml`, `scripts/sign-ed25519.py`,
`src-tauri/src/updater_key.rs` — the self-update pipeline they documented was
replaced by the bundled Tauri updater plugin, see `AGENTS.md`).

A stale changelog is worse than none, so the history lives in git instead:

    git log --oneline v0.1.35..HEAD      # everything since this file stopped
    git tag                              # release tags
    git log --oneline v0.3.2..v0.3.3     # a single release

GitHub Releases are generated from commits (`generate_release_notes: true` in
`.github/workflows/ci.yml`) and are the canonical per-version notes.
