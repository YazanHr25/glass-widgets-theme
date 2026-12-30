//! Utility: the cards on the wallpaper: which windows there are, when they are painted, what happens when they are clicked,
//! and how they are arranged. What they look like is in `views/desk.rs`, where they go in `core/desk.rs`.
//!
//! A card is painted when something on it has changed and somebody can see it, and never otherwise. The only one that
//! counts seconds is a clock that shows them.
use crate::acts::At;
use crate::app::{App, Tick};
use crate::cards;
use crate::overlay::Slot;
use crate::state::*;
use crate::ui::{Ctx, Out, Role, Spot, Ui};
use crate::views::desk::{self as view, Card};
use crate::views::topic;
use crate::win::{self, Button, Ev};
use smooth_compose::Bitmap;
use smooth_core::config::Config;
use smooth_core::date::minutes;
use smooth_core::desk::{self, CardSize, CardStyle, Item, Kind};
use smooth_core::edit::TextBox;
use smooth_core::{rect, Rect};
use smooth_platform::util::{self, Monitor};
use smooth_platform::{clipboard, glassed, wins};
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// What can be done with a card.
#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    Arrange,
    Done,
    Add(Kind),
    Remove(usize),
    Size(usize, CardSize),
    Style(usize, CardStyle),
    Seconds(usize),
    /// Type into a note.
    Write(usize),
    /// Another picture.
    Choose(usize),
    /// Every one of them is asked for twice.
    Session(usize, Session),
}

/// What the cards need to know to be painted. Part of the state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeskState {
    /// The note that is being typed into.
    pub writing: Option<usize>,
    pub arranging: bool,
    /// The one moved last; the arrow keys go on with it.
    pub chosen: Option<usize>,
    /// Clicked once.
    pub asked: Option<(usize, Session)>,
    /// Since when.
    pub asked_at: Option<Instant>,
}
impl DeskState {
    /// How long ago that click was, in seconds, and how much of the time for the second one is left, 0 – 1.
    pub fn asking(&self) -> (f32, f32) {
        let gone = self.asked_at.map_or(Duration::from_secs(1), |t| t.elapsed());
        (gone.as_secs_f32(), (1.0 - gone.as_secs_f32() * 1000.0 / SURE as f32).clamp(0.0, 1.0))
    }
}

/// How long a second click counts as "yes".
const SURE: u64 = 4000;
/// A second click sooner than this belongs to the first: a double click is no answer.
const TWICE: Duration = Duration::from_millis(400);
/// Between two pictures of the ring that runs out.
const RING: u64 = 33;
/// What is typed is kept once nothing more comes for this long, or after this time at the latest: it is written to the disk.
const KEEP: Duration = Duration::from_millis(1500);
const KEEP_AT_LAST: Duration = Duration::from_secs(10);
fn keep_at(first: Instant, now: Instant) -> Instant {
    (now + KEEP).min(first + KEEP_AT_LAST)
}
/// The desktop may take a moment to get where it goes. Somebody who always puts it elsewhere is not followed for ever.
const PATIENCE: u8 = 5;

struct Pane {
    card: Card,
    win: isize,
    screen: Monitor,
    /// The free part of that screen, and the card, in pixels of the desktop.
    area: Rect,
    r: Rect,
    /// Pixels for one unit of the interface.
    unit: f32,
    out: Out,
    seen: bool,
    /// Something has changed while nobody could see it.
    stale: bool,
    /// What was painted last, for cards that are asked more often than they change.
    stamp: u64,
}
impl Pane {
    /// The same card at the same place, so that it need not be painted again.
    fn lies_like(&self, o: &Pane) -> bool {
        (self.card.n, &self.card.item, &self.screen, self.area, self.r, self.unit) == (o.card.n, &o.card.item, &o.screen, o.area, o.r, o.unit)
    }
    fn point(&self, x: i32, y: i32) -> (f32, f32) {
        ((x as f32 - self.r.x) / self.unit, (y as f32 - self.r.y) / self.unit)
    }
    fn units(&self) -> (f32, f32) {
        (self.r.w / self.unit, self.r.h / self.unit)
    }
}
struct Tools {
    win: isize,
    r: Rect,
    unit: f32,
    monitor: isize,
    out: Out,
    stamp: u64,
}

#[derive(Default)]
enum Grab {
    #[default]
    None,
    /// What was pressed, by its name.
    Press(isize, String),
    Text,
    /// Where the card is held.
    Move(usize, f32, f32),
    Corner(usize),
}

#[derive(Default)]
pub struct Desk {
    panes: Vec<Pane>,
    tools: Option<Tools>,
    grab: Grab,
    /// Counts the wallpapers there were: another one is another glass.
    pub walls: u64,
    /// The first key since the note was kept last.
    typed: Option<Instant>,
    /// How often in a row the cards had to be laid down again.
    laid: u8,
    /// Utility: nobody uses the computer, and who tells that.
    idle: bool,
    watch: Option<smooth_platform::idle::Watch>,
    /// Utility: the cards are there, or on their way in.
    here: bool,
    /// Utility: all but them and the bar is blurred, and they lie over it.
    pub mist: bool,
    /// The black over each screen, its clock, and since when they are there.
    night: Vec<Night>,
    night_at: Option<Instant>,
}
struct Night {
    screen: Monitor,
    black: isize,
    clock: isize,
    size: (u32, u32),
    minute: i64,
}
/// Where the clock is after `t` seconds, in shares of the room it has: slowly, and hardly ever the same way twice.
fn wander(t: f32, n: usize) -> (f32, f32) {
    let of = |every: f32, from: f32| 0.5 + 0.5 * (t / every + from + n as f32 * 1.7).sin();
    (of(97.0, 0.0), of(61.0, -0.9))
}
impl Desk {
    pub fn is_empty(&self) -> bool {
        self.panes.is_empty()
    }
    fn windows(&self) -> Vec<isize> {
        self.panes.iter().map(|p| p.win).collect()
    }
    /// Is one of these being looked at?
    pub fn shows(&self, kind: Kind) -> bool {
        self.panes.iter().any(|p| p.seen && p.card.item.kind == kind)
    }
    pub fn clear(&mut self) {
        self.panes.drain(..).for_each(|p| win::destroy(p.win));
        self.tools.take().into_iter().for_each(|t| win::destroy(t.win));
        self.grab = Grab::None;
    }
}

/// The parts of the state a card shows.
fn topics(k: Kind) -> u32 {
    use topic::*;
    match k {
        Kind::Title => CLOCK,
        Kind::Clock => CLOCK | VIEW,
        Kind::Calendar => CLOCK | AGENDA,
        Kind::Todo => LISTS,
        Kind::Note => EDIT,
        Kind::Weather => WEATHER,
        Kind::Music => MEDIA,
        Kind::System => STATS,
        Kind::Batteries => POWER,
        Kind::Power => VIEW,
        Kind::Picture => ICONS,
    }
}
/// Takes in what something says about itself, without writing it down first.
#[derive(Default)]
struct Sum(std::hash::DefaultHasher);
impl std::fmt::Write for Sum {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        self.0.write(s.as_bytes());
        Ok(())
    }
}
impl Sum {
    fn add(&mut self, what: impl std::fmt::Debug) -> &mut Sum {
        use std::fmt::Write;
        let _ = write!(self, "{what:?};");
        self
    }
}

