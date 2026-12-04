//! Phase-2 security regression tests (paintkiduakan-security).
//!
//! Most tests here lock in a FIXED control: PASS means the hole stays shut.
//! R-1 and S-6 were inverted first and read as normal regression tests; the
//! S-2/S-5/R-3/R-4/R-15/A-10/S-16 tests below were rewritten the same way
//! once the source gained the corresponding guard. Each test keeps the
//! historical finding name and context in comments, then asserts the current
//! intended behavior (authorize call + ACL entry + crypto/file boundary).
//! S-1 documents an intentional non-issue (unwired idle-focus handler).
//!
//! Static + behavioral reproduction of the prior audit's top findings.
//! Safe by construction: no real services, no real registry writes, no real
//! subprocess execution. Toy inputs and source-grep assertions only.

use std::path::PathBuf;

// ===========================================================================
// R-1 — HKCU UninstallString command injection (CWE-78)
// ===========================================================================

/// R-1 (FIXED — this test is INVERTED: pass = vulnerability absent).
///
/// `install_cleanup.rs` no longer interpolates a caller-controlled directory
/// into a `cmd /c rmdir ...` string at all; it writes a bare quoted path to
/// the uninstaller. The remaining injection channel was `InstallLocation`,
/// which lives under HKCU and is writable by any process running as the user.
/// The source must now reject a path containing `"` outright — cmd.exe quoting
/// is not composably escapable, so escaping is not an option.
#[test]
fn poc_r1_uninstall_string_rejects_quote_injection() {
    // The original PoC vector, kept verbatim as the test input.
    let malicious_app_dir: PathBuf =
        PathBuf::from(r#"C:\Users\Bob\"& calc.exe & rem ATTACKER_PAYLOAD"#);

    let src = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/security/install_cleanup.rs"),
    )
    .expect("must be able to read src/security/install_cleanup.rs");

    // 1. The shell wrapper is gone — no `cmd /c` anywhere in the module.
    assert!(
        !src.contains("cmd /c"),
        "UninstallString must not route through cmd.exe at all"
    );
    assert!(
        !src.contains("rmdir /s /q"),
        "the rmdir-the-app-dir construction must be gone"
    );

    // 2. The remaining interpolation is guarded by an explicit quote check.
    assert!(
        src.contains(r#"uninstaller_path.contains('"')"#),
        "register_uninstall_inner must reject an uninstaller path containing a quote"
    );
    assert!(
        src.contains("refusing to write UninstallString"),
        "the quote rejection must return an error, not silently continue"
    );

    // 3. Behavioural mirror of that guard against the original vector: the
    //    malicious path is rejected before any string is built.
    let candidate = malicious_app_dir.display().to_string();
    let accepted = !candidate.contains('"');
    assert!(
        !accepted,
        "the attacker path must be rejected, not quoted into a command: {candidate}"
    );

    eprintln!(
        "[R-1] FIXED: no cmd.exe wrapper remains, and register_uninstall_inner \
         rejects any uninstaller path containing `\"` before writing \
         HKCU\\...\\Uninstall\\in.paintkiduakan.master\\UninstallString."
    );
}

// ===========================================================================
// S-2/A-1 — Printing commands have zero ACL enforcement
// ===========================================================================

/// S-2 (FIXED — inverted: pass = printing commands are ACL-gated).
///
/// Historical finding: `cmd_print_raw` / `cmd_print_receipt` /
/// `cmd_print_receipt_dev` had no `authorize()` call and were absent from
/// COMMAND_ACL. Current behavior: each calls `ipc_auth::authorize(...)` and
/// each has an ACL entry (receipt + dev = Cashier, raw = Stocker). This test
/// locks that gate in place so a future refactor cannot silently reopen it.
#[test]
fn poc_s2_cmd_print_raw_has_no_authorize_call() {
    let src = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/commands/printing.rs"),
    )
    .expect("must be able to read src/commands/printing.rs");
    let acl = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/security/ipc_auth.rs"),
    )
    .expect("must be able to read ipc_auth.rs");

    for cmd in &[
        "cmd_print_raw",
        "cmd_print_receipt",
        "cmd_print_receipt_dev",
    ] {
        assert!(
            src.contains(&format!("authorize(\"{cmd}\"")),
            "{cmd} must call authorize() — gate removed?"
        );
        assert!(
            acl.contains(&format!("name: \"{cmd}\"")),
            "{cmd} must be listed in COMMAND_ACL — entry removed?"
        );
    }
    // Least-privilege roles: receipt printing needs a cashier; raw pipe is
    // available to stocker for label work; neither is owner-only nor open.
    for (cmd, role) in &[
        ("cmd_print_receipt", "Role::Cashier"),
        ("cmd_print_receipt_dev", "Role::Cashier"),
        ("cmd_print_raw", "Role::Stocker"),
    ] {
        let idx = acl
            .find(&format!("name: \"{cmd}\""))
            .unwrap_or_else(|| panic!("{cmd} missing from COMMAND_ACL"));
        let window = &acl[idx..acl[idx..]
            .find('}')
            .map(|i| idx + i + 1)
            .unwrap_or(acl.len())];
        assert!(
            window.contains(role),
            "{cmd} must keep min_role {role}, got: {window}"
        );
    }

    eprintln!(
        "[S-2] FIXED: cmd_print_raw, cmd_print_receipt, cmd_print_receipt_dev \
         all call authorize() and are ACL-gated (Cashier/Cashier/Stocker)."
    );
}

