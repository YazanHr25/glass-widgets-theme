//! What is pinned in the Start menu of Windows, in the words Windows has for it; what is used most, and where apps belong.
use crate::config::StartTab;

/// A pin in the layout Windows writes: an app by its id, or the file of a shortcut.
#[derive(Clone, Debug, PartialEq)]
pub enum Exported {
    App(String),
    Link(String),
}

/// The pins in what `Export-StartLayout` writes, in their order. It puts the apps of a folder in a row and does not tell
/// that there was one. `None`: this is something else, such as the layout of Windows 10.
pub fn exported(json: &str) -> Option<Vec<Exported>> {
    let root: serde_json::Value = serde_json::from_str(json.trim_start_matches('\u{feff}')).ok()?;
    let text = |pin: &serde_json::Value, key: &str| pin.get(key)?.as_str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let pin = |p| text(p, "desktopAppLink").map(Exported::Link).or_else(|| text(p, "packagedAppId").or_else(|| text(p, "desktopAppId")).map(Exported::App));
    Some(root.get("pinnedList")?.as_array()?.iter().filter_map(pin).collect())
}

/// How long an app was in front, in seconds, and when somebody used it last, Unix seconds; 0 if nobody knows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Use {
    pub id: String,
    pub secs: i64,
    pub last: i64,
}
/// What Windows counts for its own Start menu: each name is shifted by 13 letters, the numbers have fixed places.
pub fn counted(name: &str, data: &[u8]) -> Option<Use> {
    let shifted = |c: char| match c {
        'a'..='z' => ((c as u8 - b'a' + 13) % 26 + b'a') as char,
        'A'..='Z' => ((c as u8 - b'A' + 13) % 26 + b'A') as char,
        c => c,
    };
    let id: String = name.chars().map(shifted).collect();
    let ms = u32::from_le_bytes(data.get(12..16)?.try_into().ok()?);
    let at = i64::from_le_bytes(data.get(60..68)?.try_into().ok()?);
    let last = if at > 0 { at / 10_000_000 - 11_644_473_600 } else { 0 };
    (!id.starts_with("UEME_")).then_some(Use { id, secs: ms as i64 / 1000, last: last.max(0) })
}
/// Does `used` mean this app? It is the id, the program behind it, or one from the folder of a game.
pub fn means(used: &str, id: &str, name: &str, target: &str, place: &str) -> bool {
    let (used, place) = (used.to_lowercase(), place.to_lowercase());
    let file = used.rsplit('\\').next().unwrap_or(&used);
    used == id.to_lowercase()
        || !target.is_empty() && used == target.to_lowercase()
        || !id.contains('!') && !place.is_empty() && used.starts_with(&format!("{}\\", place.trim_end_matches('\\')))
        || file.strip_suffix("-win64-shipping.exe").is_some_and(|f| f == name.to_lowercase().replace(' ', ""))
}
/// The apps used most and those used last, by their number in `apps` (id, name, target, folder).
pub fn favourites(apps: &[[&str; 4]], used: &[Use]) -> (Vec<usize>, Vec<usize>) {
    let mut sums = vec![(0i64, 0i64); apps.len()];
    for u in used.iter().filter(|u| u.secs > 0 || u.last > 0) {
        if let Some(n) = apps.iter().position(|a| means(&u.id, a[0], a[1], a[2], a[3])) {
            // Two that count the same time do not make it twice as long.
            sums[n] = (sums[n].0.max(u.secs), sums[n].1.max(u.last));
        }
    }
    let by = |key: fn(&(i64, i64)) -> i64, least: i64| {
        let mut v: Vec<usize> = (0..apps.len()).filter(|n| key(&sums[*n]) >= least).collect();
        v.sort_by_key(|n| std::cmp::Reverse(key(&sums[*n])));
        v
    };
    (by(|s| s.0, 60), by(|s| s.1, 1))
}

