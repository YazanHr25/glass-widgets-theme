//! Installing and removing this theme for the current user, by the program itself: no scripts are put on the computer, and
//! nothing asks for administrator rights. A step that fails takes back all steps before it.
use crate::{guard, win};
use serde_json::{json, Value};
use smooth_core::store::write_atomic;
use smooth_platform::{apps, deskicons, glassed, taskbar, util, wallpaper};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Programs, SHGetKnownFolderPath, KF_FLAG_DEFAULT};

type Done<T = ()> = Result<T, String>;

const EXE: &str = "utility-widgets.exe";
const PICTURES: [&str; 2] = ["wallpaper-wide.png", "wallpaper-tall.png"];
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const LINK: &str = "Widgets.lnk";
/// Files of the first version of the installer. Windows Security may hold on to them, so they are only removed if they let us.
const SCRIPTS: [&str; 2] = ["wallpaper.ps1", "uninstall.ps1"];

/// One screen: its name, whether it is wider than high, and its picture.
pub type Screen = (String, bool, String);

/// Where everything goes, and what is done to Windows. The tests have another one.
struct Place {
    program: PathBuf,
    data: PathBuf,
    desktop: PathBuf,
    menu: PathBuf,
    run: String,
    screens: Box<dyn Fn() -> Vec<Screen>>,
    paint: Box<dyn Fn(&str, &str) -> Done>,
    /// End the running copy; the path of it, to start it again.
    quit: Box<dyn Fn() -> Done<Option<PathBuf>>>,
    start: Box<dyn Fn(&Path) -> Done>,
}

/// What to do to take back what has been done, the last step first.
#[derive(Default)]
struct Undo<'a>(Vec<Box<dyn FnOnce() + 'a>>);
impl<'a> Undo<'a> {
    fn add(&mut self, f: impl FnOnce() + 'a) {
        self.0.push(Box::new(f));
    }
    /// Write a file; as it was before, or gone again, if it is taken back.
    fn write(&mut self, to: &Path, bytes: &[u8]) -> Done {
        let before = match std::fs::read(to) {
            Ok(b) => Some(b),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(at(to, e)),
        };
        write_atomic(to, bytes).map_err(|e| at(to, e))?;
        let to = to.to_path_buf();
        self.add(move || {
            let _ = match before {
                Some(b) => write_atomic(&to, &b),
                None => std::fs::remove_file(&to),
            };
        });
        Ok(())
    }
    fn all(self) {
        self.0.into_iter().rev().for_each(|f| f());
    }
}

fn at(p: &Path, e: impl std::fmt::Display) -> String {
    format!("{}: {e}", p.display())
}
fn read(p: &Path) -> Done<Vec<u8>> {
    std::fs::read(p).map_err(|e| at(p, e))
}

