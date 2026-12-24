//! Lair's local certificate authority (mkcert-style), like Flock's: a root
//! name-constrained to the local TLD, so even a leaked key can't impersonate
//! real websites, and one leaf certificate per site.
//!
//! Certificates are generated with the system's `openssl`, so no extra crate
//! has to be downloaded. Trusting the root in the system store needs an
//! administrator, so it is a separate, explicit step ([`trust`]).

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use serde::Serialize;

pub const CA_NAME: &str = "Lair Local CA";

pub fn dir(data_dir: &Path) -> PathBuf {
    data_dir.join("certs")
}

pub fn ca_cert(data_dir: &Path) -> PathBuf {
    dir(data_dir).join("ca.crt")
}

pub fn ca_key(data_dir: &Path) -> PathBuf {
    dir(data_dir).join("ca.key")
}

fn anchor_name() -> &'static str {
    "lair-local-ca.crt"
}

/// The system trust store's source directories and the command that rebuilds
/// it: Debian and Ubuntu, Fedora and RHEL, Arch.
fn anchors() -> [(&'static str, &'static str); 3] {
    [
        ("/usr/local/share/ca-certificates", "update-ca-certificates"),
        ("/etc/pki/ca-trust/source/anchors", "update-ca-trust"),
        ("/etc/ca-certificates/trust-source/anchors", "update-ca-trust"),
    ]
}

fn run(program: &str, args: &[&str]) -> Result<(), String> {
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|error| format!("{program}: {error}"))?;

    if output.status.success() {
        return Ok(());
    }

    Err(format!(
        "{program} {} failed: {}",
        args.first().copied().unwrap_or(""),
        String::from_utf8_lossy(&output.stderr).trim()
    ))
}

fn output(program: &str, args: &[&str]) -> Result<String, String> {
    let result = Command::new(program)
        .args(args)
        .output()
        .map_err(|error| format!("{program}: {error}"))?;

    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr).trim().to_string());
    }

    Ok(String::from_utf8_lossy(&result.stdout).trim().to_string())
}

/// Creates the authority when missing and returns its certificate path.
pub fn ensure_ca(data_dir: &Path, tld: &str) -> Result<PathBuf, String> {
    let tld = tld.trim_start_matches('.');
    let dir = dir(data_dir);
    fs::create_dir_all(&dir).map_err(|error| error.to_string())?;

    let cert = ca_cert(data_dir);
    let key = ca_key(data_dir);

    if cert.exists() && key.exists() {
        return Ok(cert);
    }

    let key_path = key.to_string_lossy().to_string();
    let cert_path = cert.to_string_lossy().to_string();

    run(
        "openssl",
        &[
            "genpkey",
            "-algorithm",
            "EC",
            "-pkeyopt",
            "ec_paramgen_curve:P-256",
            "-out",
            &key_path,
        ],
    )?;

    let user = std::env::var("USER").unwrap_or_else(|_| "user".to_string());
    let host = fs::read_to_string("/etc/hostname")
        .map(|name| name.trim().to_string())
        .unwrap_or_default();
    let subject = format!("/CN={CA_NAME} ({user}@{host})/O=Lair local development");
    let constraints = format!(
        "nameConstraints=critical,permitted;DNS:.{tld},permitted;DNS:{tld},permitted;DNS:localhost"
    );

    run(
        "openssl",
        &[
            "req",
            "-x509",
            "-new",
            "-key",
            &key_path,
            "-sha256",
            "-days",
            "3650",
            "-out",
            &cert_path,
            "-subj",
            &subject,
            "-addext",
            "basicConstraints=critical,CA:TRUE,pathlen:0",
            "-addext",
            "keyUsage=critical,keyCertSign,cRLSign",
            "-addext",
            &constraints,
        ],
    )?;

    Ok(cert)
}

