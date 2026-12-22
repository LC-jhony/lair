use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use serde::Serialize;
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    sync::{Mutex, Notify},
};

use crate::services;

/// The services that speak a database protocol.
pub const CONNECTION_KINDS: [&str; 4] = ["postgres", "mysql", "mariadb", "mongodb"];

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Connection {
    pub id: String,
    pub name: String,
    pub engine: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub installed: bool,
    pub running: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DatabaseInfo {
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// Output of statements that return no rows (CREATE, INSERT...).
    pub message: String,
    /// The result was cut at the row or size limit: there was more.
    pub truncated: bool,
}

impl QueryResult {
    /// A result with no table: a message for the panel.
    fn message(message: impl Into<String>) -> Self {
        Self {
            columns: Vec::new(),
            rows: Vec::new(),
            message: message.into(),
            truncated: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Column {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub primary: bool,
    /// "table.column" when this column is a foreign key.
    pub references: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Table {
    pub name: String,
    pub columns: Vec<Column>,
}

fn port_of(registry: &services::Registry, kind: &services::Kind) -> u16 {
    registry
        .get(kind.id)
        .map(|entry| entry.port)
        .filter(|port| *port != 0)
        .unwrap_or(kind.port)
}

fn version_of(registry: &services::Registry, id: &str) -> Option<String> {
    registry
        .get(id)
        .map(|entry| entry.version.clone())
        .filter(|version| !version.is_empty())
}

/// Every database-capable service, installed or not.
pub fn connections(
    registry: &services::Registry,
    data_dir: &Path,
    running: &BTreeSet<String>,
) -> Vec<Connection> {
    services::KINDS
        .iter()
        .filter(|kind| CONNECTION_KINDS.contains(&kind.id))
        .map(|kind| {
            let installed = version_of(registry, kind.id)
                .and_then(|version| services::runtime_dir(data_dir, kind.id, &version))
                .map(|dir| dir.exists())
                .unwrap_or(false);

            Connection {
                id: kind.id.to_string(),
                name: kind.name.to_string(),
                engine: kind.id.to_string(),
                host: "127.0.0.1".to_string(),
                port: port_of(registry, kind),
                user: if kind.id == "postgres" {
                    "postgres".to_string()
                } else {
                    "root".to_string()
                },
                installed,
                running: running.contains(kind.id),
            }
        })
        .collect()
}

/// Where a database client and server live for `id`.
fn install_dir(
    registry: &services::Registry,
    data_dir: &Path,
    id: &str,
) -> Result<PathBuf, String> {
    let kind = services::kind(id).ok_or_else(|| format!("unknown service {id:?}"))?;
    let version = version_of(registry, id).ok_or_else(|| format!("install {} first", kind.name))?;

    services::runtime_dir(data_dir, id, &version)
        .ok_or_else(|| format!("invalid version {version:?}"))
}

/// A database name Lair will quote into SQL and pass to a client: letters
/// (any language), digits, `_`, `-`, `.` and spaces. Quotes, semicolons and
/// control characters are out: they would break the identifier or the command.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 63
        && name.trim() == name
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ' '))
}

/// The queries in flight, so the panel can cancel them.
static RUNNING: Mutex<Vec<(u64, Arc<Notify>)>> = Mutex::const_new(Vec::new());
static NEXT: AtomicU64 = AtomicU64::new(1);

/// No query runs forever: the panel can cancel it sooner, and one that hangs
/// (a lock, a huge table) stops after this.
const QUERY_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// What one result keeps: rows are sent to the webview as JSON, so a
/// `SELECT *` on a huge table would freeze it or run the machine out of memory.
const MAX_ROWS: usize = 10_000;
const MAX_OUTPUT: usize = 8 * 1024 * 1024;

/// What a client left when it finished.
struct Collected {
    stdout: String,
    stderr: String,
    ok: bool,
    /// The output was cut at the limit (the client was stopped).
    truncated: bool,
}

enum Outcome {
    Exited(std::process::ExitStatus),
    Cancelled,
    TimedOut,
}

/// Asks every query in flight to stop (the panel's Cancel button).
pub async fn cancel() {
    let running: Vec<Arc<Notify>> = RUNNING
        .lock()
        .await
        .iter()
        .map(|(_, notify)| notify.clone())
        .collect();

    for notify in running {
        notify.notify_one();
    }
}

/// Reads a pipe to its end, keeping at most `limit` bytes: past it the pipe
/// is dropped (the client's next write fails and it stops) and the rest is
/// discarded. Returns the kept text and whether it was cut.
async fn read_capped(
    mut stream: impl AsyncRead + Unpin,
    limit: Option<usize>,
) -> std::io::Result<(String, bool)> {
    let mut kept = Vec::new();
    let mut buffer = [0u8; 64 * 1024];

    loop {
        let read = stream.read(&mut buffer).await?;

        if read == 0 {
            break;
        }

        match limit {
            Some(limit) if kept.len() + read > limit => {
                let room = limit.saturating_sub(kept.len());
                kept.extend_from_slice(&buffer[..room]);
                return Ok((String::from_utf8_lossy(&kept).to_string(), true));
            }
            _ => kept.extend_from_slice(&buffer[..read]),
        }
    }

    Ok((String::from_utf8_lossy(&kept).to_string(), false))
}

/// Runs a client with a timeout, a cancellable handle and an optional cap on
/// the output it keeps.
async fn run_collecting(
    program: &Path,
    args: &[String],
    limit: Option<usize>,
) -> Result<Collected, String> {
    let mut child = tokio::process::Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| format!("{}: {error}", program.display()))?;

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "the client has no stdout".to_string())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "the client has no stderr".to_string())?;
    let out = tokio::spawn(read_capped(stdout, limit));
    let err = tokio::spawn(read_capped(stderr, None));

    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let notify = Arc::new(Notify::new());
    RUNNING.lock().await.push((id, notify.clone()));

    let outcome = tokio::select! {
        waited = child.wait() => waited
            .map(Outcome::Exited)
            .map_err(|error| error.to_string()),
        _ = notify.notified() => {
            let _ = child.start_kill();
            let _ = child.wait().await;
            Ok(Outcome::Cancelled)
        }
        _ = tokio::time::sleep(QUERY_TIMEOUT) => {
            let _ = child.start_kill();
            let _ = child.wait().await;
            Ok(Outcome::TimedOut)
        }
    };

    RUNNING
        .lock()
        .await
        .retain(|(running, _)| *running != id);

    let (stdout, truncated) = out
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())?;
    let (stderr, _) = err
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())?;

    match outcome? {
        Outcome::Exited(status) => Ok(Collected {
            stdout,
            stderr,
            ok: status.success(),
            truncated,
        }),
        Outcome::Cancelled => Err("the query was cancelled".to_string()),
        Outcome::TimedOut => Err(format!(
            "the query ran for more than {} seconds",
            QUERY_TIMEOUT.as_secs()
        )),
    }
}

