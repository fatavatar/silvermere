//! This fork's own migrations, numbered apart from upstream's.
//!
//! The fork's first migrations (overlay records, overlay changes, text content) were
//! numbered 0003-0005 before jnfisher/silvermere 1.2.0 took those numbers for its own
//! (moderation and MajorMUD Plus). They are 1003-1005 now, so upstream's migrations keep the
//! numbers upstream gives them. A database migrated by an older build of this fork records
//! them as 3-5; [`renumber`] moves each such row to its new number, before the migrator runs,
//! when its checksum is the fork migration's. Upstream's 3-5 are then applied as new.

use sqlx::Row;

use crate::Result;
use crate::dialect::Dialect;
use crate::pool::Db;

/// Each fork migration that moved: (the number older builds of the fork gave it, its number now).
pub const MOVED: [(i64, i64); 3] = [(3, 1003), (4, 1004), (5, 1005)];

/// Moves the rows of [`MOVED`]'s migrations, as an older build of the fork recorded them, to
/// their numbers now; how many moved. A row whose checksum is not the fork migration's (an
/// upstream migration of that number) is left as it is.
pub(crate) async fn renumber(db: &Db) -> Result<u64> {
    let pool = db.pool();
    let exists = match db.dialect() {
        Dialect::Sqlite => {
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = '_sqlx_migrations'"
        }
        Dialect::Postgres => {
            "SELECT 1 FROM information_schema.tables \
             WHERE table_name = '_sqlx_migrations' AND table_schema = current_schema()"
        }
    };
    if sqlx::query(exists).fetch_optional(&pool).await?.is_none() {
        // a new database: the migrator numbers everything as it is now
        return Ok(0);
    }
    let old: Vec<String> = MOVED.iter().map(|(old, _)| old.to_string()).collect();
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT version, checksum FROM _sqlx_migrations WHERE version IN ({})",
        old.join(", ")
    )))
    .fetch_all(&pool)
    .await?;
    let migrator = db.dialect().migrator();
    let mut tx = pool.begin().await?;
    let mut moved = 0;
    for row in rows {
        let version: i64 = row.try_get("version")?;
        let checksum: Vec<u8> = row.try_get("checksum")?;
        let Some(&(_, new)) = MOVED.iter().find(|(old, _)| *old == version) else {
            continue;
        };
        let is_fork = migrator
            .iter()
            .any(|m| m.version == new && m.checksum.as_ref() == checksum.as_slice());
        if is_fork {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "UPDATE _sqlx_migrations SET version = {new} WHERE version = {version}"
            )))
            .execute(&mut *tx)
            .await?;
            tracing::info!(from = version, to = new, "renumbered a fork migration");
            moved += 1;
        }
    }
    tx.commit().await?;
    Ok(moved)
}
