//! Bounded, cancellable streams. An explicit approval starts one transport in
//! an empty directory. The credential and request body travel on stdin only.
use crate::{Event, Plan, Provider, Request, Result, Task, storage};
use command_group::{CommandGroup, GroupChild};
use crossbeam_channel::{RecvTimeoutError, bounded};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

const MAX: usize = 1024 * 1024;
pub(crate) fn arguments(r: &Request) -> Result<Vec<String>> {
    let fixed = match r.provider {
        Provider::Claude => vec![
            "--print",
            "--bare",
            "--tools",
            "",
            "--disable-slash-commands",
            "--no-session-persistence",
            "--output-format",
            "stream-json",
            "--verbose",
            "--include-partial-messages",
        ],
        Provider::Codex => vec![
            "app-server",
            "-c",
            "features.shell_tool=false",
            "-c",
            "features.unified_exec=false",
            "-c",
            "web_search=\"disabled\"",
        ],
        Provider::Acp | Provider::Mcp | Provider::Filter => {
            let args: Vec<String> = serde_json::from_str(&r.args)
                .map_err(|_| "Use a JSON string array for arguments")?;
            if args.len() > 64 || r.args.len() > 16384 || args.iter().any(|a| a.contains('\0')) {
                return Err("Invalid program arguments".into());
            }
            return Ok(args);
        }
        _ => return Err("Unsupported program provider".into()),
    };
    Ok(fixed.into_iter().map(String::from).collect())
}

fn http_request(plan: &Plan) -> Result<(Vec<String>, Zeroizing<Vec<u8>>)> {
    let r = &plan.request;
    let mut args = vec![
        "--disable",
        "--silent",
        "--no-buffer",
        "--fail",
        "--globoff",
        "--max-time",
        "180",
        "--connect-timeout",
        "15",
        "--proto",
        "=http,https",
        "--config",
        "-",
        "--request",
        "POST",
        "--url",
        &plan.target,
    ];
    let parsed = url::Url::parse(&plan.target).map_err(|_| "Invalid endpoint")?;
    if parsed.host_str() == Some("localhost")
        || matches!(parsed.host(),Some(url::Host::Ipv4(ip)) if ip.is_loopback())
        || matches!(parsed.host(),Some(url::Host::Ipv6(ip)) if ip.is_loopback())
    {
        args.extend(["--noproxy", "*"]);
    }
    let data =
        json!({"model":r.model,"stream":true,"messages":[{"role":"user","content":plan.payload}]});
    let mut config = Zeroizing::new(Vec::new());
    config.extend_from_slice(b"header = \"Content-Type: application/json\"\n");
    if r.authenticated {
        let key = storage::credential(&plan.target)?;
        config.extend_from_slice(b"header = \"Authorization: Bearer ");
        config.extend_from_slice(key.as_bytes());
        config.extend_from_slice(b"\"\n");
    }
    config.extend_from_slice(b"data-binary = ");
    serde_json::to_writer(&mut *config, &data.to_string()).map_err(|e| e.to_string())?;
    config.push(b'\n');
    Ok((args.into_iter().map(String::from).collect(), config))
}
fn rpc(id: u64, method: &str, params: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
}
fn init(provider: Provider) -> Value {
    let client = json!({"name":"sigil","title":"SIGIL","version":env!("CARGO_PKG_VERSION")});
    let params = match provider {
        Provider::Mcp => {
            json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":client})
        }
        Provider::Acp => json!({"protocolVersion":1,"clientCapabilities":{},"clientInfo":client}),
        _ => json!({"clientInfo":client,"capabilities":{}}),
    };
    rpc(1, "initialize", params)
}

