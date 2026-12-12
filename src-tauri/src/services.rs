use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

/// One managed service. `package` is its name in the signed binaries manifest.
pub struct Kind {
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub description: &'static str,
    pub package: &'static str,
    pub port: u16,
}

pub const KINDS: &[Kind] = &[
    Kind {
        id: "postgres",
        name: "PostgreSQL",
        category: "Database",
        description: "Relational database with extensions (pgvector, PostGIS, TimescaleDB…). User postgres, no password.",
        package: "postgres",
        port: 5432,
    },
    Kind {
        id: "mysql",
        name: "MySQL",
        category: "Database",
        description: "MySQL server. User root, no password.",
        package: "mysql",
        port: 3306,
    },
    Kind {
        id: "mariadb",
        name: "MariaDB",
        category: "Database",
        description: "MariaDB server. User root, no password.",
        package: "mariadb",
        port: 3307,
    },
    Kind {
        id: "mongodb",
        name: "MongoDB",
        category: "Database",
        description: "Document database.",
        package: "mongodb",
        port: 27017,
    },
    Kind {
        id: "valkey",
        name: "Valkey",
        category: "Cache & Queue",
        description: "Redis-compatible cache, sessions and queues.",
        package: "valkey",
        port: 6379,
    },
    Kind {
        id: "redis",
        name: "Redis",
        category: "Cache & Queue",
        description: "In-memory cache and queue.",
        package: "redis",
        port: 6380,
    },
    Kind {
        id: "meilisearch",
        name: "Meilisearch",
        category: "Search",
        description: "Full-text search engine.",
        package: "meilisearch",
        port: 7700,
    },
    Kind {
        id: "typesense",
        name: "Typesense",
        category: "Search",
        description: "Typo-tolerant search engine.",
        package: "typesense",
        port: 8108,
    },
    Kind {
        id: "rustfs",
        name: "RustFS",
        category: "Storage",
        description: "S3-compatible object storage.",
        package: "rustfs",
        port: 9000,
    },
];

pub fn kind(id: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|kind| kind.id == id)
}

impl Kind {
    /// The connection URL a client uses when the service runs.
    pub fn connection(&self, port: u16) -> String {
        match self.id {
            "postgres" => format!("postgres://postgres@127.0.0.1:{port}/postgres"),
            "mysql" | "mariadb" => format!("mysql://root@127.0.0.1:{port}"),
            "mongodb" => format!("mongodb://127.0.0.1:{port}"),
            "valkey" | "redis" => format!("redis://127.0.0.1:{port}"),
            "meilisearch" | "typesense" | "rustfs" => format!("http://127.0.0.1:{port}"),
            _ => format!("127.0.0.1:{port}"),
        }
    }

    /// The database the service starts with ("" when it keeps none).
    pub fn database(&self) -> &'static str {
        match self.id {
            "postgres" => "postgres",
            "mysql" | "mariadb" => "mysql",
            "mongodb" => "test",
            "valkey" | "redis" => "0",
            _ => "",
        }
    }
}

/// Bytes on disk of a directory tree (0 when it does not exist).
pub fn dir_size(path: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };

    entries
        .flatten()
        .map(|entry| {
            let path = entry.path();
            if path.is_dir() {
                dir_size(&path)
            } else {
                entry.metadata().map(|meta| meta.len()).unwrap_or(0)
            }
        })
        .sum()
}

/// What this machine has chosen for one service. `running` is the desired
/// state the supervisor follows (process control lands in its own phase).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ServiceState {
    pub version: String,
    pub port: u16,
    pub running: bool,
}

pub type Registry = BTreeMap<String, ServiceState>;

pub fn state_file(data_dir: &Path) -> PathBuf {
    data_dir.join("services.json")
}

