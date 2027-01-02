//! Companion SQLite integration contract (`sqflite` / `drift` equivalent) (#2639).
//!
//! The core crate stays dependency-free; hosts bind a native SQLite adapter
//! (Android `SQLiteDatabase`, iOS `libsqlite3`, desktop bundled `sqlite3`).
//! Web is documented as `Unsupported` in [`sqlite_platform_policy`].
//!
//! Database files are placed inside the app-specific data directory resolved
//! by [`super::os_dirs::app_data_dir`] using [`resolve_database_path`].

use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A dynamically typed SQLite value.
#[derive(Clone, Debug, PartialEq)]
pub enum SqliteValue {
    Null,
    Integer(i64),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
}

impl SqliteValue {
    /// Returns `true` for [`SqliteValue::Null`].
    #[must_use]
    pub const fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }

    /// Returns the integer value when this is an [`SqliteValue::Integer`].
    #[must_use]
    pub const fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Integer(v) => Some(*v),
            _ => None,
        }
    }

    /// Returns the text value when this is an [`SqliteValue::Text`].
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Text(v) => Some(v),
            _ => None,
        }
    }
}

/// One result row ordered by column index.
pub type SqliteRow = Vec<SqliteValue>;

/// A versioned migration containing one or more SQL statements.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SqliteMigration {
    pub version: u32,
    pub statements: Vec<String>,
}

impl SqliteMigration {
    /// Creates a migration with a list of SQL statements.
    #[must_use]
    pub fn new(version: u32, statements: &[&str]) -> Self {
        Self {
            version,
            statements: statements.iter().map(|s| (*s).to_string()).collect(),
        }
    }

    /// Validates that the version is non-zero and every statement is non-empty.
    pub fn validate(&self) -> Result<(), SqliteError> {
        if self.version == 0 {
            return Err(SqliteError::InvalidMigration(
                "migration version must be greater than zero".to_string(),
            ));
        }
        if self.statements.is_empty() || self.statements.iter().any(|s| s.trim().is_empty()) {
            return Err(SqliteError::InvalidMigration(
                "migration must contain non-empty statements".to_string(),
            ));
        }
        Ok(())
    }
}

/// Errors reported by a SQLite backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SqliteError {
    /// SQLite is unavailable on this platform (for example Web).
    Unsupported,
    /// The database file path or name was invalid.
    InvalidPath(String),
    /// A migration definition or ordering was invalid.
    InvalidMigration(String),
    /// No database connection is open.
    NotOpen,
    /// Host backend returned an error description.
    Backend(String),
}

impl SqliteError {
    /// Returns `true` when SQLite is unsupported on this platform.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }
}

/// Platform storage policy for the SQLite companion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SqlitePlatform {
    Android,
    Ios,
    Desktop,
    Web,
}

/// How the SQLite companion stores databases on a platform.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SqliteStoragePolicy {
    /// Native SQLite file stored under the app data directory.
    AppDataFile,
    /// Platform has no supported SQLite binding.
    Unsupported,
}

/// Returns the storage policy for `platform`.
#[must_use]
pub const fn sqlite_platform_policy(platform: SqlitePlatform) -> SqliteStoragePolicy {
    match platform {
        SqlitePlatform::Android | SqlitePlatform::Ios | SqlitePlatform::Desktop => {
            SqliteStoragePolicy::AppDataFile
        }
        SqlitePlatform::Web => SqliteStoragePolicy::Unsupported,
    }
}

/// Validates a database file name (no separators or traversal) and resolves it
/// under `app_data_dir/ameui/`.
pub fn resolve_database_path(app_data_dir: &Path, file_name: &str) -> Result<PathBuf, SqliteError> {
    let name = file_name.trim();
    if name.is_empty()
        || name.contains('/')
        || name.contains('\\')
        || name == ".."
        || name.contains("..")
        || Path::new(name).is_absolute()
    {
        return Err(SqliteError::InvalidPath(format!(
            "invalid database file name: {file_name:?}"
        )));
    }
    if app_data_dir.as_os_str().is_empty() {
        return Err(SqliteError::InvalidPath(
            "app_data_dir must not be empty".to_string(),
        ));
    }
    Ok(app_data_dir.join("ameui").join(name))
}

