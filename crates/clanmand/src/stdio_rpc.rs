use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::task::JoinHandle;

pub struct HarnessProcess {
    pub rpc: StdioRpc,
    child: Child,
    stderr: JoinHandle<String>,
}

impl HarnessProcess {
    pub fn spawn(mut command: Command, jsonrpc: bool) -> Result<Self> {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .context("Could not start the harness")?;
        let rpc = StdioRpc {
            stdin: child.stdin.take().context("Could not open harness stdin")?,
            lines: BufReader::new(
                child
                    .stdout
                    .take()
                    .context("Could not open harness stdout")?,
            )
            .lines(),
            next_id: 0,
            jsonrpc,
        };
        let stderr = child
            .stderr
            .take()
            .context("Could not open harness stderr")?;
        let drain = tokio::spawn(async move {
            let mut tail = std::collections::VecDeque::new();
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if tail.len() == 8 {
                    tail.pop_front();
                }
                tail.push_back(line);
            }
            tail.into_iter().collect::<Vec<_>>().join("\n")
        });

        Ok(Self {
            rpc,
            child,
            stderr: drain,
        })
    }

    pub async fn finish(self, result: Result<()>) -> Result<()> {
        let Self {
            rpc,
            mut child,
            stderr,
        } = self;
        drop(rpc);
        let _ = child.kill().await;
        match result {
            Ok(()) => {
                stderr.abort();
                Ok(())
            }
            Err(err) => {
                let tail = tokio::time::timeout(std::time::Duration::from_secs(1), stderr)
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .unwrap_or_default();
                if tail.is_empty() {
                    Err(err)
                } else {
                    Err(anyhow!("{err:#}\n{tail}"))
                }
            }
        }
    }
}

pub struct StdioRpc {
    stdin: ChildStdin,
    lines: Lines<BufReader<ChildStdout>>,
    next_id: u64,
    jsonrpc: bool,
}

impl StdioRpc {
    pub async fn send(&mut self, mut message: Value) -> Result<()> {
        if self.jsonrpc {
            message["jsonrpc"] = json!("2.0");
        } else if let Some(map) = message.as_object_mut() {
            map.remove("jsonrpc");
        }
        let mut bytes = serde_json::to_vec(&message)?;
        bytes.push(b'\n');
        self.stdin.write_all(&bytes).await?;
        Ok(())
    }

    pub async fn request(&mut self, method: &str, params: Value) -> Result<u64> {
        self.next_id += 1;
        let id = self.next_id;
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
            .await?;
        Ok(id)
    }

    pub async fn receive(&mut self) -> Result<Value> {
        loop {
            let line = self
                .lines
                .next_line()
                .await?
                .context("Harness closed its RPC connection")?;
            if let Ok(message) = serde_json::from_str(&line) {
                return Ok(message);
            }
        }
    }

    pub async fn unsupported(&mut self, id: &Value) -> Result<()> {
        self.send(json!({"jsonrpc":"2.0", "id": id, "error": {
            "code": -32601, "message": "Clanman does not support this client method"
        }}))
        .await
    }

    pub async fn setup(&mut self, method: &str, params: Value) -> Result<Value> {
        let id = self.request(method, params).await?;
        tokio::time::timeout(std::time::Duration::from_secs(60), async {
            loop {
                let msg = self.receive().await?;
                if msg.get("method").is_some() {
                    if let Some(id) = msg.get("id") {
                        self.unsupported(id).await?;
                    }
                } else if msg["id"] == id {
                    return rpc_result(&msg).with_context(|| format!("Harness {method} failed"));
                }
            }
        })
        .await
        .with_context(|| format!("Harness {method} timed out"))?
    }
}

pub fn rpc_result(msg: &Value) -> Result<Value> {
    if let Some(err) = msg.get("error") {
        let message = err["message"].as_str().unwrap_or("Unknown RPC error");
        bail!("{message}");
    }
    msg.get("result")
        .cloned()
        .context("Harness returned an invalid RPC response")
}
