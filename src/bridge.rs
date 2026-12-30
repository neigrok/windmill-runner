use std::io;

use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt};

use crate::windmill::AgentKey;

// Windmill's MCP endpoint as a program on stdio. It adds the key itself, so the session that starts it never has it.
pub struct Bridge {
    http: reqwest::Client,
    endpoint: String,
    key: AgentKey,
}

impl Bridge {
    pub fn new(http: reqwest::Client, endpoint: &str, key: AgentKey) -> Bridge {
        Bridge {
            http,
            endpoint: endpoint.to_owned(),
            key,
        }
    }

    // One message per line, until the session closes its end.
    pub async fn run<I, O>(&self, input: I, mut output: O) -> io::Result<()>
    where
        I: AsyncBufRead + Unpin,
        O: AsyncWrite + Unpin,
    {
        let mut lines = input.lines();
        while let Some(line) = lines.next_line().await? {
            let Ok(message) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            // Windmill keeps no session, so a notification means nothing to it.
            let Some(id) = message.get("id") else {
                continue;
            };

            let reply = match self.pass_on(&message).await {
                Ok(reply) => reply,
                Err(reason) => json!({"jsonrpc": "2.0", "id": id, "error": {
                    "code": -32000,
                    "message": format!("Windmill gave no answer: {reason}"),
                }}),
            };
            output.write_all(format!("{reply}\n").as_bytes()).await?;
            output.flush().await?;
        }

        Ok(())
    }

    async fn pass_on(&self, message: &Value) -> Result<Value, String> {
        let request = self.http.post(&self.endpoint).json(message);
        let request = request.header("Accept", "application/json, text/event-stream");
        let response =
            self.key.authorize(request).send().await.map_err(|error| error.to_string())?;

        let status = response.status();
        if !status.is_success() {
            return Err(format!("it said {status}"));
        }

        response.json().await.map_err(|error| error.to_string())
    }
}