/// Changes when all cards would look different: colours, glass, words.
fn world(st: &State, walls: u64) -> u64 {
    let (look, general) = (&st.cfg.look, &st.cfg.general);
    let mut s = Sum::default();
    s.add(st.pal).add(st.accent).add((st.look.transparency, st.look.accent, st.h24(), general.week_starts_monday));
    s.add((&look.accent, look.tint, &look.font, look.album_colour)).add(smooth_core::i18n::language_code()).add((walls, st.desk.arranging));
    s.0.finish()
}
/// Changes when this card would look different. `world`: see there. It does not count the seconds of a clock.
fn stamp(st: &State, card: &Card, world: u64, r: Rect, unit: f32) -> u64 {
    let i = &card.item;
    let mut s = Sum::default();
    s.add((world, r, unit, card.n)).add(i).add(st.desk.arranging && st.desk.chosen == Some(card.n));
    let h = &mut s.0;
    match i.kind {
        Kind::Title => st.today().days().hash(h),
        Kind::Clock => {
            st.now.div_euclid(60).hash(h);
            s.add(st.desk.asked.filter(|a| a.0 == card.n));
        }
        Kind::Todo => drop(s.add(&st.todos)),
        Kind::Weather => drop(s.add(&st.weather).add(&st.cfg.weather)),
        Kind::System => drop(s.add(&st.stats).add(&st.cpu)),
        Kind::Batteries => drop(s.add(st.battery).add(&st.devices).add(&st.cfg.bar.device_names)),
        Kind::Power => drop(s.add(st.desk.asked.filter(|a| a.0 == card.n))),
        Kind::Picture => st.icons.borrow().get(&format!("{}{}", view::PICTURE, i.file)).map(|b| b.as_ref().map(Rc::as_ptr)).hash(h),
        Kind::Calendar => {
            let today = st.today();
            today.days().hash(h);
            (0..today.month_len() as i64).for_each(|n| st.agenda(smooth_core::date::Date::new(today.y, today.m, 1).add(n)).is_empty().hash(h));
        }
        Kind::Music => {
            st.track.as_ref().map(|t| (&t.title, &t.artist, t.playing, t.can_next, t.can_prev)).hash(h);
            st.cover.as_ref().map(|c| Rc::as_ptr(&c.1)).hash(h);
        }
        Kind::Note => {
            st.today().days().hash(h);
            if let Some(t) = st.drafts.get(&Field::Desk).filter(|_| st.desk.writing == Some(card.n)) {
                (t.display_text(), t.display_caret(), t.selection()).hash(h);
            }
        }
    }
    s.0.finish()
}

/// The screen a card belongs to, with what is free of it. `None` while that screen is not connected.
fn home(item: &Item, all: &[Monitor], names: &[util::ScreenName]) -> Option<Monitor> {
    if item.screen.is_empty() {
        return all.first().cloned();
    }
    let device = &names.iter().find(|n| n.key == item.screen)?.device;
    all.iter().find(|m| m.name == *device).cloned()
}
fn free_part(m: &Monitor) -> Rect {
    let (x, y, w, h) = util::work_area(m.id).unwrap_or((m.x, m.y, m.w, m.h));
    rect(x as f32, y as f32, w as f32, h as f32)
}
/// Pixels for one unit of a card.
pub fn unit_of(area: Rect, scale: f32) -> f32 {
    desk::unit(area.w, area.h, scale)
}
fn whole(r: Rect) -> Rect {
    rect(r.x.round(), r.y.round(), r.w.round().max(1.0), r.h.round().max(1.0))
}

/// Paint one card off the screen, glass included. `wall`: the small blurred wallpaper of its screen, and that screen.
pub fn paint(gfx: &smooth_compose::Gfx, st: &State, card: &Card, r: Rect, unit: f32, wall: Option<(&Bitmap, Rect)>, arranging: bool) -> Result<(Vec<u8>, Out)> {
    let mut out = Out::default();
    let ctx = Ctx { apps: 0, monitor: 0, w: desk::MEANT.0, h: desk::MEANT.1 };
    let bgra = gfx.offscreen(r.w as u32, r.h as u32, unit, |p| {
        let behind = wall.map(|(b, all)| (b, rect((all.x - r.x) / unit, (all.y - r.y) / unit, all.w / unit, all.h / unit)));
        view::ground(p, &card.palette(st), card.item.style, p.area(), behind);
        let mut ui = Ui::new(p, st, ctx);
        view::draw(&mut ui, card);
        out = ui.out;
        if arranging {
            view::grips(p, &st.pal, st.desk.chosen == Some(card.n));
        }
    })?;
    Ok((bgra, out))
}

/// Where the strip with what can be added goes, and how large one unit of it is. At the top, above the title; on a small
/// screen it gets a little smaller, but never too small to read.
pub fn strip_place(area: Rect, scale: f32) -> (Rect, f32) {
    let unit = (scale * desk::factor(area.w / scale, area.h / scale).clamp(0.8, 1.25)).min(area.w / (view::TOOLS.0 + 40.0));
    let (w, h) = (view::TOOLS.0 * unit, view::TOOLS.1 * unit);
    (whole(rect(area.cx() - w / 2.0, area.y + 20.0 * unit, w, h)), unit)
}
/// Paint what can be added, and the way out.
pub fn strip(gfx: &smooth_compose::Gfx, st: &State, r: Rect, unit: f32) -> Result<(Vec<u8>, Out)> {
    let mut out = Out::default();
    let bgra = gfx.offscreen(r.w as u32, r.h as u32, unit, |p| {
        p.fill(p.area(), 22.0, st.pal.solid);
        p.stroke(p.area(), 22.0, 1.0, st.pal.rim);
        let mut ui = Ui::new(p, st, Ctx { apps: 0, monitor: 0, w: desk::MEANT.0, h: desk::MEANT.1 });
        view::tools(&mut ui);
        out = ui.out;
    })?;
    Ok((bgra, out))
}

/// Are the keys for the cards? A note goes on next to the settings, which stay open beside other windows.
fn takes_keys(d: &DeskState, panel: Option<&What>) -> bool {
    match panel {
        None => d.writing.is_some() || d.arranging,
        Some(p) => d.writing.is_some() && crate::overlay::in_the_middle(p),
    }
}

impl App {
    /// Whether anybody could see the desktop now.
    fn desk_awake(&self) -> bool {
        self.awake() && !self.lock.locked
    }

    /// The cards, or the screens, are different now: have the right windows in the right places.
    pub fn desk_sync(&mut self) {
        let d = &self.st.cfg.desktop;
        if !d.on || self.run.hands_off {
            self.desk.clear();
            self.st.desk = DeskState::default();
            self.desk.here = false;
            cards::be(&[], true);
            return;
        }
        let wanted: Vec<(usize, Item)> = d.on(false).map(|(n, i)| (n, i.clone())).collect();
        let screens = util::monitors();
        let names = if wanted.iter().any(|i| !i.1.screen.is_empty()) { util::screen_names() } else { vec![] };
        let mut old = std::mem::take(&mut self.desk.panes);
        // Cards that stay as they are keep their windows and what is painted in them.
        let mut slots = vec![];
        for (n, item) in wanted {
            let Some(screen) = home(&item, &screens, &names) else { continue };
            let area = free_part(&screen);
            let unit = unit_of(area, screen.scale) * item.zoom();
            let card = Card { item, n, light_ink: true };
            let (w, h) = view::size(&self.st, &self.gfx.shared, &card);
            let r = whole(desk::place(&card.item, (w * unit, h * unit), area));
            let new = Pane { card, win: 0, screen, area, r, unit, out: Out::default(), seen: true, stale: true, stamp: 0 };
            let same = old.iter().position(|p| p.lies_like(&new)).map(|k| old.remove(k));
            slots.push(same.unwrap_or(new));
        }
        let mut free: std::collections::VecDeque<isize> = old.into_iter().map(|p| p.win).collect();
        for p in slots.iter_mut().filter(|p| p.win == 0) {
            p.win = free.pop_front().or_else(|| cards::create(view::kind_name(p.card.item.kind)).ok()).unwrap_or(0);
        }
        slots.retain(|p| p.win != 0);
        free.into_iter().for_each(win::destroy);
        self.desk.panes = slots;
        if !self.desk.here && !self.desk_wanted() && cards::here() == 255 {
            // They were never there; the first time they come softly, too.
            cards::be(&[], false);
        }
        self.desk_presence();
        self.desk_look();
        self.desk_order();
    }

