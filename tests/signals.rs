#![cfg(target_os = "linux")]

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use pito_tui::crossterm::event::{KeyCode, KeyEvent};
use pito_tui::ratatui::Frame;
use pito_tui::ratatui::layout::Rect;
use pito_tui::ratatui::style::Color;
use pito_tui::ratatui::widgets::Paragraph;
use pito_tui::{Cx, Palette, Screen, Tui};
use rustix::process::{Pid, Signal, kill_process, test_kill_process};

const APP: &str = "PITO_TUI_SIGNALS_APP";
const NAME: &str = "a_hangup_or_a_termination_stops_every_command_then_ends_the_app_by_that_signal";
const LEAVE: &str = "PITO_TUI_START_QUIT_APP";
const LEAVING: &str = "an_app_whose_first_screen_quits_on_its_start_ends_without_waiting_for_input";
const REST: &str = "PITO_TUI_SUSPEND_APP";
const RESTING: &str = "a_suspend_hands_the_terminal_back_and_a_continue_takes_it_again_focused";

fn exact(test: &str) -> String {
    let path = module_path!().split_once("::").map_or("", |(_, rest)| rest);
    format!("{path}::{test}")
}

struct Sims(PathBuf);

impl Screen<()> for Sims {
    fn draw(&mut self, _frame: &mut Frame, _area: Rect, _palette: &Palette) {}

