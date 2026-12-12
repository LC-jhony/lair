use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Serialize;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
};

pub const DEFAULT_PORT: u16 = 2525;
pub const DEFAULT_INBOX: &str = "default";
pub const MAX_MESSAGE_BYTES: usize = 25 << 20;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: String,
    pub inbox: String,
    pub from: String,
    pub to: Vec<String>,
    pub subject: String,
    pub date: String,
    pub size: u64,
    pub path: String,
}

pub fn root(data_dir: &Path) -> PathBuf {
    data_dir.join("mail")
}

/// Turns an SMTP username into a safe inbox folder name (Flock's InboxName).
pub fn inbox_name(username: &str) -> String {
    let mut name = String::new();

    for c in username.trim().to_lowercase().chars() {
        match c {
            'a'..='z' | '0'..='9' | '-' | '_' | '.' => name.push(c),
            _ => name.push('-'),
        }
    }

    let mut name = name.trim_matches(|c| c == '.' || c == '-').to_string();

    if name.len() > 64 {
        name.truncate(64);
    }

    if name.is_empty() || name == "null" {
        DEFAULT_INBOX.to_string()
    } else {
        name
    }
}

static SEQ: AtomicU64 = AtomicU64::new(0);

fn new_id() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);

    format!(
        "{nanos:019}-{:06}",
        SEQ.fetch_add(1, Ordering::Relaxed) % 1_000_000
    )
}

pub fn store(data_dir: &Path, inbox: &str, data: &[u8]) -> Result<PathBuf, String> {
    let dir = root(data_dir).join(inbox);
    fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    let path = dir.join(format!("{}.eml", new_id()));
    fs::write(&path, data).map_err(|error| error.to_string())?;
    Ok(path)
}

fn read_summary(inbox: &str, path: &Path) -> Option<Message> {
    let meta = fs::metadata(path).ok()?;
    let text = fs::read_to_string(path).unwrap_or_default();
    let mut from = String::new();
    let mut to = Vec::new();
    let mut subject = String::new();
    let mut date = String::new();

    for line in text.lines() {
        if line.is_empty() {
            break;
        }

        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();

        match key.trim().to_ascii_lowercase().as_str() {
            "from" => from = value.to_string(),
            "to" => {
                to = value
                    .split(',')
                    .map(|part| part.trim().to_string())
                    .filter(|part| !part.is_empty())
                    .collect()
            }
            "subject" => subject = value.to_string(),
            "date" => date = value.to_string(),
            _ => {}
        }
    }

    Some(Message {
        id: path.file_stem()?.to_string_lossy().to_string(),
        inbox: inbox.to_string(),
        from,
        to,
        subject,
        date,
        size: meta.len(),
        path: path.display().to_string(),
    })
}

/// Every caught message across all inboxes, newest first.
pub fn list(data_dir: &Path) -> Vec<Message> {
    let mut messages = Vec::new();
    let Ok(inboxes) = fs::read_dir(root(data_dir)) else {
        return messages;
    };

    for inbox in inboxes.flatten() {
        if !inbox.path().is_dir() {
            continue;
        }
        let name = inbox.file_name().to_string_lossy().to_string();
        let Ok(files) = fs::read_dir(inbox.path()) else {
            continue;
        };

        for file in files.flatten() {
            let path = file.path();
            if path
                .extension()
                .map(|extension| extension != "eml")
                .unwrap_or(true)
            {
                continue;
            }
            if let Some(message) = read_summary(&name, &path) {
                messages.push(message);
            }
        }
    }

    messages.sort_by(|a, b| b.id.cmp(&a.id));
    messages
}

/// Reads one message, only from inside the mail folder.
pub fn read_message(data_dir: &Path, path: &str) -> Result<String, String> {
    let root = root(data_dir)
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let file = PathBuf::from(path)
        .canonicalize()
        .map_err(|error| error.to_string())?;

    if !file.starts_with(&root) {
        return Err(format!("{path} is not a caught message"));
    }

    fs::read_to_string(&file).map_err(|error| error.to_string())
}

pub fn clear(data_dir: &Path, inbox: &str) -> Result<(), String> {
    let target = if inbox.is_empty() {
        root(data_dir)
    } else {
        root(data_dir).join(inbox_name(inbox))
    };

    if target.exists() {
        fs::remove_dir_all(&target).map_err(|error| error.to_string())?;
    }

    Ok(())
}

pub struct Running {
    pub addr: String,
    pub task: tokio::task::JoinHandle<()>,
}

