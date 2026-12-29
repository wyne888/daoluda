use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::douyin::{DouyinSigner, HOME, UA};
use crate::json::{self, JsonVal};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn find_browser_exe(base_dir: &Path) -> Option<PathBuf> {
    let mut candidates = vec![
        base_dir.join("browser").join("chrome.exe"),
        PathBuf::from(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
        PathBuf::from(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"),
        PathBuf::from(r"C:\Program Files\Microsoft\Edge\Application\msedge.exe"),
    ];
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        candidates.push(PathBuf::from(&local).join(r"Google\Chrome\Application\chrome.exe"));
        candidates.push(PathBuf::from(local).join(r"Microsoft\Edge\Application\msedge.exe"));
    }
    candidates.into_iter().find(|p| p.is_file())
}

fn free_port() -> Result<u16, String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    Ok(listener.local_addr().map_err(|e| e.to_string())?.port())
}

fn http_get_local(port: u16, path: &str) -> Result<String, String> {
    let mut stream = TcpStream::connect_timeout(
        &format!("127.0.0.1:{port}").parse().unwrap(),
        Duration::from_secs(2),
    )
    .map_err(|e| e.to_string())?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    let _ = stream.read_to_end(&mut raw);
    let text = String::from_utf8_lossy(&raw);
    let (_, body) = text.split_once("\r\n\r\n").ok_or_else(|| "invalid CDP HTTP response".to_owned())?;
    Ok(body.to_owned())
}

struct WsClient {
    stream: TcpStream,
    buf: Vec<u8>,
}

impl WsClient {
    fn connect(ws_url: &str) -> Result<Self, String> {
        let rest = ws_url.strip_prefix("ws://").ok_or_else(|| format!("bad ws url: {ws_url}"))?;
        let (addr, path) = rest.split_once('/').ok_or_else(|| format!("missing ws path: {ws_url}"))?;
        let mut stream = TcpStream::connect_timeout(&addr.parse().map_err(|e| format!("{e}"))?, Duration::from_secs(5))
            .map_err(|e| format!("browser WS connect: {e}"))?;
        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
        let handshake = format!(
            "GET /{path} HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
        );
        stream.write_all(handshake.as_bytes()).map_err(|e| e.to_string())?;

        let mut head = Vec::new();
        let mut tmp = [0u8; 1024];
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(pos) = head.windows(4).position(|w| w == b"\r\n\r\n") {
                let status_line = String::from_utf8_lossy(&head[..pos]);
                if !status_line.contains("101") {
                    return Err(format!("browser WS upgrade rejected: {status_line}"));
                }
                let extra = head[pos + 4..].to_vec();
                return Ok(Self { stream, buf: extra });
            }
            if Instant::now() > deadline {
                return Err("browser WS handshake timed out".to_owned());
            }
            match stream.read(&mut tmp) {
                Ok(0) => return Err("browser closed WS during handshake".to_owned()),
                Ok(n) => head.extend_from_slice(&tmp[..n]),
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                Err(e) => return Err(e.to_string()),
            }
        }
    }

    fn send_frame(&mut self, opcode: u8, payload: &[u8]) -> Result<(), String> {
        let mask = [0x37u8, 0xFA, 0x21, 0x3D];
        let mut frame = Vec::with_capacity(payload.len() + 14);
        frame.push(0x80 | (opcode & 0x0F));
        let len = payload.len();
        if len < 126 {
            frame.push(0x80 | (len as u8));
        } else if len <= 65535 {
            frame.push(0x80 | 126);
            frame.extend_from_slice(&(len as u16).to_be_bytes());
        } else {
            frame.push(0x80 | 127);
            frame.extend_from_slice(&(len as u64).to_be_bytes());
        }
        frame.extend_from_slice(&mask);
        for (i, &b) in payload.iter().enumerate() {
            frame.push(b ^ mask[i & 3]);
        }
        self.stream.write_all(&frame).map_err(|e| format!("browser WS send: {e}"))
    }

    fn read_exact_cancel(&mut self, n: usize, deadline: Instant, cancelled: &AtomicBool) -> Result<Vec<u8>, String> {
        let mut tmp = [0u8; 8192];
        while self.buf.len() < n {
            if cancelled.load(Ordering::Relaxed) {
                return Err("cancelled".to_owned());
            }
            if Instant::now() > deadline {
                return Err("browser CDP timeout".to_owned());
            }
            match self.stream.read(&mut tmp) {
                Ok(0) => return Err("browser disconnected".to_owned()),
                Ok(k) => self.buf.extend_from_slice(&tmp[..k]),
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                Err(e) => return Err(e.to_string()),
            }
        }
        Ok(self.buf.drain(..n).collect())
    }

    fn read_text(&mut self, deadline: Instant, cancelled: &AtomicBool) -> Result<String, String> {
        let mut msg = Vec::new();
        loop {
            let hdr = self.read_exact_cancel(2, deadline, cancelled)?;
            let fin = (hdr[0] & 0x80) != 0;
            let opcode = hdr[0] & 0x0F;
            let masked = (hdr[1] & 0x80) != 0;
            let mut len = (hdr[1] & 0x7F) as usize;
            if len == 126 {
                let b = self.read_exact_cancel(2, deadline, cancelled)?;
                len = u16::from_be_bytes([b[0], b[1]]) as usize;
            } else if len == 127 {
                let b = self.read_exact_cancel(8, deadline, cancelled)?;
                len = u64::from_be_bytes(b.try_into().unwrap()) as usize;
            }
            let mask = if masked { Some(self.read_exact_cancel(4, deadline, cancelled)?) } else { None };
            let mut payload = self.read_exact_cancel(len, deadline, cancelled)?;
            if let Some(m) = mask {
                for (i, b) in payload.iter_mut().enumerate() {
                    *b ^= m[i & 3];
                }
            }
            match opcode {
                0x8 => return Err("browser closed CDP socket".to_owned()),
                0x9 => {
                    let _ = self.send_frame(0xA, &payload);
                }
                0xA => {}
                0x0 | 0x1 => {
                    msg.extend_from_slice(&payload);
                    if fin {
                        return String::from_utf8(msg).map_err(|e| e.to_string());
                    }
                }
                _ => {}
            }
        }
    }
}

