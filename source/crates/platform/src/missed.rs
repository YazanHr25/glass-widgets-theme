//! Tray icons that went to Explorer before we were there and whose programs do not send them again. Nothing that runs may be
//! hidden from the user, so there are two ways: an icon that came to us once is written down, with all it takes to click it,
//! for the next copy of ours; and one that never came is shown with the picture Windows remembers of it. Its program is not
//! touched for any of this: only Windows is asked.
use crate::image::{self, Pixels};
use crate::tray::Icon;
use crate::util::{data_dir, process_path, reg_bytes, reg_keys, reg_set_u32, reg_text, reg_u32};
use serde_json::{json, Value};
use std::collections::HashMap;
use windows::core::GUID;
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;

const REMEMBERED: &str = r"Control Panel\NotifyIconSettings";

/// Does the taskbar of Windows have this icon?
fn explorer_has(hwnd: isize, uid: u32, guid: GUID) -> bool {
    let i = NOTIFYICONIDENTIFIER { cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32, hWnd: crate::util::hwnd(hwnd), uID: uid, guidItem: guid };
    unsafe { Shell_NotifyIconGetRect(&i) }.is_ok()
}
fn as_guid(n: u128) -> GUID {
    let b = n.to_le_bytes();
    GUID { data1: u32::from_le_bytes([b[0], b[1], b[2], b[3]]), data2: u16::from_le_bytes([b[4], b[5]]), data3: u16::from_le_bytes([b[6], b[7]]), data4: [b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]] }
}
/// `{70D5F62D-0932-47D8-9E1A-BA4B95549E3E}`, in the order of bytes in which programs send it.
fn guid_of(text: &str) -> Option<u128> {
    let hex: String = text.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.len() != 32 {
        return None;
    }
    let mut b = u128::from_str_radix(&hex, 16).ok()?.to_be_bytes();
    b[..4].reverse();
    b[4..6].reverse();
    b[6..8].reverse();
    Some(u128::from_le_bytes(b))
}
/// Windows writes some folders by their number.
fn whole(path: &str) -> String {
    let folder = |v: &str| std::env::var(v).unwrap_or_default();
    let known = [
        ("{6D809377-6AF0-444B-8957-A3773F02200E}", folder("ProgramW6432")),
        ("{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}", folder("ProgramFiles(x86)")),
        ("{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}", folder("SystemRoot") + r"\System32"),
        ("{D65231B0-B2F1-4857-A4CE-A8E7C6EA7D27}", folder("SystemRoot") + r"\SysWOW64"),
        ("{F38BF404-1D43-42F2-9305-67DE0B28FC23}", folder("SystemRoot")),
    ];
    known.iter().find_map(|(id, f)| Some(f.clone() + path.strip_prefix(id)?)).unwrap_or(path.into())
}
/// What to call a program that gave its icon no words: `Riot Vanguard (vgtray)`.
fn called(path: &str) -> String {
    let mut parts = path.rsplit('\\');
    let file = parts.next().unwrap_or(path);
    let stem = file.rsplit_once('.').map_or(file, |f| f.0);
    match parts.next().filter(|f| !f.is_empty() && !f.eq_ignore_ascii_case("system32") && !f.eq_ignore_ascii_case(stem)) {
        Some(folder) => format!("{folder} ({stem})"),
        None => stem.into(),
    }
}

/// The icons that Explorer has and we do not. `windows`: all of other programs. `taken`: the icons that are here.
/// Not to be called while something of the tray is borrowed: the question to Windows comes through our window.
pub fn missed(windows: Vec<isize>, taken: &[Icon]) -> Vec<Icon> {
    let pids: Vec<u32> = taken.iter().map(crate::tray::owner_pid).collect();
    let mut by_program: HashMap<u32, Vec<isize>> = HashMap::new();
    for w in windows {
        by_program.entry(crate::tray::window_pid(w)).or_default().push(w);
    }
    by_program.retain(|pid, _| *pid != 0 && *pid != std::process::id() && !pids.contains(pid));
    let running: Vec<(String, u32)> = by_program.keys().filter_map(|p| Some((process_path(*p)?.to_lowercase(), *p))).collect();
    let mut out: Vec<Icon> = vec![];
    for key in reg_keys(HKEY_CURRENT_USER, REMEMBERED) {
        let at = format!(r"{REMEMBERED}\{key}");
        let path = whole(&reg_text(HKEY_CURRENT_USER, &at, "ExecutablePath").unwrap_or_default());
        let low = path.to_lowercase();
        // NVIDIA's has a stand-in of its own, see `makers`.
        if low.is_empty() || ["explorer.exe", "nvcontainer.exe", "nvdisplay.container.exe"].iter().any(|f| low.ends_with(&format!("\\{f}"))) {
            continue;
        }
        let guid = reg_text(HKEY_CURRENT_USER, &at, "IconGuid").and_then(|g| guid_of(&g)).unwrap_or(0);
        // Programs such as ChatGPT run several times under one path, and only one of them has the icon.
        if named(taken, guid) {
            continue;
        }
        let uid = reg_u32(HKEY_CURRENT_USER, &at, "UID").unwrap_or(0);
        for (_, pid) in running.iter().filter(|r| r.0 == low) {
            let own = &by_program[pid];
            let found = if guid != 0 { explorer_has(0, 0, as_guid(guid)).then(|| own[0]) } else { own.iter().copied().find(|w| explorer_has(*w, uid, GUID::zeroed())) };
            let Some(hwnd) = found else { continue };
            if out.iter().any(|i| i.is_that(guid, hwnd, uid)) {
                continue;
            }
            // On the taskbar of Windows it is to be in plain sight, not behind the arrow: that is where it gets clicked.
            if reg_u32(HKEY_CURRENT_USER, &at, "IsPromoted") != Some(1) {
                let _ = reg_set_u32(HKEY_CURRENT_USER, &at, "IsPromoted", 1);
            }
            let image = reg_bytes(HKEY_CURRENT_USER, &at, "IconSnapshot").and_then(|b| image::decode(&b, 64).ok()).or_else(|| crate::apps::icon(&path, 32, false));
            let tip = reg_text(HKEY_CURRENT_USER, &at, "InitialTooltip").filter(|t| !t.trim().is_empty()).unwrap_or_else(|| called(&path));
            out.push(Icon::missed(hwnd, uid, guid, tip, image.unwrap_or(Pixels { w: 1, h: 1, bgra: vec![200; 4] })));
        }
    }
    out.sort_by(|a, b| a.tip.cmp(&b.tip));
    out
}

