//! Start and search are one panel: typing turns the first into the second.
use crate::state::*;
use crate::ui::*;
use smooth_core::config::StartTab;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use std::rc::Rc;

const PAD: f32 = 18.0;
const COLS: usize = 6;
pub(crate) const TILE: f32 = 92.0;
pub const ROWS: usize = 7;
pub(crate) const ROW: f32 = 50.0;
/// The card next to the results: its picture, names and button, and a line for everything else that can be done.
const CARD: f32 = 198.0;
const LINE: f32 = 34.0;

/// What is pinned in Start: the user's choice, or else the taskbar's pins.
pub fn pinned(st: &State) -> Vec<String> {
    match &st.cfg.bar.start_pins {
        Some(p) => p.clone(),
        None => st.pins().to_vec(),
    }
}
/// The apps listed below the pins: those of the chosen part. Of two with the same name, the one from the store.
fn listed(st: &State) -> Vec<&smooth_platform::apps::App> {
    if !st.cfg.search.all_apps {
        return vec![];
    }
    let twin = |a: &smooth_platform::apps::App| !a.id.contains('!') && st.apps.iter().any(|b| b.id.contains('!') && b.name == a.name);
    st.apps.iter().filter(|a| smooth_core::start::group(&a.id, &a.name, &a.target) == st.cfg.search.tab && !twin(a)).collect()
}
/// Apps in one row above all others: how many of them, and what they are.
fn rows(st: &State) -> [(&'static str, &[String]); 2] {
    let of = |v: &'static str, all| (v, all);
    [of("Most used", &st.most[..st.most.len().min(2 * COLS)]), of("Last opened", &st.lately[..st.lately.len().min(COLS)])]
}
fn tabs(st: &State) -> Vec<(String, bool, Act)> {
    let name = |t| match t {
        StartTab::Apps => tr("Apps"),
        StartTab::Games => "Games",
        StartTab::Media => "Media",
        StartTab::Devices => "PC & devices",
        StartTab::Extras => "Extras",
        StartTab::Files => "Files",
    };
    let shown = StartTab::ALL.iter().copied().filter(|t| *t != StartTab::Files || st.cfg.search.recent);
    shown.map(|t| (name(t).to_string(), t == st.cfg.search.tab, Act::Set(Rc::new(move |c| c.search.tab = t)))).collect()
}
const HEAD: f32 = 34.0;
const TABS: f32 = 48.0;
/// Everything above the list of the chosen part, and that list.
fn heights(st: &State) -> (f32, f32) {
    let rows: f32 = rows(st).iter().filter(|r| !r.1.is_empty()).map(|r| HEAD + r.1.len().div_ceil(COLS) as f32 * TILE).sum();
    let top = rows + HEAD + pinned(st).len().div_ceil(COLS).max(1) as f32 * TILE;
    let list = match st.cfg.search.tab {
        _ if !st.cfg.search.all_apps => 0.0,
        StartTab::Files => TABS + recent(st).div_ceil(2) as f32 * 48.0,
        _ => TABS + listed(st).len().div_ceil(COLS) as f32 * TILE,
    };
    (top, list)
}
pub(crate) fn searching(st: &State) -> bool {
    !st.draft(Field::Search).trim().is_empty()
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    if searching(st) {
        let list = (st.results.len().min(ROWS) as f32 * ROW).max(CARD + 3.0 * LINE);
        // Enough for any of them, so that it stays as it is while going through the list.
        let list = st.results.iter().map(|h| CARD + h.more.len() as f32 * LINE).fold(list, f32::max);
        return (800.0f32.min(ctx.w - 24.0), PAD + 48.0 + 12.0 + list + 12.0 + 20.0 + PAD);
    }
    // All of the upper part and the beginning of all apps, so that it is clear there is more below. The same for each part.
    let list = heights(st).0 + if st.cfg.search.all_apps { TABS + 2.4 * TILE } else { 0.0 };
    (640.0, (PAD + 48.0 + 12.0 + list + 10.0 + 40.0 + PAD).min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let top = a.cut_top(48.0);
    ui.field(top, Field::Search, tr("Search apps, files and the web"), Some(g::SEARCH), 15.0);
    a.cut_top(12.0);
    if searching(st) {
        return results(ui, a);
    }
    let mut foot = a.cut_bottom(40.0);
    a.cut_bottom(10.0);
    let (top, list) = heights(st);
    ui.out.body = Some((a, top + list));

    let me = foot.cut_left(260.0);
    let pic = rect(me.x, me.cy() - 15.0, 30.0, 30.0);
    ui.p.fill(pic, 15.0, c.accent);
    let name = if st.user.is_empty() { &st.cfg.general.name } else { &st.user };
    let initial: String = name.chars().next().unwrap_or('S').to_uppercase().collect();
    ui.center(&initial, pic, 13.5, 600, c.on_accent);
    ui.text(name, rect(pic.right() + 10.0, me.y, me.w - 40.0, me.h), 13.0, 600, c.text);
    ui.spot(me.inset(-4.0, 1.0), tr("Account settings"), 16.0, Act::Url("ms-settings:yourinfo".into()));
    for (gl, l, act) in [
        // Behind a menu, so that no single click turns the computer off.
        (g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power))),
        (g::LOCK, tr("Lock"), Act::Session(Session::Lock)),
        (g::SETTINGS, tr("Windows settings"), Act::Url("ms-settings:".into())),
    ] {
        let b = foot.cut_right(40.0);
        ui.icon_button(b.center(36.0, 36.0), gl, l, act).tip = Some(l.into());
    }
}
fn recent(st: &State) -> usize {
    if st.cfg.search.recent {
        st.recent.len().min(6)
    } else {
        0
    }
}

