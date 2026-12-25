//! PowerShell 桥：计划任务、事件日志、系统维护这些 Win32 / COM / ETW 接口，
//! 用一段只读脚本打听最省事——读写都走系统自己的解析器，脚本只负责把结果转成 JSON。
//!
//! 约定：脚本自己设 UTF-8 输出编码，Rust 侧按 UTF-8 解码，失败也照样继续（lossy）。

use serde_json::Value;
use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 跑一段 PowerShell 脚本，返回标准输出（UTF-8 解码）
pub fn run(script: &str, timeout: Duration) -> Option<String> {
    let mut cmd = Command::new("powershell");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        script,
    ])
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .stdin(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd.spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    // 必须先起线程把管道抽干，否则输出超过管道缓冲区时子进程写阻塞、我们等超时
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.read_to_end(&mut buf);
        buf
    });

    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(_) => break,
        }
    }

    let bytes = reader.join().ok()?;
    Some(String::from_utf8_lossy(&bytes).to_string())
}

/// 跑脚本并把输出当成 JSON 对象数组（单个对象也归一成数组）
pub fn rows(script: &str, timeout: Duration) -> Vec<Value> {
    let Some(raw) = run(script, timeout) else {
        return Vec::new();
    };
    let text = raw.trim();
    // 脚本前面可能带 BOM 或空行
    let text = text.trim_start_matches('\u{feff}').trim();
    if text.is_empty() {
        return Vec::new();
    }
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Array(items)) => items,
        Ok(Value::Object(_)) => vec![serde_json::from_str(text).unwrap_or(Value::Null)],
        _ => Vec::new(),
    }
}

/// 取字符串字段（缺失 / null 都当空串）
pub fn text_of(row: &Value, key: &str) -> String {
    match row.get(key) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

/// 取整数字段
pub fn int_of(row: &Value, key: &str) -> i64 {
    match row.get(key) {
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(0),
        _ => 0,
    }
}
