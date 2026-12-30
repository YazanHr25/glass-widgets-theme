//! Utility: is the user in a voice chat, and in which program.
//!
//! Discord and the others have no way in for programs that are not registered with them, so what Windows knows is used:
//! a program that records from a microphone right now. Who that is, the privacy watcher hears of by itself; this module
//! only looks closer when one of them is a voice program. Nothing is polled unless a call runs and somebody looks.
use crate::audio::{controls, enumerator};
use crate::util::process_path;
use crate::Post;
use std::collections::HashMap;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use windows::core::Interface;
use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::CLSCTX_ALL;
use windows::Win32::System::Diagnostics::ToolHelp::*;

/// Programs for talking, by the file name of their program in small letters.
pub const APPS: &[(&str, &[&str])] = &[
    ("Discord", &["discord.exe", "discordcanary.exe", "discordptb.exe"]),
    ("TeamSpeak", &["ts3client_win64.exe", "ts3client_win32.exe", "teamspeak.exe"]),
    ("Microsoft Teams", &["ms-teams.exe", "teams.exe"]),
    ("Zoom", &["zoom.exe"]),
    ("Skype", &["skype.exe"]),
    ("Slack", &["slack.exe"]),
];
/// Teams records through this, which belongs to it only by being its child.
const WEBVIEW: &str = "msedgewebview2.exe";
/// A reading of the level, at most eight a second.
const READING: Duration = Duration::from_millis(125);
/// How loud counts as speaking, of 1, and for how many readings the ring stays after it.
const SPEAKS: f32 = 0.02;
const HOLD: u8 = 3;

fn file(path: &str) -> String {
    path.rsplit('\\').next().unwrap_or_default().to_lowercase()
}
/// The name of the voice program at `path`.
pub fn app_of(path: &str) -> Option<&'static str> {
    let file = file(path);
    APPS.iter().find(|a| a.1.contains(&file.as_str())).map(|a| a.0)
}
/// Could one of these, which record now, be a call? Then it is worth a closer look.
pub fn worth_a_look(microphone: &[String]) -> bool {
    microphone.iter().any(|p| app_of(p).is_some() || file(p) == WEBVIEW)
}

/// The voice program behind a process: itself, or for a web view the one that started it. `parents`: process to
/// parent; `path` says where a process is.
fn owner(pid: u32, parents: &dyn Fn(u32) -> Option<u32>, path: &dyn Fn(u32) -> Option<String>) -> Option<(&'static str, String)> {
    let mut pid = pid;
    let own = path(pid)?;
    if let Some(name) = app_of(&own) {
        return Some((name, own));
    }
    if file(&own) != WEBVIEW {
        return None;
    }
    // Numbers are used again, so not for ever.
    for _ in 0..6 {
        pid = parents(pid)?;
        let p = path(pid)?;
        if let Some(name) = app_of(&p) {
            return Some((name, p));
        }
    }
    None
}

fn parents() -> HashMap<u32, u32> {
    let mut out = HashMap::new();
    unsafe {
        let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(s, &mut e).is_ok();
        while ok {
            out.insert(e.th32ProcessID, e.th32ParentProcessID);
            ok = Process32NextW(s, &mut e).is_ok();
        }
        let _ = windows::Win32::Foundation::CloseHandle(s);
    }
    out
}