pub fn load(data_dir: &Path) -> Registry {
    fs::read_to_string(state_file(data_dir))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save(data_dir: &Path, registry: &Registry) -> Result<(), String> {
    fs::create_dir_all(data_dir).map_err(|error| error.to_string())?;
    let json = serde_json::to_vec_pretty(registry).map_err(|error| error.to_string())?;
    let tmp = state_file(data_dir).with_extension("json.tmp");
    fs::write(&tmp, json).map_err(|error| error.to_string())?;
    fs::rename(&tmp, state_file(data_dir)).map_err(|error| error.to_string())
}

/// Where a service version is unpacked: `<dataDir>/services/<id>/<version>`.
pub fn runtime_dir(data_dir: &Path, id: &str, version: &str) -> Option<PathBuf> {
    if !safe(id) || !safe(version) {
        return None;
    }

    Some(data_dir.join("services").join(id).join(version))
}

fn safe(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && !value.contains('/')
        && !value.contains('\\')
}

pub fn data_dir(root: &Path, id: &str) -> PathBuf {
    root.join("services-data").join(id)
}

pub fn log_file(root: &Path, id: &str) -> PathBuf {
    root.join("logs").join(format!("{id}.log"))
}

pub fn run_dir(root: &Path) -> PathBuf {
    root.join("run")
}

/// Finds a service executable inside an unpacked package: layouts differ
/// (Valkey ships its binaries at the root, MySQL under `bin/`).
pub fn find_binary(dir: &Path, name: &str) -> Option<PathBuf> {
    fn search(dir: &Path, name: &str, depth: usize) -> Option<PathBuf> {
        if depth == 0 {
            return None;
        }

        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }

        for entry in fs::read_dir(dir).ok()?.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if let Some(found) = search(&path, name, depth - 1) {
                    return Some(found);
                }
            }
        }

        None
    }

    if !safe(name) {
        return None;
    }

    search(dir, name, 4)
}