pub struct CdpSigner {
    child: Child,
    ws: WsClient,
    next_id: u64,
    base_dir: PathBuf,
    visible: bool,
}

impl CdpSigner {
    pub fn launch(base_dir: &Path, show_browser: bool, cancelled: &AtomicBool) -> Result<Self, String> {
        let mut signer = Self::launch_blank(base_dir, ".pw-profile", show_browser, cancelled)?;
        let nav = format!(r#"{{"url":{}}}"#, json::quote(HOME));
        let _ = signer.call("Page.navigate", &nav, Duration::from_secs(15), cancelled);
        signer.wait_for_secsdk(show_browser, cancelled)?;
        Ok(signer)
    }

    pub(crate) fn launch_blank(base_dir: &Path, profile_name: &str, show_browser: bool, cancelled: &AtomicBool) -> Result<Self, String> {
        let exe = find_browser_exe(base_dir).ok_or_else(|| {
            "未找到 Chrome 或 Edge，请安装浏览器后重试。".to_owned()
        })?;
        let port = free_port()?;
        let profile = base_dir.join(profile_name);
        std::fs::create_dir_all(&profile).map_err(|_| "无法创建浏览器目录，请检查程序目录的写入权限。")?;

        let mut cmd = Command::new(&exe);
        cmd.arg(format!("--remote-debugging-port={port}"))
            .arg(format!("--user-data-dir={}", profile.display()))
            .arg(format!("--user-agent={UA}"))
            .arg("--disable-blink-features=AutomationControlled")
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            .arg("--window-size=1707,1067")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW);
        if !show_browser {
            cmd.arg("--headless=new");
        }
        cmd.arg("about:blank");

        let mut child = cmd.spawn().map_err(|e| format!("browser spawn failed: {e}"))?;
        let deadline = Instant::now() + Duration::from_secs(20);
        let ws_url = loop {
            if cancelled.load(Ordering::Relaxed) {
                let _ = child.kill();
                return Err("cancelled".to_owned());
            }
            if Instant::now() > deadline {
                let _ = child.kill();
                return Err("browser CDP startup timeout".to_owned());
            }
            if let Ok(body) = http_get_local(port, "/json/list") {
                if let Ok(JsonVal::Arr(targets)) = json::parse(&body) {
                    if let Some(url) = targets.iter().find_map(|t| {
                        let is_page = t.get("type").and_then(JsonVal::as_str) == Some("page");
                        if is_page {
                            t.get("webSocketDebuggerUrl").and_then(JsonVal::as_str).map(str::to_owned)
                        } else {
                            None
                        }
                    }) {
                        break url;
                    }
                }
            }
            thread::sleep(Duration::from_millis(120));
        };

        let ws = match WsClient::connect(&ws_url) {
            Ok(w) => w,
            Err(e) => {
                let _ = child.kill();
                return Err(e);
            }
        };
        Ok(Self {
            child,
            ws,
            next_id: 1,
            base_dir: base_dir.to_path_buf(),
            visible: show_browser,
        })
    }