pub(crate) fn tile(ui: &mut Ui, r: Rect, id: &str) {
    let name = ui.st.app_name(id);
    let q = r.inset(4.0, 3.0);
    ui.spot(q, &name, 16.0, Act::Launch(id.into())).alt = Act::Open(What::Menu(Menu::StartApp(id.into())));
    let key = ui.st.cfg.bar.icons.get(id).map_or(id, |s| s.as_str());
    ui.picture(&IconRef::App(key.into()), rect(q.cx() - 20.0, q.y + 12.0, 40.0, 40.0));
    ui.center(&name, rect(q.x + 5.0, q.bottom() - 28.0, q.w - 10.0, 20.0), 12.0, 400, ui.c.text);
}

pub fn body(ui: &mut Ui) {
    if searching(ui.st) {
        return hits(ui);
    }
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    for (name, apps) in rows(st).into_iter().filter(|r| !r.1.is_empty()) {
        ui.text(name, a.cut_top(HEAD).inset(6.0, 0.0), 13.0, 600, c.dim);
        for row in apps.chunks(COLS) {
            for (id, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
                tile(ui, r, id);
            }
        }
    }
    ui.text(tr("Pinned"), a.cut_top(HEAD).inset(6.0, 0.0), 13.0, 600, c.dim);
    let pins = pinned(st);
    if pins.is_empty() {
        ui.text(tr("Right-click an app to pin it here"), a.cut_top(TILE).inset(6.0, 0.0), 13.0, 400, c.faint);
    }
    for row in pins.chunks(COLS) {
        for (id, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
            tile(ui, r, id);
        }
    }
    if !st.cfg.search.all_apps {
        return;
    }
    ui.segments(a.cut_top(TABS).inset(0.0, 6.0), &tabs(st));
    if st.cfg.search.tab == StartTab::Files {
        for row in st.recent[..recent(st)].chunks(2) {
            for ((name, path), mut r) in row.iter().zip(a.cut_top(48.0).columns(2, 6.0)) {
                r = r.inset(2.0, 2.0);
                ui.spot(r, name, 12.0, Act::Url(path.clone())).alt = Act::Open(What::Menu(Menu::File(path.clone())));
                r.cut_left(8.0);
                ui.picture(&IconRef::File(path.clone()), r.cut_left(28.0).center(26.0, 26.0));
                r.cut_left(10.0);
                ui.text(name, r, 12.5, 400, c.text);
            }
        }
        return;
    }
    for row in listed(st).chunks(COLS) {
        for (app, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
            tile(ui, r, &app.id);
        }
    }
}