// ===========================================================================
// S-1/R-9 — security::mod.rs::install is never called
// ===========================================================================

/// Reproduce S-1/R-9: statically verify that `security::mod.rs::install`
/// is never invoked from `lib.rs::run`, AND that 29+ security modules are
/// declared but most have no init/install that is actually called.
///
/// SEVERITY DOWNGRADE (verified 2026-08): this is NOT a privilege hole.
/// `security::install` only chains `ipc_auth::install`, which registers a
/// window-focus handler that refreshes `last_activity` (ipc_auth.rs:1010-1022).
/// ACL enforcement is per-command via `authorize()`, not via the builder, so
/// nothing is unguarded because of this. The only live consequence is that the
/// idle timeout does not reset on window focus — and it is already reset by
/// `touch_activity` (auth/commands.rs), `unlock`, `restore_from_recovery`, and
/// `lockout.rs`, all of which write `last_activity`. The focus handler is
/// therefore redundant dead code, not a missing control. Left unwired
/// deliberately: `security::install` takes an `&AppState` that lib.rs does not
/// bind (it constructs the state inline in `.manage(...)`), so wiring it is a
/// refactor rather than a one-line change, for zero security gain.
#[test]
fn poc_s1_security_install_is_intentionally_not_wired() {
    let lib_rs =
        std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs"))
            .expect("must be able to read src/lib.rs");

    let cleaned: String = lib_rs
        .lines()
        .map(|l| {
            if let Some(idx) = l.find("//") {
                &l[..idx]
            } else {
                l
            }
        })
        .collect::<Vec<_>>()
        .join("\n");

    assert!(
        !cleaned.contains("security::install("),
        "security::install( should NOT appear in lib.rs — if it does, the \
         hardening modules may now be wired. Current snippet:\n{cleaned}"
    );
    assert!(
        !cleaned.contains("security :: install("),
        "no whitespace-separated form of security::install should appear"
    );

    let security_mod_rs = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/security/mod.rs"),
    )
    .expect("must be able to read src/security/mod.rs");
    let pub_mods = security_mod_rs
        .lines()
        .filter(|l| l.trim_start().starts_with("pub mod "))
        .count();

    // Count modules that have `pub fn init` or `pub fn install`.
    let mut with_init = 0usize;
    let mut without_init: Vec<String> = vec![];
    for entry in std::fs::read_dir(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/security"))
        .unwrap()
        .flatten()
    {
        let p = entry.path();
        if p.extension().and_then(|x| x.to_str()) == Some("rs") {
            if let Ok(t) = std::fs::read_to_string(&p) {
                if t.contains("pub fn init(") || t.contains("pub fn install(") {
                    with_init += 1;
                } else {
                    without_init.push(p.file_name().unwrap().to_string_lossy().into_owned());
                }
            }
        }
    }

    eprintln!(
        "[S-1] security/ has {pub_mods} submodules declared ({with_init} with \
         init/install); security::install is never called from lib.rs. Modules \
         without init/install (or with init that is never wired): {} → \
         {without_init:?}",
        without_init.len()
    );

    assert!(pub_mods >= 25, "expected ≥25 security submodules");
    assert!(
        without_init.len() >= 20,
        "expected most security modules to have no init/install"
    );
}