/// Binds the SMTP catcher and serves it in the background.
pub async fn start(data_dir: &Path, port: u16) -> Result<Running, String> {
    fs::create_dir_all(root(data_dir)).map_err(|error| error.to_string())?;
    let data_dir = data_dir.to_path_buf();

    let listener = TcpListener::bind(("127.0.0.1", port))
        .await
        .map_err(|error| format!("smtp listen: {error}"))?;
    let addr = listener
        .local_addr()
        .map_err(|error| error.to_string())?
        .to_string();

    let task = tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                break;
            };
            let data_dir = data_dir.clone();
            tokio::spawn(async move {
                let _ = session(stream, data_dir).await;
            });
        }
    });

    Ok(Running { addr, task })
}

async fn reply(writer: &mut tokio::net::tcp::OwnedWriteHalf, text: &str) -> Result<(), String> {
    writer
        .write_all(text.as_bytes())
        .await
        .map_err(|error| error.to_string())
}

fn user_of_plain(payload: &str) -> Option<String> {
    let raw = STANDARD.decode(payload.trim()).ok()?;
    let parts: Vec<&[u8]> = raw.split(|byte| *byte == 0).collect();

    if parts.len() >= 3 {
        Some(String::from_utf8_lossy(parts[1]).to_string())
    } else {
        None
    }
}

fn user_of_login(payload: &str) -> Option<String> {
    let raw = STANDARD.decode(payload.trim()).ok()?;
    Some(String::from_utf8_lossy(&raw).to_string())
}