    /// Right on top of the desktop, or over everything while they are being arranged.
    pub fn desk_order(&mut self) {
        if self.desk.is_empty() || self.st.desk.arranging || !self.desk.here {
            return;
        }
        if self.desk.mist {
            return self.desk_lift();
        }
        let moved = cards::settle(&self.desk.windows());
        self.desk.laid = if moved { self.desk.laid.saturating_add(1) } else { 0 };
        if moved && self.desk.laid < PATIENCE {
            self.after(Tick::DeskOrder, 300);
        }
    }

    /// Which cards can be seen; those that come into view are brought up to date.
    pub fn desk_look(&mut self) {
        if self.desk.is_empty() {
            return;
        }
        let awake = self.desk_awake();
        // While the desktop is being shown, the other windows are still there, but behind it.
        let above: Vec<glassed::Place> = if awake && !self.st.desk.arranging && !self.desk.mist {
            let before = cards::before(self.desk.panes[0].win);
            glassed::on_top().into_iter().filter(|w| before.contains(&w.0)).map(|w| w.1).collect()
        } else {
            vec![]
        };
        for n in 0..self.desk.panes.len() {
            let p = &mut self.desk.panes[n];
            let at = glassed::Place { x: p.r.x as i32, y: p.r.y as i32, w: p.r.w as i32, h: p.r.h as i32, corners: glassed::Corners::Square };
            p.seen = awake && self.desk.here && !glassed::covered(&at, &above);
            if p.seen && p.stale {
                self.desk_paint(n);
            }
        }
        self.desk_second();
    }

    /// Paint again what shows any of this.
    pub fn desk_refresh(&mut self, dirty: u32) {
        if self.desk.is_empty() {
            return;
        }
        let all = dirty == topic::ALL;
        // A title is as wide as its text.
        let grown = |p: &Pane| {
            let (w, h) = view::size(&self.st, &self.gfx.shared, &p.card);
            p.card.item.kind == Kind::Title && ((w * p.unit).round() - p.r.w).abs().max(((h * p.unit).round() - p.r.h).abs()) > 1.0
        };
        if (all || dirty & topics(Kind::Title) != 0) && self.desk.panes.iter().any(grown) {
            self.desk_sync();
        }
        let world = world(&self.st, self.desk.walls);
        for n in 0..self.desk.panes.len() {
            let p = &mut self.desk.panes[n];
            let kind = p.card.item.kind;
            if !all && dirty & topics(kind) == 0 {
                continue;
            }
            // Told that everything may be different, as after every step of a slider in the settings.
            if stamp(&self.st, &p.card, world, p.r, p.unit) == p.stamp {
                continue;
            }
            p.stale = true;
            if p.seen {
                self.desk_paint(n);
            }
        }
        if self.desk.tools.as_ref().is_some_and(|t| t.stamp != world) {
            self.paint_tools();
        }
    }