/// One process to start: a program, its arguments and extra environment.
pub struct Launch {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

async fn run(program: &Path, args: &[&str]) -> Result<(), String> {
    let output = tokio::process::Command::new(program)
        .args(args)
        .output()
        .await
        .map_err(|error| format!("{}: {error}", program.display()))?;

    if !output.status.success() {
        return Err(format!(
            "{} failed: {}",
            program.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }

    Ok(())
}

fn empty_dir(dir: &Path) -> bool {
    fs::read_dir(dir)
        .map(|mut entries| entries.next().is_none())
        .unwrap_or(true)
}

/// Prepares a service to run: creates its data folder and describes the
/// process, initialising the data directory the first time.
pub async fn prepare(
    root: &Path,
    kind: &Kind,
    install_dir: &Path,
    port: u16,
) -> Result<Launch, String> {
    let data = data_dir(root, kind.id);
    fs::create_dir_all(&data).map_err(|error| error.to_string())?;
    fs::create_dir_all(run_dir(root)).map_err(|error| error.to_string())?;

    let data_s = data.display().to_string();
    let port_s = port.to_string();
    let run_s = run_dir(root).display().to_string();
    let basedir = format!("--basedir={}", install_dir.display());
    let datadir = format!("--datadir={data_s}");

    let launch = |name: &str, args: Vec<String>| -> Result<Launch, String> {
        let program = find_binary(install_dir, name)
            .ok_or_else(|| format!("{name} not found in {}", install_dir.display()))?;
        Ok(Launch {
            program,
            args,
            env: Vec::new(),
        })
    };

    match kind.id {
        "valkey" => launch(
            "valkey-server",
            vec![
                "--port".into(),
                port_s,
                "--bind".into(),
                "127.0.0.1".into(),
                "--dir".into(),
                data_s,
            ],
        ),
        "redis" => launch(
            "redis-server",
            vec![
                "--port".into(),
                port_s,
                "--bind".into(),
                "127.0.0.1".into(),
                "--dir".into(),
                data_s,
            ],
        ),
        "mongodb" => launch(
            "mongod",
            vec![
                "--dbpath".into(),
                data_s,
                "--port".into(),
                port_s,
                "--bind_ip".into(),
                "127.0.0.1".into(),
            ],
        ),
        "meilisearch" => {
            let mut launch = launch(
                "meilisearch",
                vec![
                    "--http-addr".into(),
                    format!("127.0.0.1:{port}"),
                    "--db-path".into(),
                    data_s,
                    "--no-analytics".into(),
                ],
            )?;
            launch.env.push(("MEILI_ENV".into(), "development".into()));
            Ok(launch)
        }
        "typesense" => launch(
            "typesense-server",
            vec![
                "--data-dir".into(),
                data_s,
                "--api-port".into(),
                port_s,
                "--api-key".into(),
                "lair".into(),
                "--listen-address".into(),
                "127.0.0.1".into(),
            ],
        ),
        "rustfs" => launch(
            "rustfs",
            vec![
                data_s,
                "--address".into(),
                format!("127.0.0.1:{port}"),
                "--console-address".into(),
                format!("127.0.0.1:{}", port + 1),
            ],
        ),
        "postgres" => {
            if empty_dir(&data) {
                let initdb = find_binary(install_dir, "initdb")
                    .ok_or_else(|| "initdb not found in the postgres package".to_string())?;
                run(
                    &initdb,
                    &[
                        "-D",
                        data_s.as_str(),
                        "-U",
                        "postgres",
                        "--auth=trust",
                        "--encoding=UTF8",
                    ],
                )
                .await?;
            }
            launch(
                "postgres",
                vec![
                    "-D".into(),
                    data_s,
                    "-p".into(),
                    port_s,
                    "-k".into(),
                    run_s,
                    "-h".into(),
                    "127.0.0.1".into(),
                ],
            )
        }
        "mysql" => {
            if empty_dir(&data) {
                let mysqld = find_binary(install_dir, "mysqld")
                    .ok_or_else(|| "mysqld not found in the mysql package".to_string())?;
                run(
                    &mysqld,
                    &[
                        "--no-defaults",
                        "--initialize-insecure",
                        basedir.as_str(),
                        datadir.as_str(),
                    ],
                )
                .await?;
            }
            launch(
                "mysqld",
                vec![
                    "--no-defaults".into(),
                    basedir.clone(),
                    datadir.clone(),
                    "--port".into(),
                    port_s,
                    "--bind-address=127.0.0.1".into(),
                    format!("--socket={run_s}/mysql.sock"),
                    "--mysqlx=OFF".into(),
                ],
            )
        }
        "mariadb" => {
            if empty_dir(&data) {
                let installer = find_binary(install_dir, "mariadb-install-db")
                    .or_else(|| find_binary(install_dir, "mysql_install_db"))
                    .ok_or_else(|| {
                        "mariadb-install-db not found in the mariadb package".to_string()
                    })?;
                run(
                    &installer,
                    &[
                        basedir.as_str(),
                        datadir.as_str(),
                        "--auth-root-authentication-method=normal",
                    ],
                )
                .await?;
            }
            launch(
                "mariadbd",
                vec![
                    basedir,
                    datadir,
                    "--port".into(),
                    port_s,
                    "--bind-address=127.0.0.1".into(),
                    format!("--socket={run_s}/mariadb.sock"),
                ],
            )
        }
        other => Err(format!("{other} cannot be started yet")),
    }
}

/// Keeps the started services' child processes.
#[derive(Default)]
pub struct Supervisor {
    children: HashMap<String, tokio::process::Child>,
}

impl Supervisor {
    pub fn running(&self, id: &str) -> bool {
        self.children.contains_key(id)
    }

    pub fn running_ids(&self) -> std::collections::BTreeSet<String> {
        self.children.keys().cloned().collect()
    }

    /// Removes processes that exited on their own (a crash) and returns their ids.
    pub fn reap(&mut self) -> Vec<String> {
        let mut dead = Vec::new();
        self.children.retain(|id, child| match child.try_wait() {
            Ok(Some(_)) | Err(_) => {
                dead.push(id.clone());
                false
            }
            Ok(None) => true,
        });
        dead
    }

    pub fn start(&mut self, id: &str, launch: Launch, log: &Path) -> Result<(), String> {
        use std::process::Stdio;

        if self.children.contains_key(id) {
            return Ok(());
        }

        if let Some(parent) = log.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }

        let stdout = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log)
            .map_err(|error| error.to_string())?;
        let stderr = stdout.try_clone().map_err(|error| error.to_string())?;

        let child = tokio::process::Command::new(&launch.program)
            .args(&launch.args)
            .envs(launch.env)
            .stdout(Stdio::from(stdout))
            .stderr(Stdio::from(stderr))
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| format!("{}: {error}", launch.program.display()))?;

        self.children.insert(id.to_string(), child);
        Ok(())
    }