async fn session(stream: TcpStream, data_dir: PathBuf) -> Result<(), String> {
    let (reader, mut writer) = stream.into_split();
    let mut reader = BufReader::new(reader);
    let mut inbox = DEFAULT_INBOX.to_string();

    reply(&mut writer, "220 lair mail catcher\r\n").await?;
    let mut line = String::new();

    loop {
        line.clear();

        if reader
            .read_line(&mut line)
            .await
            .map_err(|error| error.to_string())?
            == 0
        {
            break;
        }

        let command = line.trim_end().to_string();
        let upper = command.to_uppercase();

        if upper.starts_with("EHLO") || upper.starts_with("HELO") {
            reply(
                &mut writer,
                "250-lair\r\n250-AUTH PLAIN LOGIN\r\n250-SIZE 26214400\r\n250 8BITMIME\r\n",
            )
            .await?;
        } else if upper.starts_with("AUTH PLAIN") {
            let payload = command.split_whitespace().nth(2).map(str::to_string);
            let user = match payload {
                Some(payload) => user_of_plain(&payload),
                None => {
                    reply(&mut writer, "334 \r\n").await?;
                    line.clear();
                    let _ = reader
                        .read_line(&mut line)
                        .await
                        .map_err(|e| e.to_string())?;
                    user_of_plain(line.trim())
                }
            };

            if let Some(user) = user {
                inbox = inbox_name(&user);
            }
            reply(&mut writer, "235 2.7.0 Authentication successful\r\n").await?;
        } else if upper.starts_with("AUTH LOGIN") {
            reply(&mut writer, "334 VXNlcm5hbWU6\r\n").await?;
            line.clear();
            let _ = reader
                .read_line(&mut line)
                .await
                .map_err(|e| e.to_string())?;
            let user = user_of_login(line.trim());

            reply(&mut writer, "334 UGFzc3dvcmQ6\r\n").await?;
            line.clear();
            let _ = reader
                .read_line(&mut line)
                .await
                .map_err(|e| e.to_string())?;

            if let Some(user) = user {
                inbox = inbox_name(&user);
            }
            reply(&mut writer, "235 2.7.0 Authentication successful\r\n").await?;
        } else if upper.starts_with("MAIL FROM") || upper.starts_with("RCPT TO") {
            reply(&mut writer, "250 2.1.0 Ok\r\n").await?;
        } else if upper.starts_with("DATA") {
            reply(&mut writer, "354 End data with <CR><LF>.<CR><LF>\r\n").await?;
            let mut body = Vec::new();
            let mut too_big = false;

            loop {
                line.clear();
                let read = reader
                    .read_line(&mut line)
                    .await
                    .map_err(|e| e.to_string())?;
                if read == 0 || line == ".\r\n" || line == ".\n" {
                    break;
                }

                let content = match line.strip_prefix("..") {
                    Some(rest) => format!(".{rest}"),
                    None => line.clone(),
                };

                if body.len() + content.len() > MAX_MESSAGE_BYTES {
                    too_big = true;
                    continue;
                }
                if !too_big {
                    body.extend_from_slice(content.as_bytes());
                }
            }

            if too_big {
                reply(&mut writer, "552 5.3.4 Message too big\r\n").await?;
            } else {
                match store(&data_dir, &inbox, &body) {
                    Ok(_) => reply(&mut writer, "250 2.0.0 Ok: queued\r\n").await?,
                    Err(error) => reply(&mut writer, &format!("451 4.3.0 {error}\r\n")).await?,
                }
            }
        } else if upper.starts_with("RSET") || upper.starts_with("NOOP") {
            reply(&mut writer, "250 2.0.0 Ok\r\n").await?;
        } else if upper.starts_with("QUIT") {
            reply(&mut writer, "221 2.0.0 Bye\r\n").await?;
            break;
        } else {
            reply(&mut writer, "500 5.5.1 Command unrecognized\r\n").await?;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inbox_names_are_safe() {
        assert_eq!(inbox_name("My App"), "my-app");
        assert_eq!(inbox_name("../../etc"), "etc");
        assert_eq!(inbox_name(""), "default");
        assert_eq!(inbox_name("null"), "default");
        assert_eq!(inbox_name("ACME_Shop.1"), "acme_shop.1");
    }

    #[test]
    fn catches_mail_over_smtp() {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

        async fn read_reply(
            lines: &mut tokio::io::Lines<BufReader<tokio::net::tcp::OwnedReadHalf>>,
        ) -> String {
            let mut last = String::new();

            while let Ok(Some(line)) = lines.next_line().await {
                last = line;
                if last.len() >= 4 && last.as_bytes()[3] == b' ' {
                    break;
                }
            }

            last
        }

        let data = std::env::temp_dir().join("lair-mail-smtp-test");
        let _ = fs::remove_dir_all(&data);
        let runtime = tokio::runtime::Runtime::new().unwrap();

        runtime.block_on(async {
            let server = start(&data, 0).await.expect("start");
            let stream = tokio::net::TcpStream::connect(&server.addr)
                .await
                .expect("connect");
            let (read, mut write) = stream.into_split();
            let mut lines = BufReader::new(read).lines();

            assert!(read_reply(&mut lines).await.starts_with("220"));

            write.write_all(b"EHLO test\r\n").await.unwrap();
            assert!(read_reply(&mut lines).await.starts_with("250"));

            let payload = STANDARD.encode("\0app\0secret");
            write
                .write_all(format!("AUTH PLAIN {payload}\r\n").as_bytes())
                .await
                .unwrap();
            assert!(read_reply(&mut lines).await.starts_with("235"));

            for command in [
                "MAIL FROM:<sender@example.com>\r\n",
                "RCPT TO:<dev@acme.test>\r\n",
            ] {
                write.write_all(command.as_bytes()).await.unwrap();
                assert!(read_reply(&mut lines).await.starts_with("250"));
            }

            write.write_all(b"DATA\r\n").await.unwrap();
            assert!(read_reply(&mut lines).await.starts_with("354"));
            write
                .write_all(b"Subject: hi\r\n\r\nbody\r\n.\r\n")
                .await
                .unwrap();
            assert!(read_reply(&mut lines).await.starts_with("250"));
            write.write_all(b"QUIT\r\n").await.unwrap();

            let messages = list(&data);
            assert_eq!(messages.len(), 1);
            assert_eq!(
                messages[0].inbox, "app",
                "the AUTH username picks the inbox"
            );
            assert_eq!(messages[0].subject, "hi");

            server.task.abort();
        });

        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn stores_and_lists_messages() {
        let data = std::env::temp_dir().join("lair-mail-store-test");
        let _ = fs::remove_dir_all(&data);

        let raw = b"From: sender@example.com\r\nTo: dev@acme.test\r\nSubject: Welcome\r\nDate: Thu, 10 Dec 2026 10:00:00 +0000\r\n\r\nHello there\r\n";
        let path = store(&data, "acme", raw).expect("store");
        assert!(path.exists());

        let messages = list(&data);
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].inbox, "acme");
        assert_eq!(messages[0].subject, "Welcome");
        assert_eq!(messages[0].to, vec!["dev@acme.test".to_string()]);
        assert!(
            read_message(&data, &messages[0].path)
                .expect("read")
                .contains("Hello there")
        );
        assert!(read_message(&data, "/etc/hostname").is_err());

        clear(&data, "").expect("clear");
        assert!(list(&data).is_empty());
        let _ = fs::remove_dir_all(&data);
    }
}
