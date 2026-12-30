//! Utility: where browser windows stand. A browser remembers the size and place of the window it saw last and gives
//! them to the next one, so the small window of the search button would be what comes up the next time. This is the
//! arithmetic of putting that right; nothing here touches a window or a file.
use serde::{Deserialize, Serialize};

/// Where a window stands when it is not minimised, in pixels, edges that are not seen included.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Spot {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub max: bool,
}

/// A screen: the room for windows (left, top, right, bottom) in pixels, and the pixels in a unit.
pub type Screen = ((i32, i32, i32, i32), f32);

/// Is `r` (x, y, width, height) the shape of the small window `small`? Where it is from left to right does not count:
/// that follows the button. The height it stands at may be off by the step a browser puts a second window aside, and
/// the size by the edges that are not seen and by rounding.
pub fn like(small: (i32, i32, i32, i32), r: (i32, i32, i32, i32), k: f32) -> bool {
    let near = |a: i32, b: i32, less: f32, more: f32| ((a - b) as f32) >= -less * k && ((a - b) as f32) <= more * k;
    near(r.2, small.2, 6.0, 18.0) && near(r.3, small.3, 6.0, 18.0) && near(r.1, small.1, 48.0, 48.0)
}

/// The window Chromium will open next, from the text of its `Preferences`. It writes it in units, not pixels, with the
/// room for windows of the screen it was on, which says which screen that was.
pub fn remembered(preferences: &str, screens: &[Screen]) -> Option<Spot> {
    let v: serde_json::Value = serde_json::from_str(preferences).ok()?;
    let p = v.get("browser")?.get("window_placement")?;
    let n = |key: &str| p.get(key)?.as_i64().filter(|n| n.abs() < 100_000).map(|n| n as f32);
    let (l, t, r, b) = (n("left")?, n("top")?, n("right")?, n("bottom")?);
    let (wl, wt, wr) = (n("work_area_left")?, n("work_area_top")?, n("work_area_right")?);
    let max = p.get("maximized").and_then(|m| m.as_bool()).unwrap_or(false);
    // The one of that width whose corner is nearest.
    let far = |s: &&Screen| (s.0 .0 as f32 / s.1 - wl).abs() + (s.0 .1 as f32 / s.1 - wt).abs();
    let wide = |s: &&Screen| ((s.0 .2 - s.0 .0) as f32 / s.1 - (wr - wl)).abs() <= 2.0;
    let s = screens.iter().filter(wide).min_by(|a, b| far(a).total_cmp(&far(b))).or(screens.first())?;
    let (work, k) = *s;
    let px = |v: f32| (v * k).round() as i32;
    (r > l && b > t).then(|| Spot { x: work.0 + px(l - wl), y: work.1 + px(t - wt), w: px(r - l), h: px(b - t), max })
}

/// The folder of the profile Chromium used last, from the text of its `Local State`. Only a plain name of a folder.
pub fn profile(local_state: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(local_state).ok()?;
    let name = v.get("profile")?.get("last_used")?.as_str()?;
    (!name.is_empty() && name.len() < 64 && name.chars().all(|c| c.is_ascii_alphanumeric() || " -_".contains(c))).then(|| name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Screen = ((0, 0, 1920, 1032), 1.0);

    #[test]
    fn the_small_window_is_known_by_its_shape() {
        let small = (470, 430, 660, 580);
        assert!(like(small, small, 1.0));
        assert!(like(small, (100, 430, 660, 580), 1.0), "anywhere along the bar");
        assert!(like(small, (463, 430, 674, 587), 1.0), "with the edges that are not seen");
        assert!(like(small, (492, 462, 660, 580), 1.0), "a second one, a step aside");
        assert!(!like(small, (470, 430, 1200, 580), 1.0));
        assert!(!like(small, (470, 30, 660, 580), 1.0), "the same size elsewhere is somebody's own");
        assert!(!like(small, (470, 430, 640, 580), 1.0));
    }

    #[test]
    fn the_remembered_window_is_read_in_pixels() {
        let text = r#"{"browser":{"window_placement":{"left":100,"top":50,"right":900,"bottom":650,"maximized":false,
            "work_area_left":0,"work_area_top":0,"work_area_right":1280,"work_area_bottom":688}}}"#;
        let screens = [((0, 0, 1920, 1032), 1.5)];
        assert_eq!(remembered(text, &screens), Some(Spot { x: 150, y: 75, w: 1200, h: 900, max: false }));
        // On the second screen, told apart by its width and corner.
        let second = text.replace("\"left\":100", "\"left\":2000").replace("\"right\":900", "\"right\":2600").replace("\"work_area_left\":0", "\"work_area_left\":1920").replace("\"work_area_right\":1280", "\"work_area_right\":3840");
        let two = [SCREEN, ((1920, 0, 3840, 1032), 1.0)];
        assert_eq!(remembered(&second, &two), Some(Spot { x: 2000, y: 50, w: 600, h: 600, max: false }));
        for bad in ["", "{}", "{\"browser\":{}}", &text.replace("900", "10"), &text.replace("100", "\"x\"")] {
            assert_eq!(remembered(bad, &screens), None, "{bad}");
        }
        assert_eq!(remembered(text, &[]), None);
    }

    #[test]
    fn a_profile_is_only_a_folder_name() {
        assert_eq!(profile(r#"{"profile":{"last_used":"Profile 2"}}"#).as_deref(), Some("Profile 2"));
        for bad in [r#"{"profile":{"last_used":"..\\x"}}"#, r#"{"profile":{"last_used":"a/b"}}"#, r#"{"profile":{}}"#, "no"] {
            assert_eq!(profile(bad), None, "{bad}");
        }
    }
}