// ===========================================================================
// S-5 — PDE commands have no authorize() call
// ===========================================================================

/// S-5 (FIXED — inverted: pass = PDE commands are Owner-gated).
///
/// Historical finding: pde.rs had no `authorize` import/call and the four
/// decoy/duress commands were absent from COMMAND_ACL. Current behavior:
/// `provision_decoy_db`, `change_decoy_pin`, `change_duress_pin`,
/// `get_pde_status` (plus `disable_pde`) each call
/// `ipc_auth::authorize(...)` with Owner-only ACL entries. This test locks
/// those gates in place.
#[test]
fn poc_s5_pde_commands_have_no_authorize() {
    let pde_rs = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/security/pde.rs"),
    )
    .expect("must be able to read pde.rs");

    assert!(
        pde_rs.contains("ipc_auth"),
        "pde.rs must reference ipc_auth (Owner gate)"
    );

    for fn_name in &[
        "provision_decoy_db",
        "change_decoy_pin",
        "change_duress_pin",
        "get_pde_status",
        "disable_pde",
    ] {
        assert!(
            pde_rs.contains(&format!("authorize(\"{fn_name}\"")),
            "{fn_name} must call authorize() — gate removed?"
        );
    }

    let acl = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/security/ipc_auth.rs"),
    )
    .unwrap();
    for cmd in &[
        "provision_decoy_db",
        "change_decoy_pin",
        "change_duress_pin",
        "get_pde_status",
        "disable_pde",
    ] {
        let idx = acl
            .find(&format!("name: \"{cmd}\""))
            .unwrap_or_else(|| panic!("{cmd} must be in COMMAND_ACL"));
        let window = &acl[idx..acl[idx..]
            .find('}')
            .map(|i| idx + i + 1)
            .unwrap_or(acl.len())];
        assert!(
            window.contains("Role::Owner"),
            "{cmd} must stay Owner-only, got: {window}"
        );
    }

    eprintln!(
        "[S-5] FIXED: PDE commands call authorize() and are Owner-only in \
         COMMAND_ACL (provision_decoy_db, change_decoy_pin, change_duress_pin, \
         get_pde_status, disable_pde)."
    );
}

// ===========================================================================
// S-6 — RoleGuard defaults to "owner" on null user
// ===========================================================================

