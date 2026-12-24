//! Buttons, sliders and switches: what they are and how pointing at them works. No SteamVR or Windows calls.
use crate::settings::{Knob, Settings, Switch};
use glam::Vec2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    /// Show or hide everything that isn't pinned.
    Toggle,
    /// Put everything back in its place around the viewer.
    Recenter,
    /// Bring everything in front of the viewer, forgetting where it was.
    Front,
    AddScreen,
    /// Open or close the list of things a screen can show.
    Sources,
    /// Show one of them, by its place in the list.
    Choose(usize),
    Settings,
    Wrap,
    /// Turn a screen to face the viewer.
    Face,
    Pin,
    Close,
    Set(Knob),
    Flip(Switch),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Icon {
    /// From Windows' icon font.
    Glyph(char),
    Wrap,
    /// An app's own, by the number `Kit::keep_picture` was given.
    Picture(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Look {
    Clock,
    Date,
    Title,
    /// Over a group of settings.
    Heading,
    /// The icon goes above the text on tall ones, and beside it on others.
    Button { icon: Icon, lit: bool },
    /// A button with only its icon. Its text shows beside it once it's been pointed at for a while.
    Bare { icon: Icon, lit: bool },
    /// One of a list, which scrolls inside `LIST`. Its text is cut short if it's too long.
    Choice { icon: Icon, lit: bool },
    /// Shows how far down the list is.
    Thumb,
    /// A tab that slides the rest of the menu away, with an arrow turned this many degrees from pointing down.
    Arrow(f32),
    /// 0 to 1.
    Slider(f32),
    Switch(bool),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// Left, top, width, height in pixels.
    pub rect: [f32; 4],
    pub text: String,
    /// Shown on the right of sliders.
    pub value: String,
    pub look: Look,
    pub action: Option<Action>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Hover(usize),
    Press(usize),
    Click(Action),
    Slide(Knob, f32),
}

#[derive(Default)]
pub struct Menu {
    pub size: (f32, f32),
    /// What everything but an arrow tab sits on: left, top, width and height. Outside it is see-through.
    pub back: [f32; 4],
    /// How far a menu with an arrow tab has slid out, 0 to 1.
    pub out: f32,
    pub items: Vec<Item>,
    pub hover: [Option<usize>; 2],
    /// The slider each hand is dragging, or the button it's holding down.
    held: [Option<usize>; 2],
    was: [bool; 2],
    /// Seconds each hand has pointed at the same thing.
    rest: [f32; 2],
    /// The button whose text is showing beside it.
    pub tip: Option<usize>,
    pub dirty: bool,
}

impl Menu {
    pub fn new(size: (u32, u32)) -> Menu {
        let size = (size.0 as f32, size.1 as f32);
        Menu { size, back: [0.0, 0.0, size.0, size.1], was: [true; 2], dirty: true, ..Default::default() }
    }

    /// Call every frame. Only redraws when something is different.
    pub fn set(&mut self, items: Vec<Item>) {
        if items != self.items {
            self.items = items;
            self.dirty = true;
        }
    }

    /// Whether a point, 0 to 1 across and down, is on the part that's there.
    pub fn covers(&self, uv: Vec2) -> bool {
        self.solid(uv * Vec2::from(self.size))
    }

    fn solid(&self, p: Vec2) -> bool {
        // Whatever has slid off the edge is behind something else.
        let there = p.cmpge(Vec2::ZERO).all() && p.cmplt(Vec2::from(self.size)).all();
        there && (inside(self.back, p) || self.items.iter().any(|i| matches!(i.look, Look::Arrow(_)) && inside(i.rect, p)))
    }

    /// Call every frame for a menu that slides.
    pub fn slide(&mut self, open: bool, dt: f32) {
        let step = dt / SLIDE_SECONDS;
        self.out = (self.out + if open { step } else { -step }).clamp(0.0, 1.0);
    }

    /// `out`, but starting and stopping gently.
    pub fn eased(&self) -> f32 {
        self.out * self.out * (3.0 - 2.0 * self.out)
    }

    /// Call every frame, after `step`, for a menu with buttons that only have icons.
    pub fn wait(&mut self, dt: f32) {
        self.rest = self.rest.map(|r| r + dt);
        let waited = |h: usize| self.hover[h].filter(|i| self.rest[h] >= TIP_SECONDS && self.items.get(*i).is_some_and(|i| matches!(i.look, Look::Bare { .. })));
        let tip = waited(0).or(waited(1));
        self.dirty |= tip != self.tip;
        self.tip = tip;
    }

    pub fn holding(&self, hand: usize) -> bool {
        self.held[hand].is_some()
    }

    pub fn is_down(&self, item: usize) -> bool {
        self.held.contains(&Some(item))
    }

    fn at(&self, p: Vec2) -> Option<usize> {
        if !self.solid(p) {
            return None;
        }
        self.items.iter().position(|i| {
            let there = !matches!(i.look, Look::Choice { .. }) || inside(LIST, p);
            there && i.action.is_some() && inside(i.rect, p)
        })
    }

    pub fn step(&mut self, aim: [Option<Vec2>; 2], trigger: [bool; 2]) -> Vec<Event> {
        let mut out = Vec::new();
        for hand in 0..2 {
            let point = aim[hand].map(|uv| uv * Vec2::from(self.size));
            let over = point.and_then(|p| self.at(p));
            if over != self.hover[hand] {
                self.hover[hand] = over;
                self.rest[hand] = 0.0;
                self.dirty = true;
                if over.is_some() {
                    out.push(Event::Hover(hand));
                }
            }
            let was = std::mem::replace(&mut self.was[hand], trigger[hand]);
            if !trigger[hand] {
                self.dirty |= self.held[hand].take().is_some();
            } else if !was && over.is_some() {
                self.held[hand] = over;
                // They know what it does, so not until they come back to it.
                self.rest[hand] = f32::NEG_INFINITY;
                self.dirty = true;
                out.push(Event::Press(hand));
                let item = &self.items[over.unwrap()];
                if !matches!(item.look, Look::Slider(_)) {
                    out.extend(item.action.map(Event::Click));
                }
            }
            let Some((item, p)) = self.held[hand].and_then(|i| self.items.get(i)).zip(point) else { continue };
            if let (Look::Slider(now), Some(Action::Set(knob))) = (item.look, item.action) {
                // Whole percents, so a slightly shaky hand doesn't make it flicker.
                let to = ((p.x - item.rect[0] - SLIDER_INSET) / (item.rect[2] - SLIDER_INSET * 2.0)).clamp(0.0, 1.0);
                let to = (to * 100.0).round() / 100.0;
                if (to - now).abs() > 0.004 {
                    let (low, high) = knob.range();
                    out.push(Event::Slide(knob, low + (high - low) * to));
                }
            }
        }
        out
    }

    pub fn cancel(&mut self) {
        self.dirty |= self.hover != [None; 2] || self.held != [None; 2] || self.tip.is_some();
        (self.rest, self.tip) = ([0.0; 2], None);
        (self.hover, self.held, self.was) = ([None; 2], [None; 2], [true; 2]);
    }
}

fn inside([x, y, w, h]: [f32; 4], p: Vec2) -> bool {
    p.x >= x && p.x < x + w && p.y >= y && p.y < y + h
}

fn button(rect: [f32; 4], icon: Icon, text: &str, action: Action, lit: bool) -> Item {
    Item { rect, text: text.into(), value: String::new(), look: Look::Button { icon, lit }, action: Some(action) }
}

fn words(rect: [f32; 4], text: &str, look: Look) -> Item {
    Item { rect, text: text.into(), value: String::new(), look, action: None }
}

fn slider(rect: [f32; 4], text: &str, knob: Knob, v: f32) -> Item {
    let (low, high) = knob.range();
    Item { rect, text: text.into(), value: knob.show(v), look: Look::Slider((v - low) / (high - low)), action: Some(Action::Set(knob)) }
}

/// How far in from its ends a slider's line starts and stops.
pub const SLIDER_INSET: f32 = 24.0;
const KEYBOARD: Icon = Icon::Glyph('\u{E765}');
pub const MONITOR: Icon = Icon::Glyph('\u{E7F4}');
pub const WINDOW: Icon = Icon::Glyph('\u{E737}');

pub const WRIST: (u32, u32) = (710, 216);
pub const PANEL: (u32, u32) = (1000, 1530);
/// As wide as the settings.
pub const SOURCES: (u32, u32) = (1000, 880);
/// The part of that which scrolls. Eight rows fit.
pub const LIST: [f32; 4] = [14.0, 90.0, 972.0, 776.0];
/// From one row of the list to the next.
const ROW: f32 = 98.0;
/// How far the list goes for one notch of a mouse wheel.
pub const NOTCH: f32 = 70.0;
/// Big enough for the bar with text on its buttons. Without, it's narrower and in the middle.
pub const BAR: (u32, u32) = (1806, 178);
const BAR_EDGE: f32 = 12.0;
const BAR_GAP: f32 = 8.0;
const CURVE_WIDE: f32 = 336.0;
/// How wide each of the bar's buttons is with text, and without.
const BUTTONS: [f32; 6] = [344.0, 200.0, 200.0, 164.0, 250.0, 200.0];
const BARE: [f32; 6] = [100.0; 6];
const SLIDE_SECONDS: f32 = 0.2;
/// How long to point at a button without text before it says what it is.
const TIP_SECONDS: f32 = 1.0;
/// Not drawn, as it has an arrow instead.
pub const ARROW: &str = "Slide";

pub fn wrist(time: &str, date: &str, in_vr: &str, visible: bool, settings: &Settings, panel_open: bool) -> Vec<Item> {
    // The date and the time in VR are stacked opposite the clock, or the date's there alone.
    let timer = settings.wrist_timer;
    let mut items = vec![words([28.0, 10.0, 340.0, 80.0], time, Look::Clock), words([376.0, 14.0, 306.0, if timer { 36.0 } else { 72.0 }], date, Look::Date)];
    let (hide, show) = ((Icon::Glyph('\u{ED1A}'), "Hide"), (Icon::Glyph('\u{E890}'), "Show"));
    let buttons = [
        (if visible { hide } else { show }, Action::Toggle, false),
        ((KEYBOARD, "Keyboard"), Action::Flip(Switch::Keyboard), visible && settings.keyboard),
        ((Icon::Glyph('\u{E81D}'), "Recenter"), Action::Recenter, false),
        ((Icon::Glyph('\u{E710}'), "Add screen"), Action::AddScreen, false),
        ((Icon::Glyph('\u{E713}'), "Settings"), Action::Settings, visible && panel_open),
    ];
    for (i, ((icon, text), action, lit)) in buttons.into_iter().enumerate() {
        items.push(button([14.0 + i as f32 * 138.0, 96.0, 130.0, 106.0], icon, text, action, lit));
    }
    if timer {
        items.push(words([376.0, 50.0, 306.0, 36.0], in_vr, Look::Date));
    }
    items
}

/// The bar without its arrow tab. It's a drawer: shut, it's off the edge of the picture, behind the screen.
/// `out` is how far it's open, 0 to 1, and `text` whether its buttons have any.
pub fn bar_back(out: f32, above: bool, text: bool) -> [f32; 4] {
    const TALL: f32 = 110.0;
    // Far enough to take its outline with it.
    let shut = (1.0 - out) * (TALL + 4.0);
    let buttons = if text { BUTTONS } else { BARE };
    let wide = BAR_EDGE * 2.0 + CURVE_WIDE + buttons.iter().map(|w| BAR_GAP + w).sum::<f32>();
    [(BAR.0 as f32 - wide) / 2.0, if above { BAR.1 as f32 - TALL + shut } else { -shut }, wide, TALL]
}

pub fn bar(arc: f32, pinned: bool, keyboard: bool, out: f32, above: bool, text: bool) -> Vec<Item> {
    let [left, top, wide, tall] = bar_back(out, above, text);
    let row = |x, w| [x, top + BAR_EDGE, w, tall - BAR_EDGE * 2.0];
    // On the side away from the screen, pointing the way it'll go.
    let tab = [left + wide / 2.0 - 75.0, if above { top - 66.0 } else { top + tall }, 150.0, 66.0];
    let arrow = Look::Arrow((out + above as u8 as f32) * 180.0);
    let mut items = vec![
        Item { action: Some(Action::Flip(Switch::FullBar)), ..words(tab, ARROW, arrow) },
        slider(row(left + BAR_EDGE, CURVE_WIDE), "Curve", Knob::Arc, arc),
    ];
    let buttons = [
        (Icon::Wrap, "Wrap around me", Action::Wrap, false),
        (Icon::Glyph('\u{E77B}'), "Face me", Action::Face, false),
        (WINDOW, "Source", Action::Sources, false),
        (Icon::Glyph('\u{E718}'), "Pin", Action::Pin, pinned),
        (KEYBOARD, "Keyboard", Action::Flip(Switch::Keyboard), keyboard),
        (Icon::Glyph('\u{E711}'), "Close", Action::Close, false),
    ];
    let mut x = left + BAR_EDGE + CURVE_WIDE + BAR_GAP;
    for ((icon, name, action, lit), w) in buttons.into_iter().zip(if text { BUTTONS } else { BARE }) {
        let look = if text { Look::Button { icon, lit } } else { Look::Bare { icon, lit } };
        items.push(Item { action: Some(action), ..words(row(x, w), name, look) });
        x += w + BAR_GAP;
    }
    items
}

pub fn panel(s: &Settings) -> Vec<Item> {
    const EDGE: f32 = 14.0;
    const GAP: f32 = 8.0;
    let wide = PANEL.0 as f32 - EDGE * 2.0;
    let mut items = vec![words([EDGE + SLIDER_INSET, 14.0, 600.0, 76.0], "Settings", Look::Title)];
    let mut y = 90.0;
    let heading = |items: &mut Vec<Item>, y: &mut f32, text| {
        items.push(words([EDGE + SLIDER_INSET, *y, 600.0, 52.0], text, Look::Heading));
        *y += 52.0;
    };
    let level = |items: &mut Vec<Item>, y: &mut f32, text, knob| {
        items.push(slider([EDGE, *y, wide, 90.0], text, knob, s.knob(knob)));
        *y += 90.0 + GAP;
    };
    // Side by side if there are two.
    let switches = |items: &mut Vec<Item>, y: &mut f32, all: &[(&str, Switch)]| {
        let w = (wide - GAP * (all.len() - 1) as f32) / all.len() as f32;
        for (i, (text, switch)) in all.iter().enumerate() {
            let rect = [EDGE + i as f32 * (w + GAP), *y, w, 78.0];
            items.push(Item { action: Some(Action::Flip(*switch)), ..words(rect, text, Look::Switch(s.switch(*switch))) });
        }
        *y += 78.0 + GAP;
    };
    heading(&mut items, &mut y, "Pointing and moving");
    level(&mut items, &mut y, "Glide", Knob::Glide);
    level(&mut items, &mut y, "Keep level", Knob::Level);
    level(&mut items, &mut y, "Face me", Knob::Face);
    level(&mut items, &mut y, "Laser length", Knob::Laser);
    level(&mut items, &mut y, "Cursor size", Knob::Cursor);
    level(&mut items, &mut y, "Vibration", Knob::Buzz);
    switches(&mut items, &mut y, &[("Block game input while pointing", Switch::BlockGame)]);
    heading(&mut items, &mut y, "Screen controls");
    switches(&mut items, &mut y, &[("Text on buttons", Switch::BarText)]);
    heading(&mut items, &mut y, "Keyboard");
    level(&mut items, &mut y, "Opacity", Knob::Opacity);
    level(&mut items, &mut y, "Key sound", Knob::Sound);
    heading(&mut items, &mut y, "Wrist menu");
    level(&mut items, &mut y, "Twist range", Knob::WristAngle);
    switches(&mut items, &mut y, &[("On right hand", Switch::RightWrist), ("With screens hidden", Switch::WristWhileHidden)]);
    switches(&mut items, &mut y, &[("Show time in VR", Switch::WristTimer)]);
    items
}

/// The things a screen can show, each with whether it's showing it now, scrolled down by some pixels.
pub fn sources(all: &[(Icon, String, bool)], scroll: f32) -> Vec<Item> {
    let [left, top, wide, tall] = LIST;
    let mut items = vec![words([14.0 + SLIDER_INSET, 14.0, 600.0, 76.0], "Show on this screen", Look::Title)];
    let most = most_scroll(all.len());
    // Room for the scroll bar, if there's more than fits.
    let row = if most > 0.0 { wide - 22.0 } else { wide };
    for (i, (icon, text, lit)) in all.iter().enumerate() {
        let rect = [left, top + i as f32 * ROW - scroll, row, ROW - 8.0];
        items.push(Item { action: Some(Action::Choose(i)), ..words(rect, text, Look::Choice { icon: *icon, lit: *lit }) });
    }
    if most > 0.0 {
        let thumb = tall * tall / (tall + most);
        items.push(words([left + wide - 10.0, top + (tall - thumb) * scroll / most, 10.0, thumb], "", Look::Thumb));
    }
    items
}

/// How far down a list of this many can be scrolled.
pub fn most_scroll(rows: usize) -> f32 {
    (rows as f32 * ROW - 8.0 - LIST[3]).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choices(n: usize) -> Vec<(Icon, String, bool)> {
        (0..n).map(|i| (WINDOW, format!("Window {i}"), i == 0)).collect()
    }

    #[test]
    fn a_long_list_scrolls_to_its_end() {
        let shown = |i: &Item| i.rect[1] >= LIST[1] - 0.1 && i.rect[1] + i.rect[3] <= LIST[1] + LIST[3] + 0.1;
        assert_eq!(most_scroll(8), 0.0);
        assert!(sources(&choices(8), 0.0).iter().skip(1).all(shown), "eight fit without scrolling");
        let (top, end) = (sources(&choices(20), 0.0), sources(&choices(20), most_scroll(20)));
        assert!(shown(&top[1]) && !shown(&top[20]) && !shown(&end[1]) && shown(&end[20]));
        for thumb in [&top[21], &end[21]] {
            assert!(thumb.look == Look::Thumb && shown(thumb));
        }
    }

    #[test]
    fn rows_scrolled_out_of_sight_cannot_be_pressed() {
        // Half a row down, so the first is partly under the title.
        let mut m = ready(SOURCES, sources(&choices(20), 45.0));
        let mut press = |y: f32| {
            m.step([None; 2], [false; 2]);
            let events = m.step([Some(Vec2::new(0.5, y / SOURCES.1 as f32)), None], [true, false]);
            events.into_iter().find_map(|e| if let Event::Click(a) = e { Some(a) } else { None })
        };
        assert_eq!(press(LIST[1] - 5.0), None);
        assert_eq!(press(LIST[1] + 5.0), Some(Action::Choose(0)));
        assert_eq!(press(LIST[1] + LIST[3] + 5.0), None);
    }

    fn at(m: &Menu, i: usize, across: f32) -> Option<Vec2> {
        let [x, y, w, h] = m.items[i].rect;
        Some(Vec2::new((x + w * across) / m.size.0, (y + h / 2.0) / m.size.1))
    }
    fn ready(size: (u32, u32), items: Vec<Item>) -> Menu {
        let mut m = Menu::new(size);
        m.set(items);
        m.step([None; 2], [false; 2]);
        m
    }

    #[test]
    fn everything_fits_and_nothing_overlaps() {
        let s = Settings::default();
        for (size, items) in [(WRIST, wrist("01:23", "Tue 22 Dec", "1h 5m in VR", true, &s, false)), (SOURCES, sources(&choices(8), 0.0)), (BAR, bar(0.0, false, false, 1.0, false, true)), (BAR, bar(0.0, false, false, 1.0, true, true)), (BAR, bar(0.0, false, false, 1.0, false, false)), (PANEL, panel(&s))] {
            for (i, a) in items.iter().enumerate() {
                let [x, y, w, h] = a.rect;
                assert!(x >= 0.0 && y >= 0.0 && x + w <= size.0 as f32 && y + h <= size.1 as f32, "{}", a.text);
                for b in &items[i + 1..] {
                    let [u, v, p, q] = b.rect;
                    assert!(x + w <= u || u + p <= x || y + h <= v || v + q <= y, "{} overlaps {}", a.text, b.text);
                }
            }
        }
    }

    #[test]
    fn the_bar_is_smaller_without_text() {
        let (full, small) = (bar_back(1.0, false, true), bar_back(1.0, false, false));
        assert!(small[2] < full[2] * 0.6);
        let (a, b) = (bar(0.0, true, false, 1.0, false, true), bar(0.0, true, false, 1.0, false, false));
        assert!(a.iter().map(|i| (&i.text, i.action)).eq(b.iter().map(|i| (&i.text, i.action))), "all the same buttons");
        // Nothing to press where the longer one would be.
        let mut m = ready(BAR, b);
        m.back = small;
        assert!(m.covers(at(&m, 7, 0.5).unwrap()) && !m.covers(Vec2::new(0.1, 0.3)) && !m.covers(Vec2::new(0.9, 0.3)));
    }

    #[test]
    fn a_button_without_text_says_what_it_is_after_a_second() {
        for text in [false, true] {
            let mut m = ready(BAR, bar(0.0, false, false, 1.0, false, text));
            let mut point = |i: usize, trigger: bool, seconds: f32| {
                m.step([None, at(&m, i, 0.5)], [false, trigger]);
                m.wait(seconds);
                m.tip
            };
            assert_eq!(point(5, false, 0.9), None);
            assert_eq!(point(5, false, 0.2), (!text).then_some(5));
            assert_eq!(point(6, false, 0.9), None, "starts again on another button");
            assert_eq!(point(6, false, 0.2), (!text).then_some(6));
            assert_eq!(point(6, true, 0.1), None, "gone once it's pressed");
            assert_eq!(point(6, false, 5.0), None);
            assert_eq!(point(1, false, 5.0), None, "the slider has its text already");
            assert_eq!(point(6, false, 1.1), (!text).then_some(6));
            m.dirty = false;
            m.cancel();
            assert!(m.tip.is_none() && m.dirty);
        }
    }

    #[test]
    fn a_button_clicks_once_per_press() {
        let mut m = ready(BAR, bar(0.0, false, false, 1.0, false, true));
        let aim = [at(&m, 5, 0.5), None];
        assert_eq!(m.step(aim, [true, false]), [Event::Hover(0), Event::Press(0), Event::Click(Action::Pin)]);
        assert!(m.step(aim, [true, false]).is_empty());
        m.step(aim, [false; 2]);
        assert!(m.step(aim, [true, false]).contains(&Event::Click(Action::Pin)));
    }

    #[test]
    fn trigger_held_before_arriving_does_nothing() {
        let mut m = ready(BAR, bar(0.0, false, false, 1.0, false, true));
        m.step([None; 2], [true, false]);
        assert_eq!(m.step([at(&m, 6, 0.5), None], [true, false]), [Event::Hover(0)]);
    }

    #[test]
    fn sliders_follow_the_hand_even_past_their_ends() {
        let mut m = ready(BAR, bar(0.0, false, false, 1.0, false, true));
        assert!(m.step([at(&m, 1, 0.5), None], [true, false]).contains(&Event::Slide(Knob::Arc, 90.0)));
        assert!(m.step([at(&m, 1, 1.5), None], [true, false]).contains(&Event::Slide(Knob::Arc, 180.0)));
        assert!(m.holding(0));
        m.step([None; 2], [false; 2]);
        assert!(!m.holding(0));
    }

    #[test]
    fn the_bar_slides_out_with_its_arrow_on_the_end() {
        for above in [false, true] {
            let mut m = Menu::new(BAR);
            let set = |m: &mut Menu| {
                m.back = bar_back(m.eased(), above, true);
                m.set(bar(90.0, false, false, m.eased(), above, true));
            };
            set(&mut m);
            m.step([None; 2], [false; 2]);
            let (arrow, curve) = (at(&m, 0, 0.5), at(&m, 1, 0.5));
            assert!(m.covers(arrow.unwrap()) && !m.covers(curve.unwrap()));
            assert!(m.step([curve, None], [true, false]).is_empty(), "nothing to press while it's shut");
            m.step([arrow, None], [false; 2]);
            let flip = Event::Click(Action::Flip(Switch::FullBar));
            assert_eq!(m.step([arrow, None], [true, false]), [Event::Press(0), flip]);
            for part in [2.0, 1.0] {
                m.slide(true, SLIDE_SECONDS / part);
                set(&mut m);
                let clicks = m.step([arrow, None], [true, false]);
                assert!(!clicks.iter().any(|e| matches!(e, Event::Click(_))), "still held as things slide past");
            }
            assert!(m.out == 1.0 && m.covers(at(&m, 1, 0.5).unwrap()));
            // Now on the far side of the bar from the screen.
            let (now, row) = (at(&m, 0, 0.5).unwrap(), at(&m, 1, 0.5).unwrap());
            assert!(if above { now.y < row.y } else { now.y > row.y });
            m.step([Some(now), None], [false; 2]);
            assert!(m.step([Some(now), None], [true, false]).contains(&flip));
            m.dirty = false;
            m.slide(true, 0.01);
            set(&mut m);
            assert!(!m.dirty, "not redrawn once it's done");
        }
    }

    #[test]
    fn unchanged_contents_are_not_redrawn() {
        let mut m = ready(BAR, bar(10.0, false, false, 1.0, false, true));
        m.dirty = false;
        m.set(bar(10.0, false, false, 1.0, false, true));
        assert!(!m.dirty);
        m.set(bar(10.0, true, false, 1.0, false, true));
        assert!(m.dirty);
    }
}
