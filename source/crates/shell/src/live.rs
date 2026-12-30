//! The limits of the AI plans as they are now, asked of the programs of their makers: Claude Code answers `/usage` without
//! using a model, and the app server of Codex has a question for it. They sign in themselves; nothing of that is seen here.
use smooth_core::usage::{self, Plan};
use smooth_platform::util::{self, data_dir};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::channel;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// What a program says until `last` has come, or its time is up. Then it is ended.
fn said(mut c: Command, ask: &str, last: fn(&str) -> bool) -> Option<String> {
    let mut p = c.current_dir(data_dir()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW).spawn().ok()?;
    let mut to = p.stdin.take()?;
    let from = p.stdout.take()?;
    let _ = to.write_all(ask.as_bytes()).and_then(|_| to.flush());
    // Some wait for the end of what they are asked, others end with it.
    let to = (!ask.is_empty()).then_some(to);
    let (tx, rx) = channel();
    util::thread("live", move || BufReader::new(from).lines().map_while(Result::ok).take_while(|l| tx.send(l.clone()).is_ok()).for_each(drop));
    let end = Instant::now() + Duration::from_secs(25);
    let mut found = None;
    while let Ok(line) = rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
        if last(&line) {
            found = Some(line);
            break;
        }
    }
    drop(to);
    let _ = p.kill();
    let _ = p.wait();
    found
}

fn claude() -> Option<Plan> {
    /// It took the question for one to the model: never again, that would use the plan up.
    static STOP: AtomicBool = AtomicBool::new(false);
    let exe = PathBuf::from(std::env::var_os("USERPROFILE")?).join(".local/bin/claude.exe");
    if STOP.load(SeqCst) || !exe.is_file() {
        return None;
    }
    let mut c = Command::new(exe);
    c.args(["-p", "/usage", "--output-format", "json", "--no-session-persistence", "--setting-sources", "", "--strict-mcp-config"]);
    // Started from within Claude, it would inherit who that is.
    for k in std::env::vars_os().map(|v| v.0).filter(|k| ["CLAUDE", "ANTHROPIC"].iter().any(|w| k.to_string_lossy().starts_with(w))) {
        c.env_remove(k);
    }
    c.env("DISABLE_AUTOUPDATER", "1");
    let text = said(c, "", |l| l.contains("\"result\""))?;
    let now = util::now();
    let plan = usage::claude_says(&text, now, util::local_now() - now);
    if plan.is_none() {
        STOP.store(usage::cost_something(&text), SeqCst);
    }
    plan
}

fn codex() -> Option<Plan> {
    let all = std::fs::read_dir(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("OpenAI/Codex/bin")).ok()?;
    let exe = all.flatten().map(|d| d.path().join("codex.exe")).filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f))).max()?.1;
    let mut c = Command::new(exe);
    c.arg("app-server");
    let ask = concat!(
        r#"{"id":1,"method":"initialize","params":{"clientInfo":{"name":"utility-widgets","title":"Utility Widgets","version":"1"}}}"#,
        "\n",
        r#"{"method":"initialized"}"#,
        "\n",
        r#"{"id":2,"method":"account/rateLimits/read"}"#,
        "\n"
    );
    usage::codex_says(&said(c, ask, |l| l.starts_with("{\"id\":2,"))?, util::now())
}

/// When it was asked last, and the last answer.
type Kept = [(Option<Instant>, Option<Plan>); 2];
/// `eager`: somebody is looking at them.
pub fn limits(want: [bool; 2], eager: bool) -> Vec<Plan> {
    static KEPT: Mutex<Kept> = Mutex::new([(None, None), (None, None)]);
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    for (n, (every, read)) in [(240, claude as fn() -> Option<Plan>), (120, codex)].into_iter().enumerate() {
        let every = Duration::from_secs(if eager { 40 } else { every });
        let (at, plan) = &mut kept[n];
        if want[n] && at.is_none_or(|t| t.elapsed() >= every) {
            *plan = read().or(plan.take());
            *at = Some(Instant::now());
        }
    }
    kept.iter().zip(want).filter(|k| k.1).filter_map(|k| k.0 .1.clone()).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "asks the programs on this computer"]
    fn they_answer() {
        let from = std::time::Instant::now();
        println!("{:#?} {:?}", super::limits([true, true], false), from.elapsed());
    }
}
