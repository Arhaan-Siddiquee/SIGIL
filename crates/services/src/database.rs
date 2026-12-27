use super::*;
use rusqlite::{
    Connection, OpenFlags,
    hooks::{AuthAction, AuthContext, Authorization as Decision},
    limits::Limit,
    types::ValueRef,
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
const PAGE: usize = 25;

pub(super) fn query(req: &Request, code: u32, stop: &Arc<AtomicBool>) -> Result<Output, String> {
    let write = code % 10 == 3;
    let sql = match code {
        101 => {
            "SELECT type,name,tbl_name,sql FROM sqlite_schema WHERE name NOT LIKE 'sqlite_%' ORDER BY type,name"
        }
        111 => {
            "SELECT table_schema,table_name,column_name,data_type FROM information_schema.columns WHERE table_schema NOT IN ('information_schema','pg_catalog') ORDER BY table_schema,table_name,ordinal_position"
        }
        _ => req.get("sql").trim().trim_end_matches(';').trim(),
    };
    if sql.is_empty() || sql.contains([';', '\\', '\0']) || sql.contains("--") || sql.contains("/*")
    {
        return Err("Enter one SQL statement, without comments or backslash commands".into());
    }
    let keyword = sql
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_uppercase();
    if write {
        if !matches!(
            keyword.as_str(),
            "CREATE" | "DROP" | "ALTER" | "INSERT" | "UPDATE" | "DELETE" | "REPLACE" | "TRUNCATE"
        ) {
            return Err("Only explicit DDL or DML writes are accepted".into());
        }
    } else if !matches!(keyword.as_str(), "SELECT" | "WITH" | "VALUES") {
        return Err("Read mode accepts SELECT, WITH or VALUES".into());
    }
    let query = if write {
        sql.to_owned()
    } else {
        format!(
            "SELECT * FROM ({sql}) AS page_source LIMIT {} OFFSET {}",
            PAGE + 1,
            req.page.saturating_mul(PAGE)
        )
    };
    let mut result = if code < 110 {
        sqlite(req, &query, write, stop)?
    } else {
        postgres(req, &query, write, stop)?
    };
    if !write {
        result.more = result.rows.len() > PAGE;
        result.rows.truncate(PAGE);
        result.text = format!("Page {} · {} rows", req.page + 1, result.rows.len());
    }
    Ok(result)
}

fn sqlite(req: &Request, sql: &str, write: bool, stop: &Arc<AtomicBool>) -> Result<Output, String> {
    let path = checked(&req.root, Path::new(req.get("path")))?;
    if path.exists() && !path.is_file() {
        return Err("Choose a regular SQLite file".into());
    }
    if !path.exists()
        && !matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("db" | "sqlite" | "sqlite3")
        )
    {
        return Err("New databases require a .sqlite, .sqlite3 or .db suffix".into());
    }
    let flags = if write {
        OpenFlags::SQLITE_OPEN_CREATE | OpenFlags::SQLITE_OPEN_READ_WRITE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    let mut db = Connection::open_with_flags(path, flags | OpenFlags::SQLITE_OPEN_NO_MUTEX)
        .map_err(stringify)?;
    db.busy_timeout(Duration::from_millis(500))
        .map_err(stringify)?;
    db.set_limit(Limit::SQLITE_LIMIT_LENGTH, 4 * 1024 * 1024)
        .map_err(stringify)?;
    db.set_limit(Limit::SQLITE_LIMIT_COLUMN, 128)
        .map_err(stringify)?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON;")
        .map_err(stringify)?;
    if !write {
        db.execute_batch("PRAGMA query_only=ON;")
            .map_err(stringify)?;
    }
    let cancelled = stop.clone();
    let start = Instant::now();
    db.progress_handler(
        1000,
        Some(move || {
            cancelled.load(Ordering::Acquire) || start.elapsed() > Duration::from_secs(15)
        }),
    )
    .map_err(stringify)?;
    db.authorizer(Some(|ctx: AuthContext<'_>| match ctx.action {
        AuthAction::Attach { .. }
        | AuthAction::Detach { .. }
        | AuthAction::Pragma { .. }
        | AuthAction::CreateVtable { .. }
        | AuthAction::DropVtable { .. } => Decision::Deny,
        AuthAction::Function { function_name }
            if function_name.eq_ignore_ascii_case("load_extension") =>
        {
            Decision::Deny
        }
        _ => Decision::Allow,
    }))
    .map_err(stringify)?;
    if write {
        let tx = db.unchecked_transaction().map_err(stringify)?;
        let changed = tx.execute(sql, []).map_err(stringify)?;
        if stop.load(Ordering::Acquire) {
            return Err("Cancelled".into());
        }
        tx.commit().map_err(stringify)?;
        return Ok(Output {
            text: format!("Transaction committed · {changed} rows affected"),
            ..Default::default()
        });
    }
    let mut stmt = db.prepare(sql).map_err(stringify)?;
    if !stmt.readonly() {
        return Err("Read mode cannot change this database".into());
    }
    let columns: Vec<String> = stmt.column_names().map(|s| s.to_string()).collect();
    let mut cursor = stmt.query([]).map_err(stringify)?;
    let mut out = Output {
        columns,
        ..Default::default()
    };
    let mut bytes = 0;
    while let Some(row) = cursor.next().map_err(stringify)? {
        let mut cells = Vec::new();
        for col in 0..out.columns.len() {
            let cell = match row.get_ref(col).map_err(stringify)? {
                ValueRef::Null => "NULL".into(),
                ValueRef::Integer(n) => n.to_string(),
                ValueRef::Real(n) => n.to_string(),
                ValueRef::Text(v) if v.len() > 16384 => format!(
                    "{} … ({} bytes)",
                    String::from_utf8_lossy(&v[..16384]),
                    v.len()
                ),
                ValueRef::Text(v) => String::from_utf8_lossy(v).into_owned(),
                ValueRef::Blob(v) => format!("BLOB · {} bytes", v.len()),
            };
            bytes += cell.len();
            if bytes > 2 * 1024 * 1024 {
                return Err("Page exceeds 2 MiB. Select fewer columns.".into());
            }
            cells.push(cell);
        }
        out.rows.push(cells);
    }
    Ok(out)
}