/// Is an icon of this GUID among them?
pub fn named(icons: &[Icon], guid: u128) -> bool {
    guid != 0 && icons.iter().any(|i| i.names().0 == guid)
}

/// When a program was started: with its number that names it for good.
fn started(pid: u32) -> Option<i64> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut a, mut b, mut c, mut d) = Default::default();
        let r = GetProcessTimes(p, &mut a, &mut b, &mut c, &mut d);
        let _ = CloseHandle(p);
        r.ok()?;
        Some((a.dwHighDateTime as i64) << 32 | a.dwLowDateTime as i64)
    }
}
fn file() -> std::path::PathBuf {
    data_dir().join("tray.json")
}
/// Write down what came to us.
pub fn keep(icons: &[Icon]) {
    let one = |i: &Icon| {
        let pid = crate::tray::owner_pid(i);
        let mut v = i.written()?;
        v["pid"] = json!(pid);
        v["started"] = json!(started(pid)?);
        Some(v)
    };
    let all: Vec<Value> = icons.iter().filter_map(one).collect();
    let _ = smooth_core::store::write_atomic(&file(), Value::Array(all).to_string().as_bytes());
}
/// Those whose programs still run and whose icon is still there.
pub fn kept() -> Vec<Icon> {
    let Some(Value::Array(all)) = std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str(&t).ok()) else { return vec![] };
    let still = |v: &Value| {
        let i = Icon::read(v)?;
        let pid = crate::tray::owner_pid(&i);
        let same = pid != 0 && v["pid"].as_u64() == Some(pid as u64) && v["started"].as_i64() == started(pid);
        let (guid, hwnd, uid) = i.names();
        let there = if guid != 0 { explorer_has(0, 0, as_guid(guid)) } else { explorer_has(hwnd, uid, GUID::zeroed()) };
        (same && there).then_some(i)
    };
    all.iter().filter_map(still).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_what_windows_wrote_down() {
        let n = guid_of("{70D5F62D-0932-47D8-9E1A-BA4B95549E3E}").unwrap();
        assert_eq!(as_guid(n), GUID::from_u128(0x70D5F62D_0932_47D8_9E1A_BA4B95549E3E));
        assert_eq!(guid_of("{70D5}"), None);
        assert_eq!(called(r"C:\Program Files\Riot Vanguard\vgtray.exe"), "Riot Vanguard (vgtray)");
        assert_eq!(called(r"C:\Windows\System32\SecurityHealthSystray.exe"), "SecurityHealthSystray");
        assert!(whole(r"{F38BF404-1D43-42F2-9305-67DE0B28FC23}\a.exe").to_lowercase().ends_with(r":\windows\a.exe"));
        assert_eq!(whole(r"C:\a.exe"), r"C:\a.exe");
    }
    #[test]
    fn another_process_of_the_same_program_is_no_second_icon() {
        let here = [Icon::missed(7, 3, 5, "ChatGPT".into(), Pixels { w: 1, h: 1, bgra: vec![0; 4] })];
        assert_eq!((named(&here, 5), named(&here, 6), named(&here, 0)), (true, false, false));
    }
    #[test]
    fn an_icon_is_read_as_it_was_written() {
        let i = Icon::missed(7, 3, 5, "Tip".into(), Pixels { w: 1, h: 2, bgra: vec![1, 2, 255, 4, 5, 6, 7, 8] });
        assert_eq!(i.written(), None, "nobody knows how to click that one");
        let v = i.with_callback(1025, 4).written().unwrap();
        let back = Icon::read(&v).unwrap();
        assert_eq!((back.names(), back.tip.as_str(), back.image.clone(), back.written()), ((5, 7, 3), "Tip", i.image.clone(), Some(v)));
        assert_eq!(Icon::read(&json!({"hwnd": 1})), None);
    }
    #[test]
    #[ignore = "looks at the programs of this computer"]
    fn what_this_computer_hides() {
        for i in missed(crate::tray::owners(), &[]) {
            println!("{} ({})", i.tip, process_path(crate::tray::owner_pid(&i)).unwrap_or_default());
        }
    }
}