fn install(from: &Path, light: bool, p: &Place) -> Done<Vec<String>> {
    // All of the package is read first: with a file missing nothing has been changed yet.
    let mut files = vec![];
    for f in [EXE].into_iter().chain(PICTURES) {
        files.push((p.program.join(f), read(&from.join(f))?));
    }
    files.push((p.program.join("Uninstall.cmd"), read(&from.join("Uninstall-installed.cmd"))?));
    let settings = read(&from.join(if light { "settings-light.toml" } else { "settings-full.toml" }))?;

    let mut undo = Undo::default();
    let done = steps(files, &settings, p, &mut undo);
    if done.is_err() {
        undo.all();
        // Only if they are empty.
        let _ = std::fs::remove_dir(&p.program);
        let _ = std::fs::remove_dir(&p.data);
    }
    done
}
fn steps<'a>(files: Vec<(PathBuf, Vec<u8>)>, settings: &[u8], p: &'a Place, undo: &mut Undo<'a>) -> Done<Vec<String>> {
    let mut notes = vec![];
    if let Some(old) = (p.quit)()? {
        undo.add(move || drop((p.start)(&old)));
    }
    let (exe, mark, config) = (p.program.join(EXE), p.program.join("installed.txt"), p.data.join("config.toml"));
    let first = !mark.exists();
    // The bytes are written, as every installer does it. Windows Security looks at each file as it comes.
    for (to, bytes) in files {
        undo.write(&to, &bytes)?;
    }
    // Settings that were there before come back when it is removed.
    let kept = p.data.join("config.toml.before-theme");
    if first && config.exists() && !kept.exists() {
        undo.write(&kept, &read(&config)?)?;
    }
    undo.write(&config, settings)?;

    let screens = (p.screens)();
    let before = p.program.join("before.json");
    if !before.exists() {
        // Copies, because Windows writes over its own.
        let mut all = vec![];
        for (n, (id, _, picture)) in screens.iter().enumerate() {
            let mut copy = String::new();
            if let Ok(bytes) = std::fs::read(picture) {
                let kind = Path::new(picture).extension().map_or("jpg".into(), |e| e.to_string_lossy().into_owned());
                let to = p.program.join(format!("before-{}.{kind}", n + 1));
                undo.write(&to, &bytes)?;
                copy = to.to_string_lossy().into_owned();
            }
            all.push(json!({ "Id": id, "Picture": copy }));
        }
        undo.write(&before, Value::Array(all).to_string().as_bytes())?;
    }
    for (n, dir) in [&p.menu, &p.desktop].into_iter().enumerate() {
        let link = dir.join(LINK);
        let old = std::fs::read(&link).ok();
        match apps::write_link(&link, &exe.to_string_lossy(), "", "") {
            Ok(()) => undo.add(move || {
                let _ = match old {
                    Some(b) => write_atomic(&link, &b),
                    None => std::fs::remove_file(&link),
                };
            }),
            // "Controlled folder access" of Windows keeps the desktop from unknown programs. That is the user's choice.
            Err(_) if n == 1 => notes.push("Windows did not allow the shortcut on the desktop. \"Widgets\" is in the Start menu.".into()),
            Err(e) => return Err(at(&link, e)),
        }
    }
    let run = util::reg_text(HKEY_CURRENT_USER, &p.run, smooth_core::APP);
    undo.add(move || match run {
        Some(r) => drop(util::reg_set_text(HKEY_CURRENT_USER, &p.run, smooth_core::APP, &r)),
        None => util::reg_delete(HKEY_CURRENT_USER, &p.run, smooth_core::APP),
    });
    util::reg_set_text(HKEY_CURRENT_USER, &p.run, smooth_core::APP, &format!("\"{}\" {}", exe.display(), crate::install::SIGN_IN)).map_err(|e| format!("start with Windows: {e}"))?;

    for (id, wide, picture) in screens {
        let new = p.program.join(PICTURES[!wide as usize]);
        undo.add({
            let id = id.clone();
            move || drop((p.paint)(&id, &picture))
        });
        (p.paint)(&id, &new.to_string_lossy()).map_err(|e| format!("desktop picture: {e}"))?;
    }
    undo.write(&mark, b"yes")?;
    (p.start)(&exe)?;
    for s in SCRIPTS {
        let _ = std::fs::remove_file(p.program.join(s));
    }
    Ok(notes)
}

