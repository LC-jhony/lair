//! `lair mcp`: Lair's MCP server on stdio, which AI agents (Claude Code,
//! Cursor, …) start to work with Lair. JSON-RPC 2.0 messages, one per line,
//! as the Model Context Protocol's stdio transport defines.
//!
//! The tools are read-only (plus waking a dev server): the daemon owns
//! `config` and the sites, so agents ask it for state instead of editing it.

use std::{
    io::{BufRead, Write},
    path::Path,
};

use crate::exec;

/// Handles `lair mcp` when called with it: `None` when this isn't one.
pub fn from_args(args: &[String]) -> Option<i32> {
    if args.first().map(String::as_str) != Some("mcp") {
        return None;
    }

    Some(match run() {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("lair: {error}");
            1
        }
    })
}

fn run() -> Result<(), String> {
    let data_dir = exec::data_dir()?;
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();

    for line in stdin.lock().lines() {
        let line = line.map_err(|error| error.to_string())?;
        if line.trim().is_empty() {
            continue;
        }

        let response = match serde_json::from_str::<serde_json::Value>(&line) {
            Ok(message) => handle(&message, &data_dir),
            Err(_) => Some(serde_json::json!({
                "jsonrpc": "2.0",
                "id": null,
                "error": {"code": -32700, "message": "parse error"},
            })),
        };

        if let Some(response) = response {
            writeln!(stdout, "{response}").map_err(|error| error.to_string())?;
            stdout.flush().map_err(|error| error.to_string())?;
        }
    }

    Ok(())
}

/// Answers one JSON-RPC message, `None` for notifications (no `id`).
fn handle(message: &serde_json::Value, data_dir: &Path) -> Option<serde_json::Value> {
    let id = message.get("id").cloned();
    // Notifications (initialized, cancelled, …) have no id and no answer.
    let id = id?;

    let method = message
        .get("method")
        .and_then(|method| method.as_str())
        .unwrap_or_default();
    let params = message.get("params").cloned().unwrap_or_default();

    let result = match method {
        "initialize" => Ok(serde_json::json!({
            // Echo the client's version: the server speaks the same protocol.
            "protocolVersion": params.get("protocolVersion").cloned().unwrap_or(serde_json::json!("2024-11-05")),
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "lair", "version": env!("CARGO_PKG_VERSION")},
        })),
        "ping" => Ok(serde_json::json!({})),
        "tools/list" => Ok(serde_json::json!({ "tools": tools() })),
        "tools/call" => Ok(call_tool(&params, data_dir)),
        other => Err((-32601, format!("method {other:?} not found"))),
    };

    Some(match result {
        Ok(result) => serde_json::json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err((code, message)) => serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {"code": code, "message": message},
        }),
    })
}

fn tools() -> serde_json::Value {
    serde_json::json!([
        {
            "name": "sites_list",
            "description": "List the sites Lair serves: name, address, folder, PHP and Node versions.",
            "inputSchema": {"type": "object", "properties": {}, "required": []},
        },
        {
            "name": "server_status",
            "description": "The background server's state, from the Lair daemon when it runs.",
            "inputSchema": {"type": "object", "properties": {}, "required": []},
        },
        {
            "name": "wake_site",
            "description": "Start a Node.js site's dev server (when the server runs) and report its state.",
            "inputSchema": {
                "type": "object",
                "properties": {"site": {"type": "string", "description": "The site name, as sites_list shows it."}},
                "required": ["site"],
            },
        },
    ])
}

/// Runs one tool call: a result with its text, or the error as an `isError`
/// result (the protocol's way for tool failures, not a JSON-RPC error).
fn call_tool(params: &serde_json::Value, data_dir: &Path) -> serde_json::Value {
    let name = params
        .get("name")
        .and_then(|name| name.as_str())
        .unwrap_or_default();
    let args = params.get("arguments").cloned().unwrap_or_default();

    match run_tool(name, &args, data_dir) {
        Ok(text) => serde_json::json!({"content": [{"type": "text", "text": text}]}),
        Err(error) => serde_json::json!({
            "content": [{"type": "text", "text": error}],
            "isError": true,
        }),
    }
}