    fn desk_paint(&mut self, n: usize) {
        // Everything else goes by the minute that has begun.
        let ticks = self.desk.panes.get(n).is_some_and(|p| p.card.item.kind == Kind::Clock && p.card.item.seconds);
        let minute = self.st.now;
        if ticks {
            self.st.now = util::local_now();
        }
        self.paint_card(n);
        self.st.now = minute;
    }
    fn paint_card(&mut self, n: usize) {
        let wall = self.desk_wall(self.desk.panes[n].screen.id);
        let world = world(&self.st, self.desk.walls);
        let (gfx, st) = (self.gfx.clone(), &self.st);
        let Some(p) = self.desk.panes.get_mut(n) else { return };
        let m = &p.screen;
        let all = rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32);
        if let Some(b) = &wall {
            let share = rect((p.r.x - all.x) / all.w, (p.r.y - all.y) / all.h, p.r.w / all.w, p.r.h / all.h);
            p.card.light_ink = view::light_behind(b, share) < view::LIGHT;
        }
        // Without transparency in Windows the glass is a plain colour.
        let glass = wall.as_deref().filter(|_| st.look.transparency).map(|b| (b, all));
        let painted = paint(&gfx, st, &p.card, p.r, p.unit, glass, st.desk.arranging);
        let done = painted.and_then(|(bgra, out)| {
            p.out = out;
            cards::show(p.win, (p.r.x as i32, p.r.y as i32), (p.r.w as u32, p.r.h as u32), &bgra, cards::here())
        });
        p.stale = done.is_err();
        p.stamp = stamp(st, &p.card, world, p.r, p.unit);
        if done.is_err() {
            self.gfx.recover();
        } else if self.st.desk.writing == Some(self.desk.panes[n].card.n) {
            self.desk_caret(n);
        }
    }

    // Time.

    /// The next second, if a clock that shows them can be seen.
    pub fn desk_second(&mut self) {
        let counts = |p: &Pane| p.seen && p.card.item.kind == Kind::Clock && p.card.item.seconds;
        if self.desk.panes.iter().any(counts) {
            let gone = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_millis());
            self.after(Tick::Desk, 1000 - gone as u64 + 4);
        } else {
            self.cancel(Tick::Desk);
        }
    }
    pub fn desk_tick(&mut self) {
        for n in 0..self.desk.panes.len() {
            let p = &self.desk.panes[n];
            if p.seen && p.card.item.kind == Kind::Clock && p.card.item.seconds {
                self.desk_paint(n);
            }
        }
        self.desk_second();
    }

    // The mouse and the keyboard.

    fn pane_of(&self, h: isize) -> Option<usize> {
        self.desk.panes.iter().position(|p| p.win == h)
    }
    /// What the cards make of an event; `true` if it was theirs.
    pub fn desk_event(&mut self, e: &Ev) -> bool {
        if self.desk.is_empty() && self.desk.tools.is_none() {
            return false;
        }
        let tools = self.desk.tools.as_ref().map(|t| t.win);
        let ours = |h: &isize| Some(*h) == tools || self.pane_of(*h).is_some();
        match e {
            Ev::Move(h, x, y) if ours(h) => self.desk_moved(*h, *x, *y),
            Ev::Press(h, b, x, y) if ours(h) => self.desk_press(*h, *b, *x, *y),
            Ev::Release(h, b, x, y) if ours(h) => self.desk_release(*h, *b, *x, *y),
            Ev::Leave(h) if ours(h) => win::text_cursor(false),
            Ev::Wheel(h, ..) if ours(h) => {}
            Ev::Active(h, on) if ours(h) => {
                if !on && self.st.desk.writing.is_some() {
                    self.set_field(None);
                }
            }
            Ev::Lost if !matches!(self.desk.grab, Grab::None) && !win::captured() => {
                if matches!(std::mem::take(&mut self.desk.grab), Grab::Move(..)) {
                    self.desk_sync();
                }
            }
            Ev::Key(k) if self.shown.menu.is_none() && takes_keys(&self.st.desk, self.panel()) => return self.desk_key(VIRTUAL_KEY(*k)),
            _ => return false,
        }
        true
    }
    fn spot_at(&self, h: isize, x: i32, y: i32) -> Option<(Spot, Rect)> {
        let (out, r, unit) = match self.pane_of(h) {
            Some(n) => {
                let p = &self.desk.panes[n];
                (&p.out, p.r, p.unit)
            }
            None => self.desk.tools.as_ref().filter(|t| t.win == h).map(|t| (&t.out, t.r, t.unit))?,
        };
        let (px, py) = ((x as f32 - r.x) / unit, (y as f32 - r.y) / unit);
        let s = out.spots.iter().rfind(|s| s.r.contains(px, py))?;
        Some((s.clone(), rect(r.x + s.r.x * unit, r.y + s.r.y * unit, s.r.w * unit, s.r.h * unit)))
    }

    fn desk_moved(&mut self, h: isize, x: i32, y: i32) {
        match self.desk.grab {
            Grab::Move(n, dx, dy) => self.drag_card(n, x as f32 - dx, y as f32 - dy, util::monitor_at(x, y)),
            Grab::Corner(n) => self.pull_corner(n, x, y),
            Grab::Text => {
                if let Some(n) = self.pane_of(h) {
                    self.desk_point_caret(n, x, y, true);
                }
            }
            Grab::Press(..) => {}
            Grab::None => {
                let field = !self.st.desk.arranging && self.spot_at(h, x, y).is_some_and(|s| s.0.role == Role::Field);
                win::text_cursor(field);
            }
        }
    }
    fn desk_press(&mut self, h: isize, b: Button, x: i32, y: i32) {
        if self.shown.menu.is_some() {
            return self.close_menu();
        }
        // As a click anywhere else would.
        if !self.soft && self.panel().is_some_and(|p| !crate::overlay::in_the_middle(p)) {
            self.close(false);
        }
        let pane = self.pane_of(h);
        let spot = self.spot_at(h, x, y).map(|s| s.0);
        if let (Some(n), Button::Left, true) = (pane, b, self.st.desk.arranging) {
            let p = &self.desk.panes[n];
            let (px, py) = p.point(x, y);
            let (gone, corner) = view::handles(p.units());
            let item = p.card.n;
            win::capture(Some(h));
            self.desk.grab = if gone.contains(px, py) {
                Grab::Press(h, REMOVE.into())
            } else if corner.contains(px, py) {
                Grab::Corner(n)
            } else {
                Grab::Move(n, x as f32 - p.r.x, y as f32 - p.r.y)
            };
            if self.st.desk.chosen.replace(item) != Some(item) {
                self.desk_all();
            }
            // For the arrow keys.
            return self.desk_focus(self.desk.tools.as_ref().map_or(h, |t| t.win));
        }
        let writes = match &spot {
            Some(Spot { act: Act::Desk(Do::Write(n)), .. }) if b == Button::Left => Some(*n),
            _ => None,
        };
        if self.st.desk.writing.is_some() && self.st.desk.writing != writes {
            self.set_field(None);
        }
        win::capture(Some(h));
        if let (Some(n), Some(item)) = (pane, writes) {
            if self.st.desk.writing != Some(item) {
                self.write_note(item, h);
            }
            self.desk_point_caret(n, x, y, win::held(VK_SHIFT));
            self.desk.grab = Grab::Text;
        } else {
            self.desk.grab = Grab::Press(h, spot.map_or(String::new(), |s| s.label));
        }
    }
    fn desk_release(&mut self, h: isize, b: Button, x: i32, y: i32) {
        let grab = std::mem::take(&mut self.desk.grab);
        win::capture(None);
        match grab {
            Grab::Move(n, ..) => self.drop_card(n),
            Grab::Press(from, label) if from == h => {
                let item = self.pane_of(h).map(|n| self.desk.panes[n].card.n);
                if label == REMOVE {
                    let there = self.pane_of(h).is_some_and(|n| {
                        let p = &self.desk.panes[n];
                        let (px, py) = p.point(x, y);
                        view::handles(p.units()).0.contains(px, py)
                    });
                    if let (Some(n), true) = (item, there) {
                        self.desk_do(Do::Remove(n));
                    }
                    return;
                }
                if let (Some(n), Button::Right) = (item, b) {
                    return self.card_menu(n, h, x, y);
                }
                let Some((spot, r)) = self.spot_at(h, x, y).filter(|s| s.0.label == label && b == Button::Left) else { return };
                let monitor = util::monitor_at(x, y);
                let to = |x: f32, y: f32| self.screen(monitor).map_or((0.0, 0.0), |s| s.desktop_point(x as i32, y as i32));
                let ((l, t), (right, bottom), (px, py)) = (to(r.x, r.y), to(r.right(), r.bottom()), to(x as f32, y as f32));
                self.act(spot.act, At { monitor, slot: Slot::Pop, from: rect(l, t, right - l, bottom - t), x: px, y: py });
            }
            _ => {}
        }
    }
    /// The menu of a card. It is drawn by the bar, so on a screen without one the cards can be arranged at once.
    fn card_menu(&mut self, n: usize, h: isize, x: i32, y: i32) {
        let monitor = util::monitor_at(x, y);
        match self.screen(monitor).map(|s| s.desktop_point(x, y)) {
            Some((px, py)) => self.open_menu(What::Menu(Menu::Card(n)), monitor, px, py),
            None => {
                self.desk_do(Do::Arrange);
                self.desk_focus(h);
            }
        }
    }
    fn desk_focus(&mut self, h: isize) {
        if !self.run.hands_off && wins::foreground() != h {
            win::focus(h);
        }
    }

    fn desk_key(&mut self, k: VIRTUAL_KEY) -> bool {
        let (ctrl, shift) = (win::held(VK_CONTROL), win::held(VK_SHIFT));
        self.key_used = false;
        if self.st.desk.arranging {
            let step = if shift { 1.0 } else { desk::GAP };
            match k {
                VK_ESCAPE | VK_RETURN => self.desk_do(Do::Done),
                VK_LEFT => self.nudge_card(-step, 0.0),
                VK_RIGHT => self.nudge_card(step, 0.0),
                VK_UP => self.nudge_card(0.0, -step),
                VK_DOWN => self.nudge_card(0.0, step),
                VK_DELETE => self.st.desk.chosen.into_iter().for_each(|n| self.desk_do(Do::Remove(n))),
                _ => {}
            }
            return true;
        }
        let Some(n) = self.desk.panes.iter().position(|p| Some(p.card.n) == self.st.desk.writing) else { return false };
        if self.st.drafts.get(&Field::Desk).is_some_and(TextBox::composing) {
            return true;
        }
        let area = view::note_area(self.desk.panes[n].units());
        let sh = self.gfx.shared.clone();
        let host = self.link_host();
        let t = self.st.drafts.entry(Field::Desk).or_default();
        // Where a line up, a line down, or the ends of this line are.
        let to = |t: &TextBox, dx: Option<f32>, lines: f32| {
            let c = sh.caret_in(&t.text, view::NOTE_TEXT, 400, area.w, t.caret);
            let y = c.cy() + lines * c.h;
            match y {
                y if y < 0.0 => 0,
                _ => sh.char_in(&t.text, view::NOTE_TEXT, 400, area.w, dx.unwrap_or(c.x), y),
            }
        };
        match k {
            VK_ESCAPE => {
                self.set_field(None);
                return true;
            }
            VK_RETURN => t.insert_lines("\n"),
            VK_UP | VK_DOWN => {
                let at = to(t, None, if k == VK_UP { -1.0 } else { 1.0 });
                t.place(at, shift);
            }
            VK_HOME | VK_END if !ctrl => {
                let at = to(t, Some(if k == VK_HOME { -1.0 } else { 1e5 }), 0.0);
                t.place(at, shift);
            }
            VK_V if ctrl => {
                if let Some(s) = clipboard::read_text(host) {
                    t.insert_lines(&s);
                }
            }
            _ => {
                if self.edit_key(Field::Desk, k, ctrl, shift) {
                    self.edited(Field::Desk);
                }
                return true;
            }
        }
        // The letter this key makes, if any, is used up.
        self.key_used = matches!(k, VK_RETURN) || ctrl;
        self.dirty |= topic::EDIT;
        if matches!(k, VK_RETURN | VK_V) {
            self.edited(Field::Desk);
        }
        true
    }

    // Notes.

    fn write_note(&mut self, n: usize, h: isize) {
        let Some(i) = self.st.cfg.desktop.items.get(n) else { return };
        self.st.drafts.insert(Field::Desk, TextBox::new(&i.text));
        self.set_field(Some(Field::Desk));
        self.st.desk.writing = Some(n);
        self.dirty |= topic::EDIT;
        self.desk_focus(h);
    }
    fn desk_point_caret(&mut self, n: usize, x: i32, y: i32, select: bool) {
        let p = &self.desk.panes[n];
        let area = view::note_area(p.units());
        let (px, py) = p.point(x, y);
        let sh = self.gfx.shared.clone();
        let Some(t) = self.st.drafts.get_mut(&Field::Desk) else { return };
        let up = view::note_shift(&sh, area, t);
        let at = if py < area.y - up { 0 } else { sh.char_in(&t.text, view::NOTE_TEXT, 400, area.w, px - area.x, py - area.y + up) };
        t.place(at, select);
        self.dirty |= topic::EDIT;
    }
    /// Input methods open their list next to the caret.
    fn desk_caret(&self, n: usize) {
        let p = &self.desk.panes[n];
        let area = view::note_area(p.units());
        let Some(t) = self.st.drafts.get(&Field::Desk) else { return };
        let sh = &self.gfx.shared;
        let c = sh.caret_in(&t.display_text(), view::NOTE_TEXT, 400, area.w, t.display_caret());
        let (x, y) = (area.x + c.x, area.y + c.y - view::note_shift(sh, area, t));
        win::caret(p.win, (x * p.unit) as i32, (y * p.unit) as i32, (c.h * p.unit) as i32);
    }
    /// Keep what was typed. `end`: the keyboard goes elsewhere.
    pub fn keep_note(&mut self, end: bool) {
        let Some(n) = self.st.desk.writing else { return };
        let text = desk::clean(self.st.draft(Field::Desk));
        if end {
            self.st.desk.writing = None;
            self.dirty |= topic::EDIT;
        }
        self.cancel(Tick::DeskKeep);
        self.desk.typed = None;
        if self.st.cfg.desktop.items.get(n).is_some_and(|i| i.text != text) {
            let now = util::local_now();
            // The windows stay as they are, so this does not go through `set`.
            if let Some(i) = self.st.cfg.desktop.items.get_mut(n) {
                (i.text, i.edited) = (text, now);
            }
            for p in self.desk.panes.iter_mut().filter(|p| p.card.n == n) {
                p.card.item = self.st.cfg.desktop.items[n].clone();
            }
            self.unsaved.config = true;
            self.after(Tick::Save, 300);
        }
    }
    pub fn note_typed(&mut self) {
        let now = Instant::now();
        let first = *self.desk.typed.get_or_insert(now);
        self.cancel(Tick::DeskKeep);
        self.at(Tick::DeskKeep, keep_at(first, now));
    }

    // Arranging.

    fn desk_all(&mut self) {
        self.desk_refresh(topic::ALL);
    }
    fn items(&mut self, f: impl FnOnce(&mut Vec<Item>)) {
        self.set(|c: &mut Config| f(&mut c.desktop.items));
    }
    fn others(&self, but: usize, monitor: isize) -> Vec<Rect> {
        self.desk.panes.iter().enumerate().filter(|(n, p)| *n != but && p.screen.id == monitor).map(|x| x.1.r).collect()
    }
    fn drag_card(&mut self, n: usize, x: f32, y: f32, monitor: isize) {
        let Some(p) = self.desk.panes.get(n) else { return };
        if p.screen.id != monitor {
            let Some(m) = util::monitors().into_iter().find(|m| m.id == monitor) else { return };
            let size = p.units();
            let p = &mut self.desk.panes[n];
            p.area = free_part(&m);
            p.unit = unit_of(p.area, m.scale) * p.card.item.zoom();
            (p.r.w, p.r.h) = ((size.0 * p.unit).round(), (size.1 * p.unit).round());
            p.screen = m;
        }
        let others = self.others(n, monitor);
        let p = &mut self.desk.panes[n];
        p.r = whole(desk::snap(rect(x, y, p.r.w, p.r.h), &others, p.area, p.unit));
        cards::move_to(p.win, p.r.x as i32, p.r.y as i32);
    }
    fn drop_card(&mut self, n: usize) {
        let Some(p) = self.desk.panes.get(n) else { return };
        let (item, r, area) = (p.card.n, p.r, p.area);
        let main = util::monitors().first().map(|m| m.id) == Some(p.screen.id);
        let key = if main { Some(String::new()) } else { util::screen_names().into_iter().find(|s| s.device == p.screen.name).map(|s| s.key) };
        let before = self.st.cfg.desktop.clone();
        self.items(|all| {
            if let Some(i) = all.get_mut(item) {
                desk::put(i, r, area);
                i.screen = key.unwrap_or_default();
            }
        });
        if self.st.cfg.desktop == before {
            // Back where it was: only the glass has to fit again.
            self.desk_paint(n);
        }
    }
    fn nudge_card(&mut self, dx: f32, dy: f32) {
        let Some(n) = self.desk.panes.iter().position(|p| Some(p.card.n) == self.st.desk.chosen) else { return };
        let p = &mut self.desk.panes[n];
        p.r = whole(desk::inside(p.r.offset(dx * p.unit, dy * p.unit), p.area));
        self.drop_card(n);
    }
    fn pull_corner(&mut self, n: usize, x: i32, y: i32) {
        let Some(p) = self.desk.panes.get(n) else { return };
        let (px, py) = p.point(x, y);
        let far = |s: CardSize| {
            let (w, h) = view::size(&self.st, &self.gfx.shared, &Card { item: Item { size: s, ..p.card.item.clone() }, ..p.card });
            (w - px).hypot(h - py)
        };
        let near = CardSize::ALL.iter().copied().min_by(|a, b| far(*a).total_cmp(&far(*b))).unwrap_or_default();
        if near == p.card.item.size {
            return;
        }
        // It grows from the corner that stays.
        let (item, corner, area, unit) = (p.card.n, (p.r.x, p.r.y), p.area, p.unit);
        let (w, h) = view::size(&self.st, &self.gfx.shared, &Card { item: Item { size: near, ..p.card.item.clone() }, ..p.card });
        self.items(|all| {
            if let Some(i) = all.get_mut(item) {
                i.size = near;
                desk::put(i, desk::inside(rect(corner.0, corner.1, w * unit, h * unit), area), area);
            }
        });
    }

    fn show_tools(&mut self) {
        let monitor = self.here();
        let all = util::monitors();
        let Some(m) = all.iter().find(|m| m.id == monitor).or(all.first()) else { return };
        let area = free_part(m);
        let (r, unit) = strip_place(area, m.scale);
        if self.desk.tools.is_none() {
            let Ok(win) = cards::create(smooth_core::i18n::tr("Arrange the cards")) else { return };
            self.desk.tools = Some(Tools { win, r, unit, monitor: m.id, out: Out::default(), stamp: 0 });
        }
        self.paint_tools();
    }
    fn paint_tools(&mut self) {
        let world = world(&self.st, self.desk.walls);
        let Some(t) = &mut self.desk.tools else { return };
        t.stamp = world;
        if let Ok((bgra, out)) = strip(&self.gfx, &self.st, t.r, t.unit) {
            t.out = out;
            let _ = cards::show(t.win, (t.r.x as i32, t.r.y as i32), (t.r.w as u32, t.r.h as u32), &bgra, 255);
        }
    }

    pub fn desk_do(&mut self, d: Do) {
        match d {
            Do::Arrange => {
                self.close(false);
                self.set_field(None);
                self.st.desk.arranging = true;
                self.set(|c| c.desktop.on = true);
                self.show_tools();
                self.desk_presence();
                self.desk_look();
                self.desk_all();
                self.desk_lift();
                if let Some(t) = &self.desk.tools {
                    self.desk_focus(t.win);
                }
            }
            Do::Done => {
                (self.st.desk.arranging, self.st.desk.chosen) = (false, None);
                self.desk.tools.take().into_iter().for_each(|t| win::destroy(t.win));
                self.desk_look();
                self.desk_all();
                self.desk_order();
                self.desk_presence();
            }
            Do::Add(kind) => {
                let monitor = self.desk.tools.as_ref().map(|t| t.monitor);
                let all = util::monitors();
                let Some(m) = all.iter().find(|m| Some(m.id) == monitor).or(all.first()) else { return };
                let main = all.first().is_some_and(|f| f.id == m.id);
                let screen = if main { None } else { util::screen_names().into_iter().find(|s| s.device == m.name).map(|s| s.key) };
                let style = if matches!(kind, Kind::Title | Kind::Power) { CardStyle::Plain } else { CardStyle::Dark };
                let mut item = Item { kind, style, seconds: kind == Kind::Clock, screen: screen.unwrap_or_default(), ..Default::default() };
                let area = free_part(m);
                let unit = unit_of(area, m.scale);
                let (w, h) = view::size(&self.st, &self.gfx.shared, &Card { item: item.clone(), n: 0, light_ink: true });
                let others = self.others(usize::MAX, m.id);
                desk::put(&mut item, desk::free((w * unit, h * unit), &others, area), area);
                if self.st.cfg.desktop.items.len() < desk::MOST {
                    self.st.desk.chosen = Some(self.st.cfg.desktop.items.len());
                    self.items(|all| all.push(item));
                }
            }
            Do::Remove(n) => {
                self.set_field(None);
                self.st.desk.chosen = None;
                self.items(|all| {
                    if n < all.len() {
                        all.remove(n);
                    }
                });
            }
            Do::Size(n, s) => self.items(|all| all.get_mut(n).into_iter().for_each(|i| i.size = s)),
            Do::Style(n, s) => self.items(|all| all.get_mut(n).into_iter().for_each(|i| i.style = s)),
            Do::Seconds(n) => self.items(|all| all.get_mut(n).into_iter().for_each(|i| i.seconds ^= true)),
            Do::Write(_) => {}
            Do::Choose(n) => {
                let link = self.link.clone();
                util::thread("picture", move || {
                    if let Some(p) = crate::pick::file() {
                        link.send(crate::jobs::Msg::DeskPicture(n, p));
                    }
                });
            }
            Do::Session(n, s) => {
                if self.st.desk.asked != Some((n, s)) {
                    (self.st.desk.asked, self.st.desk.asked_at) = (Some((n, s)), Some(Instant::now()));
                    self.later(Tick::DeskAsk, RING);
                    self.dirty |= topic::VIEW;
                    return;
                }
                if self.st.desk.asked_at.is_some_and(|t| t.elapsed() < TWICE) {
                    return;
                }
                (self.st.desk.asked, self.st.desk.asked_at) = (None, None);
                self.cancel(Tick::DeskAsk);
                self.dirty |= topic::VIEW;
                self.close(false);
                self.save();
                crate::jobs::session(&self.link, s);
            }
        }
    }
    /// The ring around the button that was clicked once runs out; without a second click nothing happens.
    pub fn desk_ask(&mut self) {
        let Some((n, _)) = self.st.desk.asked else { return };
        if self.st.desk.asked_at.is_none_or(|t| t.elapsed() >= Duration::from_millis(SURE)) {
            (self.st.desk.asked, self.st.desk.asked_at) = (None, None);
            self.dirty |= topic::VIEW;
            return;
        }
        if let Some(k) = self.desk.panes.iter().position(|p| p.seen && p.card.n == n) {
            self.desk_paint(k);
        }
        self.later(Tick::DeskAsk, RING);
    }
    /// Another picture was chosen in the dialog.
    pub fn desk_picture(&mut self, n: usize, file: String) {
        if !desk::photo(&file) {
            return self.say(smooth_core::i18n::tr("That did not work"), smooth_core::i18n::tr("Choose a photo from a drive of this computer"));
        }
        self.items(|all| {
            if let Some(i) = all.get_mut(n).filter(|i| i.kind == Kind::Picture) {
                i.file = file;
            }
        });
    }
    fn desk_lift(&self) {
        self.desk.windows().into_iter().chain(self.desk.tools.as_ref().map(|t| t.win)).for_each(cards::lift);
    }
    /// Utility: are the cards to be there now? While they are arranged or written on in any case.
    fn desk_wanted(&self) -> bool {
        self.st.cfg.desktop.shown == desk::Shown::Always || self.desk.idle || self.st.desk.arranging || self.st.desk.writing.is_some()
    }
    /// Utility: let them come or go.
    fn desk_presence(&mut self) {
        let here = self.desk_wanted();
        if here == self.desk.here {
            return;
        }
        self.desk.here = here;
        // Nobody watches what lies behind other windows.
        let seen = |a: &Self| a.desk.panes.iter().any(|p| p.seen);
        let was = seen(self);
        self.desk_look();
        self.desk_order();
        let places: Vec<_> = self.desk.panes.iter().map(|p| (p.win, p.r.x as i32, p.r.y as i32)).collect();
        if self.motion.reduced || !(was || seen(self)) {
            cards::be(&places, here);
            if !here {
                self.desk_gone();
            }
            return;
        }
        let link = self.link.clone();
        cards::fade(places, here, move || {
            if !here {
                link.send(crate::jobs::Msg::DeskGone);
            }
        });
    }
    /// Utility: they have faded. What cannot be seen is not in the way of the mouse either.
    pub fn desk_gone(&mut self) {
        if !self.desk.here {
            cards::hide(&self.desk.windows());
        }
    }
    /// Utility: nobody uses the computer any more, or somebody does again.
    pub fn desk_idle(&mut self, on: bool) {
        self.desk.idle = on;
        self.mist();
        self.desk_presence();
    }
    /// Utility: blur all but the cards and the bar while nobody uses the computer. Not while a film is running or something
    /// fills a screen: then somebody may well be looking.
    pub fn mist(&mut self) {
        let waits = self.st.cfg.desktop.blur && self.desk.idle && !self.run.hands_off;
        let on = waits && self.desk_awake() && !self.st.desk.arranging && !self.busy_screen() && !smooth_platform::idle::watching();
        if waits {
            self.later(Tick::Mist, 3000);
        }
        let black = self.st.cfg.desktop.black;
        self.night(on && black);
        let on = on && !black;
        self.lay_mist(on);
        if std::mem::replace(&mut self.desk.mist, on) != on {
            self.desk_look();
            self.desk_order();
        }
    }
    /// Every screen black, over everything there is, or no longer.
    fn night(&mut self, on: bool) {
        if on != self.desk.night.is_empty() {
            return;
        }
        if !on {
            cards::pointless(vec![]);
            self.desk.night.drain(..).for_each(|n| [n.clock, n.black].into_iter().for_each(win::destroy));
            self.desk.night_at = None;
            return self.cancel(Tick::Night);
        }
        for screen in util::monitors() {
            let Ok(black) = cards::create("Black") else { continue };
            let Ok(clock) = cards::create("Clock") else {
                win::destroy(black);
                continue;
            };
            let all = [0u8, 0, 0, 255].repeat((screen.w * screen.h) as usize);
            let _ = cards::show(black, (screen.x, screen.y), (screen.w as u32, screen.h as u32), &all, 0);
            self.desk.night.push(Night { screen, black, clock, size: (0, 0), minute: -1 });
        }
        cards::pointless(self.desk.night.iter().flat_map(|n| [n.black, n.clock]).collect());
        self.desk.night_at = Some(Instant::now());
        self.night_moves();
    }
    pub fn night_moves(&mut self) {
        let Some(at) = self.desk.night_at else { return };
        let (gone, now) = (at.elapsed().as_secs_f32(), util::local_now());
        let here = ((gone / 1.2).min(1.0) * 255.0) as u8;
        let (time, date) = (self.st.clock(minutes(now)), smooth_core::i18n::long_date(smooth_core::date::Date::of(now)));
        for (k, n) in self.desk.night.iter_mut().enumerate() {
            let unit = n.screen.scale * desk::factor(n.screen.w as f32 / n.screen.scale, n.screen.h as f32 / n.screen.scale).max(0.8);
            let (w, h) = (330.0, 134.0);
            let size = ((w * unit).ceil() as u32, (h * unit).ceil() as u32);
            let (x, y) = wander(gone, k);
            let place = |from: i32, all: i32, own: u32, share: f32| from + (all as f32 * 0.03 + (all as f32 * 0.94 - own as f32).max(0.0) * share) as i32;
            let to = (place(n.screen.x, n.screen.w, size.0, x), place(n.screen.y, n.screen.h, size.1, y));
            let new = n.minute != now.div_euclid(60);
            if new {
                n.minute = now.div_euclid(60);
                n.size = size;
                let accent = self.st.pal.accent;
                let painted = self.gfx.offscreen(size.0, size.1, unit, |p| {
                    let style = |size, weight, col| crate::ui::Ui::style(size, weight, col, smooth_compose::Align::Center);
                    p.text(&time, rect(0.0, 0.0, w, 96.0), style(84.0, 300, smooth_core::color::Color::WHITE.alpha(0.42)));
                    p.text(&date, rect(0.0, 98.0, w, 28.0), style(17.0, 400, accent.alpha(0.55)));
                });
                if let Ok(bgra) = painted {
                    let _ = cards::show(n.clock, to, size, &bgra, here);
                }
            }
            if here < 255 || gone < 1.4 {
                [n.black, n.clock].into_iter().for_each(|h| cards::strength(h, here));
            }
            cards::move_to(n.clock, to.0, to.1);
            // Others may have come over them.
            if new || gone < 0.1 || gone.fract() < 0.06 {
                cards::lift(n.black);
                cards::lift(n.clock);
            }
        }
        self.later(Tick::Night, 50);
    }
    /// Utility: whether anybody has to look for that.
    pub fn idle_wish(&mut self) {
        let d = &self.st.cfg.desktop;
        let (after, awake) = (d.icons_after, self.desk_awake());
        if !(d.blur || d.on && d.shown == desk::Shown::Idle) || self.run.hands_off {
            (self.desk.watch, self.desk.idle) = (None, false);
            self.mist();
        } else if let Some(w) = &self.desk.watch {
            w.tell(after, awake);
        } else {
            self.desk.watch = Some(smooth_platform::idle::Watch::new(after, awake, self.link.post(crate::jobs::Msg::Idle)));
        }
    }
    /// The shortcuts of Windows on the desktop, as the settings have it.
    pub fn icons_wish(&mut self) {
        self.idle_wish();
        use smooth_core::desk::Icons;
        use smooth_platform::deskicons::{set, Mode, Wish};
        let d = &self.st.cfg.desktop;
        let mode = match d.icons {
            Icons::Show => Mode::Show,
            Icons::Idle => Mode::Idle(d.icons_after),
            Icons::Hide => Mode::Hide,
        };
        set(Wish { mode, smooth: !self.motion.reduced, awake: self.desk_awake() });
    }

    /// After the settings have changed.
    pub fn desk_changed(&mut self, was: &smooth_core::desk::Desktop) {
        let now = self.st.cfg.desktop.clone();
        if (was.icons, was.icons_after, was.on, was.shown, was.blur) != (now.icons, now.icons_after, now.on, now.shown, now.blur) {
            self.icons_wish();
        }
        if was.on != now.on || was.lock != now.lock || was.blur != now.blur {
            // The glass needs the blurred wallpaper.
            self.wallpaper();
        }
        if (was.on, was.on(false).collect::<Vec<_>>()) != (now.on, now.on(false).collect::<Vec<_>>()) {
            self.desk_sync();
            if self.st.desk.arranging {
                self.desk_lift();
            }
        }
        self.desk_presence();
        let locked = |d: &desk::Desktop| (d.lock, d.on(true).map(|i| i.1.clone()).collect::<Vec<_>>());
        if (was.lock || now.lock) && locked(was) != locked(&now) {
            self.lock_changed(now.lock && now.on(true).next().is_some());
        }
    }
    pub fn desk_wait(&mut self) {
        self.desk.laid = 0;
        self.after(Tick::DeskOrder, 80);
    }
}
/// The name of the button that takes a card away; no spot is called like this.
const REMOVE: &str = "\u{0}remove";

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::desk::Desktop;

    #[test]
    fn a_card_follows_its_screen_and_waits_for_one_that_is_away() {
        let m = |n: usize| Monitor { id: n as isize, name: format!("D{n}"), x: 0, y: 0, w: 1920, h: 1080, scale: 1.0, primary: n == 1 };
        let names = [util::ScreenName { device: "D2".into(), key: "K2".into(), model: String::new() }];
        let on = |screen: &str| home(&Item { screen: screen.into(), ..Default::default() }, &[m(1), m(2)], &names).map(|m| m.id);
        assert_eq!([on(""), on("K2"), on("K9")], [Some(1), Some(2), None]);
    }
    #[test]
    fn the_clock_at_night_stays_on_the_screen_and_moves() {
        let all: Vec<_> = (0..7200).step_by(10).map(|t| wander(t as f32, t as usize % 2)).collect();
        assert!(all.iter().all(|p| (0.0..=1.0).contains(&p.0) && (0.0..=1.0).contains(&p.1)));
        assert!(all.iter().any(|p| p.0 < 0.1) && all.iter().any(|p| p.0 > 0.9), "all over the screen");
        let (a, b) = (wander(100.0, 0), wander(160.0, 0));
        assert!((a.0 - b.0).abs().max((a.1 - b.1).abs()) > 0.1, "a minute is enough");
    }
    fn example() -> State {
        let look = util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Config::default(), look);
        st.now = smooth_core::date::Date::new(2026, 12, 24).at(600);
        st
    }
    /// Which kinds would be painted again after this.
    fn changed(st: &mut State, f: impl FnOnce(&mut State)) -> Vec<Kind> {
        let all = |st: &State| {
            let one = |(n, k): (usize, &Kind)| stamp(st, &Card { item: Item { kind: *k, ..Default::default() }, n, light_ink: true }, world(st, 1), rect(0.0, 0.0, 9.0, 9.0), 1.0);
            Kind::ALL.iter().enumerate().map(one).collect::<Vec<_>>()
        };
        let before = all(st);
        f(st);
        let after = all(st);
        Kind::ALL.iter().zip(before.iter().zip(&after)).filter(|x| x.1 .0 != x.1 .1).map(|x| *x.0).collect()
    }
    #[test]
    fn a_card_is_only_painted_when_it_would_look_different() {
        let mut st = example();
        let place = |k| Kind::ALL.iter().position(|x| *x == k).unwrap();
        // Settings that have nothing to do with the cards, such as a step of a slider.
        assert_eq!(changed(&mut st, |st| (st.cfg.bar.shelf_strength, st.cfg.bar.icon_size, st.cfg.look.shadow_strength) = (0.4, 20.0, 0.3)), []);
        // What belongs to one of them.
        assert_eq!(changed(&mut st, |st| st.now += 60), [Kind::Clock]);
        assert_eq!(changed(&mut st, |st| st.now += 86_400), [Kind::Title, Kind::Clock, Kind::Calendar, Kind::Note]);
        assert_eq!(changed(&mut st, |st| st.stats.cpu = 0.5), [Kind::System]);
        assert_eq!(changed(&mut st, |st| st.todos.push(smooth_core::store::Todo { text: "x".into(), done: false, day: st.today() })), [Kind::Todo]);
        assert_eq!(changed(&mut st, |st| st.todos[0].done = true), [Kind::Todo]);
        assert_eq!(changed(&mut st, |st| st.cfg.weather.units = smooth_core::config::Units::Fahrenheit), [Kind::Weather]);
        assert_eq!(changed(&mut st, |st| st.desk.asked = Some((place(Kind::Power), Session::Restart))), [Kind::Power]);
        assert_eq!(changed(&mut st, |st| st.desk.asked = Some((place(Kind::Clock), Session::Sleep))), [Kind::Clock, Kind::Power], "one is asked now, the other no longer");
        st.desk.asked_at = Instant::now().checked_sub(Duration::from_secs(1));
        let (gone, left) = st.desk.asking();
        assert!((1.0..1.5).contains(&gone) && (0.6..=0.75).contains(&left), "a quarter of the ring has run out");
        assert_eq!(changed(&mut st, |st| drop(st.icons.borrow_mut().insert(view::PICTURE.into(), None))), [Kind::Picture]);
        st.desk.writing = Some(place(Kind::Note));
        assert_eq!(changed(&mut st, |st| drop(st.drafts.insert(Field::Desk, TextBox::new("Milk")))), [Kind::Note]);
        // What belongs to all of them.
        assert_eq!(changed(&mut st, |st| st.pal.accent = smooth_core::color::rgb(0x123456)), Kind::ALL);
        assert_eq!(changed(&mut st, |st| st.look.transparency = false), Kind::ALL);
        assert_eq!(changed(&mut st, |st| st.cfg.look.font = "Georgia".into()), Kind::ALL);
        assert_eq!(changed(&mut st, |st| st.desk.arranging = true), Kind::ALL);
        assert_eq!(changed(&mut st, |st| st.desk.chosen = Some(0)), [Kind::Title]);
        assert_ne!(world(&st, 1), world(&st, 2), "another wallpaper");
    }
    #[test]
    fn a_card_that_stays_where_it_is_keeps_its_window() {
        let m = |id| Monitor { id, name: "D1".into(), x: 0, y: 0, w: 1920, h: 1080, scale: 1.0, primary: true };
        let pane = |n: usize, text: &str, x: f32, screen: isize| Pane {
            card: Card { item: Item { text: text.into(), ..Default::default() }, n, light_ink: n == 0 },
            win: n as isize,
            screen: m(screen),
            area: rect(0.0, 0.0, 1920.0, 1000.0),
            r: rect(x, 0.0, 10.0, 10.0),
            unit: 1.0,
            out: Out::default(),
            seen: true,
            stale: false,
            stamp: 0,
        };
        let one = pane(1, "a", 0.0, 1);
        let mut same = pane(1, "a", 0.0, 1);
        (same.win, same.stale, same.card.light_ink) = (9, true, true);
        assert!(one.lies_like(&same));
        for other in [pane(2, "a", 0.0, 1), pane(1, "b", 0.0, 1), pane(1, "a", 5.0, 1), pane(1, "a", 0.0, 2)] {
            assert!(!one.lies_like(&other));
        }
    }
    #[test]
    fn a_note_goes_on_next_to_the_settings() {
        let (note, cards) = (DeskState { writing: Some(1), ..Default::default() }, DeskState { arranging: true, ..Default::default() });
        for beside in [What::Settings(Page::General), What::Welcome(0)] {
            assert!(takes_keys(&note, Some(&beside)) && !takes_keys(&cards, Some(&beside)));
        }
        assert!(!takes_keys(&note, Some(&What::Start)), "that one is typed into");
        assert!(takes_keys(&note, None) && takes_keys(&cards, None) && !takes_keys(&DeskState::default(), None));
    }
    #[test]
    fn a_note_is_kept_when_the_typing_pauses_but_never_too_late() {
        let first = Instant::now();
        let after = |s: f32| (keep_at(first, first + Duration::from_secs_f32(s)) - first).as_secs_f32();
        assert!((after(0.0) - 1.5).abs() < 0.01 && (after(4.0) - 5.5).abs() < 0.01);
        assert!((after(9.5) - 10.0).abs() < 0.01 && (after(9.99) - 10.0).abs() < 0.01);
    }
    #[test]
    fn the_strip_leaves_the_title_free() {
        for (w, h, scale) in [(1366.0, 706.0, 1.0), (1920.0, 1018.0, 1.0), (2560.0, 1360.0, 1.25), (3840.0, 2067.0, 1.5), (1080.0, 1858.0, 1.0)] {
            let area = rect(0.0, 40.0, w, h);
            let (r, unit) = strip_place(area, scale);
            let title = Desktop::default().items[0].clone();
            let k = unit_of(area, scale);
            let place = desk::place(&title, (770.0 * k, 108.0 * k), area);
            assert!(r.x >= area.x && r.right() <= area.right() && r.y > area.y && r.bottom() <= place.y, "{r:?} over {place:?} in {area:?}");
            assert!(unit >= 0.8 * scale);
        }
    }
    #[test]
    fn cards_are_as_large_on_any_scale_of_windows() {
        // The same screen at 100 % and at 150 %: the desktop shows the same picture.
        let area = rect(0.0, 0.0, 2560.0, 1400.0);
        assert!((unit_of(area, 1.0) - unit_of(area, 1.5)).abs() < 0.001);
        assert_eq!(unit_of(rect(0.0, 0.0, 1920.0, 1000.0), 1.0), 1.0);
    }
}
