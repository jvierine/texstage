// Use Codex's public CLI for both discovery and delivery. Never resume or fork a chat.
use super::*;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader};
use std::process::{Child, Stdio};

#[derive(Clone, Debug, Deserialize)]
pub struct Thread {
    pub id: String,
    pub name: Option<String>,
    #[serde(default)]
    preview: String,
}
impl Thread {
    pub fn label(&self) -> String {
        let title = self
            .name
            .as_deref()
            .unwrap_or(&self.preview)
            .lines()
            .next()
            .unwrap_or("Untitled");
        format!(
            "{}   ·   {}",
            title.chars().take(34).collect::<String>(),
            self.id
                .chars()
                .rev()
                .take(6)
                .collect::<String>()
                .chars()
                .rev()
                .collect::<String>()
        )
    }
}
pub fn list() -> Result<Vec<Thread>> {
    let mut child = Command::new("timeout")
        .args(["10s", "codex", "app-server", "--stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let result = discover(&mut child);
    drop(child.stdin.take());
    let _ = child.wait();
    result
}
fn discover(child: &mut Child) -> Result<Vec<Thread>> {
    let input = child.stdin.as_mut().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut rpc = |id: u32, method: &str, params: Value| -> Result<Value> {
        writeln!(
            input,
            "{}",
            json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
        )?;
        for line in lines.by_ref() {
            let r: Value = serde_json::from_str(&line?)?;
            if r["id"] == id {
                if let Some(e) = r["error"]["message"].as_str() {
                    bail!("{e}")
                }
                return Ok(r["result"].clone());
            }
        }
        bail!("Could not list Codex chats. Check the CLI or refresh.")
    };
    rpc(
        1,
        "initialize",
        json!({"clientInfo":{"name":"texstage","version":env!("CARGO_PKG_VERSION")}}),
    )?;
    let mut result = rpc(
        2,
        "thread/list",
        json!({"limit":80,"sortKey":"updated_at","sourceKinds":["cli","vscode","appServer"]}),
    )?;
    Ok(serde_json::from_value(result["data"].take())?)
}
pub fn queue(thread: &str, message: &str) -> Result<Child> {
    Ok(Command::new("timeout")
        .args([
            "12s",
            "codex",
            "queue",
            "--thread",
            thread,
            "--message",
            message,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?)
}