/// Goes on after a problem, so that as much as possible is as before; what is needed to try again stays.
fn remove(p: &Place) -> Done {
    let mark = p.program.join("installed.txt");
    if !mark.exists() {
        return Err("The widgets are not installed.".into());
    }
    let mut bad: Vec<String> = (p.quit)().err().into_iter().collect();
    let exe = p.program.join(EXE);
    let gone = |f: &Path| match std::fs::remove_file(f) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Some(at(f, e)),
        _ => None,
    };
    if util::reg_text(HKEY_CURRENT_USER, &p.run, smooth_core::APP).is_some_and(|r| r.to_lowercase().contains(&exe.to_string_lossy().to_lowercase())) {
        util::reg_delete(HKEY_CURRENT_USER, &p.run, smooth_core::APP);
    }
    for link in [p.desktop.join(LINK), p.menu.join(LINK)] {
        if apps::link_target(&link.to_string_lossy()).is_some_and(|t| t.eq_ignore_ascii_case(&exe.to_string_lossy())) {
            bad.extend(gone(&link));
        }
    }
    let (config, kept) = (p.data.join("config.toml"), p.data.join("config.toml.before-theme"));
    if kept.exists() {
        bad.extend(std::fs::rename(&kept, &config).err().map(|e| at(&kept, e)));
    }
    // Written by the first version with a mark at the start.
    let text = std::fs::read_to_string(p.program.join("before.json")).unwrap_or_default();
    let before: Vec<Value> = serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_default();
    let here = (p.screens)();
    for b in &before {
        let (id, picture) = (b["Id"].as_str().unwrap_or(""), b["Picture"].as_str().unwrap_or(""));
        if here.iter().any(|s| s.0 == id) {
            bad.extend((p.paint)(id, picture).err().map(|e| format!("desktop picture: {e}")));
        }
    }
    if bad.is_empty() {
        for f in PICTURES.into_iter().chain(SCRIPTS).chain(["LICENSE", "before.json"]) {
            bad.extend(gone(&p.program.join(f)));
        }
        // The one that runs cannot remove itself; Uninstall.cmd does it.
        if std::env::current_exe().ok().and_then(|e| e.canonicalize().ok()) != exe.canonicalize().ok() {
            bad.extend(gone(&exe));
            bad.extend(gone(&p.program.join("Uninstall.cmd")));
        }
        bad.extend(gone(&mark));
        // The earlier pictures stay, Windows may read them again.
        let _ = std::fs::remove_dir(&p.program);
    }
    if bad.is_empty() { Ok(()) } else { Err(bad.join("\n")) }
}

fn folder(id: &windows::core::GUID) -> Done<PathBuf> {
    unsafe {
        let s = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None::<HANDLE>).map_err(|e| e.to_string())?;
        let p = s.to_string().map_err(|e| e.to_string());
        CoTaskMemFree(Some(s.0 as _));
        p.map(PathBuf::from)
    }
}
fn quit() -> Done<Option<PathBuf>> {
    let Some(pid) = win::call(win::Call::Quit) else { return Ok(None) };
    let path = util::process_path(pid).map(PathBuf::from);
    if guard::ended(pid, Duration::from_secs(10)) { Ok(path) } else { Err("The widgets are still running. Close them and try again.".into()) }
}
fn start(exe: &Path) -> Done {
    let mut c = Command::new(exe).current_dir(exe.parent().unwrap_or(exe)).spawn().map_err(|e| at(exe, e))?;
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(100));
        if let Ok(Some(s)) = c.try_wait() {
            return Err(format!("The widgets ended right after the start ({s})."));
        }
    }
    Ok(())
}
fn real() -> Done<Place> {
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is not set")?);
    Ok(Place {
        program: local.join(r"Programs\Glass-Widgets"),
        data: util::data_dir(),
        desktop: folder(&FOLDERID_Desktop)?,
        menu: folder(&FOLDERID_Programs)?,
        run: RUN.into(),
        screens: Box::new(wallpaper::screens),
        paint: Box::new(|id, picture| wallpaper::set_on(id, picture).map_err(|e| e.to_string())),
        quit: Box::new(quit),
        start: Box::new(start),
    })
}

