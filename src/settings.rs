//! Everything that's remembered between runs.
use crate::interact::{Pose, FACE_ALWAYS, GLIDE_DEFAULT, GLIDE_RANGE, WIDTH_RANGE};
use crate::board::SIZE;
use crate::menu;
use crate::typing;
use crate::window::Name;
use glam::{Quat, Vec3};
use std::path::PathBuf;

pub const MAX_ARC: f32 = 180.0;
/// The keyboard's size in keys, back when it had no F keys and nothing on the right.
const COMPACT: (f32, f32) = (16.3, 5.3);
pub const WRIST_WIDTHS: (f32, f32) = (0.08, 0.5);

/// Settings with a slider. Curve, size and opacity belong to one screen, the rest are shared.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Knob {
    Arc,
    Width,
    Opacity,
    Glide,
    Level,
    Face,
    Laser,
    Cursor,
    KeyOpacity,
    Sound,
    Buzz,
    WristAngle,
}

impl Knob {
    /// Lowest and highest value.
    pub fn range(self) -> (f32, f32) {
        match self {
            Knob::Arc => (0.0, MAX_ARC),
            Knob::Width => WIDTH_RANGE,
            Knob::Glide => GLIDE_RANGE,
            Knob::Level => (0.0, 30.0),
            Knob::Face => (0.0, FACE_ALWAYS),
            Knob::Laser | Knob::Sound | Knob::Buzz => (0.0, 1.0),
            Knob::Cursor => (0.5, 2.5),
            // Never so faint that it can't be found again.
            Knob::Opacity => (0.1, 1.0),
            Knob::KeyOpacity => (0.2, 1.0),
            Knob::WristAngle => (15.0, 90.0),
        }
    }

    pub fn show(self, v: f32) -> String {
        match self {
            Knob::Level | Knob::Face if v < 0.5 => "Off".into(),
            Knob::Face if v >= FACE_ALWAYS => "Always".into(),
            Knob::Arc | Knob::WristAngle | Knob::Level | Knob::Face => format!("{v:.0}°"),
            Knob::Width => format!("{v:.2} m"),
            Knob::Glide => format!("{v:.2} s"),
            _ => format!("{:.0}%", v * 100.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Switch {
    BlockGame,
    Keyboard,
    RightWrist,
    WristWhileHidden,
    WristTime,
    WristDate,
    WristTimer,
    /// Whether the wrist menu shows this.
    Shows(Gauge),
    FullBar,
    BarText,
    /// Whether screens' bars have this control.
    Has(Part),
}

/// How much of the computer is in use, for the wrist menu to show.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gauge {
    Cpu,
    Gpu,
    Ram,
    Vram,
}

impl Gauge {
    /// From left to right. Each one's number is its place in this.
    pub const ALL: [Gauge; 4] = [Gauge::Cpu, Gauge::Gpu, Gauge::Ram, Gauge::Vram];

    /// What it's called in the settings file.
    fn key(self) -> &'static str {
        match self {
            Gauge::Cpu => "wrist_cpu",
            Gauge::Gpu => "wrist_gpu",
            Gauge::Ram => "wrist_ram",
            Gauge::Vram => "wrist_vram",
        }
    }
}

/// The controls a screen's bar can have.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Curve,
    Wrap,
    Opacity,
    Face,
    Source,
    Pin,
    Keyboard,
    Close,
}

impl Part {
    /// In the order they start in.
    pub const ALL: [Part; 8] = [Part::Curve, Part::Wrap, Part::Opacity, Part::Face, Part::Source, Part::Pin, Part::Keyboard, Part::Close];

    /// What it's called in the settings file.
    fn key(self) -> &'static str {
        match self {
            Part::Curve => "curve",
            Part::Wrap => "wrap",
            Part::Opacity => "opacity",
            Part::Face => "face",
            Part::Source => "source",
            Part::Pin => "pin",
            Part::Keyboard => "keyboard",
            Part::Close => "close",
        }
    }
}

/// The parts of the settings panel, one of which shows at a time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Page {
    Moving,
    Pointing,
    Keyboard,
    Wrist,
    Usage,
    Bar,
}