fn run_tool(name: &str, args: &serde_json::Value, data_dir: &Path) -> Result<String, String> {
    match name {
        "sites_list" => {
            let rows: Vec<serde_json::Value> = crate::sites::load(data_dir)
                .iter()
                .map(|site| {
                    serde_json::json!({
                        "name": site.name,
                        "address": site.address,
                        "path": site.path,
                        "documentRoot": site.document_root,
                        "phpVersion": site.php_version,
                        "nodeVersion": site.node_version,
                        "kind": site.kind,
                    })
                })
                .collect();
            serde_json::to_string_pretty(&rows).map_err(|error| error.to_string())
        }

        "server_status" => {
            if let Some(reply) = crate::daemon::status_via_socket() {
                return Ok(reply);
            }
            let wake = data_dir.join("run").join("wake.sock").exists();
            Ok(serde_json::json!({"running": false, "wakeSocket": wake}).to_string())
        }

        "wake_site" => {
            let site = args
                .get("site")
                .and_then(|site| site.as_str())
                .ok_or("wake_site needs a site")?;
            wake_site(data_dir, site)
        }

        other => Err(format!("unknown tool {other:?}")),
    }
}

/// Asks the running server to start a site's dev server, and reports it.
#[cfg(unix)]
fn wake_site(data_dir: &Path, site: &str) -> Result<String, String> {
    use std::io::{BufRead, BufReader};

    let path = data_dir.join("run").join("wake.sock");
    let mut stream = std::os::unix::net::UnixStream::connect(&path).map_err(|error| {
        format!(
            "the wake socket isn't running ({}): start the server first: {error}",
            path.display()
        )
    })?;

    let message = serde_json::json!({"site": site});
    writeln!(stream, "{message}").map_err(|error| error.to_string())?;

    let mut line = String::new();
    BufReader::new(stream)
        .read_line(&mut line)
        .map_err(|error| error.to_string())?;
    Ok(line.trim().to_string())
}

#[cfg(not(unix))]
fn wake_site(_data_dir: &Path, _site: &str) -> Result<String, String> {
    Err("waking a dev server is not supported on this platform".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("lair-mcp-test-{name}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("scratch");
        dir
    }

    fn request(id: i64, method: &str, params: serde_json::Value) -> serde_json::Value {
        serde_json::json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
    }

    #[test]
    fn initialize_echoes_the_protocol_version() {
        let dir = scratch("init");
        let reply = handle(
            &request(1, "initialize", serde_json::json!({"protocolVersion": "2025-06-18"})),
            &dir,
        )
        .expect("reply");
        assert_eq!(reply["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(reply["result"]["serverInfo"]["name"], "lair");
        assert_eq!(reply["result"]["capabilities"]["tools"], serde_json::json!({}));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn notifications_get_no_answer() {
        let dir = scratch("notif");
        assert!(handle(
            &serde_json::json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
            &dir
        )
        .is_none());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn tools_are_listed() {
        let dir = scratch("tools");
        let reply = handle(&request(2, "tools/list", serde_json::json!({})), &dir).expect("reply");
        let names: Vec<&str> = reply["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["sites_list", "server_status", "wake_site"]);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn sites_list_reads_the_registry() {
        let dir = scratch("sites");
        fs::write(
            dir.join("sites.json"),
            r#"[{"id":"a","name":"acme","path":"/home/me/Lair/acme","address":"acme.test","domains":["acme.test"],"documentRoot":"public","phpVersion":"8.5.13","nodeVersion":"26.15.0","servedBy":"PHP-FPM","status":"running","kind":"php"}]"#,
        )
        .expect("sites.json");

        let reply = handle(
            &request(
                3,
                "tools/call",
                serde_json::json!({"name": "sites_list", "arguments": {}}),
            ),
            &dir,
        )
        .expect("reply");

        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("\"acme\""), "{text}");
        assert!(text.contains("acme.test"));
        assert!(reply["result"].get("isError").is_none());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_failing_tool_is_an_iserror_result() {
        let dir = scratch("error");

        let reply = handle(
            &request(
                4,
                "tools/call",
                serde_json::json!({"name": "wake_site", "arguments": {}}),
            ),
            &dir,
        )
        .expect("reply");
        assert_eq!(reply["result"]["isError"], true);
        assert!(reply["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("needs a site"));

        let unknown = handle(
            &request(
                5,
                "tools/call",
                serde_json::json!({"name": "nope", "arguments": {}}),
            ),
            &dir,
        )
        .expect("reply");
        assert_eq!(unknown["result"]["isError"], true);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn unknown_methods_are_jsonrpc_errors() {
        let dir = scratch("method");
        let reply = handle(&request(6, "nope", serde_json::json!({})), &dir).expect("reply");
        assert_eq!(reply["error"]["code"], -32601);
        let _ = fs::remove_dir_all(dir);
    }
}