fn postgres(req: &Request, sql: &str, write: bool, stop: &AtomicBool) -> Result<Output, String> {
    let host = req.get("host");
    let user = req.get("user");
    let db = req.get("database");
    let port = req.get("port");
    if [host, user, db].iter().any(|s| {
        s.is_empty() || s.contains(['=', '\n', '\r']) || s.contains("://") || s.starts_with('-')
    }) || port.parse::<u16>().map_or(true, |n| n == 0)
    {
        return Err(
            "Provide host, port, database and role. Configure credentials externally for psql."
                .into(),
        );
    }
    let command = if write {
        format!("BEGIN;\nSET LOCAL statement_timeout='15s';\n{sql};\nCOMMIT;\n")
    } else {
        format!(
            "BEGIN READ ONLY;\nSET LOCAL statement_timeout='15s';\nSELECT COALESCE(json_agg(row_to_json(page)), '[]'::json) FROM ({sql}) AS page;\nCOMMIT;\n"
        )
    };
    let mut cmd = std::process::Command::new("psql");
    cmd.args([
        "-X",
        "-w",
        "-t",
        "-q",
        "-A",
        "-v",
        "ON_ERROR_STOP=1",
        "-h",
        host,
        "-p",
        port,
        "-U",
        user,
        "-d",
        db,
    ])
    .env("PGCONNECT_TIMEOUT", "5")
    .env("PGCLIENTENCODING", "UTF8");
    if !host.starts_with('/') && !matches!(host, "127.0.0.1" | "localhost" | "::1") {
        cmd.env("PGSSLMODE", "verify-full");
    }
    let res = host::capture(cmd, command.as_bytes(), stop, 25)?;
    if !res.success {
        return Err(res.stderr);
    }
    if write {
        return Ok(Output {
            text: "PostgreSQL transaction committed".into(),
            ..Default::default()
        });
    }
    let values: Vec<BTreeMap<String, serde_json::Value>> =
        serde_json::from_str(&res.stdout).map_err(stringify)?;
    let mut out = Output::default();
    if let Some(first) = values.first() {
        out.columns = first.keys().cloned().collect()
    }
    for row in values {
        out.rows.push(
            row.values()
                .map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned))
                .collect(),
        );
    }
    Ok(out)
}