/// Issues (or reuses) the leaf certificate of a site: `domain`, `*.domain`
/// and `localhost`, as Flock does for its Vite dev server.
pub fn site_cert(data_dir: &Path, domain: &str) -> Result<(PathBuf, PathBuf), String> {
    let ca = ca_cert(data_dir);
    let ca_key_path = ca_key(data_dir);

    if !ca.exists() || !ca_key_path.exists() {
        return Err("the local certificate authority is not created yet".to_string());
    }

    let safe: String = domain
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let sites = dir(data_dir).join("sites");
    fs::create_dir_all(&sites).map_err(|error| error.to_string())?;

    let cert = sites.join(format!("{safe}.crt"));
    let key = sites.join(format!("{safe}.key"));

    if cert.exists() && key.exists() {
        return Ok((cert, key));
    }

    let csr = sites.join(format!("{safe}.csr"));
    let ext = sites.join(format!("{safe}.ext"));
    let key_path = key.to_string_lossy().to_string();
    let cert_path = cert.to_string_lossy().to_string();
    let csr_path = csr.to_string_lossy().to_string();
    let ext_path = ext.to_string_lossy().to_string();
    let ca_path = ca.to_string_lossy().to_string();
    let ca_key = ca_key_path.to_string_lossy().to_string();
    let subject = format!("/CN={domain}");

    run(
        "openssl",
        &[
            "genpkey",
            "-algorithm",
            "EC",
            "-pkeyopt",
            "ec_paramgen_curve:P-256",
            "-out",
            &key_path,
        ],
    )?;
    run(
        "openssl",
        &["req", "-new", "-key", &key_path, "-out", &csr_path, "-subj", &subject],
    )?;
    fs::write(
        &ext,
        format!(
            "subjectAltName=DNS:{domain},DNS:*.{domain},DNS:localhost\nbasicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature,keyEncipherment\nextendedKeyUsage=serverAuth\n"
        ),
    )
    .map_err(|error| error.to_string())?;

    let result = run(
        "openssl",
        &[
            "x509",
            "-req",
            "-in",
            &csr_path,
            "-CA",
            &ca_path,
            "-CAkey",
            &ca_key,
            "-CAcreateserial",
            "-out",
            &cert_path,
            "-days",
            "825",
            "-sha256",
            "-extfile",
            &ext_path,
        ],
    );

    let _ = fs::remove_file(&csr);
    let _ = fs::remove_file(&ext);
    result?;

    Ok((cert, key))
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub path: String,
    pub fingerprint: String,
    /// The system trust store has it.
    pub trusted: bool,
    /// Chrome (NSS) and Firefox have it too.
    pub browsers: bool,
}

impl Status {
    pub fn empty(data_dir: &Path) -> Self {
        Self {
            path: ca_cert(data_dir).display().to_string(),
            fingerprint: String::new(),
            trusted: false,
            browsers: false,
        }
    }
}

fn home_dir() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|home| home.is_absolute())
        .ok_or_else(|| "could not resolve the home directory".to_string())
}

/// The authority's certificate path, its SHA-256 fingerprint and where it is
/// trusted: the system store, and the browsers' own stores.
pub fn status(data_dir: &Path) -> Result<Status, String> {
    let cert = ca_cert(data_dir);

    if !cert.exists() {
        return Ok(Status::empty(data_dir));
    }

    let cert_path = cert.to_string_lossy().to_string();
    let fingerprint = output(
        "openssl",
        &["x509", "-in", &cert_path, "-noout", "-fingerprint", "-sha256"],
    )?;
    let trusted = anchors().iter().any(|(dir, _)| {
        fs::read(Path::new(dir).join(anchor_name()))
            .ok()
            .zip(fs::read(&cert).ok())
            .is_some_and(|(anchor, ours)| anchor == ours)
    });
    let user = user_name();
    let browsers = home_dir().is_ok_and(|home| {
        let pem = fs::read_to_string(&cert).unwrap_or_default();

        nss_databases(&home)
            .iter()
            .all(|db| nss_has(db, &pem))
            && firefox_trusted(&user, &cert)
    });

    Ok(Status {
        path: cert_path,
        fingerprint: fingerprint
            .trim_start_matches("sha256 Fingerprint=")
            .to_string(),
        trusted,
        browsers,
    })
}