    pub async fn stop(&mut self, id: &str) -> Result<(), String> {
        if let Some(mut child) = self.children.remove(id) {
            child.kill().await.map_err(|error| error.to_string())?;
            let _ = child.wait().await;
        }

        Ok(())
    }
}

pub const EXTENSIONS: [&str; 4] = ["pgvector", "postgis", "pgrouting", "timescaledb"];

pub fn postgres_major(version: &str) -> String {
    version.split('.').next().unwrap_or("").to_string()
}

/// Where one extension for one PostgreSQL major is kept:
/// `<dataDir>/services-data/postgres/extensions/<name>/<major>/<version>`.
pub fn extension_dir(root: &Path, name: &str, major: &str) -> Option<PathBuf> {
    if !safe(name) || !safe(major) {
        return None;
    }

    Some(
        root.join("services-data")
            .join("postgres")
            .join("extensions")
            .join(name)
            .join(major),
    )
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;

    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());

        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
        }
    }

    Ok(())
}

/// Copies an unpacked extension into the PostgreSQL installation: the
/// `extension/` files into the share extension folder and the libraries
/// into the lib folder PostgreSQL loads them from.
pub fn link_extension(pg_dir: &Path, package_dir: &Path) -> Result<(), String> {
    let share = ["share/postgresql/extension", "share/extension"]
        .iter()
        .map(|rel| pg_dir.join(rel))
        .find(|dir| dir.is_dir())
        .ok_or_else(|| format!("no extension folder in {}", pg_dir.display()))?;
    let lib = ["lib/postgresql", "lib"]
        .iter()
        .map(|rel| pg_dir.join(rel))
        .find(|dir| dir.is_dir())
        .ok_or_else(|| format!("no lib folder in {}", pg_dir.display()))?;

    if package_dir.join("extension").is_dir() {
        copy_tree(&package_dir.join("extension"), &share).map_err(|error| error.to_string())?;
    }

    if package_dir.join("lib").is_dir() {
        copy_tree(&package_dir.join("lib"), &lib).map_err(|error| error.to_string())?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_is_unique_and_valid() {
        let mut ids = std::collections::BTreeSet::new();

        for kind in KINDS {
            assert!(ids.insert(kind.id), "duplicate {}", kind.id);
            assert!(safe(kind.id) && safe(kind.package), "{}", kind.id);
            assert!(kind.port >= 1024, "{} port", kind.id);
        }
    }

    #[test]
    fn registry_round_trips() {
        let data = std::env::temp_dir().join("lair-services-registry-test");
        let _ = fs::remove_dir_all(&data);

        let mut registry = Registry::new();
        registry.insert(
            "valkey".into(),
            ServiceState {
                version: "9.1.2".into(),
                port: 6379,
                running: true,
            },
        );

        save(&data, &registry).expect("save");
        assert_eq!(load(&data), registry);
        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn runtime_dir_rejects_traversal() {
        let data = Path::new("/tmp/data");
        assert!(runtime_dir(data, "valkey", "9.1.2").is_some());
        assert!(runtime_dir(data, "valkey", "../x").is_none());
        assert!(runtime_dir(data, "..", "9.1.2").is_none());
    }

    #[test]
    fn finds_binaries_at_any_package_depth() {
        let dir = std::env::temp_dir().join("lair-find-binary-test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("bin")).unwrap();
        fs::write(dir.join("bin").join("mysqld"), "").unwrap();
        fs::write(dir.join("valkey-server"), "").unwrap();

        assert_eq!(
            find_binary(&dir, "mysqld"),
            Some(dir.join("bin").join("mysqld"))
        );
        assert_eq!(
            find_binary(&dir, "valkey-server"),
            Some(dir.join("valkey-server"))
        );
        assert_eq!(find_binary(&dir, "nope"), None);
        assert_eq!(find_binary(&dir, "../x"), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn prepares_a_service_launch() {
        let root = std::env::temp_dir().join("lair-prepare-test");
        let install = root.join("install");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&install).unwrap();
        fs::write(install.join("valkey-server"), "").unwrap();

        let service = kind("valkey").unwrap();
        let launch = tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(prepare(&root, service, &install, 6381))
            .expect("launch");

        assert!(launch.program.ends_with("valkey-server"));
        assert!(launch.args.contains(&"6381".to_string()));
        assert!(launch.args.contains(&"--dir".to_string()));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn supervisor_starts_and_stops_a_process() {
        let log = std::env::temp_dir().join("lair-supervisor-test.log");
        let _ = fs::remove_file(&log);
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let mut supervisor = Supervisor::default();

        runtime.block_on(async {
            let launch = Launch {
                program: "/bin/sleep".into(),
                args: vec!["30".into()],
                env: vec![],
            };

            supervisor.start("demo", launch, &log).expect("start");
            assert!(supervisor.running("demo"));
            assert!(supervisor.reap().is_empty());

            supervisor.stop("demo").await.expect("stop");
            assert!(!supervisor.running("demo"));
        });

        let _ = fs::remove_file(&log);
    }

    #[test]
    fn links_an_extension_into_postgres() {
        let root = std::env::temp_dir().join("lair-link-ext-test");
        let _ = fs::remove_dir_all(&root);
        let pg = root.join("pg");
        let pkg = root.join("pkg");
        fs::create_dir_all(pg.join("share/postgresql/extension")).unwrap();
        fs::create_dir_all(pg.join("lib/postgresql")).unwrap();
        fs::create_dir_all(pkg.join("extension")).unwrap();
        fs::create_dir_all(pkg.join("lib")).unwrap();
        fs::write(pkg.join("extension/vector.control"), "x").unwrap();
        fs::write(pkg.join("lib/vector.so"), "x").unwrap();

        link_extension(&pg, &pkg).expect("link");
        assert!(
            pg.join("share/postgresql/extension/vector.control")
                .exists()
        );
        assert!(pg.join("lib/postgresql/vector.so").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn postgres_major_from_version() {
        assert_eq!(postgres_major("17.12"), "17");
        assert_eq!(postgres_major(""), "");
    }

    #[test]
    fn measures_a_tree() {
        let dir = std::env::temp_dir().join("lair-dir-size-test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("nested")).unwrap();
        fs::write(dir.join("a"), vec![0u8; 10]).unwrap();
        fs::write(dir.join("nested/b"), vec![0u8; 32]).unwrap();

        assert_eq!(dir_size(&dir), 42);
        assert_eq!(dir_size(&dir.join("missing")), 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "downloads valkey from the published manifest and starts it"]
    fn installs_and_runs_valkey() {
        use crate::binaries::{
            install,
            manifest::{Channel, Source, platform},
        };

        let root = std::env::temp_dir().join("lair-valkey-run-test");
        let _ = fs::remove_dir_all(&root);

        let source = Source::new(root.join("cache")).expect("source");
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let manifest = runtime
            .block_on(source.fetch(Channel::Experimental))
            .expect("manifest");
        let platform = platform().expect("platform");
        let (version, entry) = manifest
            .versions("valkey", platform)
            .into_iter()
            .next()
            .expect("valkey published");
        let install_dir = runtime_dir(&root, "valkey", &version).expect("dir");
        let client = reqwest::Client::new();

        runtime.block_on(async {
            install::install(&client, &entry, &install_dir, |_, _| {})
                .await
                .expect("install");

            let service = kind("valkey").unwrap();
            let launch = prepare(&root, service, &install_dir, 16379)
                .await
                .expect("launch");
            let mut supervisor = Supervisor::default();
            supervisor
                .start("valkey", launch, &log_file(&root, "valkey"))
                .expect("start");
            tokio::time::sleep(std::time::Duration::from_millis(800)).await;

            assert!(supervisor.running("valkey"));
            assert!(supervisor.reap().is_empty(), "valkey exited early");
            assert!(
                tokio::net::TcpStream::connect("127.0.0.1:16379")
                    .await
                    .is_ok(),
                "valkey is not listening"
            );

            supervisor.stop("valkey").await.expect("stop");
        });

        let _ = fs::remove_dir_all(&root);
    }
}