/// Resolves a database path inside the platform app data directory.
pub fn resolve_app_database_path(file_name: &str) -> Result<PathBuf, SqliteError> {
    let base = super::os_dirs::app_data_dir()
        .ok_or_else(|| SqliteError::InvalidPath("app data directory is unavailable".to_string()))?;
    resolve_database_path(&base, file_name)
}

/// Host backend contract for local SQLite access.
///
/// Prepared statements are addressed by a backend-issued `u64` handle:
/// call [`SqliteBackend::prepare`], the [`SqliteBackend::execute_prepared`]
/// / [`SqliteBackend::query_prepared`], then [`SqliteBackend::finalize_prepared`].
pub trait SqliteBackend: Send + Sync {
    /// Opens the database file at `path`.
    fn open(&self, path: &Path) -> Result<(), SqliteError>;

    /// Closes the active database connection.
    fn close(&self) -> Result<(), SqliteError>;

    /// Executes a single DML statement and returns affected rows.
    fn execute(&self, sql: &str, params: &[SqliteValue]) -> Result<u64, SqliteError>;

    /// Runs a query and returns all rows.
    fn query(&self, sql: &str, params: &[SqliteValue]) -> Result<Vec<SqliteRow>, SqliteError>;

    /// Begins a transaction.
    fn begin_transaction(&self) -> Result<(), SqliteError>;

    /// Commits the active transaction.
    fn commit(&self) -> Result<(), SqliteError>;

    /// Rolls back the active transaction.
    fn rollback(&self) -> Result<(), SqliteError>;

    /// Compiles a prepared statement and returns its handle.
    fn prepare(&self, sql: &str) -> Result<u64, SqliteError>;

    /// Executes a prepared statement and returns affected rows.
    fn execute_prepared(&self, handle: u64, params: &[SqliteValue]) -> Result<u64, SqliteError>;

    /// Queries a prepared statement.
    fn query_prepared(
        &self,
        handle: u64,
        params: &[SqliteValue],
    ) -> Result<Vec<SqliteRow>, SqliteError>;

    /// Releases a prepared statement handle.
    fn finalize_prepared(&self, handle: u64) -> Result<(), SqliteError>;

    /// Returns the current `PRAGMA user_version`.
    fn schema_version(&self) -> Result<u32, SqliteError>;

    /// Sets `PRAGMA user_version`.
    fn set_schema_version(&self, version: u32) -> Result<(), SqliteError>;

    /// Applies pending migrations atomically and advances the schema version.
    ///
    /// Returns the number of migrations applied.
    fn run_migrations(&self, migrations: &[SqliteMigration]) -> Result<usize, SqliteError> {
        let mut sorted = migrations.to_vec();
        for migration in &sorted {
            migration.validate()?;
        }
        sorted.sort_by_key(|m| m.version);
        if sorted.windows(2).any(|w| w[0].version == w[1].version) {
            return Err(SqliteError::InvalidMigration(
                "migration versions must be unique".to_string(),
            ));
        }
        let current = self.schema_version()?;
        let pending: Vec<&SqliteMigration> =
            sorted.iter().filter(|m| m.version > current).collect();
        if pending.is_empty() {
            return Ok(0);
        }
        self.begin_transaction()?;
        for migration in &pending {
            for statement in &migration.statements {
                if let Err(err) = self.execute(statement, &[]) {
                    let _ = self.rollback();
                    return Err(err);
                }
            }
            if let Err(err) = self.set_schema_version(migration.version) {
                let _ = self.rollback();
                return Err(err);
            }
        }
        if let Err(err) = self.commit() {
            let _ = self.rollback();
            return Err(err);
        }
        Ok(pending.len())
    }
}