/// The list on the left.
pub(crate) fn hits(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    if st.results.len() > ROWS {
        // The scroll bar has its own place.
        a.cut_right(crate::ui::LANE);
    }
    for (i, h) in st.results.iter().enumerate() {
        let r = a.cut_top(ROW);
        let q = r.inset(0.0, 1.5);
        if i == st.selected {
            ui.out.ring = Some((q, 13.0));
        }
        let s = ui.spot(q, &format!("{}. {}", h.title, h.kind), 13.0, Act::Result(i));
        s.role = Role::Radio(i == st.selected);
        s.alt = match (&h.act, &h.icon) {
            (Act::Launch(id), _) => Act::Open(What::Menu(Menu::StartApp(id.clone()))),
            (_, IconRef::File(p)) => Act::Open(What::Menu(Menu::File(p.clone()))),
            _ => Act::None,
        };
        let mut r = q.inset(10.0, 0.0);
        ui.picture(&h.icon, r.cut_left(30.0).center(28.0, 28.0));
        r.cut_left(12.0);
        let w = ui.p.measure(h.kind, 11.5, 400) + 4.0;
        ui.right(h.kind, r.cut_right(w), 11.5, 400, c.faint);
        r.cut_right(8.0);
        if h.sub.is_empty() {
            ui.text(&h.title, r, 13.5, 600, c.text);
        } else {
            ui.text(&h.title, rect(r.x, r.y + 5.0, r.w, 20.0), 13.5, 600, c.text);
            ui.text(&h.sub, rect(r.x, r.y + 24.0, r.w, 17.0), 11.5, 400, c.dim);
        }
    }
}

/// The keys that work in a list of results, along the bottom.
pub(crate) fn keys(ui: &mut Ui, mut foot: Rect, all: &[(&str, &str)]) {
    let c = ui.c;
    for (key, what) in all {
        let w = ui.p.measure(key, 11.0, 600) + 12.0;
        let k = foot.cut_left(w);
        ui.p.fill(k, 6.0, c.track);
        ui.center(key, k, 11.0, 600, c.dim);
        foot.cut_left(7.0);
        let w = ui.p.measure(what, 11.5, 400) + 18.0;
        ui.text(what, foot.cut_left(w), 11.5, 400, c.faint);
    }
}

fn results(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let foot = a.cut_bottom(20.0);
    keys(ui, foot, &[("Enter", tr("Open")), ("Ctrl + Enter", tr("As administrator")), ("↑ ↓", tr("Choose")), ("Esc", tr("Close"))]);
    a.cut_bottom(12.0);
    let mut side = a.cut_right(a.w * 0.4);
    a.cut_right(14.0);
    if st.results.is_empty() {
        ui.empty(a, g::SEARCH, tr("Nothing found"), st.draft(Field::Search));
        return;
    }
    ui.out.body = Some((a, st.results.len() as f32 * ROW));
    ui.out.bar = st.results.len() > ROWS;
    let Some(h) = st.results.get(st.selected) else { return };
    ui.card(side);
    side = side.inset(14.0, 16.0);
    let file = matches!(h.icon, IconRef::File(_));
    let pic = side.cut_top(if file { 76.0 } else { 62.0 });
    match &h.icon {
        IconRef::File(p) => ui.picture(&IconRef::File(format!("preview:{p}")), pic.center(110.0, 72.0)),
        i => ui.picture(i, pic.center(58.0, 58.0)),
    }
    side.cut_top(10.0);
    ui.center(&h.title, side.cut_top(24.0), 16.0, 600, c.text);
    ui.center(if h.sub.is_empty() { h.kind } else { &h.sub }, side.cut_top(20.0), 12.0, 400, c.dim);
    side.cut_top(12.0);
    ui.button(side.cut_top(36.0), None, tr("Open"), Kind::Primary, Act::Result(st.selected));
    for (gl, l, act) in &h.more {
        if side.h < LINE {
            break;
        }
        side.cut_top(2.0);
        let mut r = side.cut_top(32.0);
        let bad = *gl == g::DELETE;
        ui.spot(r, l, 10.0, act.clone());
        r.cut_left(10.0);
        ui.p.icon(*gl, r.cut_left(18.0), 14.0, if bad { c.bad } else { c.dim });
        r.cut_left(10.0);
        ui.text(l, r, 13.0, 400, if bad { c.bad } else { c.text });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "reads what is installed on this computer"]
    fn where_the_apps_of_this_computer_go() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.apps = smooth_platform::apps::installed();
        st.apps.extend(smooth_platform::apps::steam().into_iter().filter(|g| !st.apps.iter().any(|a| a.id == g.id)).collect::<Vec<_>>());
        st.used = smooth_platform::apps::used();
        st.count_use();
        let names = |v: &[String]| v.iter().map(|id| st.app_name(id)).collect::<Vec<_>>().join(", ");
        println!("MOST {}\nLAST {}", names(&st.most), names(&st.lately));
        for t in StartTab::ALL {
            st.cfg.search.tab = *t;
            println!("{t:?} ({}): {}", listed(&st).len(), listed(&st).iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", "));
        }
    }
}