    fn start(&mut self, cx: &mut Cx<'_, ()>) {
        for id in [1, 2] {
            let mut command = Command::new("sh");
            command
                .args(["-c", r#"echo $$ >> "$0"; exec sleep 30"#])
                .arg(self.0.join("commands"));
            cx.run(id, "sim", command);
        }
        cx.forget(2);
        fs::write(self.0.join("app"), std::process::id().to_string()).unwrap();
    }
}

struct Leaver;

impl Screen<()> for Leaver {
    fn draw(&mut self, _frame: &mut Frame, _area: Rect, _palette: &Palette) {}

    fn start(&mut self, cx: &mut Cx<'_, ()>) {
        cx.quit();
    }
}

fn pids(path: &Path, count: usize) -> Option<Vec<Pid>> {
    let text = fs::read_to_string(path).ok()?;
    let pids: Vec<Pid> = text
        .lines()
        .filter_map(|line| Pid::from_raw(line.trim().parse().ok()?))
        .collect();
    (pids.len() == count).then_some(pids)
}

fn gone(pid: Pid) -> bool {
    let stat =
        fs::read_to_string(format!("/proc/{}/stat", pid.as_raw_nonzero())).unwrap_or_default();
    let state = stat
        .rsplit_once(") ")
        .and_then(|(_, rest)| rest.chars().next());
    test_kill_process(pid).is_err() || matches!(state, None | Some('Z'))
}

fn until<T>(what: &str, mut ready: impl FnMut() -> Option<T>) -> T {
    let limit = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(value) = ready() {
            return value;
        }
        assert!(Instant::now() < limit, "no {what} within 10 s");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_hangup_or_a_termination_stops_every_command_then_ends_the_app_by_that_signal() {
    if let Some(dir) = std::env::var_os(APP) {
        Tui::new("signals", "0", Color::Blue)
            .screen("Sims", Sims(PathBuf::from(dir)))
            .run()
            .unwrap();
        return;
    }
    let exe = std::env::current_exe().unwrap();
    let line = format!(
        "stty cols 80 rows 24; exec '{}' --exact {} --nocapture",
        exe.display(),
        exact(NAME)
    );
    for signal in [
        None,
        Some(Signal::HUP),
        Some(Signal::TERM),
        Some(Signal::INT),
    ] {
        let case = signal.map_or(0, Signal::as_raw);
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("signal-{case}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mut script = Command::new("script")
            .args(["-qec", &line, "/dev/null"])
            .env(APP, &dir)
            .env("SHELL", "/bin/sh")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let app = until("app", || Some(pids(&dir.join("app"), 1)?[0]));
        let commands = until("commands", || pids(&dir.join("commands"), 2));
        match signal {
            Some(signal) => kill_process(app, signal).unwrap(),
            None => script.kill().unwrap(),
        }
        let status: Option<ExitStatus> = {
            let limit = Instant::now() + Duration::from_secs(10);
            loop {
                if let Some(status) = script.try_wait().unwrap() {
                    break Some(status);
                }
                if Instant::now() >= limit {
                    let _ = script.kill();
                    break None;
                }
                thread::sleep(Duration::from_millis(10));
            }
        };
        if signal.is_none() {
            until("end of the app", || gone(app).then_some(()));
        }
        let left: Vec<Pid> = commands.into_iter().filter(|pid| !gone(*pid)).collect();
        for pid in &left {
            let _ = kill_process(*pid, Signal::KILL);
        }
        assert!(left.is_empty(), "{signal:?} left {left:?} running");
        if let Some(signal) = signal {
            let code = status.and_then(|status| status.code());
            assert_eq!(code, Some(128 + signal.as_raw()), "{signal:?}");
        }
    }
}

#[test]
fn an_app_whose_first_screen_quits_on_its_start_ends_without_waiting_for_input() {
    if std::env::var_os(LEAVE).is_some() {
        Tui::new("leave", "0", Color::Blue)
            .screen("Leave", Leaver)
            .run()
            .unwrap();
        return;
    }
    let exe = std::env::current_exe().unwrap();
    let line = format!(
        "stty cols 80 rows 24; exec '{}' --exact {} --nocapture",
        exe.display(),
        exact(LEAVING)
    );
    let mut script = Command::new("script")
        .args(["-qec", &line, "/dev/null"])
        .env(LEAVE, "1")
        .env("SHELL", "/bin/sh")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let limit = Instant::now() + Duration::from_secs(10);
    let status = loop {
        if let Some(status) = script.try_wait().unwrap() {
            break Some(status);
        }
        if Instant::now() >= limit {
            let _ = script.kill();
            let _ = script.wait();
            break None;
        }
        thread::sleep(Duration::from_millis(10));
    };
    assert!(
        status.is_some_and(|status| status.success()),
        "the app still waited for input 10 s after its start quit: {status:?}"
    );
}

struct Watched(PathBuf);

impl Screen<()> for Watched {
    fn draw(&mut self, frame: &mut Frame, area: Rect, _palette: &Palette) {
        frame.render_widget(Paragraph::new("resting"), area);
    }

    fn start(&mut self, _cx: &mut Cx<'_, ()>) {
        fs::write(self.0.join("app"), std::process::id().to_string()).unwrap();
    }

    fn key(&mut self, key: KeyEvent, cx: &mut Cx<'_, ()>) {
        match key.code {
            KeyCode::Char('f') => {
                let mut file = fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(self.0.join("focus"))
                    .unwrap();
                writeln!(file, "{}", cx.terminal_focused()).unwrap();
            }
            KeyCode::Char('x') => cx.quit(),
            _ => {}
        }
    }
}

struct Held {
    script: Child,
    app: Option<Pid>,
}

impl Drop for Held {
    fn drop(&mut self) {
        if let Some(app) = self.app.filter(|app| !gone(*app)) {
            let _ = kill_process(app, Signal::KILL);
        }
        let _ = self.script.kill();
        let _ = self.script.wait();
    }
}

fn stopped(pid: Pid) -> bool {
    let stat =
        fs::read_to_string(format!("/proc/{}/stat", pid.as_raw_nonzero())).unwrap_or_default();
    stat.rsplit_once(") ")
        .is_some_and(|(_, rest)| rest.starts_with('T'))
}

fn wrote(pty: &Path, what: &str, times: usize) {
    until(&format!("{what:?} written {times} times"), || {
        let written = fs::read(pty).unwrap_or_default();
        (String::from_utf8_lossy(&written).matches(what).count() == times).then_some(())
    });
}

#[test]
fn a_suspend_hands_the_terminal_back_and_a_continue_takes_it_again_focused() {
    if let Some(dir) = std::env::var_os(REST) {
        Tui::new("rest", "0", Color::Blue)
            .screen("Watched", Watched(PathBuf::from(dir)))
            .run()
            .unwrap();
        return;
    }
    let exe = std::env::current_exe().unwrap();
    let line = format!(
        "stty cols 80 rows 24; '{}' --exact {} --nocapture; exit $?",
        exe.display(),
        exact(RESTING)
    );
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("suspend");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let pty = dir.join("pty");
    let script = Command::new("script")
        .args(["-qec", &line, "/dev/null"])
        .env(REST, &dir)
        .env("SHELL", "/bin/sh")
        .stdin(Stdio::piped())
        .stdout(fs::File::create(&pty).unwrap())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut held = Held { script, app: None };
    let app = until("app", || Some(pids(&dir.join("app"), 1)?[0]));
    held.app = Some(app);
    let mut keys = held.script.stdin.take().unwrap();
    let mut press = |bytes: &str| {
        keys.write_all(bytes.as_bytes()).unwrap();
        keys.flush().unwrap();
    };
    let answers = |wanted: &str| {
        until(&format!("focus answers {wanted:?}"), || {
            (fs::read_to_string(dir.join("focus")).ok()? == wanted).then_some(())
        });
    };
    wrote(&pty, "\x1b[?1004h", 1);
    wrote(&pty, "resting", 1);
    press("f");
    answers("true\n");
    press("\x1b[Of");
    answers("true\nfalse\n");
    press("\x1b[If");
    answers("true\nfalse\ntrue\n");
    press("\x1b[Of");
    answers("true\nfalse\ntrue\nfalse\n");
    wrote(&pty, "\x1b[?1004l", 0);

    kill_process(app, Signal::TSTP).unwrap();
    until("the stop", || stopped(app).then_some(()));
    wrote(&pty, "\x1b[?1004l", 1);
    wrote(&pty, "\x1b[?2004l", 1);
    wrote(&pty, "\x1b[?1049l", 1);
    wrote(&pty, "\x1b[?1004h", 1);

    kill_process(app, Signal::CONT).unwrap();
    wrote(&pty, "\x1b[?1049h", 2);
    wrote(&pty, "\x1b[?2004h", 2);
    wrote(&pty, "\x1b[?1004h", 2);
    wrote(&pty, "resting", 2);
    press("f");
    answers("true\nfalse\ntrue\nfalse\ntrue\n");

    press("x");
    let status = until("the end", || held.script.try_wait().unwrap());
    assert_eq!(status.code(), Some(0));
    wrote(&pty, "\x1b[?1004l", 2);
    wrote(&pty, "\x1b[?1049l", 2);
}