impl Page {
    /// From top to bottom.
    pub const ALL: [Page; 6] = [Page::Moving, Page::Pointing, Page::Keyboard, Page::Wrist, Page::Usage, Page::Bar];

    /// What it's called in the settings file.
    fn key(self) -> &'static str {
        match self {
            Page::Moving => "moving",
            Page::Pointing => "pointing",
            Page::Keyboard => "keyboard",
            Page::Wrist => "wrist",
            Page::Usage => "usage",
            Page::Bar => "bar",
        }
    }
}

/// Reads names in order, with a minus before those that are turned off. Any it doesn't mention, such as those that are
/// new since it was written, go after whichever they start out after.
fn read_parts(text: &str) -> [(Part, bool); Part::ALL.len()] {
    let named = text.split_whitespace().filter_map(|word| {
        let name = word.trim_start_matches('-');
        Part::ALL.into_iter().find(|p| p.key() == name).map(|p| (p, name == word))
    });
    let mut all: Vec<(Part, bool)> = Vec::new();
    for (part, on) in named {
        if !all.iter().any(|a| a.0 == part) {
            all.push((part, on));
        }
    }
    let mut next = 0;
    for part in Part::ALL {
        let at = all.iter().position(|a| a.0 == part).unwrap_or_else(|| {
            all.insert(next, (part, true));
            next
        });
        next = at + 1;
    }
    all.try_into().unwrap()
}

#[derive(Clone, Debug, PartialEq)]
pub struct SavedScreen {
    /// 1 is the main monitor.
    pub monitor: usize,
    /// Shown instead of the monitor.
    pub window: Option<Name>,
    pub arc: f32,
    pub width: f32,
    pub opacity: f32,
    pub pinned: bool,
    /// Relative to where the viewer was when screens were opened.
    pub place: Pose,
}

impl SavedScreen {
    pub fn new(monitor: usize) -> SavedScreen {
        SavedScreen { monitor, window: None, arc: 0.0, width: 1.8, opacity: 1.0, pinned: false, place: Pose { pos: Vec3::new(0.0, 0.0, -1.5), rot: Quat::IDENTITY } }
    }

    /// The settings that belong to a screen.
    pub fn knob(&self, k: Knob) -> Option<f32> {
        match k {
            Knob::Arc => Some(self.arc),
            Knob::Width => Some(self.width),
            Knob::Opacity => Some(self.opacity),
            _ => None,
        }
    }

    pub fn shows(&self, monitor: usize) -> bool {
        self.window.is_none() && self.monitor == monitor
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub screens: Vec<SavedScreen>,
    /// Seconds for a moved screen to settle.
    pub glide: f32,
    /// Moved screens are held level until rolled this many degrees. 0 always follows the hand.
    pub level: f32,
    /// Moved screens are held facing the viewer until turned this many degrees. 0 always follows the hand.
    pub face: f32,
    /// How far along the laser it has faded to nothing. 1 reaches the screen, 0 turns the beam off.
    pub laser: f32,
    /// Size of the mouse pointer at the end of the laser. 1 is normal.
    pub cursor: f32,
    pub block: bool,
    /// Whether the keyboard comes up along with the screens.
    pub keyboard: bool,
    pub keyboard_width: f32,
    /// None until it's been moved, which puts it under the screen.
    pub keyboard_place: Option<Pose>,
    pub keyboard_opacity: f32,
    /// Whether screens' bars show all their controls, or just the button that opens them.
    pub full_bar: bool,
    /// Whether the buttons on those have text, or just icons.
    pub bar_text: bool,
    /// Those controls from left to right, and whether each is there. Every one is always listed once.
    pub bar: [(Part, bool); Part::ALL.len()],
    /// Key click volume.
    pub sound: f32,
    /// Vibration strength. 0.5 is normal.
    pub buzz: f32,
    pub right_wrist: bool,
    pub wrist_while_hidden: bool,
    /// Whether the wrist menu shows the time.
    pub wrist_time: bool,
    pub wrist_date: bool,
    /// Whether the wrist menu shows how long they've been in VR.
    pub wrist_timer: bool,
    /// Which of `Gauge::ALL` the wrist menu shows.
    pub gauges: [bool; Gauge::ALL.len()],
    /// The wrist menu shows once the wrist is twisted to within this many degrees of turning it towards you.
    pub wrist_angle: f32,
    pub wrist_width: f32,
    /// The middle of the menu without gauges, which go on top. On the left controller. Mirrored when worn on the right.
    pub wrist_place: Pose,
    /// The part of the settings panel that was last open.
    pub page: Page,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            screens: Vec::new(),
            glide: GLIDE_DEFAULT,
            level: 10.0,
            face: 15.0,
            laser: 0.7,
            cursor: 1.0,
            block: false,
            keyboard: false,
            keyboard_width: typing::WIDTH,
            keyboard_place: None,
            keyboard_opacity: 1.0,
            full_bar: false,
            bar_text: true,
            bar: Part::ALL.map(|p| (p, true)),
            sound: 0.5,
            buzz: 0.5,
            right_wrist: false,
            wrist_while_hidden: true,
            wrist_time: true,
            wrist_date: true,
            wrist_timer: true,
            gauges: [false; Gauge::ALL.len()],
            wrist_angle: 45.0,
            wrist_width: 0.169,
            // Where the user wore XSOverlay's menu: it takes a twist of the wrist to see it.
            wrist_place: Pose {
                pos: Vec3::new(-0.0911, -0.0438, 0.1207),
                rot: Quat::from_xyzw(0.7115, -0.5598, -0.3697, -0.2090).normalize(),
            },
            page: Page::Moving,
        }
    }
}