/// S-6 (FIXED — this test is INVERTED: pass = vulnerability absent).
///
/// The old finding was that `roleGuard.tsx` resolved a null session user to
/// `"owner"`, so any null-user state satisfied every `minRole` gate. The
/// source now resolves a missing role to level `-1` (deny). This test reads
/// the real file instead of mirroring the old logic in Rust — the previous
/// version hardcoded the buggy behaviour and therefore passed forever.
#[test]
fn poc_s6_role_guard_null_user_is_denied() {
    let guard = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../src/lib/security/roleGuard.tsx"),
    )
    .expect("must be able to read src/lib/security/roleGuard.tsx");

    // The `?? "owner"` fallback must be gone.
    assert!(
        !guard.contains(r#"?? "owner""#),
        "roleGuard.tsx must not fall back to the owner role: {guard}"
    );

    // A missing/unknown role must resolve to -1 (below every real level).
    assert!(
        guard.contains("currentRole ? (ROLE_HIERARCHY[currentRole] ?? -1) : -1"),
        "null user must resolve to level -1 (deny), not an owner-level allow: {guard}"
    );
    assert!(
        guard.contains("ROLE_HIERARCHY[minRole] ?? -1"),
        "an unknown minRole must also resolve to -1"
    );

    // Behavioural mirror of the fixed expression: null user vs minRole=stocker
    // (the weakest gate) must still deny.
    let role_level = |r: Option<&str>| -> i32 {
        match r {
            Some("stocker") => 0,
            Some("cashier") => 1,
            Some("owner") => 2,
            Some(_) => -1, // unknown role → deny
            None => -1,    // null user  → deny
        }
    };
    let current_level = role_level(None);
    assert_eq!(current_level, -1, "null user must be level -1");
    for gate in ["stocker", "cashier", "owner"] {
        assert!(
            current_level < role_level(Some(gate)),
            "null user must NOT satisfy the {gate} gate"
        );
    }

    eprintln!(
        "[S-6] FIXED: roleGuard.tsx resolves a null session user to level -1, \
         which is below every minRole gate including `stocker`."
    );
}

// ===========================================================================
// R-3 — bare-name Command::new() enables PATH hijack
// ===========================================================================

