use super::{check_sql_drift_at, parse_frontend_invokes, RUST_SRC, SCHEMA_PATH};
use std::{fs, path::PathBuf};

struct Fixture(PathBuf);

impl Fixture {
    fn new(case: &str) -> Self {
        let root = std::env::temp_dir().join(format!("xtask-{case}-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        Self(root)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn arg_shape_keeps_invokes_across_utf8_comments() {
    let root = Fixture::new("arg-shape");
    fs::write(
        root.0.join("api.ts"),
        r#"invoke("cmd_first", /* § */ {});
           invoke("cmd_second", {});"#,
    )
    .unwrap();

    let calls = parse_frontend_invokes(&root.0).unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].cmd, "cmd_first");
    assert_eq!(calls[1].cmd, "cmd_second");
}

#[test]
fn sql_keeps_earlier_drift_and_ignores_unclosed_literal_at_eof() {
    let root = Fixture::new("sql");
    let schema = root.0.join(SCHEMA_PATH);
    fs::create_dir_all(schema.parent().unwrap()).unwrap();
    fs::write(schema, "CREATE TABLE items (\n id INTEGER\n);\n").unwrap();
    let commands = root.0.join(RUST_SRC);
    fs::create_dir_all(&commands).unwrap();
    fs::write(
        commands.join("items.rs"),
        r#"let sql = "INSERT INTO items (id, missing_a, missing_b) VALUES (?, ?, ?)";
           let unfinished = "UPDATE items SET unfinished = ?"#,
    )
    .unwrap();

    assert_eq!(check_sql_drift_at(&root.0), 2);
}