impl Settings {
    fn path() -> Option<PathBuf> {
        Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Panorama").join("settings.txt"))
    }

    pub fn load() -> Settings {
        Self::path().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| Self::parse(&t)).unwrap_or_default()
    }

    /// Makes sure there's a screen to show, for monitor `number` if one was asked for.
    pub fn with_monitor(mut self, number: Option<usize>) -> Settings {
        if self.screens.is_empty() {
            self.screens.push(SavedScreen::new(number.unwrap_or(1)));
        } else if let Some(n) = number.filter(|n| !self.screens.iter().any(|s| s.shows(*n))) {
            (self.screens[0].monitor, self.screens[0].window) = (n, None);
        }
        self
    }

    pub fn save(&self) {
        let Some(path) = Self::path() else { return };
        let _ = std::fs::create_dir_all(path.parent().unwrap());
        if let Err(e) = std::fs::write(&path, self.text()) {
            crate::log::note(format!("Couldn't save settings: {e}"));
        }
    }

    pub fn knob(&self, k: Knob) -> f32 {
        match k {
            Knob::Arc | Knob::Width | Knob::Opacity => 0.0,
            Knob::Glide => self.glide,
            Knob::Level => self.level,
            Knob::Face => self.face,
            Knob::Laser => self.laser,
            Knob::Cursor => self.cursor,
            Knob::KeyOpacity => self.keyboard_opacity,
            Knob::Sound => self.sound,
            Knob::Buzz => self.buzz,
            Knob::WristAngle => self.wrist_angle,
        }
    }

    pub fn switch(&self, s: Switch) -> bool {
        match s {
            Switch::BlockGame => self.block,
            Switch::Keyboard => self.keyboard,
            Switch::RightWrist => self.right_wrist,
            Switch::WristWhileHidden => self.wrist_while_hidden,
            Switch::WristTime => self.wrist_time,
            Switch::WristDate => self.wrist_date,
            Switch::WristTimer => self.wrist_timer,
            Switch::Shows(gauge) => self.gauges[gauge as usize],
            Switch::FullBar => self.full_bar,
            Switch::BarText => self.bar_text,
            Switch::Has(part) => self.bar.contains(&(part, true)),
        }
    }

    /// Moves one of the bar's controls to a place in the order, and the ones between along to make room.
    pub fn arrange(&mut self, part: Part, to: usize) {
        let Some(from) = self.bar.iter().position(|b| b.0 == part) else { return };
        let to = to.min(self.bar.len() - 1);
        if from < to {
            self.bar[from..=to].rotate_left(1);
        } else {
            self.bar[to..=from].rotate_right(1);
        }
    }

    /// Anything missing or unreadable keeps its default.
    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        let (mut at, mut turn) = (None, None);
        // Written by versions that only had one screen.
        let mut old: Option<SavedScreen> = None;
        // Likewise by versions with the compact keyboard.
        let mut compact = None;
        let pose = |v: &[f32]| {
            let q = Quat::from_xyzw(v[3], v[4], v[5], v[6]);
            (q.length() > 0.5).then(|| Pose { pos: Vec3::new(v[0], v[1], v[2]), rot: q.normalize() })
        };
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            if key.trim() == "screen_window" {
                // Belongs to the screen above it.
                if let (Some(screen), Some((exe, title))) = (s.screens.last_mut(), value.trim().split_once('|')) {
                    screen.window = Some(Name { exe: exe.into(), title: title.into() });
                }
                continue;
            }
            if key.trim() == "bar_controls" {
                s.bar = read_parts(value);
                continue;
            }
            if key.trim() == "settings_page" {
                s.page = Page::ALL.into_iter().find(|p| p.key() == value.trim()).unwrap_or(s.page);
                continue;
            }
            if let Some(gauge) = Gauge::ALL.into_iter().find(|g| g.key() == key.trim()) {
                s.gauges[gauge as usize] = value.trim() == "1";
                continue;
            }
            let n: Vec<f32> = value.split_whitespace().filter_map(|v| v.parse().ok()).filter(|v: &f32| v.is_finite()).collect();
            let within = |k: Knob, v: f32| v.clamp(k.range().0, k.range().1);
            match (key.trim(), &n[..]) {
                ("screen", [monitor, arc, width, pinned, rest @ ..]) if rest.len() == 7 => {
                    if let Some(place) = pose(rest) {
                        s.screens.push(SavedScreen {
                            monitor: monitor.max(1.0) as usize,
                            window: None,
                            arc: within(Knob::Arc, *arc),
                            width: within(Knob::Width, *width),
                            opacity: 1.0,
                            pinned: *pinned != 0.0,
                            place,
                        });
                    }
                }
                // Belongs to the screen above it.
                ("screen_opacity", [v]) => {
                    if let Some(screen) = s.screens.last_mut() {
                        screen.opacity = within(Knob::Opacity, *v);
                    }
                }
                ("curve", [v]) => old.get_or_insert(SavedScreen::new(1)).arc = within(Knob::Arc, *v),
                ("width", [v]) => old.get_or_insert(SavedScreen::new(1)).width = within(Knob::Width, *v),
                ("position", [x, y, z]) => old.get_or_insert(SavedScreen::new(1)).place.pos = Vec3::new(*x, *y, *z),
                ("rotation", [x, y, z, w]) if Quat::from_xyzw(*x, *y, *z, *w).length() > 0.5 => {
                    old.get_or_insert(SavedScreen::new(1)).place.rot = Quat::from_xyzw(*x, *y, *z, *w).normalize()
                }
                ("glide", [v]) => s.glide = within(Knob::Glide, *v),
                ("keep_level", [v]) => s.level = within(Knob::Level, *v),
                ("face_me", [v]) => s.face = within(Knob::Face, *v),
                ("laser", [v]) => s.laser = within(Knob::Laser, *v),
                ("cursor_size", [v]) => s.cursor = within(Knob::Cursor, *v),
                ("block_game_input", [v]) => s.block = *v != 0.0,
                ("keyboard", [v]) => s.keyboard = *v != 0.0,
                ("keyboard_width", [v]) => compact = Some(*v),
                ("full_keyboard_width", [v]) => s.keyboard_width = v.clamp(WIDTH_RANGE.0, WIDTH_RANGE.1),
                ("keyboard_position", [x, y, z]) => at = Some(Vec3::new(*x, *y, *z)),
                ("keyboard_rotation", [x, y, z, w]) => turn = Some(Quat::from_xyzw(*x, *y, *z, *w)).filter(|q| q.length() > 0.5),
                ("keyboard_opacity", [v]) => s.keyboard_opacity = within(Knob::KeyOpacity, *v),
                ("full_bar", [v]) => s.full_bar = *v != 0.0,
                ("bar_text", [v]) => s.bar_text = *v != 0.0,
                ("key_sound", [v]) => s.sound = within(Knob::Sound, *v),
                ("vibration", [v]) => s.buzz = within(Knob::Buzz, *v),
                ("wrist_on_right", [v]) => s.right_wrist = *v != 0.0,
                ("wrist_while_hidden", [v]) => s.wrist_while_hidden = *v != 0.0,
                ("wrist_angle", [v]) => s.wrist_angle = within(Knob::WristAngle, *v),
                ("wrist_time", [v]) => s.wrist_time = *v != 0.0,
                ("wrist_date", [v]) => s.wrist_date = *v != 0.0,
                ("wrist_timer", [v]) => s.wrist_timer = *v != 0.0,
                // Written by versions with the bigger menu, which was 900 across. Keeps the text the same size.
                ("wrist_width", [v]) => s.wrist_width = (v * menu::WRIST.0 as f32 / 900.0).clamp(WRIST_WIDTHS.0, WRIST_WIDTHS.1),
                ("wrist_menu_width", [v]) => s.wrist_width = v.clamp(WRIST_WIDTHS.0, WRIST_WIDTHS.1),
                ("wrist_place", v) if v.len() == 7 => s.wrist_place = pose(v).unwrap_or(s.wrist_place),
                _ => {}
            }
        }
        s.keyboard_place = at.zip(turn).map(|(pos, rot)| Pose { pos, rot: rot.normalize() });
        if let Some(width) = compact {
            // Same size keys and the same top edge, so it grows sideways and away from the screen above.
            let key = width / COMPACT.0;
            s.keyboard_width = (key * SIZE.0).clamp(WIDTH_RANGE.0, WIDTH_RANGE.1);
            if let Some(p) = &mut s.keyboard_place {
                p.pos -= p.rot * Vec3::Y * key * (SIZE.1 - COMPACT.1) / 2.0;
            }
        }
        if s.screens.is_empty() {
            s.screens.extend(old);
        }
        s
    }

    fn text(&self) -> String {
        let pose = |p: &Pose| {
            let (p, r) = (p.pos, p.rot);
            format!("{} {} {} {} {} {} {}", p.x, p.y, p.z, r.x, r.y, r.z, r.w)
        };
        let mut t = String::new();
        for s in &self.screens {
            t += &format!("screen = {} {} {} {} {}\n", s.monitor, s.arc, s.width, s.pinned as u8, pose(&s.place));
            t += &format!("screen_opacity = {}\n", s.opacity);
            if let Some(w) = &s.window {
                t += &format!("screen_window = {}|{}\n", w.exe, w.title);
            }
        }
        for (key, value) in [
            ("glide", self.glide),
            ("keep_level", self.level),
            ("face_me", self.face),
            ("laser", self.laser),
            ("cursor_size", self.cursor),
            ("block_game_input", self.block as u8 as f32),
            ("keyboard", self.keyboard as u8 as f32),
            ("full_keyboard_width", self.keyboard_width),
            ("keyboard_opacity", self.keyboard_opacity),
            ("full_bar", self.full_bar as u8 as f32),
            ("bar_text", self.bar_text as u8 as f32),
            ("key_sound", self.sound),
            ("vibration", self.buzz),
            ("wrist_on_right", self.right_wrist as u8 as f32),
            ("wrist_while_hidden", self.wrist_while_hidden as u8 as f32),
            ("wrist_angle", self.wrist_angle),
            ("wrist_time", self.wrist_time as u8 as f32),
            ("wrist_date", self.wrist_date as u8 as f32),
            ("wrist_timer", self.wrist_timer as u8 as f32),
            ("wrist_menu_width", self.wrist_width),
        ] {
            t += &format!("{key} = {value}\n");
        }
        for gauge in Gauge::ALL {
            t += &format!("{} = {}\n", gauge.key(), self.gauges[gauge as usize] as u8);
        }
        t += &format!("bar_controls = {}\n", self.bar.map(|(p, on)| format!("{}{}", if on { "" } else { "-" }, p.key())).join(" "));
        t += &format!("settings_page = {}\n", self.page.key());
        t += &format!("wrist_place = {}\n", pose(&self.wrist_place));
        if let Some(Pose { pos: p, rot: r }) = &self.keyboard_place {
            t += &format!("keyboard_position = {} {} {}\nkeyboard_rotation = {} {} {} {}\n", p.x, p.y, p.z, r.x, r.y, r.z, r.w);
        }
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: &Pose, b: &Pose) -> bool {
        a.pos.distance(b.pos) < 1e-5 && a.rot.angle_between(b.rot) < 1e-3
    }

    #[test]
    fn settings_survive_saving() {
        let place = |x: f32| Pose { pos: Vec3::new(x, 0.2, -1.1), rot: Quat::from_rotation_y(x) };
        let s = Settings {
            screens: vec![
                SavedScreen { monitor: 1, window: None, arc: 68.75, width: 2.4, opacity: 0.35, pinned: false, place: place(-0.3) },
                SavedScreen { monitor: 2, window: Some(Name { exe: "a.exe".into(), title: "x = 1 | y".into() }), arc: 0.0, width: 1.1, opacity: 1.0, pinned: true, place: place(0.9) },
            ],
            glide: 0.4,
            level: 17.0,
            face: 22.5,
            laser: 0.55,
            cursor: 1.4,
            block: true,
            keyboard: true,
            keyboard_width: 0.9,
            keyboard_place: Some(place(0.1)),
            keyboard_opacity: 0.8,
            full_bar: true,
            bar_text: false,
            bar: [(Part::Pin, true), (Part::Curve, false), (Part::Wrap, true), (Part::Opacity, false), (Part::Close, true), (Part::Face, false), (Part::Source, true), (Part::Keyboard, true)],
            sound: 0.25,
            buzz: 0.75,
            right_wrist: true,
            wrist_while_hidden: false,
            wrist_time: false,
            wrist_date: false,
            wrist_timer: false,
            gauges: [true, false, true, true],
            wrist_angle: 50.0,
            wrist_width: 0.3,
            wrist_place: place(0.05),
            page: Page::Wrist,
        };
        let t = Settings::parse(&s.text());
        assert!(close(&t.wrist_place, &s.wrist_place) && close(&t.keyboard_place.unwrap(), &s.keyboard_place.unwrap()));
        assert!(t.screens.len() == 2 && t.screens.iter().zip(&s.screens).all(|(a, b)| close(&a.place, &b.place)));
        // Rotations are renormalised on loading, so compare everything else exactly without them.
        let plain = |mut s: Settings| {
            let still = Pose { pos: Vec3::ZERO, rot: Quat::IDENTITY };
            (s.wrist_place, s.keyboard_place) = (still, None);
            s.screens.iter_mut().for_each(|x| x.place = still);
            s
        };
        assert_eq!(plain(t), plain(s));
    }

    #[test]
    fn single_screen_settings_carry_over() {
        let s = Settings::parse("curve = 30\nwidth = 1.4371036\nglide = 0.35\nkeyboard = 1\nposition = 0.03 0.73 -1.27\nrotation = -0.22945537 -0.014679343 0.003461011 -0.97320235\n");
        assert_eq!((s.screens.len(), s.screens[0].monitor, s.screens[0].arc, s.screens[0].width), (1, 1, 30.0, 1.4371036));
        assert_eq!(s.screens[0].place.pos, Vec3::new(0.03, 0.73, -1.27));
        assert!(s.keyboard && !s.screens[0].pinned);
    }

    #[test]
    fn a_compact_keyboard_grows_without_changing_its_keys_or_top_edge() {
        let text = "keyboard_width = 0.93163395\nkeyboard_position = 0.1 0.4 -1.5\nkeyboard_rotation = -0.14 -0.02 0.003 -0.99\n";
        let s = Settings::parse(text);
        let p = s.keyboard_place.unwrap();
        let key = s.keyboard_width / SIZE.0;
        assert!((key - 0.93163395 / 16.3).abs() < 1e-5);
        let top = |centre: Vec3, keys: f32| centre + p.rot * Vec3::Y * key * keys / 2.0;
        assert!(top(p.pos, SIZE.1).distance(top(Vec3::new(0.1, 0.4, -1.5), 5.3)) < 1e-5);
        // Only once.
        let again = Settings::parse(&s.text());
        assert!(again.keyboard_width == s.keyboard_width && close(&again.keyboard_place.unwrap(), &p));
    }

    #[test]
    fn a_monitor_that_is_asked_for_gets_a_screen() {
        let of = |list: &[usize], n| {
            let s = Settings { screens: list.iter().map(|m| SavedScreen::new(*m)).collect(), ..Default::default() };
            s.with_monitor(n).screens.iter().map(|s| s.monitor).collect::<Vec<_>>()
        };
        assert_eq!(of(&[], None), [1]);
        assert_eq!(of(&[], Some(2)), [2]);
        assert_eq!(of(&[1, 1], None), [1, 1]);
        assert_eq!(of(&[1, 2], Some(2)), [1, 2]);
        assert_eq!(of(&[1, 2], Some(3)), [3, 2]);
        let window = SavedScreen { window: Some(Name { exe: "a.exe".into(), title: "A".into() }), ..SavedScreen::new(1) };
        let s = Settings { screens: vec![window], ..Default::default() };
        assert!(s.clone().with_monitor(None).screens[0].window.is_some());
        assert!(s.with_monitor(Some(1)).screens[0].shows(1));
    }

    #[test]
    fn every_bar_control_is_listed_once_whatever_the_file_says() {
        let s = Settings::parse("bar_controls = pin -curve 7 pin nonsense -- close");
        let order = |s: &Settings| s.bar.map(|b| b.0.key()).join(" ");
        assert_eq!(order(&s), "pin keyboard curve wrap opacity face source close");
        assert!(s.bar.iter().all(|b| b.1 == (b.0 != Part::Curve)));
        // From before there was opacity.
        let s = Settings::parse("bar_controls = close pin wrap curve face -source keyboard");
        assert_eq!(order(&s), "close pin wrap opacity curve face source keyboard");
        assert_eq!(order(&Settings::parse("bar_controls = close")), "curve wrap opacity face source pin keyboard close");
        assert_eq!(Settings::parse("bar_controls =").bar, Settings::default().bar);
    }

    #[test]
    fn moving_a_bar_control_shifts_the_ones_between() {
        let mut s = Settings::default();
        let order = |s: &Settings| s.bar.map(|b| b.0.key()).join(" ");
        s.arrange(Part::Wrap, 4);
        assert_eq!(order(&s), "curve opacity face source wrap pin keyboard close");
        s.arrange(Part::Close, 0);
        assert_eq!(order(&s), "close curve opacity face source wrap pin keyboard");
        s.arrange(Part::Close, 99);
        assert_eq!(order(&s), "curve opacity face source wrap pin keyboard close");
    }

    #[test]
    fn damaged_settings_fall_back_to_defaults() {
        assert_eq!(Settings::parse("glide = NaN\nlaser =\nscreen = 1 2 3\nkeyboard_rotation = 0 0 0 0\nwrist_place = 1 1 1 0 0 0 0\nsettings_page = 3\njunk"), Settings::default());
        assert_eq!(Settings::parse("wrist_angle = 9000").wrist_angle, 90.0);
        let s = Settings::parse("screen_opacity = 1\nscreen = 1 0 1 0 0 0 -1 0 0 0 1\nscreen_opacity = 0");
        assert_eq!(s.screens[0].opacity, 0.1, "never invisible");
    }

    #[test]
    fn the_smaller_wrist_menu_keeps_its_text_the_same_size() {
        let s = Settings::parse("wrist_width = 0.214");
        assert!((s.wrist_width / menu::WRIST.0 as f32 - 0.214 / 900.0).abs() < 1e-7);
        assert_eq!(Settings::parse(&s.text()).wrist_width, s.wrist_width);
    }
}