type HostSqliteBackend = Arc<dyn SqliteBackend>;

static HOST_SQLITE_BACKEND: std::sync::OnceLock<std::sync::Mutex<Option<HostSqliteBackend>>> =
    std::sync::OnceLock::new();

fn host_sqlite_slot() -> &'static std::sync::Mutex<Option<HostSqliteBackend>> {
    HOST_SQLITE_BACKEND.get_or_init(|| std::sync::Mutex::new(None))
}

fn host_sqlite_backend() -> Option<HostSqliteBackend> {
    let slot = host_sqlite_slot().lock().ok()?;
    slot.clone()
}

/// Registers the process-wide host SQLite backend.
pub fn register_host_sqlite_backend(backend: Option<Arc<dyn SqliteBackend>>) {
    if let Ok(mut slot) = host_sqlite_slot().lock() {
        *slot = backend;
    }
}

macro_rules! forward_sqlite {
    ($self:ident, $method:ident $(, $arg:expr)*) => {
        host_sqlite_backend().map_or(Err(SqliteError::Unsupported), |b| b.$method($($arg),*))
    };
}

/// Native SQLite backend forwarding to the registered host adapter.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeSqliteBackend;

impl SqliteBackend for NativeSqliteBackend {
    fn open(&self, path: &Path) -> Result<(), SqliteError> {
        forward_sqlite!(self, open, path)
    }

    fn close(&self) -> Result<(), SqliteError> {
        forward_sqlite!(self, close)
    }

    fn execute(&self, sql: &str, params: &[SqliteValue]) -> Result<u64, SqliteError> {
        forward_sqlite!(self, execute, sql, params)
    }

    fn query(&self, sql: &str, params: &[SqliteValue]) -> Result<Vec<SqliteRow>, SqliteError> {
        forward_sqlite!(self, query, sql, params)
    }

    fn begin_transaction(&self) -> Result<(), SqliteError> {
        forward_sqlite!(self, begin_transaction)
    }

    fn commit(&self) -> Result<(), SqliteError> {
        forward_sqlite!(self, commit)
    }

    fn rollback(&self) -> Result<(), SqliteError> {
        forward_sqlite!(self, rollback)
    }

    fn prepare(&self, sql: &str) -> Result<u64, SqliteError> {
        forward_sqlite!(self, prepare, sql)
    }

    fn execute_prepared(&self, handle: u64, params: &[SqliteValue]) -> Result<u64, SqliteError> {
        forward_sqlite!(self, execute_prepared, handle, params)
    }

    fn query_prepared(
        &self,
        handle: u64,
        params: &[SqliteValue],
    ) -> Result<Vec<SqliteRow>, SqliteError> {
        forward_sqlite!(self, query_prepared, handle, params)
    }

    fn finalize_prepared(&self, handle: u64) -> Result<(), SqliteError> {
        forward_sqlite!(self, finalize_prepared, handle)
    }

    fn schema_version(&self) -> Result<u32, SqliteError> {
        forward_sqlite!(self, schema_version)
    }

    fn set_schema_version(&self, version: u32) -> Result<(), SqliteError> {
        forward_sqlite!(self, set_schema_version, version)
    }
}

/// Default no-op SQLite backend returning `Unsupported`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopSqliteBackend;

