use rusqlite::Connection;
use std::sync::OnceLock;

fn register_sqlite_vec() {
    static REGISTERED: OnceLock<()> = OnceLock::new();
    REGISTERED.get_or_init(|| {
        type ExtensionInit = unsafe extern "C" fn(
            *mut rusqlite::ffi::sqlite3,
            *mut *mut std::ffi::c_char,
            *const rusqlite::ffi::sqlite3_api_routines,
        ) -> std::ffi::c_int;
        let init = unsafe {
            std::mem::transmute::<*const (), ExtensionInit>(
                sqlite_vec::sqlite3_vec_init as *const (),
            )
        };
        let rc = unsafe { rusqlite::ffi::sqlite3_auto_extension(Some(init)) };
        assert_eq!(rc, rusqlite::ffi::SQLITE_OK);
    });
}

#[test]
fn sqlite_compileoption_reports_fts5_disabled() {
    let connection = Connection::open_in_memory().unwrap();
    let enabled: i64 = connection
        .query_row(
            "SELECT sqlite_compileoption_used('ENABLE_FTS5')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(enabled, 0);

    let fts5_result =
        connection.execute_batch("CREATE VIRTUAL TABLE probe_fts USING fts5(content)");
    assert!(fts5_result.is_err());
}

#[test]
fn sqlite_vec_extension_remains_enabled_without_fts5() {
    register_sqlite_vec();
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(
            "CREATE VIRTUAL TABLE probe_vec USING vec0(skill_id INTEGER PRIMARY KEY, embedding float[2] distance_metric=cosine);",
        )
        .unwrap();

    let embedding = [0.6_f32, 0.8_f32]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect::<Vec<u8>>();
    connection
        .execute(
            "INSERT INTO probe_vec(skill_id, embedding) VALUES (?1, ?2)",
            rusqlite::params![1_i64, embedding],
        )
        .unwrap();

    let version: String = connection
        .query_row("SELECT vec_version()", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, "v0.1.9");

    let count: i64 = connection
        .query_row("SELECT count(*) FROM probe_vec", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 1);
}