/// R-3 (FIXED — inverted: pass = subprocess spawns avoid PATH hijack).
///
/// Historical finding: bare `Command::new("powershell" | "wmic" | ...)`
/// relied on PATH order, so a user-writable directory earlier on PATH could
/// supply the binary (CWE-426). Current behavior: every Windows/system tool
/// goes through `crate::sys_tool::resolve(...)` (absolute path from
/// SystemRoot / FHS locations), and `discover_printers` reuses the resolved
/// `lpstat` PathBuf (`Command::new(&lpstat)`).
///
/// Residual risk (reported, not asserted away): the macOS-only `codesign`
/// verification path still uses a bare `"codesign"` lookup (2 sites in
/// self_integrity.rs). macOS ships codesign in /usr/bin, but a hostile PATH
/// could still shadow it. Mapping `codesign` to `/usr/bin/codesign` in
/// `sys_tool::resolve` would close it.
#[test]
fn poc_r3_bare_command_new_in_security_paths() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut bare = vec![];
    let mut absolute = vec![];

    fn walk(dir: &std::path::Path, bare: &mut Vec<String>, absolute: &mut Vec<String>) {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, bare, absolute);
                } else if p.extension().and_then(|x| x.to_str()) == Some("rs") {
                    if let Ok(text) = std::fs::read_to_string(&p) {
                        for (lineno, line) in text.lines().enumerate() {
                            if line.trim_start().starts_with("//") {
                                continue; // doc/example comment, not a spawn
                            }
                            if let Some(idx) = line.find("Command::new(") {
                                // Safe: resolved absolute path, or a PathBuf
                                // variable cloned from resolve() (e.g. &lpstat).
                                if line.contains("sys_tool::resolve")
                                    || line.contains("Command::new(&")
                                {
                                    continue;
                                }
                                let after = &line[idx + "Command::new(".len()..];
                                let arg = after
                                    .split([',', ')'])
                                    .next()
                                    .unwrap_or("")
                                    .trim()
                                    .trim_matches('"');
                                let rel = p
                                    .strip_prefix(
                                        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src"),
                                    )
                                    .unwrap_or(&p)
                                    .display()
                                    .to_string();
                                let entry = format!("{rel}:{}", lineno + 1);
                                let is_abs = arg.starts_with('/')
                                    || arg.starts_with(r"\")
                                    || (arg.len() >= 2
                                        && arg.chars().nth(1).map(|c| c == ':').unwrap_or(false));
                                if is_abs {
                                    absolute.push(format!("{entry} → \"{arg}\""));
                                } else {
                                    bare.push(format!("{entry} → \"{arg}\""));
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    walk(&root, &mut bare, &mut absolute);

    eprintln!("[R-3] remaining bare Command::new sites: {bare:?}");

    // No Windows/system tool may be spawned by bare name anymore.
    let bare_lc = bare.join("\n").to_lowercase();
    for tool in &[
        "powershell",
        "wmic",
        "lpstat",
        "lpoptions",
        "net",
        "powercfg",
        "rundll32",
        "ps",
        "netstat",
        "ss",
        "defaults",
    ] {
        assert!(
            !bare_lc.contains(&format!("\"{tool}\"")),
            "bare Command::new(\"{tool}\") must stay routed via sys_tool::resolve; sites: {bare:?}"
        );
    }
    // The only accepted bare site is the macOS codesign verifier (residual).
    for site in &bare {
        assert!(
            site.to_lowercase().contains("codesign"),
            "unexpected new bare spawn (non-codesign): {site}"
        );
    }

    // Positive check: the resolver actually maps every tool it claims to.
    let resolver =
        std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/sys_tool.rs"))
            .expect("must read sys_tool.rs");
    for tool in &[
        "powershell",
        "wmic",
        "netstat",
        "lpstat",
        "lpoptions",
        "net",
        "powercfg",
        "rundll32",
    ] {
        assert!(
            resolver.contains(&format!("\"{tool}\"")),
            "sys_tool::resolve must keep mapping \"{tool}\" to an absolute path"
        );
    }
}

// ===========================================================================
// R-4/R-5 — self-integrity unconditionally sets `signed = true`
// ===========================================================================

/// R-4/R-5 (FIXED — inverted: pass = signature actually verified).
///
/// Historical finding: the Windows verifier hardcoded `let signed = true;`
/// after calling WinVerifyTrust, so an unsigned binary reported signed.
/// Current behavior derives `signed` from the real status
/// (`(status as u32) != TRUST_E_NOSIGNATURE`) and `trusted` from
/// `status == 0`, alongside a SHA-256 hash of the executable.
#[test]
fn poc_r4_self_integrity_signed_is_unconditional() {
    let src = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/security/self_integrity.rs"),
    )
    .expect("must read self_integrity.rs");

    assert!(
        !src.contains("let signed = true;"),
        "unconditional `let signed = true;` must stay gone"
    );
    assert!(
        src.contains("WinVerifyTrust"),
        "Windows path must call WinVerifyTrust"
    );
    assert!(
        src.contains("0x800B_0100") || src.contains("0x800B0100"),
        "verifier must distinguish TRUST_E_NOSIGNATURE (unsigned binary)"
    );
    assert!(
        src.contains("let signed = (status as u32)"),
        "signed must derive from the WinVerifyTrust status"
    );
    assert!(
        src.contains("let trusted = status == 0"),
        "trusted must require STATUS_SUCCESS, not mere presence of a signature"
    );
    assert!(
        src.contains("hash_own_exe") || src.contains("exe_hash"),
        "integrity report must still carry the executable hash"
    );
    // macOS path must gate signer extraction on a successful verify.
    assert!(
        src.contains("let signed = output.status.success()"),
        "macOS codesign path must derive signed from the verify exit status"
    );

    eprintln!(
        "[R-4] FIXED: signed/trusted derive from the real verifier status \
         (TRUST_E_NOSIGNATURE vs STATUS_SUCCESS); no unconditional signed=true."
    );
}

// ===========================================================================
// R-15 — machine salt derived from COMPUTERNAME/HOSTNAME env var
// ===========================================================================

/// R-15 (FIXED — inverted: pass = keystore is machine/user-bound).
///
/// Historical finding: the machine-salt module was inert (not declared in
/// `security/mod.rs`), so the keystore had no host binding. Current
/// behavior: `dpapi_keystore` IS declared and wired into
/// `commands::auth::open_keystore` — Windows DPAPI (user+machine-bound)
/// with app entropy, OS keyring elsewhere — and `app_paths` derives opaque
/// file names from SHA-256(APP_ENTROPY ‖ machine_id ‖ purpose) where
/// machine_id is kern.uuid / MachineGuid-or-COMPUTERNAME / /etc/machine-id.
#[test]
fn poc_r15_machine_salt_module_is_inert() {
    let security_mod_rs = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/security/mod.rs"),
    )
    .expect("must read security/mod.rs");
    assert!(
        security_mod_rs.contains("pub mod dpapi_keystore"),
        "dpapi_keystore must stay declared in security/mod.rs"
    );

    // The keystore open path must actually use the module.
    let ks = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/commands/auth/keystore.rs"),
    )
    .expect("must read auth/keystore.rs");
    assert!(
        ks.contains("dpapi_keystore::decrypt_keystore"),
        "open_keystore must decrypt via dpapi_keystore"
    );
    assert!(
        ks.contains("dpapi_keystore::is_sqlite_plaintext"),
        "open_keystore must detect plaintext legacy keystores"
    );

    // Machine binding: platform machine id feeds the opaque-name derivation.
    let paths = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/security/app_paths.rs"),
    )
    .expect("must read app_paths.rs");
    assert!(
        paths.contains("platform_machine_id"),
        "app_paths must derive names from a platform machine id"
    );
    assert!(
        paths.contains("COMPUTERNAME") && paths.contains("machine-id"),
        "machine id must cover Windows + Linux (+ kern.uuid on macOS)"
    );
    assert!(
        paths.contains("APP_ENTROPY") || paths.contains("obfstr!"),
        "derivation must mix in app entropy, not machine id alone"
    );

    eprintln!(
        "[R-15] FIXED: dpapi_keystore is declared and wired into open_keystore \
         (DPAPI/keyring-bound); file names derive from machine id + entropy."
    );
}

// ===========================================================================
// A-10 — Non-Windows keystore is plaintext SQLite
// ===========================================================================

/// A-10 (FIXED — inverted: pass = keystore at rest is encrypted).
///
/// Historical finding: `open_keystore` opened the sidecar SQLite file
/// directly, so a stolen keystore exposed pin_salt / pin_verifier /
/// pin_wrapped_dek in the clear. Current behavior
/// (`src/commands/auth/keystore.rs`): a plaintext legacy sidecar is REFUSED
/// outright, the stored blob is decrypted via `dpapi_keystore`, and SQLite
/// never opens the on-disk sidecar at all — the plaintext is deserialized
/// into an in-memory `Connection::open_in_memory` database.
#[test]
fn poc_a10_keystore_open_path_is_plaintext_sqlite() {
    // 1. dpapi_keystore is compiled in.
    let security_mod_rs = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/security/mod.rs"),
    )
    .expect("must read security/mod.rs");
    assert!(
        security_mod_rs.contains("pub mod dpapi_keystore"),
        "dpapi_keystore must stay declared in mod.rs"
    );

    // 2. open_keystore decrypts and refuses plaintext.
    let ks = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/commands/auth/keystore.rs"),
    )
    .expect("must read auth/keystore.rs");

    // The open path lives in the shared inner helper; the public entry
    // points must route through it so the guard cannot be bypassed.
    let open_keystore_start = ks
        .find("pub(crate) fn open_keystore(")
        .expect("open_keystore must exist");
    let open_keystore_end = ks[open_keystore_start..]
        .find("\n}\n")
        .map(|i| open_keystore_start + i + 2)
        .expect("end of open_keystore");
    let entry = &ks[open_keystore_start..open_keystore_end];
    assert!(
        entry.contains("open_keystore_inner(path, true)"),
        "open_keystore must delegate to open_keystore_inner — body:\n{entry}"
    );

    let read_only_start = ks
        .find("pub(crate) fn open_keystore_read_only")
        .expect("open_keystore_read_only must exist");
    let read_only_end = ks[read_only_start..]
        .find("\n}\n")
        .map(|i| read_only_start + i + 2)
        .expect("end of open_keystore_read_only");
    let read_only_entry = &ks[read_only_start..read_only_end];
    assert!(
        read_only_entry.contains("open_keystore_inner(path, false)"),
        "open_keystore_read_only must delegate to open_keystore_inner — body:\n{read_only_entry}"
    );

    let inner_start = ks
        .find("fn open_keystore_inner")
        .expect("open_keystore_inner must exist");
    let inner_end = ks[inner_start..]
        .find("\n}\n")
        .map(|i| inner_start + i + 2)
        .expect("end of open_keystore_inner");
    let body = &ks[inner_start..inner_end];

    assert!(
        body.contains("dpapi_keystore::decrypt_keystore"),
        "open_keystore must decrypt via dpapi_keystore — body:\n{body}"
    );
    assert!(
        body.contains("is_sqlite_plaintext"),
        "open_keystore must detect plaintext legacy keystores — body:\n{body}"
    );
    assert!(
        body.contains("refusing to open") || body.contains("not encrypted"),
        "plaintext keystore must be refused with an error, not opened"
    );
    assert!(
        body.contains("Connection::open_in_memory"),
        "SQLite must operate on an in-memory database — body:\n{body}"
    );
    assert!(
        !body.contains("Connection::open("),
        "SQLite must never open the on-disk sidecar path directly — body:\n{body}"
    );

    eprintln!(
        "[A-10] FIXED: open_keystore refuses plaintext sidecars, decrypts via \
         dpapi_keystore, and SQLite only ever runs in memory."
    );
}