/// Serializes the clients of one connection: a query and a tables refresh (or
/// two windows) would otherwise interleave on the same server.
async fn connection(id: &str) -> tokio::sync::OwnedMutexGuard<()> {
    static LOCKS: Mutex<Vec<(String, Arc<tokio::sync::Mutex<()>>)>> = Mutex::const_new(Vec::new());

    let mutex = {
        let mut locks = LOCKS.lock().await;

        match locks.iter().find(|(name, _)| name == id) {
            Some((_, mutex)) => mutex.clone(),
            None => {
                let mutex = Arc::new(tokio::sync::Mutex::new(()));
                locks.push((id.to_string(), mutex.clone()));
                mutex
            }
        }
    };

    mutex.lock_owned().await
}

async fn run(program: &Path, args: &[String]) -> Result<String, String> {
    let collected = run_collecting(program, args, None).await?;

    if !collected.ok {
        return Err(collected.stderr.trim().to_string());
    }

    Ok(collected.stdout)
}

fn client(dir: &Path, data_dir: &Path, names: &[&str]) -> Result<PathBuf, String> {
    for name in names {
        if let Some(found) = services::find_binary(dir, name) {
            return Ok(found);
        }

        // Clients installed with Lair's npm (mongosh) live in its Node runtime.
        if let Some(found) = services::find_binary(&data_dir.join("runtimes").join("node"), name)
        {
            return Ok(found);
        }

        // A system-wide client (mongosh from npm, mysql-client…) works too.
        if let Some(found) = find_in_path(name) {
            return Ok(found);
        }
    }

    Err(if names.contains(&"mongosh") {
        "MongoDB ships no shell: install mongosh (npm i -g mongosh) to browse its databases"
            .to_string()
    } else {
        format!(
            "none of {} was found in {} or PATH",
            names.join(", "),
            dir.display()
        )
    })
}

