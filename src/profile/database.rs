//! Floe's own SQLite indexes only ever run in memory after migration.
//! Keep imported history out of login metadata reads and writes.
use super::*;
use rusqlite::{Connection, OpenFlags};

pub const LIMIT: u64 = 256 * 1024 * 1024;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub fn logins(history: &Path) -> PathBuf {
    let mut name = history.as_os_str().to_owned();
    name.push(".logins");
    name.into()
}

fn memory() -> Result<Connection> {
    let db = Connection::open_in_memory()?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY;")?;
    Ok(db)
}

fn create(metadata: bool) -> Result<Connection> {
    let db = memory()?;
    db.execute_batch(if metadata {
        "CREATE TABLE never_save(origin TEXT PRIMARY KEY);
         CREATE TABLE accounts(origin TEXT, username TEXT, UNIQUE(origin,username));"
    } else {
        "CREATE TABLE history(url TEXT UNIQUE, title TEXT);"
    })?;
    Ok(db)
}

pub fn load(profile: &Profile, path: &Path) -> Result<Connection> {
    match profile.read(path, LIMIT) {
        Ok(data) => {
            let mut db = memory()?;
            db.deserialize_read_exact("main", &data[..], data.len(), false)?;
            Ok(db)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            create(purpose(path)?.ends_with(".logins"))
        }
        Err(e) => Err(e.into()),
    }
}

pub fn save(profile: &Profile, path: &Path, db: &mut Connection) -> Result<()> {
    let data = db.serialize("main")?;
    if data.len() as u64 > LIMIT {
        return Err(invalid().into());
    }
    Ok(profile.write(path, &data)?)
}

pub(super) fn is_corrupt(e: &(dyn std::error::Error + 'static)) -> bool {
    use rusqlite::ErrorCode::{ConstraintViolation, DatabaseCorrupt, NotADatabase, TooBig};
    e.downcast_ref::<io::Error>()
        .is_some_and(|e| e.kind() == io::ErrorKind::InvalidData)
        || matches!(
            e.downcast_ref::<rusqlite::Error>()
                .and_then(|e| e.sqlite_error_code()),
            Some(DatabaseCorrupt | NotADatabase | ConstraintViolation | TooBig)
        )
        || matches!(
            e.downcast_ref::<rusqlite::Error>(),
            Some(
                rusqlite::Error::SqlInputError { .. }
                    | rusqlite::Error::InvalidColumnType(..)
                    | rusqlite::Error::FromSqlConversionFailure(..)
            )
        )
}

pub(super) fn migrate(profile: &Profile, path: &Path) -> Result<()> {
    // Let SQLite recover a hot journal or checkpoint a WAL before replacing
    // the original. Never discard a sidecar that could hold committed rows.
    for suffix in ["-journal", "-wal", "-shm"] {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        match storage::open_regular(Path::new(&name), u64::MAX) {
            Ok(file) if file.metadata()?.len() > LIMIT => return Err(invalid().into()),
            Ok(_) => (),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
    }
    let old = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    old.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY;")?;
    let mode: String = old.query_row("PRAGMA journal_mode=DELETE", [], |r| r.get(0))?;
    if mode != "delete" {
        return Err(invalid().into());
    }
    old.execute_batch("PRAGMA query_only=ON; BEGIN;")?;
    let check: String = old.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
    if check != "ok" {
        return Err(invalid().into());
    }
    // An unrecognized schema must never be replaced by an empty index.
    if old.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table'
            AND name NOT IN ('history','accounts','never_save') AND name NOT LIKE 'sqlite_%')",
        [],
        |row| row.get::<_, bool>(0),
    )? {
        return Err(invalid().into());
    }
    let mut history = create(false)?;
    let mut metadata = create(true)?;
    // Rebuild both databases so even free pages cannot mix the two stores.
    for (table, columns, target) in [
        ("history", "url,title", &history),
        ("accounts", "origin,username", &metadata),
        ("never_save", "origin", &metadata),
    ] {
        if !old.table_exists(None, table)? {
            continue;
        }
        let mut rows = old.prepare(&format!("SELECT {columns} FROM {table} ORDER BY rowid"))?;
        let mut rows = rows.query([])?;
        let values = if table == "never_save" { "?1" } else { "?1,?2" };
        let mut insert = target.prepare(&format!("INSERT INTO {table} VALUES({values})"))?;
        while let Some(row) = rows.next()? {
            let first = row.get::<_, String>(0)?;
            if table == "never_save" {
                insert.execute([first])?;
            } else {
                insert.execute([first, row.get::<_, String>(1)?])?;
            }
        }
    }
    old.execute_batch("COMMIT;")?;
    old.close().map_err(|(_, e)| e)?;
    // Publish metadata first. Until the final rename the source still holds
    // both tables, so an interrupted conversion is safe to run again.
    let index = logins(path);
    if index.try_exists()? {
        // On retry only reuse the authenticated image from this conversion.
        // A conflicting index may be the only mapping to native passwords.
        let bytes = storage::read(&index, LIMIT + OVERHEAD)?;
        let previous = profile.open(purpose(&index)?, &bytes)?;
        if previous[..] != metadata.serialize("main")?[..] {
            return Err(invalid().into());
        }
    } else {
        save(profile, &index, &mut metadata)?;
    }
    save(profile, path, &mut history)
}