#[derive(Default)]
struct Stream {
    answer: String,
    finished: bool,
    next: Vec<Value>,
    usage: String,
}
impl Stream {
    fn append(&mut self, text: &str) -> Result<()> {
        if self.answer.len() + text.len() > MAX {
            return Err("Agent response exceeded 1 MiB".into());
        }
        self.answer.push_str(text);
        Ok(())
    }
    fn line(&mut self, line: &str, plan: &Plan, cwd: &Path) -> Result<()> {
        let provider = plan.request.provider;
        if provider == Provider::Filter {
            return self.append(line);
        }
        let text = line.trim();
        if text.is_empty() || text.starts_with(':') || text.starts_with("event:") {
            return Ok(());
        }
        let text = text.strip_prefix("data:").unwrap_or(text).trim();
        if text == "[DONE]" {
            self.finished = true;
            return Ok(());
        }
        let v: Value = serde_json::from_str(text).map_err(
            |_| "Unexpected provider output. Check the selected protocol, endpoint and model.",
        )?;
        if !v["error"].is_null() || v["type"] == "error" || v["is_error"] == true {
            return Err("The provider rejected or failed the request. Check your model, credentials and protocol version.".into());
        }
        match provider {
            Provider::Ollama => {
                if let Some(t) = v["message"]["content"].as_str() {
                    self.append(t)?;
                }
                if v["done"] == true {
                    self.finished = true;
                    if let Some(n) = v["eval_count"].as_u64() {
                        self.usage = format!("Output tokens · {n}");
                    }
                }
            }
            Provider::OpenAi => {
                if let Some(t) = v
                    .pointer("/choices/0/delta/content")
                    .or_else(|| v.pointer("/choices/0/message/content"))
                    .and_then(Value::as_str)
                {
                    self.append(t)?;
                }
                if v.pointer("/choices/0/finish_reason")
                    .is_some_and(|x| !x.is_null())
                {
                    self.finished = true;
                }
                if let Some(n) = v["usage"]["total_tokens"].as_u64() {
                    self.usage = format!("Total tokens · {n}");
                }
            }
            Provider::Claude => {
                if v["type"] == "stream_event"
                    && v["event"]["delta"]["type"] == "text_delta"
                    && let Some(t) = v["event"]["delta"]["text"].as_str()
                {
                    self.append(t)?;
                }
                if v["type"] == "result" {
                    if self.answer.is_empty()
                        && let Some(t) = v["result"].as_str()
                    {
                        self.append(t)?;
                    }
                    self.finished = true;
                    if let Some(n) = v["usage"]["output_tokens"].as_u64() {
                        self.usage = format!("Output tokens · {n}");
                    }
                }
            }
            Provider::Mcp | Provider::Acp | Provider::Codex => self.protocol(v, plan, cwd)?,
            _ => return Err("No provider selected".into()),
        }
        Ok(())
    }
    fn protocol(&mut self, v: Value, plan: &Plan, cwd: &Path) -> Result<()> {
        let provider = plan.request.provider;
        let method = v["method"].as_str().unwrap_or_default();
        if !method.is_empty() && !v["id"].is_null() {
            // Never service a provider's filesystem, shell, sampling, elicitation,
            // or other reverse requests. Only the human MCP form can call tools.
            let response = match method {
                "session/request_permission" => {
                    json!({"result":{"outcome":{"outcome":"cancelled"}}})
                }
                "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" => {
                    json!({"result":{"decision":"decline"}})
                }
                "ping" => json!({"result":{}}),
                _ => json!({"error":{"code":-32601,"message":"Reverse request disabled"}}),
            };
            let mut reply = response;
            reply["id"] = v["id"].clone();
            reply["jsonrpc"] = json!("2.0");
            self.next.push(reply);
            return Ok(());
        }
        let p = &v["params"];
        let res = &v["result"];
        let id = v["id"].as_u64().unwrap_or_default();
        match (provider, id, method) {
            (Provider::Mcp, 1, _) => {
                if !matches!(
                    res["protocolVersion"].as_str(),
                    Some("2025-06-18" | "2025-11-25" | "2025-03-26" | "2024-11-05")
                ) {
                    return Err("Unsupported MCP server version".into());
                }
                let input: Value =
                    serde_json::from_str(&plan.payload).map_err(|_| "Invalid MCP parameters")?;
                if !crate::MCP.contains(&plan.request.mcp_method.as_str()) {
                    return Err("Unsupported MCP operation".into());
                }
                self.next
                    .push(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
                self.next
                    .push(rpc(2, &plan.request.mcp_method, input["params"].clone()));
            }
            (Provider::Mcp, 2, _) => {
                self.append(&serde_json::to_string_pretty(res).map_err(|e| e.to_string())?)?;
                if res["isError"] == true {
                    return Err("MCP tool reported failure".into());
                }
                self.finished = true;
            }
            (Provider::Acp, 1, _) => {
                if res["protocolVersion"] != 1 {
                    return Err("Expected ACP protocol version 1".into());
                }
                self.next
                    .push(rpc(2, "session/new", json!({"cwd":cwd,"mcpServers":[]})));
            }
            (Provider::Acp, 2, _) => {
                let session = res["sessionId"]
                    .as_str()
                    .ok_or("ACP session did not start")?;
                self.next.push(rpc(
                    3,
                    "session/prompt",
                    json!({"sessionId":session,"prompt":[{"type":"text","text":plan.payload}]}),
                ));
            }
            (Provider::Acp, 0, "session/update")
                if p["update"]["sessionUpdate"] == "agent_message_chunk" =>
            {
                if let Some(t) = p["update"]["content"]["text"].as_str() {
                    self.append(t)?;
                }
            }
            (Provider::Acp, 3, _) => {
                if res["stopReason"] != "end_turn" {
                    return Err("ACP response stopped before the end of the turn".into());
                }
                self.finished = true;
            }
            (Provider::Codex, 1, _) => {
                self.next.push(json!({"method":"initialized","params":{}}));
                self.next.push(rpc(2,"thread/start",json!({"cwd":cwd,"sandbox":"read-only","approvalPolicy":"untrusted","ephemeral":true})));
            }
            (Provider::Codex, 2, _) => {
                let thread = res["thread"]["id"]
                    .as_str()
                    .ok_or("Codex thread did not start")?;
                self.next.push(rpc(
                    3,
                    "turn/start",
                    json!({"threadId":thread,"input":[{"type":"text","text":plan.payload}]}),
                ));
            }
            (Provider::Codex, 0, "item/agentMessage/delta") => {
                if let Some(t) = p["delta"].as_str() {
                    self.append(t)?;
                }
            }
            (Provider::Codex, 0, "turn/completed") => {
                if p["turn"]["status"] != "completed" {
                    return Err("Codex turn failed or was interrupted".into());
                }
                self.finished = true;
            }
            (Provider::Codex, 0, "thread/tokenUsage/updated") => {
                if let Some(n) = p["tokenUsage"]["total"]["totalTokens"].as_u64() {
                    self.usage = format!("Total tokens · {n}");
                }
            }
            _ => (),
        }
        Ok(())
    }
}
struct Guard(GroupChild);
impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn encode(provider: Provider, mut v: Value) -> Zeroizing<Vec<u8>> {
    if provider == Provider::Codex
        && let Some(obj) = v.as_object_mut()
    {
        obj.remove("jsonrpc");
    }
    Zeroizing::new(format!("{v}\n").into_bytes())
}
pub(crate) fn run(task: &Task, plan: &Plan) -> Result<String> {
    let r = &plan.request;
    let provider = r.provider;
    let protocol = matches!(provider, Provider::Acp | Provider::Mcp | Provider::Codex);
    let (exe, args, input) = if provider.http() {
        let (args, payload) = http_request(plan)?;
        (storage::executable("curl")?, args, payload)
    } else {
        let input = if protocol {
            encode(provider, init(provider))
        } else {
            Zeroizing::new(format!("{}\n", plan.payload).into_bytes())
        };
        (plan.target.clone().into(), arguments(r)?, input)
    };
    if task.cancelled() {
        return Err("Cancelled".into());
    }
    let dir = tempfile::TempDir::new().map_err(|e| e.to_string())?;
    let mut command = Command::new(exe);
    command
        .args(args)
        .current_dir(dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut proc = Guard(
        command
            .group_spawn()
            .map_err(|e| format!("Start failed: {e}"))?,
    );
    let mut stdout = BufReader::new(proc.0.inner().stdout.take().ok_or("No agent output")?);
    let mut stdin = proc.0.inner().stdin.take().ok_or("No agent input")?;
    let (out, rx) = bounded::<Result<String>>(16);
    let (send, write) = bounded::<Zeroizing<Vec<u8>>>(4);
    std::thread::spawn(move || {
        while let Ok(msg) = write.recv() {
            if stdin.write_all(&msg).and_then(|_| stdin.flush()).is_err() || !protocol {
                break;
            }
        }
    });
    std::thread::spawn(move || {
        let mut remaining = MAX * 4;
        loop {
            let mut line = String::new();
            let item = match Read::by_ref(&mut stdout)
                .take((MAX + 1) as u64)
                .read_line(&mut line)
            {
                Ok(0) => break,
                Ok(n) if n <= MAX && n <= remaining => {
                    remaining -= n;
                    Ok(line)
                }
                _ => Err("Invalid or oversized provider response".into()),
            };
            let failed = item.is_err();
            if out.send(item).is_err() || failed {
                break;
            }
        }
    });
    send.send(input).map_err(|_| "Cannot write to agent")?;
    let mut stream = Stream::default();
    let mut published = 0;
    let deadline = Instant::now() + Duration::from_secs(180);
    loop {
        if task.cancelled() {
            return Err("Cancelled".into());
        }
        if Instant::now() >= deadline {
            return Err("Agent timed out".into());
        }
        match rx.recv_timeout(Duration::from_millis(80)) {
            Ok(result) => {
                stream.line(&result?, plan, dir.path())?;
                for msg in stream.next.drain(..) {
                    send.try_send(encode(provider, msg))
                        .map_err(|_| "Agent input disconnected or busy")?;
                }
                // The panel can be hidden for a whole turn. Preserve half the
                // bounded event queue for the final text, status and outcome.
                if stream.answer.len() > published && task.tx.len() < 32 {
                    task.send(Event::Text(stream.answer[published..].to_string()))?;
                    published = stream.answer.len();
                }
                if protocol && stream.finished {
                    break;
                }
            }
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => {
                let until = Instant::now() + Duration::from_secs(2);
                let status = loop {
                    if task.cancelled() || Instant::now() >= until {
                        return Err("Agent stopped responding".into());
                    }
                    if let Some(code) = proc.0.try_wait().map_err(|e| e.to_string())? {
                        break code;
                    }
                    std::thread::sleep(Duration::from_millis(15));
                };
                if !status.success() {
                    return Err(format!(
                        "{} failed ({status}). Check the executable, endpoint and credentials.",
                        provider.label()
                    ));
                }
                break;
            }
        }
    }
    if provider != Provider::Filter && !stream.finished {
        return Err("Incomplete provider response".into());
    }
    if stream.answer.is_empty() {
        return Err("The provider returned no text.".into());
    }
    if stream.answer.len() > published {
        task.send(Event::Text(stream.answer[published..].to_string()))?;
    }
    if !stream.usage.is_empty() {
        task.send(Event::Usage(stream.usage))?;
    }
    Ok(stream.answer)
}