/// Where an app belongs. Nothing says so, thus by how Windows knows it and by its name.
pub fn group(id: &str, name: &str, target: &str) -> StartTab {
    use StartTab::*;
    let (name, target) = (name.to_lowercase(), target.to_lowercase());
    let any = |all: &[&str]| all.iter().any(|w| name.contains(w));
    let is = |all: &[&str]| all.contains(&name.as_str());
    const DEVICES: &[&str] = &[
        "l-connect", "lghub", "g hub", "ngenuity", "wootility", "alienware", "nvidia", "hwinfo", "galaxy buds", "accessories", "apple devices", "speedtest", "translucenttb", "wallpaper engine",
        "ultraviewer", "armoury", "corsair", "razer", "synapse", "signalrgb", "canon print", "windows security",
    ];
    const EXTRAS: &[&str] = &[
        "uninstall", "reset preferences", "skinned", "internal)", "lav ", "madvr", "directvobsub", "mpc video", "codec", "mediainfo", "troubleshoot", "reference", "readme", "release notes", "additional tools",
        "git ", "node.js", "click to do", "get help", "get started", "windows back up", "remote desktop", "accessibility insights", "media player legacy", "powershell", "background service", "windows tools",
        "libreoffice base", "libreoffice draw", "libreoffice math", "gaming bar", "game bar", "samples", "performance monitor", "computer management", "event viewer", "local security policy", "task scheduler", "resource monitor",
    ];
    if any(EXTRAS) || is(&["run", "terminal", "command prompt"]) {
        return Extras;
    }
    if any(DEVICES) || is(&["dsx", "msi afterburner", "settings", "task manager", "control panel"]) {
        return Devices;
    }
    if any(&["spotify", "itunes", "netflix", "vlc", "media player", "medal", "youtube", "obs studio", "prime video", "disney"]) || is(&["photos", "camera"]) {
        return Media;
    }
    let app = id.split_once('!').map_or("", |i| i.1).to_lowercase();
    let games = ["minecraft", "valorant", "league of legends", "teamfight tactics", "overwatch", "ori and the", "steam", "epic games", "battle.net", "riot client", "rockstar", "ubisoft connect", "ea app", "gog galaxy"];
    if id.starts_with("steam:") || id.contains("Shipping") || app == "game" || app.contains("codship") || any(&games) || is(&["xbox", "deadlock mod manager"]) {
        return Games;
    }
    // The program itself is a part of Windows.
    const SYSTEM: [&str; 3] = ["{1AC14E77-", "{D65231B0-", "{F38BF404-"];
    if SYSTEM.iter().any(|s| id.starts_with(s)) || (target.contains(":\\windows\\") || target.starts_with("%windir%") || target.starts_with("%systemroot%")) && !id.starts_with("Microsoft.Windows.Explorer") {
        return Extras;
    }
    Apps
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn apps_go_where_somebody_would_look_for_them() {
        use StartTab::*;
        let of = |id: &str, name: &str| group(id, name, "");
        for (id, name) in [("Brave", "Brave"), ("com.squirrel.Discord.Discord", "Discord"), ("Claude_x!Claude", "Claude"), ("OpenAI.Codex_x!App", "ChatGPT"), ("Microsoft.Windows.Explorer", "File Explorer"), ("x!App", "Notepad"), ("x", "LibreOffice Writer"), ("x", "WinRAR"), ("x", "Google Drive"), ("x!App", "Snipping Tool")] {
            assert_eq!(of(id, name), Apps, "{name}");
        }
        for (id, name) in [("steam://rungameid/1", "ELDEN RING"), ("Kepler_x!AppExpedition33Shipping", "Clair Obscur"), ("M_x!Game", "Minecraft for Windows"), ("x!codShip", "Call of Duty"), ("Microsoft.AutoGenerated.{1}", "VALORANT"), ("x", "Steam"), ("x!Microsoft.Xbox.App", "XBOX")] {
            assert_eq!(of(id, name), Games, "{name}");
        }
        for (id, name) in [("steam://rungameid/431960", "Wallpaper Engine"), ("steam://rungameid/1", "DSX"), ("x", "NVIDIA App"), ("x", "Logitech G HUB"), ("x!App", "XBOX Accessories"), ("{1AC14E77-02E7}\\x", "Task Manager"), ("x!settings", "Settings")] {
            assert_eq!(of(id, name), Devices, "{name}");
        }
        for name in ["Spotify", "VLC media player", "Netflix", "Media Player Classic"] {
            assert_eq!(of("x", name), Media, "{name}");
        }
        for (id, name) in [("{1AC14E77-02E7}\\charmap.exe", "Character Map"), ("{1AC14E77-02E7}\\comexp.msc", "Component Services"), ("x!ClickToDoApp", "Click to Do"), ("x", "VLC media player skinned"), ("x", "Uninstall Node.js"), ("x", "Git Bash"), ("x", "MSI Afterburner skin format reference")] {
            assert_eq!(of(id, name), Extras, "{name}");
        }
        assert_eq!(group("Microsoft.AutoGenerated.{2}", "Event Viewer", r"C:\Windows\System32\eventvwr.msc"), Extras);
    }
    #[test]
    fn knows_what_is_used_most_and_last() {
        let mut data = vec![0u8; 72];
        data[12..16].copy_from_slice(&90_000u32.to_le_bytes());
        data[60..68].copy_from_slice(&((1_000 + 11_644_473_600i64) * 10_000_000).to_le_bytes());
        assert_eq!(counted("Oenir", &data), Some(Use { id: "Brave".into(), secs: 90, last: 1_000 }));
        assert_eq!((counted("HRZR_PGYFRFFVBA", &data), counted("Oenir", &data[..50])), (None, None));
        let apps = [["Brave", "Brave", "", ""], ["x.{1}", "VALORANT", r"C:\Riot\Client.exe", ""], ["steam://rungameid/7", "Game", "", r"D:\Games\Seven"], ["Old", "Old", "", ""], ["A!B", "Pack", "", r"C:\Apps\Pack"]];
        let u = |id: &str, secs, last| Use { id: id.into(), secs, last };
        let used = [u("brave", 100, 50), u("Brave", 300, 20), u(r"D:\r\VALORANT-Win64-Shipping.exe", 9000, 0), u(r"d:\games\seven\bin\g.exe", 200, 70), u("Old", 10, 5), u("Gone", 99_999, 999), u(r"C:\Apps\Pack\x.exe", 5000, 60)];
        assert_eq!(favourites(&apps, &used), (vec![1, 0, 2], vec![2, 0, 3]));
    }
    #[test]
    fn reads_the_layout_windows_writes() {
        let json = r#"{"pinnedList":[{"desktopAppLink":"%APPDATA%\\Editor.lnk"},{"packagedAppId":"One!App"},{"secondaryTile":{}},{"desktopAppId":" MSEdge "},{"desktopAppId":""},null]}"#;
        let pins = [Exported::Link(r"%APPDATA%\Editor.lnk".into()), Exported::App("One!App".into()), Exported::App("MSEdge".into())];
        assert_eq!(exported(&format!("\u{feff}{json}")), Some(pins.into()));
        assert!(["", "{}", "<LayoutModificationTemplate/>", r#"{"pinnedList":1}"#].iter().all(|s| exported(s).is_none()));
    }
}