impl SqliteBackend for NoopSqliteBackend {
    fn open(&self, _path: &Path) -> Result<(), SqliteError> {
        Err(SqliteError::Unsupported)
    }
    fn close(&self) -> Result<(), SqliteError> {
        Err(SqliteError::Unsupported)
    }
    fn execute(&self, _sql: &str, _params: &[SqliteValue]) -> Result<u64, SqliteError> {
        Err(SqliteError::Unsupported)
    }
    fn query(&self, _sql: &str, _params: &[SqliteValue]) -> Result<Vec<SqliteRow>, SqliteError> {
        Err(SqliteError::Unsupported)
    }
    fn begin_transaction(&self) -> Result<(), SqliteError> {
        Err(SqliteError::Unsupported)
    }
    fn commit(&self) -> Result<(), SqliteError> {
        Err(SqliteError::Unsupported)
    }
    fn rollback(&self) -> Result<(), SqliteError> {
        Err(SqliteError::Unsupported)
    }
    fn prepare(&self, _sql: &str) -> Result<u64, SqliteError> {
        Err(SqliteError::Unsupported)
    }
    fn execute_prepared(&self, _handle: u64, _params: &[SqliteValue]) -> Result<u64, SqliteError> {
        Err(SqliteError::Unsupported)
    }
    fn query_prepared(
        &self,
        _handle: u64,
        _params: &[SqliteValue],
    ) -> Result<Vec<SqliteRow>, SqliteError> {
        Err(SqliteError::Unsupported)
    }
    fn finalize_prepared(&self, _handle: u64) -> Result<(), SqliteError> {
        Err(SqliteError::Unsupported)
    }
    fn schema_version(&self) -> Result<u32, SqliteError> {
        Err(SqliteError::Unsupported)
    }
    fn set_schema_version(&self, _version: u32) -> Result<(), SqliteError> {
        Err(SqliteError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn validates_database_paths() {
        let base = Path::new("/data/app");
        assert_eq!(
            resolve_database_path(base, "app.db").unwrap(),
            base.join("ameui").join("app.db")
        );
        assert!(resolve_database_path(base, "../escape.db").is_err());
        assert!(resolve_database_path(base, "sub/dir.db").is_err());
        assert!(resolve_database_path(base, "").is_err());
        assert!(resolve_database_path(Path::new(""), "app.db").is_err());
    }

    #[test]
    fn platform_policy_documents_web_unsupported() {
        assert_eq!(
            sqlite_platform_policy(SqlitePlatform::Android),
            SqliteStoragePolicy::AppDataFile
        );
        assert_eq!(
            sqlite_platform_policy(SqlitePlatform::Ios),
            SqliteStoragePolicy::AppDataFile
        );
        assert_eq!(
            sqlite_platform_policy(SqlitePlatform::Desktop),
            SqliteStoragePolicy::AppDataFile
        );
        assert_eq!(
            sqlite_platform_policy(SqlitePlatform::Web),
            SqliteStoragePolicy::Unsupported
        );
    }

    #[test]
    fn noop_backend_is_unsupported() {
        let noop = NoopSqliteBackend;
        assert!(
            noop.open(Path::new("/tmp/a.db"))
                .unwrap_err()
                .is_unsupported()
        );
        assert!(noop.execute("DELETE FROM t", &[]).is_err());
        assert!(noop.schema_version().is_err());
    }

    #[test]
    fn migration_validation() {
        let ok = SqliteMigration::new(1, &["CREATE TABLE t (id INTEGER)"]);
        assert!(ok.validate().is_ok());
        assert!(SqliteMigration::new(0, &["SELECT 1"]).validate().is_err());
        assert!(SqliteMigration::new(1, &[]).validate().is_err());
        assert!(SqliteMigration::new(1, &["   "]).validate().is_err());
    }

    struct MemoryDb {
        version: Mutex<u32>,
        log: Mutex<Vec<String>>,
        fail_on: Mutex<Option<String>>,
    }

    impl SqliteBackend for MemoryDb {
        fn open(&self, _path: &Path) -> Result<(), SqliteError> {
            Ok(())
        }
        fn close(&self) -> Result<(), SqliteError> {
            Ok(())
        }
        fn execute(&self, sql: &str, _params: &[SqliteValue]) -> Result<u64, SqliteError> {
            if self.fail_on.lock().unwrap().as_deref() == Some(sql) {
                return Err(SqliteError::Backend("boom".to_string()));
            }
            self.log.lock().unwrap().push(sql.to_string());
            Ok(1)
        }
        fn query(
            &self,
            _sql: &str,
            _params: &[SqliteValue],
        ) -> Result<Vec<SqliteRow>, SqliteError> {
            Ok(vec![vec![SqliteValue::Integer(
                self.schema_version()? as i64
            )]])
        }
        fn begin_transaction(&self) -> Result<(), SqliteError> {
            self.log.lock().unwrap().push("BEGIN".to_string());
            Ok(())
        }
        fn commit(&self) -> Result<(), SqliteError> {
            self.log.lock().unwrap().push("COMMIT".to_string());
            Ok(())
        }
        fn rollback(&self) -> Result<(), SqliteError> {
            self.log.lock().unwrap().push("ROLLBACK".to_string());
            Ok(())
        }
        fn prepare(&self, _sql: &str) -> Result<u64, SqliteError> {
            Ok(1)
        }
        fn execute_prepared(
            &self,
            _handle: u64,
            _params: &[SqliteValue],
        ) -> Result<u64, SqliteError> {
            Ok(1)
        }
        fn query_prepared(
            &self,
            _handle: u64,
            _params: &[SqliteValue],
        ) -> Result<Vec<SqliteRow>, SqliteError> {
            Ok(vec![])
        }
        fn finalize_prepared(&self, _handle: u64) -> Result<(), SqliteError> {
            Ok(())
        }
        fn schema_version(&self) -> Result<u32, SqliteError> {
            Ok(*self.version.lock().unwrap())
        }
        fn set_schema_version(&self, version: u32) -> Result<(), SqliteError> {
            *self.version.lock().unwrap() = version;
            Ok(())
        }
    }

    #[test]
    fn migrations_apply_in_order_and_skip_applied() {
        let db = MemoryDb {
            version: Mutex::new(0),
            log: Mutex::new(Vec::new()),
            fail_on: Mutex::new(None),
        };
        let migrations = vec![
            SqliteMigration::new(2, &["CREATE TABLE b (id INTEGER)"]),
            SqliteMigration::new(1, &["CREATE TABLE a (id INTEGER)"]),
        ];
        assert_eq!(db.run_migrations(&migrations).unwrap(), 2);
        assert_eq!(db.schema_version().unwrap(), 2);
        let log = db.log.lock().unwrap().clone();
        assert_eq!(log[0], "BEGIN");
        assert_eq!(log[1], "CREATE TABLE a (id INTEGER)");
        assert_eq!(log[2], "CREATE TABLE b (id INTEGER)");
        assert_eq!(log[3], "COMMIT");
        assert_eq!(db.run_migrations(&migrations).unwrap(), 0);
    }

    #[test]
    fn migration_failure_rolls_back() {
        let db = MemoryDb {
            version: Mutex::new(0),
            log: Mutex::new(Vec::new()),
            fail_on: Mutex::new(Some("BAD".to_string())),
        };
        let migrations = vec![SqliteMigration::new(1, &["GOOD", "BAD"])];
        assert!(db.run_migrations(&migrations).is_err());
        let log = db.log.lock().unwrap().clone();
        assert!(log.contains(&"ROLLBACK".to_string()));
        assert_eq!(db.schema_version().unwrap(), 0);
    }

    #[test]
    fn duplicate_migration_versions_rejected() {
        let db = MemoryDb {
            version: Mutex::new(0),
            log: Mutex::new(Vec::new()),
            fail_on: Mutex::new(None),
        };
        let migrations = vec![
            SqliteMigration::new(1, &["A"]),
            SqliteMigration::new(1, &["B"]),
        ];
        assert!(matches!(
            db.run_migrations(&migrations),
            Err(SqliteError::InvalidMigration(_))
        ));
    }

    #[test]
    fn host_backend_forwards_and_clears() {
        register_host_sqlite_backend(Some(Arc::new(MemoryDb {
            version: Mutex::new(3),
            log: Mutex::new(Vec::new()),
            fail_on: Mutex::new(None),
        })));
        let native = NativeSqliteBackend;
        assert_eq!(native.schema_version().unwrap(), 3);
        register_host_sqlite_backend(None);
        assert!(native.schema_version().is_err());
    }
}