    pub(crate) fn call(&mut self, method: &str, params_json: &str, timeout: Duration, cancelled: &AtomicBool) -> Result<JsonVal, String> {
        let id = self.next_id;
        self.next_id += 1;
        let payload = format!(r#"{{"id":{id},"method":{},"params":{params_json}}}"#, json::quote(method));
        self.ws.send_frame(0x1, payload.as_bytes())?;
        let deadline = Instant::now() + timeout;
        loop {
            let text = self.ws.read_text(deadline, cancelled)?;
            let parsed = json::parse(&text)?;
            if parsed.get("id").and_then(JsonVal::as_u64) == Some(id) {
                if let Some(err) = parsed.get("error") {
                    let msg = err.get("message").and_then(JsonVal::as_str).unwrap_or("CDP error");
                    return Err(msg.to_owned());
                }
                return Ok(parsed.get("result").cloned().unwrap_or(JsonVal::Null));
            }
        }
    }

    fn wait_for_secsdk(&mut self, show_browser: bool, cancelled: &AtomicBool) -> Result<(), String> {
        let deadline = Instant::now() + Duration::from_secs(45);
        while Instant::now() < deadline {
            if cancelled.load(Ordering::Relaxed) {
                return Err("cancelled".to_owned());
            }
            let params = r#"{"expression":"JSON.stringify({u:typeof window.use==='function',t:document.title||''})","returnByValue":true}"#;
            if let Ok(res) = self.call("Runtime.evaluate", params, Duration::from_secs(5), cancelled) {
                if let Some(raw) = res.get("result").and_then(|r| r.get("value")).and_then(JsonVal::as_str) {
                    if let Ok(info) = json::parse(raw) {
                        if info.get("u").and_then(JsonVal::as_bool) == Some(true) {
                            return Ok(());
                        }
                        if !show_browser {
                            let title = info.get("t").and_then(JsonVal::as_str).unwrap_or("");
                            if title.contains("验证") {
                                return Err("抖音触发人机验证，请勾选「显示浏览器」并在窗口中手动完成验证后重试。".to_owned());
                            }
                        }
                    }
                }
            }
            thread::sleep(Duration::from_millis(250));
        }
        Err("secsdk 未在当前浏览器会话中初始化，请勾选「显示浏览器」后重试。".to_owned())
    }
}

impl Drop for CdpSigner {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl DouyinSigner for CdpSigner {
    fn reopen_visible(&mut self, cancelled: &AtomicBool) -> Result<(), String> {
        if self.visible {
            return Ok(());
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        let fresh = Self::launch(&self.base_dir, true, cancelled)?;
        *self = fresh;
        Ok(())
    }

    fn get_json(&mut self, base_url: &str, params: &[(&str, String)], cancelled: &AtomicBool) -> Result<JsonVal, String> {
        let qs: String = params
            .iter()
            .map(|(k, v)| format!("{k}={}", percent_encode(v)))
            .collect::<Vec<_>>()
            .join("&");
        let full_url = format!("{base_url}?{qs}");
        let expr = format!(
            "(async () => {{ try {{ const r = await fetch({}, {{credentials: 'include', signal: AbortSignal.timeout(20000)}}); return r.status === 200 ? await r.text() : ('HTTP' + r.status); }} catch (e) {{ return 'ERR' + e; }} }})()",
            json::quote(&full_url)
        );
        let eval_params = format!(r#"{{"expression":{},"awaitPromise":true,"returnByValue":true}}"#, json::quote(&expr));

        for attempt in 1..=2 {
            let res = self.call("Runtime.evaluate", &eval_params, Duration::from_secs(25), cancelled)?;
            if let Some(txt) = res.get("result").and_then(|r| r.get("value")).and_then(JsonVal::as_str) {
                if let Ok(val) = json::parse(txt) {
                    return Ok(val);
                }
            }
            if attempt == 1 {
                let nav = format!(r#"{{"url":{}}}"#, json::quote(HOME));
                let _ = self.call("Page.navigate", &nav, Duration::from_secs(15), cancelled);
                self.wait_for_secsdk(false, cancelled)?;
                continue;
            }
            return Err("抖音未返回作品信息，请在设置中开启「显示浏览器」后重试。".to_owned());
        }
        unreachable!()
    }
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}