/// What the program's icon in the notification area says of a call. Discord paints a pale green disc with a dark rim while
/// the microphone is open and silent, a full bright one while its user speaks, and a red stroke through a microphone while they
/// are muted there, or through headphones while they hear nothing either. Nothing else tells that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Plain,
    Open,
    Talking,
    Muted,
    Deaf,
}
pub fn mark(p: &crate::image::Pixels) -> Mark {
    let (mut solid, mut green, mut bright, mut red) = (0u32, 0u32, 0u32, 0u32);
    let (mut left, mut right, mut top, mut bottom) = (p.w, 0, p.h, 0);
    let (mut from, mut to) = (p.w, 0);
    for (n, px) in p.bgra.as_chunks::<4>().0.iter().enumerate() {
        let [b, g, r, a] = px.map(|v| v as i32);
        if a < 128 {
            continue;
        }
        solid += 1;
        if g > r + 50 && g > b + 25 {
            green += 1;
            bright += (g >= 150) as u32;
        }
        if r.min(g).min(b) > 150 {
            let x = n as u32 % p.w;
            (from, to) = (from.min(x), to.max(x));
        }
        if r > g + 60 && r > b + 60 {
            red += 1;
            let (x, y) = (n as u32 % p.w, n as u32 / p.w);
            (left, right, top, bottom) = (left.min(x), right.max(x), top.min(y), bottom.max(y));
        }
    }
    // The stroke goes all across. A dot in the corner only says that there are messages.
    let across = red * 50 > solid && (right + 1).saturating_sub(left) * 5 > p.w * 3 && (bottom + 1).saturating_sub(top) * 5 > p.h * 3;
    if across {
        // Headphones are wider than a microphone on its stand: at least 7 tenths against 6.
        if (to + 1).saturating_sub(from) * 100 > p.w * 66 { Mark::Deaf } else { Mark::Muted }
    } else if green * 20 > solid {
        // Of the pale disc only its rim is solid, and that is dark.
        if bright * 2 > green { Mark::Talking } else { Mark::Open }
    } else {
        Mark::Plain
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    /// Its name, such as `Discord`, and the path of its program.
    pub name: &'static str,
    pub exe: String,
    /// The microphone it records from is muted in Windows. What is muted inside the program cannot be seen.
    pub muted: bool,
    /// Sound is coming in from the microphone.
    pub talking: bool,
    /// How loud, 0–20.
    pub level: u8,
    /// Its volume in the mixer, if it plays anything.
    pub volume: Option<f32>,
    /// When it was first seen.
    pub since: Instant,
}

#[derive(Clone, Debug)]
pub enum Cmd {
    /// The programs that record from a microphone now.
    Mics(Vec<String>),
    /// Somebody looks, so levels are wanted; `panel`: at the panel, which also shows the volume.
    Look { seen: bool, panel: bool },
    /// Mute or unmute the microphone the call uses, for all programs, as Windows does.
    Mute(bool),
    Volume(f32),
}

/// What is held on to while a call runs.
struct Live {
    control: IAudioSessionControl2,
    meter: Option<IAudioMeterInformation>,
    mic: Option<IAudioEndpointVolume>,
}

/// The sessions of the program that plays it, on every output.
fn plays(e: &IMMDeviceEnumerator, name: &str) -> Vec<ISimpleAudioVolume> {
    let tree = parents();
    let mut out = vec![];
    unsafe {
        let Ok(all) = e.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else { return out };
        for d in (0..all.GetCount().unwrap_or(0)).filter_map(|i| all.Item(i).ok()) {
            for (c, v, _) in controls(&d).unwrap_or_default() {
                let found = c.GetProcessId().ok().and_then(|p| owner(p, &|p| tree.get(&p).copied(), &process_path));
                if found.is_some_and(|f| f.0 == name) {
                    out.push(v);
                }
            }
        }
    }
    out
}

fn find(e: &IMMDeviceEnumerator, since: Option<(&str, Instant)>) -> Option<(Call, Live)> {
    let tree = parents();
    unsafe {
        let all = e.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE).ok()?;
        for d in (0..all.GetCount().ok()?).filter_map(|i| all.Item(i).ok()) {
            for (c, _, _) in controls(&d).unwrap_or_default() {
                if c.GetState() != Ok(AudioSessionStateActive) {
                    continue;
                }
                let Some((name, exe)) = c.GetProcessId().ok().and_then(|p| owner(p, &|p| tree.get(&p).copied(), &process_path)) else { continue };
                let meter = c.cast::<IAudioMeterInformation>().ok().or_else(|| d.Activate(CLSCTX_ALL, None).ok());
                let mic: Option<IAudioEndpointVolume> = d.Activate(CLSCTX_ALL, None).ok();
                let since = since.filter(|s| s.0 == name).map_or_else(Instant::now, |s| s.1);
                let call = Call { name, exe, muted: false, talking: false, level: 0, volume: None, since };
                return Some((call, Live { control: c, meter, mic }));
            }
        }
    }
    None
}

