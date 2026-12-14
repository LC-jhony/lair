use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    process::Stdio,
};

use serde::Serialize;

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

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 63
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

async fn run(program: &Path, args: &[String]) -> Result<String, String> {
    let output = tokio::process::Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .await
        .map_err(|error| format!("{}: {error}", program.display()))?;

    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }

    Ok(String::from_utf8_lossy(&output.stdout).to_string())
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
        other => return Err(format!("dropping databases on {other} is not wired yet")),
    }

    Ok(())
}

/// Splits one CSV line (PostgreSQL `--csv` output).
fn csv_line(line: &str) -> Vec<String> {
    let mut cells = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cell.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => cells.push(std::mem::take(&mut cell)),
            other => cell.push(other),
        }
    }

    cells.push(cell);
    cells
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
    let port = port_of(registry, services::kind(id).unwrap()).to_string();

    match id {
        "postgres" => {
            let psql = client(&dir, data_dir, &["psql"])?;
            let text = run(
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
            )
            .await?;
            let mut lines = text.lines();
            let columns = lines.next().map(csv_line).unwrap_or_default();
            let rows = lines.map(csv_line).collect();

            if columns.is_empty() {
                Ok(QueryResult {
                    columns,
                    rows,
                    message: text.trim().to_string(),
                })
            } else {
                Ok(QueryResult {
                    columns,
                    rows,
                    message: String::new(),
                })
            }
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
            let text = run(&mysql, &args).await?;
            let mut lines = text.lines();
            let columns: Vec<String> = lines
                .next()
                .map(|line| line.split('\t').map(str::to_string).collect())
                .unwrap_or_default();
            let rows = lines
                .map(|line| line.split('\t').map(str::to_string).collect())
                .collect();
            Ok(QueryResult {
                columns,
                rows,
                message: String::new(),
            })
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
    fn parses_csv_lines() {
        assert_eq!(csv_line("id,name"), vec!["id", "name"]);
        assert_eq!(csv_line("1,\"a,b\""), vec!["1", "a,b"]);
        assert_eq!(csv_line("2,\"say \"\"hi\"\"\""), vec!["2", "say \"hi\""]);
    }

    #[test]
    fn validates_names() {
        assert!(valid_name("acme"));
        assert!(valid_name("my_db-2"));
        assert!(!valid_name(""));
        assert!(!valid_name("a b"));
        assert!(!valid_name("a;drop"));
        assert!(!valid_name("`x`"));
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