/// First `name` executable in `PATH`.
fn find_in_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;

    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

/// Runs a mongosh script against the local server (`database` may be empty).
async fn mongo(
    dir: &Path,
    data_dir: &Path,
    port: &str,
    database: &str,
    script: &str,
) -> Result<String, String> {
    let shell = client(dir, data_dir, &["mongosh", "mongo"])?;
    let url = if database.is_empty() {
        format!("mongodb://127.0.0.1:{port}")
    } else {
        format!("mongodb://127.0.0.1:{port}/{database}")
    };

    run(&shell, &[url, "--quiet".into(), "--eval".into(), script.into()]).await
}

/// One document value as a table cell.
fn mongo_cell(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Null => String::new(),
        serde_json::Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// Turns mongosh's EJSON output into columns and rows: an array of documents is
/// a table, an object a single row and anything else a message.
fn mongo_result(text: &str) -> QueryResult {
    let trimmed = text.trim();

    let Ok(value) = serde_json::from_str::<serde_json::Value>(trimmed) else {
        return QueryResult::message(trimmed.to_string());
    };

    match value {
        serde_json::Value::Array(items) => {
            if items.iter().all(serde_json::Value::is_object) {
                let mut columns: Vec<String> = Vec::new();

                for item in &items {
                    for key in item.as_object().map(|object| object.keys()).into_iter().flatten() {
                        if !columns.contains(key) {
                            columns.push(key.clone());
                        }
                    }
                }

                let rows = items
                    .iter()
                    .map(|item| {
                        columns
                            .iter()
                            .map(|column| item.get(column).map(mongo_cell).unwrap_or_default())
                            .collect()
                    })
                    .collect();

                QueryResult {
                    columns,
                    rows,
                    message: String::new(),
                    truncated: false,
                }
            } else {
                QueryResult {
                    columns: vec!["value".to_string()],
                    rows: items.iter().map(|item| vec![mongo_cell(item)]).collect(),
                    message: String::new(),
                    truncated: false,
                }
            }
        }
        serde_json::Value::Object(object) => QueryResult {
            columns: object.keys().cloned().collect(),
            rows: vec![object.values().map(mongo_cell).collect()],
            message: String::new(),
            truncated: false,
        },
        other => QueryResult::message(mongo_cell(&other)),
    }
}

/// The databases a server creates for itself: the Database panel lists only
/// the ones the user or a project created.
pub fn is_system_database(id: &str, name: &str) -> bool {
    match id {
        "postgres" => name == "postgres",
        "mysql" | "mariadb" => matches!(
            name,
            "information_schema" | "mysql" | "performance_schema" | "sys"
        ),
        "mongodb" => matches!(name, "admin" | "config" | "local"),
        _ => false,
    }
}

pub async fn list(
    registry: &services::Registry,
    data_dir: &Path,
    id: &str,
) -> Result<Vec<DatabaseInfo>, String> {
    let dir = install_dir(registry, data_dir, id)?;
    let _connection = connection(id).await;
    let port = port_of(registry, services::kind(id).unwrap()).to_string();

    let text = match id {
        "postgres" => {
            let psql = client(&dir, data_dir, &["psql"])?;
            run(
                &psql,
                &[
                    "-h".into(),
                    "127.0.0.1".into(),
                    "-p".into(),
                    port,
                    "-U".into(),
                    "postgres".into(),
                    "-d".into(),
                    "postgres".into(),
                    "-X".into(),
                    "-t".into(),
                    "-A".into(),
                    "-c".into(),
                    "SELECT datname FROM pg_database WHERE NOT datistemplate ORDER BY datname"
                        .into(),
                ],
            )
            .await?
        }
        "mysql" | "mariadb" => {
            let mysql = client(&dir, data_dir, &["mysql"])?;
            run(
                &mysql,
                &[
                    "-h".into(),
                    "127.0.0.1".into(),
                    "-P".into(),
                    port,
                    "-u".into(),
                    "root".into(),
                    "-N".into(),
                    "-e".into(),
                    "SHOW DATABASES".into(),
                ],
            )
            .await?
        }
        "mongodb" => {
            let shell = client(&dir, data_dir, &["mongosh", "mongo"])?;
            run(
                &shell,
                &[
                    format!("mongodb://127.0.0.1:{port}"),
                    "--quiet".into(),
                    "--eval".into(),
                    "db.adminCommand({listDatabases:1}).databases.map(d=>d.name).join('\\n')"
                        .into(),
                ],
            )
            .await?
        }
        other => return Err(format!("{other} is not a database service")),
    };

    Ok(text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .filter(|name| !is_system_database(id, name))
        .map(|name| DatabaseInfo {
            name: name.to_string(),
        })
        .collect())
}

pub async fn create(
    registry: &services::Registry,
    data_dir: &Path,
    id: &str,
    name: &str,
) -> Result<(), String> {
    if !valid_name(name) {
        return Err(format!("invalid database name {name:?}"));
    }

    let dir = install_dir(registry, data_dir, id)?;
    let _connection = connection(id).await;
    let port = port_of(registry, services::kind(id).unwrap()).to_string();

    match id {
        "postgres" => {
            let psql = client(&dir, data_dir, &["psql"])?;
            run(
                &psql,
                &[
                    "-h".into(),
                    "127.0.0.1".into(),
                    "-p".into(),
                    port,
                    "-U".into(),
                    "postgres".into(),
                    "-d".into(),
                    "postgres".into(),
                    "-X".into(),
                    "-c".into(),
                    format!("CREATE DATABASE \"{name}\""),
                ],
            )
            .await?;
        }
        "mysql" | "mariadb" => {
            let mysql = client(&dir, data_dir, &["mysql"])?;
            run(
                &mysql,
                &[
                    "-h".into(),
                    "127.0.0.1".into(),
                    "-P".into(),
                    port,
                    "-u".into(),
                    "root".into(),
                    "-e".into(),
                    format!("CREATE DATABASE `{name}`"),
                ],
            )
            .await?;
        }
        "mongodb" => {
            // A database exists once it has something in it.
            let script = format!(r#"db.getSiblingDB("{name}").createCollection("default")"#);
            mongo(&dir, data_dir, &port, "", &script).await?;
        }
        other => return Err(format!("creating databases on {other} is not wired yet")),
    }

    Ok(())
}

pub async fn drop(
    registry: &services::Registry,
    data_dir: &Path,
    id: &str,
    name: &str,
) -> Result<(), String> {
    if !valid_name(name) {
        return Err(format!("invalid database name {name:?}"));
    }

    let dir = install_dir(registry, data_dir, id)?;
    let _connection = connection(id).await;
    let port = port_of(registry, services::kind(id).unwrap()).to_string();

    match id {
        "postgres" => {
            let psql = client(&dir, data_dir, &["psql"])?;
            run(
                &psql,
                &[
                    "-h".into(),
                    "127.0.0.1".into(),
                    "-p".into(),
                    port,
                    "-U".into(),
                    "postgres".into(),
                    "-d".into(),
                    "postgres".into(),
                    "-X".into(),
                    "-c".into(),
                    format!("DROP DATABASE \"{name}\""),
                ],
            )
            .await?;
        }
        "mysql" | "mariadb" => {
            let mysql = client(&dir, data_dir, &["mysql"])?;
            run(
                &mysql,
                &[
                    "-h".into(),
                    "127.0.0.1".into(),
                    "-P".into(),
                    port,
                    "-u".into(),
                    "root".into(),
                    "-e".into(),
                    format!("DROP DATABASE `{name}`"),
                ],
            )
            .await?;
        }
        "mongodb" => {
            let script = format!(r#"db.getSiblingDB("{name}").dropDatabase()"#);
            mongo(&dir, data_dir, &port, "", &script).await?;
        }
        other => return Err(format!("dropping databases on {other} is not wired yet")),
    }

    Ok(())
}

/// Splits PostgreSQL's `--csv` output into records: a quoted field may hold
/// commas and newlines, so this parses the whole text, not one line at a time.
fn csv_records(text: &str) -> Vec<Vec<String>> {
    let mut records = Vec::new();
    let mut record = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cell.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => record.push(std::mem::take(&mut cell)),
            '\n' if !quoted => {
                record.push(std::mem::take(&mut cell));
                records.push(std::mem::take(&mut record));
            }
            '\r' if !quoted && chars.peek() == Some(&'\n') => {}
            other => cell.push(other),
        }
    }

    if !cell.is_empty() || !record.is_empty() {
        record.push(cell);
        records.push(record);
    }

    records
}

/// Whether a lone PostgreSQL output line is a command tag ("CREATE TABLE",
/// "INSERT 0 1") rather than a column header: all-uppercase words.
fn command_tag(line: &str) -> bool {
    !line.is_empty()
        && line
            .split_whitespace()
            .all(|word| {
                word.chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
            })
        && line.chars().any(|c| c.is_ascii_uppercase())
}

/// Keeps at most MAX_ROWS rows, saying whether there were more.
fn cap_rows(mut rows: Vec<Vec<String>>, already_truncated: bool) -> (Vec<Vec<String>>, bool) {
    let truncated = already_truncated || rows.len() > MAX_ROWS;
    rows.truncate(MAX_ROWS);
    (rows, truncated)
}

pub async fn query(
    registry: &services::Registry,
    data_dir: &Path,
    id: &str,
    database: &str,
    sql: &str,
) -> Result<QueryResult, String> {
    if sql.trim().is_empty() {
        return Err("the query is empty".to_string());
    }

    if !database.is_empty() && !valid_name(database) {
        return Err(format!("invalid database name {database:?}"));
    }

    let dir = install_dir(registry, data_dir, id)?;
    let _connection = connection(id).await;
    let port = port_of(registry, services::kind(id).unwrap()).to_string();

    match id {
        "postgres" => {
            let psql = client(&dir, data_dir, &["psql"])?;
            let collected = run_collecting(
                &psql,
                &[
                    "-h".into(),
                    "127.0.0.1".into(),
                    "-p".into(),
                    port,
                    "-U".into(),
                    "postgres".into(),
                    "-d".into(),
                    if database.is_empty() {
                        "postgres".into()
                    } else {
                        database.to_string()
                    },
                    "-X".into(),
                    "--csv".into(),
                    "-c".into(),
                    sql.to_string(),
                ],
                Some(MAX_OUTPUT),
            )
            .await?;

            // A cut result is not an error: the rows kept are served below.
            if !collected.ok && !collected.truncated {
                return Err(collected.stderr.trim().to_string());
            }

            let mut records = csv_records(&collected.stdout).into_iter();
            let columns = records.next().unwrap_or_default();
            let rows: Vec<Vec<String>> = records.collect();

            // A statement without rows answers with its command tag.
            if rows.is_empty() && columns.len() == 1 && command_tag(&columns[0]) {
                return Ok(QueryResult {
                    columns: Vec::new(),
                    rows: Vec::new(),
                    message: columns[0].clone(),
                    truncated: false,
                });
            }

            let (rows, truncated) = cap_rows(rows, collected.truncated);

            Ok(QueryResult {
                columns,
                rows,
                message: String::new(),
                truncated,
            })
        }
        "mysql" | "mariadb" => {
            let mysql = client(&dir, data_dir, &["mysql"])?;
            let mut args: Vec<String> = vec![
                "-h".into(),
                "127.0.0.1".into(),
                "-P".into(),
                port,
                "-u".into(),
                "root".into(),
                "--batch".into(),
                "--column-names".into(),
                "-e".into(),
                sql.to_string(),
            ];
            if !database.is_empty() {
                args.insert(6, database.to_string());
                args.insert(6, "-D".into());
            }
            let collected = run_collecting(&mysql, &args, Some(MAX_OUTPUT)).await?;

            if !collected.ok && !collected.truncated {
                return Err(collected.stderr.trim().to_string());
            }

            let mut lines = collected.stdout.lines();
            let columns: Vec<String> = lines
                .next()
                .map(|line| line.split('\t').map(str::to_string).collect())
                .unwrap_or_default();
            let rows: Vec<Vec<String>> = lines
                .map(|line| line.split('\t').map(str::to_string).collect())
                .collect();
            let (rows, truncated) = cap_rows(rows, collected.truncated);
            // Statements without a result set print nothing at all.
            let message = if rows.is_empty() && columns.is_empty() {
                "OK".to_string()
            } else {
                String::new()
            };

            Ok(QueryResult {
                columns,
                rows,
                message,
                truncated,
            })
        }
        "mongodb" => {
            // mongosh JavaScript: the code runs with `db` on the open database,
            // and a cursor is turned into its documents so the EJSON is a table.
            let code = serde_json::to_string(sql).map_err(|error| error.to_string())?;
            let script = format!(
                r#"const __r = eval({code}); print(EJSON.stringify(__r && typeof __r.toArray === "function" ? __r.toArray() : __r, null, 2))"#
            );
            let text = mongo(&dir, data_dir, &port, database, &script).await?;
            return Ok(mongo_result(&text));
        }
        other => Err(format!("running queries on {other} is not wired yet")),
    }
}

use std::collections::BTreeMap;

/// Tables of one database with their columns, keys and foreign keys.
pub async fn tables(
    registry: &services::Registry,
    data_dir: &Path,
    id: &str,
    database: &str,
) -> Result<Vec<Table>, String> {
    if !valid_name(database) {
        return Err(format!("invalid database name {database:?}"));
    }

    let dir = install_dir(registry, data_dir, id)?;
    let _connection = connection(id).await;
    let port = port_of(registry, services::kind(id).unwrap()).to_string();

    let (columns_text, keys_text, refs_text) = match id {
        "postgres" => {
            let psql = client(&dir, data_dir, &["psql"])?;
            let base = |sql: &str| -> Vec<String> {
                vec![
                    "-h".into(),
                    "127.0.0.1".into(),
                    "-p".into(),
                    port.clone(),
                    "-U".into(),
                    "postgres".into(),
                    "-d".into(),
                    database.to_string(),
                    "-X".into(),
                    "-t".into(),
                    "-A".into(),
                    "-F".into(),
                    "\t".into(),
                    "-c".into(),
                    sql.to_string(),
                ]
            };
            let columns = run(&psql, &base(
                "SELECT table_name, column_name, data_type, is_nullable FROM information_schema.columns WHERE table_schema = 'public' ORDER BY table_name, ordinal_position",
            )).await?;
            let keys = run(&psql, &base(
                "SELECT tc.table_name, kcu.column_name, tc.constraint_type FROM information_schema.table_constraints tc JOIN information_schema.key_column_usage kcu ON tc.constraint_name = kcu.constraint_name AND tc.table_schema = kcu.table_schema WHERE tc.table_schema = 'public' AND tc.constraint_type IN ('PRIMARY KEY', 'UNIQUE')",
            )).await?;
            let refs = run(&psql, &base(
                "SELECT tc.table_name, kcu.column_name, ccu.table_name, ccu.column_name FROM information_schema.table_constraints tc JOIN information_schema.key_column_usage kcu ON tc.constraint_name = kcu.constraint_name AND tc.table_schema = kcu.table_schema JOIN information_schema.constraint_column_usage ccu ON ccu.constraint_name = tc.constraint_name AND ccu.table_schema = tc.table_schema WHERE tc.constraint_type = 'FOREIGN KEY' AND tc.table_schema = 'public'",
            )).await?;
            (columns, keys, refs)
        }
        "mysql" | "mariadb" => {
            let mysql = client(&dir, data_dir, &["mysql"])?;
            let base = |sql: &str| -> Vec<String> {
                vec![
                    "-h".into(),
                    "127.0.0.1".into(),
                    "-P".into(),
                    port.clone(),
                    "-u".into(),
                    "root".into(),
                    "-D".into(),
                    database.to_string(),
                    "-N".into(),
                    "-B".into(),
                    "-e".into(),
                    sql.to_string(),
                ]
            };
            let columns = run(&mysql, &base(
                "SELECT table_name, column_name, column_type, is_nullable FROM information_schema.columns WHERE table_schema = DATABASE() ORDER BY table_name, ordinal_position",
            )).await?;
            let keys = run(&mysql, &base(
                "SELECT table_name, column_name, column_key FROM information_schema.columns WHERE table_schema = DATABASE() AND column_key IN ('PRI', 'UNI')",
            )).await?;
            let refs = run(&mysql, &base(
                "SELECT table_name, column_name, referenced_table_name, referenced_column_name FROM information_schema.key_column_usage WHERE table_schema = DATABASE() AND referenced_table_name IS NOT NULL",
            )).await?;
            (columns, keys, refs)
        }
        "mongodb" => {
            // Collections are the tables; their fields come from a sample.
            let script = r#"const __out = db.getCollectionNames().sort().map(__name => { const __fields = {}; db.getCollection(__name).find({}).limit(25).toArray().forEach(__doc => { Object.entries(__doc).forEach(([__k, __v]) => { if (!__fields[__k]) __fields[__k] = __v === null ? "null" : (__v && __v.constructor && __v.constructor.name) || typeof __v; }); }); return { name: __name, columns: Object.entries(__fields).map(([__k, __t]) => ({ name: __k, type: __t })) }; }); print(EJSON.stringify(__out))"#;
            let text = mongo(&dir, data_dir, &port, database, script).await?;
            let entries: Vec<serde_json::Value> =
                serde_json::from_str(text.trim()).map_err(|error| error.to_string())?;

            return Ok(entries
                .into_iter()
                .map(|entry| {
                    let columns = entry["columns"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default()
                        .into_iter()
                        .map(|column| {
                            let name =
                                column["name"].as_str().unwrap_or_default().to_string();
                            Column {
                                primary: name == "_id",
                                data_type: column["type"]
                                    .as_str()
                                    .unwrap_or("mixed")
                                    .to_string(),
                                nullable: true,
                                references: None,
                                name,
                            }
                        })
                        .collect();

                    Table {
                        name: entry["name"].as_str().unwrap_or_default().to_string(),
                        columns,
                    }
                })
                .collect());
        }
        other => return Err(format!("inspecting tables on {other} is not wired yet")),
    };

    let mut tables: BTreeMap<String, Table> = BTreeMap::new();

    for line in columns_text.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() < 4 {
            continue;
        }
        let table = tables
            .entry(fields[0].to_string())
            .or_insert_with(|| Table {
                name: fields[0].to_string(),
                columns: Vec::new(),
            });
        table.columns.push(Column {
            name: fields[1].to_string(),
            data_type: fields[2].to_string(),
            nullable: fields[3].eq_ignore_ascii_case("yes"),
            primary: false,
            references: None,
        });
    }

    for line in keys_text.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() < 3 {
            continue;
        }
        if let Some(table) = tables.get_mut(fields[0]) {
            if let Some(column) = table.columns.iter_mut().find(|c| c.name == fields[1]) {
                column.primary = fields[2].contains("PRIMARY") || fields[2] == "PRI";
            }
        }
    }

    for line in refs_text.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() < 4 {
            continue;
        }
        if let Some(table) = tables.get_mut(fields[0]) {
            if let Some(column) = table.columns.iter_mut().find(|c| c.name == fields[1]) {
                column.references = Some(format!("{}.{}", fields[2], fields[3]));
            }
        }
    }

    Ok(tables.into_values().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_csv_records() {
        assert_eq!(
            csv_records("id,name\n1,\"a,b\"\n2,\"say \"\"hi\"\"\"\n"),
            vec![
                vec!["id", "name"],
                vec!["1", "a,b"],
                vec!["2", "say \"hi\""],
            ]
        );
    }

    #[test]
    fn a_quoted_newline_stays_in_its_cell() {
        assert_eq!(
            csv_records("id,note\n1,\"line one\nline two\"\n"),
            vec![vec!["id", "note"], vec!["1", "line one\nline two"]]
        );
    }

    #[test]
    fn command_tags_are_messages_not_columns() {
        assert!(command_tag("CREATE TABLE"));
        assert!(command_tag("INSERT 0 1"));
        assert!(!command_tag("id"));
        assert!(!command_tag(""));
    }

    #[tokio::test]
    async fn cuts_the_output_at_the_limit() {
        let data = b"0123456789abcdef".to_vec();

        let (kept, truncated) = read_capped(&data[..], Some(10)).await.expect("read");
        assert_eq!(kept, "0123456789");
        assert!(truncated, "the rest is discarded, not kept");

        let (kept, truncated) = read_capped(&data[..], Some(100)).await.expect("read");
        assert_eq!(kept, "0123456789abcdef");
        assert!(!truncated);
    }

    #[test]
    fn caps_the_rows() {
        let rows = vec![vec!["x".to_string()]; MAX_ROWS + 5];
        let (rows, truncated) = cap_rows(rows, false);
        assert_eq!(rows.len(), MAX_ROWS);
        assert!(truncated);

        let (rows, truncated) = cap_rows(vec![vec!["x".to_string()]], false);
        assert_eq!(rows.len(), 1);
        assert!(!truncated);

        let (_, truncated) = cap_rows(Vec::new(), true);
        assert!(truncated, "a cut output stays truncated");
    }

    #[test]
    fn turns_mongo_output_into_a_table() {
        let result = mongo_result(
            r#"[{"_id": {"$oid": "ab"}, "name": "uno", "n": 1}, {"name": "dos", "ok": true}]"#,
        );
        assert_eq!(result.columns, vec!["_id", "n", "name", "ok"]);
        assert_eq!(result.rows[0], vec![r#"{"$oid":"ab"}"#, "1", "uno", ""]);
        assert_eq!(result.rows[1], vec!["", "", "dos", "true"]);

        let single = mongo_result(r#"{"acknowledged": true, "insertedId": {"$oid": "cd"}}"#);
        assert_eq!(single.columns, vec!["acknowledged", "insertedId"]);
        assert_eq!(
            single.rows,
            vec![vec!["true".to_string(), r#"{"$oid":"cd"}"#.to_string()]]
        );

        let scalar = mongo_result("42");
        assert!(scalar.columns.is_empty());
        assert_eq!(scalar.message, "42");

        let text = mongo_result("WriteError: nope");
        assert_eq!(text.message, "WriteError: nope");
    }

    #[test]
    fn validates_names() {
        assert!(valid_name("acme"));
        assert!(valid_name("my_db-2"));
        assert!(valid_name("mi.app"));
        assert!(valid_name("datos ñandú"));
        assert!(!valid_name(""));
        assert!(!valid_name(" a"));
        assert!(!valid_name("a b;drop"));
        assert!(!valid_name("a`b"));
        assert!(!valid_name("a\"b"));
        assert!(!valid_name("a\nb"));
    }

    #[test]
    fn hides_the_servers_own_databases() {
        assert!(is_system_database("postgres", "postgres"));
        assert!(!is_system_database("postgres", "acme"));
        assert!(is_system_database("mysql", "information_schema"));
        assert!(is_system_database("mariadb", "mysql"));
        assert!(!is_system_database("mysql", "acme"));
        assert!(is_system_database("mongodb", "admin"));
        assert!(!is_system_database("mongodb", "acme"));
    }

    #[test]
    fn lists_connections_from_the_catalog() {
        let registry = services::Registry::new();
        let connections = connections(&registry, Path::new("/tmp/data"), &BTreeSet::new());
        assert_eq!(connections.len(), 4);
        assert!(
            connections
                .iter()
                .any(|c| c.id == "postgres" && c.port == 5432)
        );
        assert!(connections.iter().all(|c| !c.installed && !c.running));
    }
}
