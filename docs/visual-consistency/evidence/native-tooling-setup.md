# Native macOS screenshot/control tooling setup

Status: DONE for install + MCP enumeration + PaintKiDukaan window list + window screenshot. Activation of the MCP in a fresh OpenCode session is not verified (see Remaining).

## Tool
- Name: Peekaboo (macOS CLI + MCP server), publisher openclaw (author steipete). Repo: https://github.com/openclaw/Peekaboo (old steipete/Peekaboo URL redirects here).
- Install: `brew install openclaw/tap/peekaboo` (tap `openclaw/tap`), version 4.9.10, binary `/opt/homebrew/bin/peekaboo`.
- Requirement: macOS 15+. Host: macOS 27.2 (26B123), arm64.
- No API key, no paid service, no cloud upload used. Browser policy unchanged (Obscura default; no other browser used).

## Config changed
- File: `~/.config/opencode/opencode.jsonc` (global), added `mcp.servers.peekaboo`:
  `{"type":"local","command":["/opt/homebrew/bin/peekaboo","mcp"],"codemode":true}`
- Not added: `--allow-foreground`, `--allow-temporary-clipboard`. Background-only.
- Backup before edit: `$TMPDIR/opencode/peekaboo-setup-20261130-005412/opencode.jsonc.pre-peekaboo` (mode 600).
- No agent grants changed. No model routing changed.

## Verification
- `peekaboo permissions status --all-sources --no-remote`: Screen Recording Granted, Accessibility Granted, Event Synthesizing Granted (local runtime).
- MCP stdio handshake (`initialize` + `tools/list`): server `peekaboo-mcp` 4.9.10, protocol 2025-11-25, 26 tools (set_value, scroll, dock, capture, space, click, permissions, see, paste, dialog, app, select_text, type, analyze, action, verify_state, menu, inspect_ui, press, window, clipboard, drag, agent, sleep, image, browser).
- OpenCode Code Mode exposed `tools.peekaboo.*`; `tools.peekaboo.permissions()` returned all three permissions granted.
- `tools.peekaboo.window({action:"list", app:"paintkiduakan-master"})`: 6 windows, main window `"PaintKiDukaan v0.4.0"` ID 9907, 1280×800. (App name `PaintKiDukaan` is not recognized; process name is `paintkiduakan-master`.)
- `tools.peekaboo.capture({mode:"window", app:"paintkiduakan-master", capture_focus:"background"})`: produced frames via CGWindowList. Frame keep-0012 = PaintKiDukaan lock screen ("Enter your PIN"). Copied to `docs/visual-consistency/evidence/native-tooling-paintkiduakan-lock-9907.png`. PIN not entered.
- Note: the capture ran 60s default duration, sampled 118 frames, kept 12. Set `duration_seconds` small next time.
- CLI `peekaboo see --window-id 9907 --mode window` failed: `CAPTURE_FAILED`, ScreenCaptureKit owned by another process (pid 61618, `peekaboo mcp`). Use the MCP capture route, or the CLI with a different route.

## Runtime launched
- `pnpm tauri:dev` started in background from project root; log: `$TMPDIR/opencode/pkb-tauri-dev-005443.log`. Binary `target/debug/paintkiduakan-master`. Stop with the dev process owner when done.
- Creds not used; no secrets printed.

## Activation requirement
- `opencode mcp list` showed `peekaboo pending` (lazy connect). Tools were callable in the current Code Mode session. A fresh OpenCode session or `/mcps` connect is needed to confirm global load. Restart not performed.

## Remaining
- Confirm peekaboo connected via `opencode mcp list` / `/mcps` in a new session.
- Stop the `tauri:dev` runtime when audit done.
- Optional: install official Peekaboo skill (not done).