/// `--setup [light]` and `--remove`. The exit code says whether it worked.
pub fn run(what: &str, light: bool) -> i32 {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let done = if !util::win11() {
        Err("This needs Windows 11.".into())
    } else if what == "--setup" {
        let from = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)).unwrap_or_default();
        real().and_then(|p| install(&from, light, &p)).map(|n| {
            n.iter().for_each(|n| println!("{n}"));
            println!("DONE. The bar is at the bottom of the screen now. You can delete the downloaded folder.");
        })
    } else {
        real().and_then(|p| {
            let done = remove(&p);
            taskbar::restore();
            glassed::restore();
            deskicons::restore();
            crate::lock::restore_now(Duration::from_secs(5));
            let _ = crate::install::forget();
            done
        })
        .map(|_| println!("DONE. Windows is as before. Notes and to-dos are still in {}.", util::data_dir().display()))
    };
    match done {
        Ok(()) => 0,
        Err(e) => {
            println!("FAILED: {e}");
            if what == "--setup" {
                println!("Nothing was installed; everything is as it was.");
            }
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::rc::Rc;

    type Painted = Rc<RefCell<BTreeMap<String, String>>>;
    struct Room {
        dir: PathBuf,
        place: Place,
        painted: Painted,
    }
    impl Room {
        fn new(name: &str) -> Room {
            crate::render::com_stays();
            let dir = std::env::temp_dir().join(format!("smooth-setup-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            for d in ["package", "desktop", "menu", "data", "old"] {
                std::fs::create_dir_all(dir.join(d)).unwrap();
            }
            for f in [EXE, PICTURES[0], PICTURES[1], "Uninstall-installed.cmd", "settings-light.toml", "settings-full.toml"] {
                std::fs::write(dir.join("package").join(f), f).unwrap();
            }
            std::fs::write(dir.join("old/a.png"), "old picture").unwrap();
            std::fs::write(dir.join("data/config.toml"), "old settings").unwrap();
            let painted: Painted = Rc::new(RefCell::new([("A".into(), dir.join("old/a.png").to_string_lossy().into_owned()), ("B".into(), String::new())].into()));
            let (see, put) = (painted.clone(), painted.clone());
            let place = Place {
                program: dir.join("program"),
                data: dir.join("data"),
                desktop: dir.join("desktop"),
                menu: dir.join("menu"),
                run: format!(r"Software\SmoothTest-{name}-{}", std::process::id()),
                screens: Box::new(move || see.borrow().iter().map(|(id, p)| (id.clone(), id == "A", p.clone())).collect()),
                paint: Box::new(move |id, p| {
                    put.borrow_mut().insert(id.into(), p.into());
                    Ok(())
                }),
                quit: Box::new(|| Ok(None)),
                start: Box::new(|_| Ok(())),
            };
            Room { dir, place, painted }
        }
        fn install(&self, light: bool) -> Done<Vec<String>> {
            install(&self.dir.join("package"), light, &self.place)
        }
        /// Every file with what is in it, the pictures of the screens and the start with Windows.
        fn all(&self) -> (BTreeMap<String, Vec<u8>>, BTreeMap<String, String>, Option<String>) {
            let (mut files, mut dirs) = (BTreeMap::new(), vec![self.dir.clone()]);
            while let Some(d) = dirs.pop() {
                for e in std::fs::read_dir(d).unwrap().flatten() {
                    if e.path().is_dir() {
                        files.insert(e.path().display().to_string(), vec![]);
                        dirs.push(e.path());
                    } else {
                        files.insert(e.path().display().to_string(), std::fs::read(e.path()).unwrap());
                    }
                }
            }
            (files, self.painted.borrow().clone(), util::reg_text(HKEY_CURRENT_USER, &self.place.run, smooth_core::APP))
        }
        fn text(&self, f: &str) -> String {
            std::fs::read_to_string(self.dir.join(f)).unwrap_or_default()
        }
    }
    impl Drop for Room {
        fn drop(&mut self) {
            util::reg_delete_tree(HKEY_CURRENT_USER, &self.place.run);
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn both_kinds_come_and_go() {
        for light in [false, true] {
            let r = Room::new(if light { "light" } else { "full" });
            // Twice: the second time must not take the new things for the old ones.
            assert_eq!(r.install(light), Ok(vec![]));
            assert_eq!(r.install(light), Ok(vec![]));
            assert_eq!(r.text("data/config.toml"), if light { "settings-light.toml" } else { "settings-full.toml" });
            assert_eq!(r.text("program/before-1.png"), "old picture");
            assert!(r.painted.borrow()["A"].ends_with(PICTURES[0]) && r.painted.borrow()["B"].ends_with(PICTURES[1]));
            assert!(r.all().2.unwrap().ends_with("utility-widgets.exe\" --signin"));
            assert!(r.dir.join("desktop").join(LINK).exists() && r.dir.join("menu").join(LINK).exists());
            assert!(!r.all().0.keys().any(|f| f.ends_with(".ps1")), "no scripts");

            assert_eq!(remove(&r.place), Ok(()));
            assert_eq!(r.text("data/config.toml"), "old settings");
            assert_eq!(std::fs::read_to_string(&r.painted.borrow()["A"]).unwrap(), "old picture");
            assert_eq!(r.painted.borrow()["B"], "", "a plain colour again");
            assert_eq!(r.all().2, None);
            let left: Vec<_> = std::fs::read_dir(&r.place.program).unwrap().flatten().map(|e| e.file_name()).collect();
            assert_eq!(left, ["before-1.png"]);
            assert!(!r.dir.join("desktop").join(LINK).exists() && !r.dir.join("menu").join(LINK).exists());
        }
    }

    #[test]
    fn whatever_fails_leaves_nothing_behind() {
        // Each place in turn cannot be written, because a folder is in its way.
        for f in ["program/utility-widgets.exe", "program/wallpaper-tall.png", "program/Uninstall.cmd", "data/config.toml.before-theme", "program/before-1.png", "menu/Widgets.lnk", "program/installed.txt"] {
            let r = Room::new("blocked");
            // One that is there already counts as installed, or as kept.
            let blocked = r.dir.join(f);
            if !f.ends_with("installed.txt") && !f.ends_with("before-theme") {
                std::fs::create_dir_all(blocked.join("x")).unwrap();
                let before = r.all();
                assert!(r.install(false).is_err(), "{f}");
                assert_eq!(r.all(), before, "{f}");
            }
        }
        // It does not start; and a screen refuses its picture.
        for what in ["start", "paint"] {
            let mut r = Room::new(what);
            let before = r.all();
            if what == "start" {
                r.place.start = Box::new(|_| Err("no".into()));
            } else {
                let put = r.painted.clone();
                r.place.paint = Box::new(move |id, p| {
                    if id == "B" && !p.is_empty() {
                        return Err("no".into());
                    }
                    put.borrow_mut().insert(id.into(), p.into());
                    Ok(())
                });
            }
            assert!(r.install(true).is_err());
            assert_eq!(r.all(), before, "{what}");
        }
        // A file missing in the package: not even the running copy was ended.
        let mut r = Room::new("missing");
        std::fs::remove_file(r.dir.join("package").join(PICTURES[1])).unwrap();
        r.place.quit = Box::new(|| panic!("too early"));
        assert!(r.install(false).is_err());
    }

    #[test]
    fn over_the_first_version_and_its_blocked_script() {
        let r = Room::new("first");
        let p = &r.place.program;
        // A script that nobody may open or delete, as after a refusal by Windows Security.
        std::fs::create_dir_all(p.join("wallpaper.ps1/x")).unwrap();
        std::fs::write(p.join("uninstall.ps1"), "x").unwrap();
        assert_eq!(r.install(true), Ok(vec![]));
        assert!(!p.join("uninstall.ps1").exists());
        // What the first version wrote about the pictures is understood.
        std::fs::write(p.join("before.json"), format!("\u{feff}{}", json!([{ "Id": "A", "Picture": "C:\\was.jpg" }]))).unwrap();
        std::fs::remove_dir_all(p.join("wallpaper.ps1")).unwrap();
        assert_eq!(remove(&r.place), Ok(()));
        assert_eq!(r.painted.borrow()["A"], "C:\\was.jpg");
    }

    #[test]
    fn a_desktop_that_is_protected_is_no_failure() {
        let r = Room::new("desktop");
        std::fs::create_dir_all(r.dir.join("desktop").join(LINK).join("x")).unwrap();
        assert_eq!(r.install(false).unwrap().len(), 1);
    }
}