fn user_name() -> String {
    std::env::var("USER").unwrap_or_else(|_| "user".to_string())
}

const NSS_NICKNAME: &str = "Lair CA";

/// The NSS databases the Chromium family reads on Linux: the shared one
/// (created when missing, so a browser installed later finds the CA) and
/// those of Snap and Flatpak browsers that exist.
fn nss_databases(home: &Path) -> Vec<PathBuf> {
    let mut databases = vec![home.join(".pki").join("nssdb")];

    if let Ok(entries) = fs::read_dir(home.join("snap")) {
        for entry in entries.flatten() {
            let db = entry.path().join("current").join(".pki").join("nssdb");

            if db.is_dir() {
                databases.push(db);
            }
        }
    }

    if let Ok(entries) = fs::read_dir(home.join(".var").join("app")) {
        for entry in entries.flatten() {
            let db = entry.path().join(".pki").join("nssdb");

            if db.is_dir() {
                databases.push(db);
            }
        }
    }

    databases
}

/// Whether the NSS tools (`certutil`) are available on this machine.
fn has_certutil() -> bool {
    Command::new("certutil")
        .arg("-H")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok()
}

fn certutil(args: &[&str]) -> Result<(), String> {
    let output = Command::new("certutil")
        .args(args)
        .output()
        .map_err(|error| {
            format!("certutil: {error} (install libnss3-tools or nss-tools)")
        })?;

    if output.status.success() {
        return Ok(());
    }

    Err(format!(
        "certutil {}: {}",
        args.first().copied().unwrap_or(""),
        String::from_utf8_lossy(&output.stderr).trim()
    ))
}

/// Compares a PEM certificate to another, ignoring the header lines and the
/// line breaks (certutil rewraps them).
fn same_pem(a: &[u8], b: &str) -> bool {
    fn body(text: &str) -> String {
        text.lines()
            .filter(|line| !line.trim_start().starts_with("-----"))
            .flat_map(str::split_whitespace)
            .collect()
    }

    body(&String::from_utf8_lossy(a)) == body(b)
}

fn nss_has(db: &Path, ca_pem: &str) -> bool {
    let source = format!("sql:{}", db.display());

    Command::new("certutil")
        .args(["-L", "-d", &source, "-n", NSS_NICKNAME, "-a"])
        .output()
        .map(|output| output.status.success() && same_pem(&output.stdout, ca_pem))
        .unwrap_or(false)
}

/// Adds the authority to Chrome's NSS databases (no administrator needed).
/// Returns `false` when the NSS tools are not installed, so the rest of the
/// trust store can still be configured instead of failing the whole step.
fn trust_nss(home: &Path, ca: &Path) -> Result<bool, String> {
    if !has_certutil() {
        log::warn!(
            "certutil is not installed: skipping Chrome/Chromium certificate trust (install libnss3-tools on Debian/Ubuntu or nss-tools on Fedora/RHEL)"
        );
        return Ok(false);
    }

    let pem = fs::read_to_string(ca).map_err(|error| error.to_string())?;

    for db in nss_databases(home) {
        let source = format!("sql:{}", db.display());

        if !db.join("cert9.db").exists() {
            fs::create_dir_all(&db).map_err(|error| error.to_string())?;
            certutil(&["-N", "-d", &source, "--empty-password"])?;
        }

        if nss_has(&db, &pem) {
            continue;
        }

        // A stale entry under our nickname would keep the old certificate.
        let _ = Command::new("certutil")
            .args(["-D", "-d", &source, "-n", NSS_NICKNAME])
            .output();
        certutil(&[
            "-A",
            "-d",
            &source,
            "-t",
            "C,,",
            "-n",
            NSS_NICKNAME,
            "-i",
            &ca.to_string_lossy(),
        ])?;
    }

    Ok(true)
}