// ===========================================================================
// S-16 — PdeSettingsCard + SecurityPolicyCard have no RoleGuard
// ===========================================================================

/// S-16 (FIXED — inverted: pass = PDE/safety UI is Owner-gated).
#[test]
fn poc_s16_pde_security_card_has_no_roleguard() {
    let sys = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../src/shell/routes/settings/SystemSettings.tsx"),
    )
    .expect("must read SystemSettings.tsx");

    // The aggregator must gate both cards at Owner level.
    let agg_start = sys
        .find("export function SecuritySettings")
        .expect("SecuritySettings must exist");
    let agg_end = sys[agg_start..]
        .find("function SecretField")
        .map(|i| agg_start + i)
        .expect("SecuritySettings body end");
    let agg = &sys[agg_start..agg_end];
    assert!(
        agg.contains("RoleGuard minRole=\"owner\""),
        "SecuritySettings must wrap PdeSettingsCard + SecurityPolicyCard in RoleGuard owner"
    );

    // Defense in depth: the IPC commands behind the cards stay Owner-only,
    // so even a future UI refactor cannot expose them to lesser roles.
    let acl = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/security/ipc_auth.rs"),
    )
    .expect("must read ipc_auth.rs");
    for cmd in &[
        "provision_decoy_db",
        "change_decoy_pin",
        "change_duress_pin",
        "disable_pde",
        "set_setting",
    ] {
        let idx = acl
            .find(&format!("name: \"{cmd}\""))
            .unwrap_or_else(|| panic!("{cmd} must be in COMMAND_ACL"));
        let window = &acl[idx..acl[idx..]
            .find('}')
            .map(|i| idx + i + 1)
            .unwrap_or(acl.len())];
        assert!(
            window.contains("Role::Owner"),
            "{cmd} must stay Owner-only, got: {window}"
        );
    }

    eprintln!(
        "[S-16] FIXED: SecuritySettings gates PDE + safety cards at Owner; \
         backing IPC commands (PDE set + set_setting) are Owner-only."
    );
}