/// What the meter shows: loudness is heard by ratio, so the quiet part gets more room.
fn level(peak: f32) -> u8 {
    (peak.clamp(0.0, 1.0).sqrt() * 20.0).round() as u8
}

/// Whether it is muted, and for the panel how loud it plays, which takes more looking for.
fn read(e: &IMMDeviceEnumerator, call: &mut Call, live: &Live, panel: bool) {
    unsafe {
        call.muted = live.mic.as_ref().is_some_and(|v| v.GetMute().is_ok_and(|m| m.as_bool()));
    }
    if panel {
        call.volume = plays(e, call.name).first().and_then(|v| unsafe { v.GetMasterVolume().ok() });
    }
}

/// Runs until the sender is dropped.
pub fn start(post: Post<Option<Call>>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    crate::util::thread("voice", move || {
        let Ok(e) = enumerator() else { return };
        let (mut mics, mut look, mut panel) = (vec![], false, false);
        let mut now: Option<(Call, Live)> = None;
        let mut last: Option<Call> = None;
        let (mut due, mut readings, mut hold) = (Instant::now(), 0u32, 0u8);
        loop {
            // Without a call, or with nobody looking, this sleeps until it is told something.
            let cmd = if now.is_some() && look {
                match rx.recv_timeout(due.saturating_duration_since(Instant::now())) {
                    Ok(c) => Some(c),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(_) => break,
                }
            } else {
                match rx.recv() {
                    Ok(c) => Some(c),
                    Err(_) => break,
                }
            };
            let mut again = false;
            match cmd {
                Some(Cmd::Mics(v)) => {
                    mics = v;
                    again = true;
                }
                Some(Cmd::Look { seen, panel: open }) => {
                    (look, panel) = (seen, open);
                    if let Some((c, l)) = now.as_mut().filter(|_| seen) {
                        read(&e, c, l, panel);
                    }
                    (due, readings) = (Instant::now(), 1);
                }
                Some(Cmd::Mute(m)) => {
                    if let Some((c, l)) = now.as_mut() {
                        if let Some(v) = &l.mic {
                            let _ = unsafe { v.SetMute(m, std::ptr::null()) };
                        }
                        read(&e, c, l, panel);
                    }
                }
                Some(Cmd::Volume(x)) => {
                    if let Some((c, _)) = now.as_mut() {
                        for v in plays(&e, c.name) {
                            unsafe {
                                let _ = v.SetMasterVolume(x.clamp(0.0, 1.0), std::ptr::null());
                                let _ = v.SetMute(false, std::ptr::null());
                            }
                        }
                        c.volume = Some(x.clamp(0.0, 1.0));
                    }
                }
                None => {}
            }
            // The program may have moved to another microphone, or hung up while another one still records.
            if now.as_ref().is_some_and(|(_, l)| unsafe { l.control.GetState() } != Ok(AudioSessionStateActive)) {
                again = true;
            }
            if again {
                let since = now.as_ref().map(|(c, _)| (c.name, c.since));
                now = if worth_a_look(&mics) { find(&e, since) } else { None };
                if let Some((c, l)) = &mut now {
                    read(&e, c, l, panel);
                }
            }
            if let Some((c, l)) = now.as_mut().filter(|_| look) {
                if Instant::now() >= due {
                    due = Instant::now() + READING;
                    readings = readings.wrapping_add(1);
                    // Whether it is muted, and how loud it plays, once a second.
                    if readings % 8 == 0 {
                        read(&e, c, l, panel);
                    }
                    let peak = l.meter.as_ref().and_then(|m| unsafe { m.GetPeakValue().ok() }).unwrap_or(0.0);
                    hold = if peak > SPEAKS { HOLD } else { hold.saturating_sub(1) };
                    // How loud it is only the panel shows. The bar would be drawn again for every change of it.
                    (c.level, c.talking) = (if panel && !c.muted { level(peak) } else { 0 }, hold > 0 && !c.muted);
                }
            } else if let Some((c, _)) = &mut now {
                (c.level, c.talking, hold) = (0, false, 0);
            }
            let seen = now.as_ref().map(|(c, _)| c.clone());
            if seen != last {
                last = seen.clone();
                post(seen);
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_tells_who_is_muted() {
        let icon = |colour: &dyn Fn(u32, u32) -> Option<[u8; 4]>| {
            let bgra = (0..256u32).flat_map(|n| colour(n % 16, n / 16).unwrap_or([0; 4])).collect();
            mark(&crate::image::Pixels { w: 16, h: 16, bgra })
        };
        const WHITE: [u8; 4] = [255; 4];
        const RED: [u8; 4] = [70, 66, 240, 255];
        let mic = |x: u32, y: u32| (5..11).contains(&x) && y < 14;
        assert_eq!(icon(&|x, y| mic(x, y).then_some(WHITE)), Mark::Plain);
        assert_eq!(icon(&|x, y| if x == y && (2..14).contains(&x) { Some(RED) } else { mic(x, y).then_some(WHITE) }), Mark::Muted);
        let phones = |x: u32, y: u32| (2..14).contains(&x) && y > 0 && y < 14 && (y < 3 || !(5..11).contains(&x));
        assert_eq!(icon(&|x, y| if x == y && (2..14).contains(&x) { Some(RED) } else { phones(x, y).then_some(WHITE) }), Mark::Deaf);
        // The mark for new messages, in the corner.
        assert_eq!(icon(&|x, y| if x > 10 && y < 5 { Some(RED) } else { (y > 3).then_some(WHITE) }), Mark::Plain);
        assert_eq!(icon(&|x, y| mic(x, y).then_some([90, 165, 35, 255])), Mark::Talking);
        // The numbers of Discord's own pictures, multiplied by their opacity as `from_hicon` does.
        let disc = |rim: [u8; 4], fill: [u8; 4]| move |x: u32, y: u32| {
            let far = (x as f32 - 7.5).hypot(y as f32 - 7.5);
            (far < 7.5).then_some(if far > 6.2 { rim } else { fill })
        };
        assert_eq!(icon(&disc([88, 123, 46, 255], [52, 72, 27, 102])), Mark::Open);
        assert_eq!(icon(&disc([73, 101, 37, 191], [52, 72, 27, 102])), Mark::Open);
        assert_eq!(icon(&disc([64, 90, 33, 127], [129, 181, 67, 255])), Mark::Talking);
        assert_eq!(icon(&|_, _| None), Mark::Plain);
    }

    #[test]
    fn voice_programs_are_known_by_their_file_name() {
        assert_eq!(app_of(r"C:\Users\a\AppData\Local\Discord\app-1.0\Discord.exe"), Some("Discord"));
        assert_eq!(app_of("DiscordPTB.exe"), Some("Discord"));
        assert_eq!(app_of(r"C:\x\ms-teams.exe"), Some("Microsoft Teams"));
        assert_eq!(app_of(r"C:\x\obs64.exe"), None);
        assert!(worth_a_look(&[r"C:\x\msedgewebview2.exe".into()]) && !worth_a_look(&[r"C:\x\obs64.exe".into()]) && !worth_a_look(&[]));
    }
    #[test]
    fn a_web_view_counts_as_the_program_that_started_it() {
        let path = |p: u32| Some(match p { 1 => r"C:\t\ms-teams.exe", 2 | 3 => r"C:\w\msedgewebview2.exe", 4 => r"C:\o\other.exe", 5 => r"C:\w\msedgewebview2.exe", _ => return None }.to_string());
        let up = |p: u32| Some(match p { 3 => 2, 2 => 1, 5 => 4, _ => return None });
        assert_eq!(owner(3, &up, &path).map(|o| o.0), Some("Microsoft Teams"));
        assert_eq!(owner(5, &up, &path), None, "a web view of another program");
        assert_eq!(owner(4, &up, &path), None);
    }
    #[test]
    fn the_meter_has_twenty_steps() {
        assert_eq!((level(0.0), level(0.25), level(1.0), level(2.0)), (0, 10, 20, 20));
    }
}