fn remove_nss(home: &Path) {
    for db in nss_databases(home) {
        if !db.join("cert9.db").exists() {
            continue;
        }

        let source = format!("sql:{}", db.display());
        let _ = Command::new("certutil")
            .args(["-D", "-d", &source, "-n", NSS_NICKNAME])
            .output();
    }
}

fn firefox_dir() -> PathBuf {
    PathBuf::from("/etc/firefox/policies")
}

fn firefox_ca(user: &str) -> PathBuf {
    firefox_dir().join(format!("lair-{user}.crt"))
}

fn firefox_policies() -> PathBuf {
    firefox_dir().join("policies.json")
}

fn install_list(doc: &serde_json::Value) -> Vec<String> {
    doc["policies"]["Certificates"]["Install"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn set_install_list(doc: &mut serde_json::Value, list: Vec<String>) {
    doc["policies"]["Certificates"]["Install"] = serde_json::json!(list);
}

/// policies.json with `ca` in `policies.Certificates.Install`, keeping what an
/// administrator set for other policies.
fn firefox_policy(existing: Option<&str>, ca: &Path) -> Result<String, String> {
    let mut doc: serde_json::Value = existing
        .and_then(|text| serde_json::from_str(text).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::json!({}));
    let mut list = install_list(&doc);
    let ca = ca.display().to_string();

    if !list.iter().any(|entry| entry == &ca) {
        list.push(ca);
    }

    set_install_list(&mut doc, list);

    serde_json::to_string_pretty(&doc)
        .map(|text| text + "\n")
        .map_err(|error| error.to_string())
}

fn firefox_trusted(user: &str, ca: &Path) -> bool {
    let installed = fs::read(firefox_ca(user))
        .ok()
        .zip(fs::read(ca).ok())
        .is_some_and(|(installed, ours)| installed == ours);

    installed
        && fs::read_to_string(firefox_policies())
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .map(|doc| {
                install_list(&doc)
                    .iter()
                    .any(|entry| entry == &firefox_ca(user).display().to_string())
            })
            .unwrap_or(false)
}

/// Trusts the authority everywhere a browser reads it: the system store,
/// Chrome's NSS databases and Firefox's policy, asking for the administrator
/// password through polkit (`pkexec`) only when one of the rooted stores is
/// missing it. Only Linux is implemented.
pub fn trust(data_dir: &Path) -> Result<String, String> {
    let cert = ca_cert(data_dir);

    if !cert.exists() {
        return Err("the local certificate authority is not created yet".to_string());
    }

    if !cfg!(target_os = "linux") {
        return Err("trusting the certificate is only implemented on Linux".to_string());
    }

    let home = home_dir()?;
    let user = user_name();

    // Chrome and the Chromium family read NSS databases, not the system store.
    let nss_trusted = trust_nss(&home, &cert)?;

    let (dir, update) = anchors()
        .into_iter()
        .find(|(dir, _)| Path::new(dir).is_dir())
        .unwrap_or(("/usr/local/share/ca-certificates", "update-ca-certificates"));
    let anchor = Path::new(dir).join(anchor_name());
    let system_trusted = fs::read(&anchor)
        .ok()
        .zip(fs::read(&cert).ok())
        .is_some_and(|(anchored, ours)| anchored == ours);
    let firefox_ok = firefox_trusted(&user, &cert);
    let policy_path = firefox_policies();
    let policy = firefox_policy(
        fs::read_to_string(&policy_path).ok().as_deref(),
        &firefox_ca(&user),
    )?;
    let policy_tmp = data_dir.join("certs").join("policies.json");
    fs::write(&policy_tmp, policy).map_err(|error| error.to_string())?;

    if !system_trusted || !firefox_ok {
        let script = format!(
            "install -D -m 644 \"$1\" \"{}\" && {update} && install -D -m 644 \"$1\" \"{}\" && install -D -m 644 \"$2\" \"{}\"",
            anchor.display(),
            firefox_ca(&user).display(),
            policy_path.display()
        );
        let result = Command::new("timeout")
            .args([
                "180",
                "pkexec",
                "sh",
                "-c",
                &script,
                "sh",
                &cert.to_string_lossy(),
                &policy_tmp.to_string_lossy(),
            ])
            .stdin(std::process::Stdio::null())
            .status()
            .map_err(|error| format!("pkexec: {error}"))?;

        if !result.success() {
            return Err(format!(
                "the trust store was not changed; copy {} into {} and run {update}",
                cert.display(),
                dir
            ));
        }
    }

    if nss_trusted {
        Ok("the certificate is trusted by the system and your browsers".to_string())
    } else {
        Ok("the certificate is trusted by the system and Firefox; Chrome/Chromium trust was skipped because certutil is not installed (install libnss3-tools on Debian/Ubuntu or nss-tools on Fedora/RHEL)".to_string())
    }
}

/// Removes the authority from every store, asking for the administrator
/// password through polkit on Linux.
pub fn untrust(data_dir: &Path) -> Result<String, String> {
    if !cfg!(target_os = "linux") {
        return Err("removing the trusted certificate is only implemented on Linux".to_string());
    }

    let home = home_dir()?;
    let user = user_name();
    remove_nss(&home);

    let anchor = anchors()
        .into_iter()
        .map(|(dir, update)| (Path::new(dir).join(anchor_name()), update))
        .find(|(path, _)| path.exists());
    let ca_file = firefox_ca(&user);
    let policy_path = firefox_policies();

    if anchor.is_none() && !ca_file.exists() && !policy_path.exists() {
        return Ok("the certificate was not trusted".to_string());
    }

    let update = anchor
        .as_ref()
        .map(|(_, update)| *update)
        .unwrap_or("update-ca-certificates");
    let policy_tmp = data_dir.join("certs").join("policies.json");
    let policy = fs::read_to_string(&policy_path)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .map(|mut doc| {
            let ca = ca_file.display().to_string();
            let list = install_list(&doc)
                .into_iter()
                .filter(|entry| entry != &ca)
                .collect();
            set_install_list(&mut doc, list);
            serde_json::to_string_pretty(&doc).map(|text| text + "\n")
        })
        .transpose()
        .map_err(|error| error.to_string())?;

    if let Some(policy) = &policy {
        fs::write(&policy_tmp, policy).map_err(|error| error.to_string())?;
    }

    let mut script = String::new();

    if let Some((anchor, _)) = &anchor {
        script.push_str(&format!("rm -f \"{}\" && {update}; ", anchor.display()));
    }

    script.push_str(&format!("rm -f \"{}\"; ", ca_file.display()));

    if policy.is_some() {
        script.push_str(&format!(
            "install -D -m 644 \"$1\" \"{}\"",
            policy_path.display()
        ));
    }

    let result = Command::new("timeout")
        .args([
            "180",
            "pkexec",
            "sh",
            "-c",
            &script,
            "sh",
            &policy_tmp.to_string_lossy(),
        ])
        .stdin(std::process::Stdio::null())
        .status()
        .map_err(|error| format!("pkexec: {error}"))?;

    if !result.success() {
        return Err("the trusted certificate could not be removed".to_string());
    }

    Ok("the certificate is no longer trusted".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unsafe_domain_stays_inside_the_sites_folder() {
        let data = std::env::temp_dir().join("lair-certs-test-path");
        let _ = fs::remove_dir_all(&data);
        fs::create_dir_all(dir(&data)).expect("dir");
        fs::write(ca_cert(&data), "ca").expect("ca");
        fs::write(ca_key(&data), "key").expect("key");

        // The certificate exists already: the call returns it without running
        // openssl, so only the path mapping is under test.
        let safe = data.join("certs").join("sites");
        fs::create_dir_all(&safe).expect("sites");
        fs::write(safe.join("a-b.test.crt"), "crt").expect("crt");
        fs::write(safe.join("a-b.test.key"), "key").expect("key");

        let (cert, key) = site_cert(&data, "a/b.test").expect("paths");
        assert_eq!(cert, safe.join("a-b.test.crt"));
        assert_eq!(key, safe.join("a-b.test.key"));

        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn creates_a_reusable_authority_and_site_certificates() {
        if Command::new("openssl").arg("version").output().is_err() {
            return; // no openssl on this machine
        }

        let data = std::env::temp_dir().join("lair-certs-test-real");
        let _ = fs::remove_dir_all(&data);

        let ca = ensure_ca(&data, ".test").expect("ca");
        assert!(ca.exists(), "the authority certificate was written");
        assert_eq!(ensure_ca(&data, ".test").expect("again"), ca, "reused");

        let (cert, key) = site_cert(&data, "acme.test").expect("site certificate");
        assert!(cert.exists() && key.exists());

        let verified = Command::new("openssl")
            .args([
                "verify",
                "-CAfile",
                &ca.to_string_lossy(),
                &cert.to_string_lossy(),
            ])
            .output()
            .expect("openssl verify");
        assert!(
            verified.status.success(),
            "{}",
            String::from_utf8_lossy(&verified.stderr)
        );

        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn status_is_empty_without_an_authority() {
        let data = std::env::temp_dir().join("lair-certs-test-empty");
        let _ = fs::remove_dir_all(&data);
        let status = status(&data).expect("status");
        assert!(!status.trusted);
        assert!(!status.browsers);
        assert_eq!(status.fingerprint, "");
    }

    #[test]
    fn the_firefox_policy_adds_our_ca_once_and_keeps_others() {
        let ca = Path::new("/etc/firefox/policies/lair-a.crt");
        let existing = r#"{"policies":{"Certificates":{"Install":["/other.crt"]}}}"#;

        let first = firefox_policy(Some(existing), ca).expect("policy");
        let again = firefox_policy(Some(&first), ca).expect("again");

        assert_eq!(first, again, "idempotent");

        let doc: serde_json::Value = serde_json::from_str(&first).expect("json");
        let list = install_list(&doc);
        assert!(list.contains(&"/other.crt".to_string()), "kept");
        assert!(list.contains(&"/etc/firefox/policies/lair-a.crt".to_string()));
        assert_eq!(list.len(), 2);
    }

    #[test]
    fn nss_databases_include_snap_and_flatpak_browsers() {
        let home = std::env::temp_dir().join("lair-certs-test-nss");
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(home.join("snap/chromium/current/.pki/nssdb")).expect("snap");
        fs::create_dir_all(home.join(".var/app/com.brave.Browser/.pki/nssdb")).expect("flatpak");

        let databases = nss_databases(&home);
        assert!(
            databases.contains(&home.join(".pki/nssdb")),
            "the shared db is always listed so it can be created"
        );
        assert!(
            databases
                .iter()
                .any(|db| db.ends_with("snap/chromium/current/.pki/nssdb"))
        );
        assert!(
            databases
                .iter()
                .any(|db| db.ends_with(".var/app/com.brave.Browser/.pki/nssdb"))
        );

        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn pem_comparison_ignores_headers_and_wrapping() {
        let pem =
            "-----BEGIN CERTIFICATE-----\nQUJD\nREVG\n-----END CERTIFICATE-----\n";
        assert!(same_pem(
            pem.as_bytes(),
            "-----BEGIN CERTIFICATE-----\nQUJDREVG\n-----END CERTIFICATE-----"
        ));
        assert!(!same_pem(
            pem.as_bytes(),
            "-----BEGIN CERTIFICATE-----\nTk9Q\n-----END CERTIFICATE-----"
        ));
    }
}
