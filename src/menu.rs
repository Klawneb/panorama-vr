//! Buttons, sliders and switches: what they are and how pointing at them works. No SteamVR or Windows calls.
use crate::settings::{Gauge, Knob, Page, Part, SavedScreen, Settings, Switch};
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
    /// Go to another part of the settings.
    Page(Page),
    /// Show or hide a slider beside the button. The menu sees to it.
    Pop(Knob),
    Wrap,
    /// Turn a screen to face the viewer.
    Face,
    Pin,
    Close,
    Set(Knob),
    Flip(Switch),
    /// Move one of the bar's controls up or down the list of them.
    Arrange(Part),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Icon {
    /// From Windows' icon font.
    Glyph(char),
    Curve,
    Wrap,
    Opacity,
    Watch,
    /// An app's own, by the number `Kit::keep_picture` was given.
    Picture(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Look {
    Clock,
    /// Smaller words beside the clock, or instead of it.
    Date { right: bool },
    /// Something that's measured, with its value under its name.
    Gauge,
    Title,
    /// What the setting that was last pointed at does. The setting's name is its text, and the rest is its value.
    About,
    /// Goes to a part of the settings. Lit while that's showing.
    Page { icon: Icon, lit: bool },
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
    /// What a slider sits on when it's popped out beside a menu.
    Popup,
    Switch(bool),
    Check { icon: Icon, on: bool },
    /// Drags the item after it, and itself, up and down between the places that other handles are.
    Handle,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// Left, top, width, height in pixels.
    pub rect: [f32; 4],
    pub text: String,
    /// Shown on the right of sliders, and under the name in gauges and explanations.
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
    /// A hand has dragged something to this place in its list, counting from 0.
    Arrange(usize, Part, usize),
}

/// A row that's being moved by its handle.
#[derive(Clone, Copy)]
struct Drag {
    hand: usize,
    /// The handle.
    item: usize,
    /// How far below the top of the row it's held.
    grip: f32,
    /// Where the top of the row is now.
    top: f32,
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
    drag: Option<Drag>,
    was: [bool; 2],
    /// Seconds each hand has pointed at the same thing.
    rest: [f32; 2],
    /// The button whose text is showing beside it.
    pub tip: Option<usize>,
    /// The slider that's showing beside its button, and how many seconds it has left if nothing points at it.
    pub popup: Option<(Knob, f32)>,
    /// The last setting that was pointed at, out of those that have an explanation.
    pub about: Option<Action>,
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
        there && (inside(self.back, p) || self.items.iter().any(|i| matches!(i.look, Look::Arrow(_) | Look::Popup) && inside(i.rect, p)))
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

    /// Call every frame, after `step`, for a menu with things that come and go by themselves.
    pub fn wait(&mut self, dt: f32) {
        let action = |h: usize| self.hover[h].and_then(|i| self.items.get(i)).and_then(|i| i.action);
        self.popup = self.popup.and_then(|(knob, left)| {
            let near = self.sliding() || (0..2).any(|h| matches!(action(h), Some(Action::Pop(k) | Action::Set(k)) if k == knob));
            let left = if near { POPUP_SECONDS } else { left - dt };
            (left > 0.0).then_some((knob, left))
        });
        self.rest = self.rest.map(|r| r + dt);
        let waited = |h: usize| self.hover[h].filter(|i| self.rest[h] >= TIP_SECONDS && self.items.get(*i).is_some_and(|i| matches!(i.look, Look::Bare { .. })));
        // They'd be in the same place.
        let tip = waited(0).or(waited(1)).filter(|_| self.popup.is_none());
        self.dirty |= tip != self.tip;
        self.tip = tip;
    }

    pub fn holding(&self, hand: usize) -> bool {
        self.held[hand].is_some()
    }

    /// Whether a hand is dragging a slider.
    fn sliding(&self) -> bool {
        self.held.iter().flatten().any(|i| self.items.get(*i).is_some_and(|i| matches!(i.look, Look::Slider(_))))
    }

    pub fn is_down(&self, item: usize) -> bool {
        self.held.contains(&Some(item))
    }

    fn at(&self, p: Vec2) -> Option<usize> {
        if !self.solid(p) {
            return None;
        }
        // Later ones are drawn over earlier ones.
        self.items.iter().rposition(|i| {
            let there = !matches!(i.look, Look::Choice { .. }) || inside(LIST, p);
            there && i.action.is_some() && inside(i.rect, p)
        })
    }

    /// Whether an item is being dragged, so is drawn over the others.
    pub fn lifted(&self, item: usize) -> bool {
        self.drag.is_some_and(|d| item == d.item || item == d.item + 1)
    }

    /// Where an item is drawn, which is away from its place while it's being dragged.
    pub fn rect(&self, item: usize) -> [f32; 4] {
        let [x, y, w, h] = self.items[item].rect;
        [x, self.drag.filter(|_| self.lifted(item)).map_or(y, |d| d.top), w, h]
    }

    /// Follows the hand with what it's dragging. Gives the place that should now be its own, if that's changed.
    fn pull(&mut self, hand: usize, y: f32) -> Option<Event> {
        let drag = self.drag.as_mut().filter(|d| d.hand == hand)?;
        let Some(Item { rect, action: Some(Action::Arrange(part)), .. }) = self.items.get(drag.item) else { return None };
        let mut places: Vec<f32> = self.items.iter().filter(|i| i.look == Look::Handle).map(|i| i.rect[1]).collect();
        places.sort_by(f32::total_cmp);
        let top = (y - drag.grip).clamp(places[0], places[places.len() - 1]).round();
        self.dirty |= top != drag.top;
        drag.top = top;
        let away = |place: f32| (place - top).abs();
        let to = (0..places.len()).min_by(|a, b| away(places[*a]).total_cmp(&away(places[*b])))?;
        // Clearly nearer, so a shaky hand halfway between two doesn't keep swapping them.
        (away(places[to]) + 12.0 < away(rect[1])).then_some(Event::Arrange(hand, *part, to))
    }

    pub fn step(&mut self, aim: [Option<Vec2>; 2], trigger: [bool; 2]) -> Vec<Event> {
        let mut out = Vec::new();
        for hand in 0..2 {
            let point = aim[hand].map(|uv| uv * Vec2::from(self.size));
            // What's being dragged stays under the hand, whatever it passes.
            let dragged = self.drag.filter(|d| d.hand == hand).map(|d| d.item);
            let over = dragged.or_else(|| point.and_then(|p| self.at(p)));
            let changed = over != self.hover[hand];
            if changed {
                self.hover[hand] = over;
                self.rest[hand] = 0.0;
                self.dirty = true;
                if over.is_some() {
                    out.push(Event::Hover(hand));
                }
            }
            // A slider that's being dragged keeps its explanation, whatever else the hand passes.
            if self.held[hand].is_none() {
                let action = over.and_then(|i| self.items.get(i)).and_then(|i| i.action);
                if let Some(a) = action.filter(|a| changed && explain(*a).is_some()) {
                    self.about = Some(a);
                }
            }
            let was = std::mem::replace(&mut self.was[hand], trigger[hand]);
            let mut clicked = None;
            if !trigger[hand] {
                self.dirty |= self.held[hand].take().is_some();
                self.drag = self.drag.filter(|d| d.hand != hand);
            } else if let (false, Some(i), Some(p)) = (was, over, point) {
                let item = &self.items[i];
                if item.look == Look::Handle {
                    // One at a time.
                    if self.drag.is_some() {
                        continue;
                    }
                    self.drag = Some(Drag { hand, item: i, grip: p.y - item.rect[1], top: item.rect[1] });
                } else if !matches!(item.look, Look::Slider(_)) {
                    clicked = item.action.map(Event::Click);
                    // Using anything else puts it away, but not out of the other hand.
                    if !self.sliding() {
                        self.popup = match item.action {
                            Some(Action::Pop(k)) if self.popup.is_none_or(|p| p.0 != k) => Some((k, POPUP_SECONDS)),
                            _ => None,
                        };
                    }
                }
                if matches!(item.action, Some(Action::Page(_))) {
                    // Whatever the other hand has hold of is about to go.
                    (self.held, self.drag) = ([None; 2], None);
                }
                self.held[hand] = over;
                // They know what it does, so not until they come back to it.
                self.rest[hand] = f32::NEG_INFINITY;
                self.dirty = true;
                out.push(Event::Press(hand));
                out.extend(clicked);
            }
            if let Some(p) = point {
                out.extend(self.pull(hand, p.y));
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
        if out.iter().any(|e| matches!(e, Event::Click(Action::Page(_)))) {
            self.about = None;
        }
        out
    }

    pub fn cancel(&mut self) {
        self.dirty |= self.hover != [None; 2] || self.held != [None; 2] || self.tip.is_some();
        (self.rest, self.tip, self.popup, self.drag) = ([0.0; 2], None, None, None);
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

pub const WRIST: (u32, u32) = (710, 292);
/// How much of the height of that is for gauges. It's see-through without any.
pub const GAUGES: f32 = 76.0;
/// Tall enough for the longest page, which is the bar's controls, and an explanation under it.
pub const PANEL: (u32, u32) = (1084, 938);
/// How much of the bottom of it is for that.
const ABOUT: f32 = 144.0;
const PANEL_EDGE: f32 = 14.0;
/// How wide the list of pages is.
const PAGES: f32 = 336.0;
const COLUMN: f32 = 700.0;
/// How wide the part of a row that drags it is.
const HANDLE: f32 = 72.0;
pub const SOURCES: (u32, u32) = (1000, 880);
/// The part of that which scrolls. Eight rows fit.
pub const LIST: [f32; 4] = [14.0, 90.0, 972.0, 776.0];
/// From one row of the list to the next.
const ROW: f32 = 98.0;
/// How far the list goes for one notch of a mouse wheel.
pub const NOTCH: f32 = 70.0;
/// Big enough for the bar with every control and text on its buttons, and a slider popped out beside it. With less, it's
/// narrower and in the middle.
pub const BAR: (u32, u32) = (1902, 208);
const BAR_EDGE: f32 = 12.0;
const BAR_GAP: f32 = 8.0;
/// A popped out slider and its outline, and how far that is from the bar.
const POPUP: [f32; 2] = [440.0, 90.0];
const POPUP_GAP: f32 = 6.0;
/// How wide the bar's buttons are without text.
const BARE: f32 = 100.0;
/// The bar's never narrower than this, so its arrow tab has an edge to grow from.
const BAR_LEAST: f32 = 250.0;
const SLIDE_SECONDS: f32 = 0.2;
/// How long to point at a button without text before it says what it is.
const TIP_SECONDS: f32 = 1.0;
/// How long a popped out slider stays after it was last pointed at.
const POPUP_SECONDS: f32 = 1.0;
/// Not drawn, as it has an arrow instead.
pub const ARROW: &str = "Slide";

/// How far down the wrist menu everything starts, which leaves out the space for gauges if there aren't any.
fn above_gauges(s: &Settings) -> f32 {
    if s.gauges.contains(&true) { 0.0 } else { GAUGES }
}

/// The part of the wrist menu that's there. It loses height from the top when there's less to show above the buttons.
pub fn wrist_back(s: &Settings) -> [f32; 4] {
    let top = above_gauges(s) + match (s.wrist_time, s.wrist_date || s.wrist_timer) {
        (true, _) => 0.0,
        (false, true) => 36.0,
        (false, false) => 82.0,
    };
    [0.0, top, WRIST.0 as f32, WRIST.1 as f32 - top]
}

/// `usage` is what to show for each of `Gauge::ALL`.
pub fn wrist(time: &str, date: &str, in_vr: &str, usage: &[String; Gauge::ALL.len()], visible: bool, settings: &Settings, panel_open: bool) -> Vec<Item> {
    let (hide, show) = ((Icon::Glyph('\u{ED1A}'), "Hide"), (Icon::Glyph('\u{E890}'), "Show"));
    let buttons = [
        (if visible { hide } else { show }, Action::Toggle, false),
        ((KEYBOARD, "Keyboard"), Action::Flip(Switch::Keyboard), visible && settings.keyboard),
        ((Icon::Glyph('\u{E81D}'), "Recenter"), Action::Recenter, false),
        ((Icon::Glyph('\u{E710}'), "Add screen"), Action::AddScreen, false),
        ((Icon::Glyph('\u{E713}'), "Settings"), Action::Settings, visible && panel_open),
    ];
    // Buttons come first, so they keep their places in the list whatever's shown above them.
    let mut items = Vec::new();
    for (i, ((icon, text), action, lit)) in buttons.into_iter().enumerate() {
        items.push(button([14.0 + i as f32 * 138.0, GAUGES + 96.0, 130.0, 106.0], icon, text, action, lit));
    }
    let top = above_gauges(settings);
    let small: Vec<&str> = [(settings.wrist_date, date), (settings.wrist_timer, in_vr)].into_iter().filter(|s| s.0).map(|s| s.1).collect();
    if settings.wrist_time {
        items.push(words([28.0, top + 10.0, 340.0, 80.0], time, Look::Clock));
        // Stacked opposite the clock, or level with it if there's only one.
        for (i, text) in small.iter().enumerate() {
            let (y, h) = if small.len() > 1 { (14.0 + i as f32 * 36.0, 36.0) } else { (14.0, 72.0) };
            items.push(words([376.0, top + y, 306.0, h], text, Look::Date { right: true }));
        }
    } else {
        // One at each end of a single line.
        for (i, text) in small.iter().enumerate() {
            items.push(words([if i == 0 { 28.0 } else { 376.0 }, top + 48.0, 306.0, 40.0], text, Look::Date { right: i > 0 }));
        }
    }
    // Amounts are longer than percentages. Together they fill the width, however many there are.
    let wide = |g: Gauge| if matches!(g, Gauge::Ram | Gauge::Vram) { 1.5 } else { 1.0 };
    let shown = || Gauge::ALL.into_iter().filter(|g| settings.gauges[*g as usize]);
    let (all, mut x) = (shown().map(wide).sum::<f32>(), 28.0);
    for gauge in shown() {
        let w = (WRIST.0 as f32 - 56.0) * wide(gauge) / all;
        let (name, _, _) = gauge_name(gauge);
        items.push(Item { value: usage[gauge as usize].clone(), ..words([x, 94.0, w, 68.0], name, Look::Gauge) });
        x += w;
    }
    items
}

/// What a gauge is called on the wrist menu and in the settings, and its explanation there.
fn gauge_name(gauge: Gauge) -> (&'static str, &'static str, &'static str) {
    match gauge {
        Gauge::Cpu => ("CPU", "Show CPU usage", "Shows how busy the processor is, across all its cores, on the wrist menu."),
        Gauge::Gpu => ("GPU", "Show GPU usage", "Shows how busy the graphics card that SteamVR uses is on the wrist menu."),
        Gauge::Ram => ("RAM", "Show RAM usage", "Shows how much of the computer's memory is in use on the wrist menu."),
        Gauge::Vram => ("VRAM", "Show VRAM usage", "Shows how much of the graphics card's own memory is in use on the wrist menu."),
    }
}

/// What a control on a screen's bar looks like, and how wide it is with text.
fn describe(part: Part) -> (Icon, &'static str, f32) {
    match part {
        Part::Curve => (Icon::Curve, "Curve", 200.0),
        Part::Wrap => (Icon::Wrap, "Wrap around me", 344.0),
        Part::Opacity => (Icon::Opacity, "Opacity", 220.0),
        Part::Face => (Icon::Glyph('\u{E77B}'), "Face me", 200.0),
        Part::Source => (WINDOW, "Source", 200.0),
        Part::Pin => (Icon::Glyph('\u{E718}'), "Pin", 164.0),
        Part::Keyboard => (KEYBOARD, "Keyboard", 250.0),
        Part::Close => (Icon::Glyph('\u{E711}'), "Close", 200.0),
    }
}

/// The controls that are on, from left to right, and how wide each one is.
fn parts(s: &Settings) -> impl Iterator<Item = (Part, f32)> + '_ {
    let wide = |p| if s.bar_text { describe(p).2 } else { BARE };
    s.bar.iter().filter(|b| b.1).map(move |b| (b.0, wide(b.0)))
}

/// How wide those are together, without the edges.
fn parts_wide(s: &Settings) -> f32 {
    parts(s).map(|(_, w)| w + BAR_GAP).sum::<f32>() - BAR_GAP
}

/// Whether there's anything on screens' bars. If not, there's no need for them.
pub fn has_bar(s: &Settings) -> bool {
    parts(s).next().is_some()
}

/// The bar without its arrow tab. It's a drawer: shut, it's off the edge of the picture, behind the screen.
/// `out` is how far it's open, 0 to 1.
pub fn bar_back(s: &Settings, out: f32, above: bool) -> [f32; 4] {
    const TALL: f32 = 110.0;
    // Far enough to take its outline with it.
    let shut = (1.0 - out) * (TALL + 4.0);
    let wide = (parts_wide(s) + BAR_EDGE * 2.0).max(BAR_LEAST);
    [(BAR.0 as f32 - wide) / 2.0, if above { BAR.1 as f32 - TALL + shut } else { -shut }, wide, TALL]
}

/// `popup` is the slider that's wanted beside its button.
pub fn bar(s: &Settings, screen: &SavedScreen, keyboard: bool, popup: Option<Knob>, out: f32, above: bool) -> Vec<Item> {
    let [left, top, wide, tall] = bar_back(s, out, above);
    // On the side away from the screen, pointing the way it'll go.
    let tab = [left + wide / 2.0 - 75.0, if above { top - 66.0 } else { top + tall }, 150.0, 66.0];
    let arrow = Look::Arrow((out + above as u8 as f32) * 180.0);
    let mut items = vec![Item { action: Some(Action::Flip(Switch::FullBar)), ..words(tab, ARROW, arrow) }];
    let mut x = left + (wide - parts_wide(s)) / 2.0;
    let popup = popup.filter(|_| out >= 1.0);
    let mut slot = None;
    for (part, w) in parts(s) {
        let rect = [x, top + BAR_EDGE, w, tall - BAR_EDGE * 2.0];
        x += w + BAR_GAP;
        let (action, lit) = match part {
            Part::Curve => (Action::Pop(Knob::Arc), popup == Some(Knob::Arc)),
            Part::Opacity => (Action::Pop(Knob::Opacity), popup == Some(Knob::Opacity)),
            Part::Wrap => (Action::Wrap, false),
            Part::Face => (Action::Face, false),
            Part::Source => (Action::Sources, false),
            Part::Pin => (Action::Pin, screen.pinned),
            Part::Keyboard => (Action::Flip(Switch::Keyboard), keyboard),
            Part::Close => (Action::Close, false),
        };
        let (icon, name, _) = describe(part);
        if let (Action::Pop(knob), true) = (action, lit) {
            slot = Some((rect, name, knob));
        }
        let look = if s.bar_text { Look::Button { icon, lit } } else { Look::Bare { icon, lit } };
        items.push(Item { action: Some(action), ..words(rect, name, look) });
    }
    // Last, so it's over the arrow tab if that's in the way.
    if let Some(([x, _, w, _], name, knob)) = slot {
        let [wide, high] = POPUP;
        let x = (x + (w - wide) / 2.0).clamp(0.0, BAR.0 as f32 - wide);
        let y = if above { top - POPUP_GAP - high } else { top + tall + POPUP_GAP };
        items.push(words([x, y, wide, high], "", Look::Popup));
        items.push(slider([x + 2.0, y + 2.0, wide - 4.0, high - 4.0], name, knob, screen.knob(knob).unwrap_or(0.0)));
    }
    items
}

/// What a part of the settings is listed as.
fn page_name(page: Page) -> (Icon, &'static str) {
    match page {
        Page::Moving => (Icon::Glyph('\u{E7C2}'), "Moving"),
        Page::Pointing => (Icon::Glyph('\u{E8B0}'), "Pointing"),
        Page::Keyboard => (KEYBOARD, "Keyboard"),
        Page::Wrist => (Icon::Watch, "Wrist menu"),
        Page::Usage => (Icon::Glyph('\u{E9D9}'), "System usage"),
        Page::Bar => (MONITOR, "Screen controls"),
    }
}

/// What a setting is called and does. Short enough for two lines.
fn explain(action: Action) -> Option<(&'static str, &'static str)> {
    Some(match action {
        Action::Set(knob) => match knob {
            Knob::Glide => ("Glide", "How long things you move take to catch up with your hand and settle. Lower feels tighter, higher feels smoother."),
            Knob::Level => ("Keep level", "Things you move stay level until you tilt your hand further than this. 0 turns it off."),
            Knob::Face => ("Keep facing me", "Things you move keep facing you until you turn your hand further than this. 0 turns it off, and the top is always."),
            Knob::Laser => ("Laser length", "How far the beam reaches towards what you're pointing at before it fades out. 0 hides it."),
            Knob::Cursor => ("Cursor size", "The size of the mouse pointer at the end of your laser."),
            Knob::Buzz => ("Vibration", "How strongly the controllers buzz when you point at, press or grab things. 0 turns it off."),
            Knob::KeyOpacity => ("Opacity", "How solid the keyboard is. Lower lets you see through it."),
            Knob::Sound => ("Key sound", "How loud the click is when you press a key. 0 turns it off."),
            Knob::WristAngle => ("Twist range", "How close to facing you your wrist has to be for its menu to show. Higher makes it easier to open."),
            Knob::Arc | Knob::Width | Knob::Opacity => return None,
        },
        Action::Flip(switch) => match switch {
            Switch::BlockGame => ("Block game input while pointing", "Stops the game reacting to a controller while it's pointing at a screen, menu or keyboard."),
            Switch::RightWrist => ("Wear on right hand", "Puts the wrist menu on your right wrist instead of your left, in its usual place."),
            Switch::WristWhileHidden => ("Show when screens are hidden", "Lets you open the wrist menu while your screens are hidden."),
            Switch::WristTime => ("Show time", "Shows the time on the wrist menu."),
            Switch::WristDate => ("Show date", "Shows the day and date on the wrist menu."),
            Switch::WristTimer => ("Show time in VR", "Shows how long SteamVR has been running on the wrist menu."),
            Switch::Shows(gauge) => {
                let (_, name, text) = gauge_name(gauge);
                (name, text)
            }
            Switch::BarText => ("Text on buttons", "Names the buttons on each screen's bar. Off leaves just icons, which name themselves when you point at one for a second."),
            Switch::Has(part) => (describe(part).1, match part {
                Part::Curve => "Has a slider for how much the screen bends.",
                Part::Wrap => "Curves the screen to match how far away it is, so every part of it is the same distance from you.",
                Part::Opacity => "Has a slider for how solid the screen is.",
                Part::Face => "Turns the screen towards you, and levels it, without moving it.",
                Part::Source => "Picks which monitor or window the screen shows.",
                Part::Pin => "Keeps the screen up when you hide the others. You can't click on it until they're back.",
                Part::Keyboard => "Opens and closes the keyboard.",
                Part::Close => "Removes the screen.",
            }),
            Switch::Keyboard | Switch::FullBar => return None,
        },
        Action::Arrange(_) => ("Order", "Drag up or down to move this button. The top one is furthest left on the bar."),
        _ => return None,
    })
}

/// A list of pages down the left, and what's on the open one beside it. Every control keeps its place in the list this
/// gives, wherever it's moved to on the page, so a hand that's dragging one keeps hold of it. `about` is what to explain
/// underneath.
pub fn panel(s: &Settings, about: Option<Action>) -> Vec<Item> {
    const GAP: f32 = 8.0;
    const TALL: f32 = 78.0;
    let mut items = vec![words([PANEL_EDGE + SLIDER_INSET, PANEL_EDGE, PAGES - SLIDER_INSET, 76.0], "Settings", Look::Title)];
    for (i, page) in Page::ALL.into_iter().enumerate() {
        let (icon, name) = page_name(page);
        let rect = [PANEL_EDGE, PANEL_EDGE + (i + 1) as f32 * (TALL + GAP), PAGES, TALL];
        items.push(Item { action: Some(Action::Page(page)), ..words(rect, name, Look::Page { icon, lit: page == s.page }) });
    }
    let (x, mut y) = (PANEL.0 as f32 - PANEL_EDGE - COLUMN, PANEL_EDGE);
    let mut level = |y: &mut f32, text, knob| {
        items.push(slider([x, *y, COLUMN, 90.0], text, knob, s.knob(knob)));
        *y += 90.0 + GAP;
    };
    match s.page {
        Page::Moving => {
            level(&mut y, "Glide", Knob::Glide);
            level(&mut y, "Keep level", Knob::Level);
            level(&mut y, "Keep facing me", Knob::Face);
        }
        Page::Pointing => {
            level(&mut y, "Laser length", Knob::Laser);
            level(&mut y, "Cursor size", Knob::Cursor);
            level(&mut y, "Vibration", Knob::Buzz);
        }
        Page::Keyboard => {
            level(&mut y, "Opacity", Knob::KeyOpacity);
            level(&mut y, "Key sound", Knob::Sound);
        }
        Page::Wrist => level(&mut y, "Twist range", Knob::WristAngle),
        Page::Usage | Page::Bar => {}
    }
    let switches: &[(&str, Switch)] = match s.page {
        Page::Moving | Page::Keyboard => &[],
        Page::Pointing => &[("Block game input while pointing", Switch::BlockGame)],
        Page::Wrist => &[
            ("Wear on right hand", Switch::RightWrist),
            ("Show when screens are hidden", Switch::WristWhileHidden),
            ("Show time", Switch::WristTime),
            ("Show date", Switch::WristDate),
            ("Show time in VR", Switch::WristTimer),
        ],
        Page::Usage => &Gauge::ALL.map(|g| (gauge_name(g).1, Switch::Shows(g))),
        Page::Bar => &[("Text on buttons", Switch::BarText)],
    };
    for (text, switch) in switches {
        let look = Look::Switch(s.switch(*switch));
        items.push(Item { action: Some(Action::Flip(*switch)), ..words([x, y, COLUMN, TALL], text, look) });
        y += TALL + GAP;
    }
    for part in Part::ALL.into_iter().filter(|_| s.page == Page::Bar) {
        let (icon, name, _) = describe(part);
        let row = s.bar.iter().position(|b| b.0 == part).unwrap_or(0);
        let on = s.switch(Switch::Has(part));
        let y = y + row as f32 * (TALL + GAP);
        items.push(Item { action: Some(Action::Arrange(part)), ..words([x, y, HANDLE, TALL], &format!("Move {name}"), Look::Handle) });
        let rest = [x + HANDLE + GAP, y, COLUMN - HANDLE - GAP, TALL];
        items.push(Item { action: Some(Action::Flip(Switch::Has(part))), ..words(rest, name, Look::Check { icon, on }) });
    }
    if let Some((name, text)) = about.and_then(explain) {
        let rect = [PANEL_EDGE + SLIDER_INSET, PANEL.1 as f32 - ABOUT, PANEL.0 as f32 - (PANEL_EDGE + SLIDER_INSET) * 2.0, ABOUT - PANEL_EDGE];
        items.push(Item { value: text.into(), ..words(rect, name, Look::About) });
    }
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

    fn on_page(page: Page) -> Settings {
        Settings { page, ..Default::default() }
    }
    fn with_text(bar_text: bool) -> Settings {
        Settings { bar_text, ..Default::default() }
    }
    fn screen(arc: f32, pinned: bool) -> SavedScreen {
        SavedScreen { arc, pinned, opacity: 0.55, ..SavedScreen::new(1) }
    }
    /// The bar with every control.
    fn full(arc: f32, pinned: bool, out: f32, above: bool, text: bool) -> Vec<Item> {
        bar(&with_text(text), &screen(arc, pinned), false, None, out, above)
    }
    /// The same with the curve slider showing.
    fn popped(arc: f32, above: bool, text: bool) -> Vec<Item> {
        bar(&with_text(text), &screen(arc, false), false, Some(Knob::Arc), 1.0, above)
    }

    fn usage() -> [String; 4] {
        ["23%", "87%", "38.2 / 64 GB", "10.4 / 16 GB"].map(String::from)
    }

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
        let pages = Page::ALL.map(|p| (PANEL, panel(&on_page(p), Some(Action::Set(Knob::Glide)))));
        let rest = [(WRIST, wrist("01:23", "Tue 22 Dec", "1h 5m in VR", &usage(), true, &s, false)), (SOURCES, sources(&choices(8), 0.0)), (BAR, full(0.0, false, 1.0, false, true)), (BAR, full(0.0, false, 1.0, true, true)), (BAR, full(0.0, false, 1.0, false, false))];
        for (size, items) in rest.into_iter().chain(pages) {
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
    fn the_wrist_menu_shows_what_is_chosen() {
        let texts = ["01:23", "Tue 22 Dec", "1h 5m in VR"];
        for n in 0..128 {
            let on = [n & 1 != 0, n & 2 != 0, n & 4 != 0];
            let s = Settings { wrist_time: on[0], wrist_date: on[1], wrist_timer: on[2], gauges: [8, 16, 32, 64].map(|bit| n & bit != 0), ..Default::default() };
            let items = wrist(texts[0], texts[1], texts[2], &usage(), true, &s, false);
            assert_eq!(texts.map(|t| items.iter().any(|i| i.text == t)), on);
            assert_eq!(["CPU", "GPU", "RAM", "VRAM"].map(|t| items.iter().any(|i| i.text == t)), s.gauges);
            assert!(items.iter().filter(|i| i.look == Look::Gauge).all(|i| usage().contains(&i.value)));
            assert!(items[..5].iter().all(|i| i.action.is_some()) && items.len() == 5 + on.iter().chain(&s.gauges).filter(|o| **o).count());
            let [_, top, _, tall] = wrist_back(&s);
            assert_eq!(top + tall, WRIST.1 as f32);
            for (i, a) in items.iter().enumerate() {
                let [x, y, w, h] = a.rect;
                assert!(y >= top && y + h <= top + tall, "{} is on it", a.text);
                for b in &items[i + 1..] {
                    let [u, v, p, q] = b.rect;
                    assert!(x + w <= u || u + p <= x || y + h <= v || v + q <= y, "{} overlaps {}", a.text, b.text);
                }
            }
        }
    }

    #[test]
    fn the_bar_is_smaller_without_text() {
        let (large, small) = (bar_back(&with_text(true), 1.0, false), bar_back(&with_text(false), 1.0, false));
        assert!(small[2] < large[2] * 0.6);
        let (a, b) = (full(0.0, true, 1.0, false, true), full(0.0, true, 1.0, false, false));
        assert!(a.iter().map(|i| (&i.text, i.action)).eq(b.iter().map(|i| (&i.text, i.action))), "all the same buttons");
        // Nothing to press where the longer one would be.
        let mut m = ready(BAR, b);
        m.back = small;
        assert!(m.covers(at(&m, 7, 0.5).unwrap()) && !m.covers(Vec2::new(0.1, 0.3)) && !m.covers(Vec2::new(0.9, 0.3)));
    }

    #[test]
    fn the_bar_has_the_chosen_controls_in_order() {
        let names = |s: &Settings| bar(s, &screen(0.0, false), false, None, 1.0, false).iter().skip(1).map(|i| i.text.clone()).collect::<Vec<_>>();
        for text in [true, false] {
            let mut s = with_text(text);
            s.bar.iter_mut().for_each(|b| b.1 = matches!(b.0, Part::Curve | Part::Pin | Part::Close));
            s.arrange(Part::Close, 0);
            assert_eq!(names(&s), ["Close", "Curve", "Pin"]);
            for alone in Part::ALL {
                s.bar.iter_mut().for_each(|b| b.1 = b.0 == alone);
                let [left, _, wide, _] = bar_back(&s, 1.0, false);
                let items = bar(&s, &screen(0.0, false), false, None, 1.0, false);
                assert!(has_bar(&s) && items.len() == 2);
                for i in items {
                    let (a, b) = (i.rect[0] - left, left + wide - i.rect[0] - i.rect[2]);
                    assert!(a >= BAR_EDGE && (a - b).abs() < 0.01, "{} in the middle", i.text);
                }
            }
            s.bar.iter_mut().for_each(|b| b.1 = false);
            assert!(!has_bar(&s));
        }
    }

    #[test]
    fn dragging_a_handle_moves_its_row() {
        let mut s = on_page(Page::Bar);
        let mut m = ready(PANEL, panel(&s, None));
        let find = |m: &Menu, text: &str| m.items.iter().position(|i| i.text == text).unwrap();
        let (wrap, close) = (find(&m, "Move Wrap around me"), find(&m, "Move Close"));
        let spot = |m: &Menu, i: usize, down: f32| at(m, i, 0.5).map(|p| p + Vec2::new(0.0, down / m.size.1));
        let pitch = m.items[find(&m, "Move Opacity")].rect[1] - m.items[wrap].rect[1];
        let start = spot(&m, wrap, 0.0).unwrap();
        let below = |rows: f32| Some(start + Vec2::new(0.0, rows * pitch / PANEL.1 as f32));

        assert_eq!(m.step([below(0.0), None], [true, false]), [Event::Hover(0), Event::Press(0)], "no click");
        assert!(m.lifted(wrap) && m.lifted(wrap + 1) && !m.lifted(wrap + 2));
        assert!(m.step([below(0.5), None], [true, false]).is_empty(), "not until it's clearly nearer the next");
        assert_eq!(m.rect(wrap)[1], m.rect(wrap + 1)[1]);
        assert!((m.rect(wrap)[1] - m.items[wrap].rect[1] - pitch / 2.0).abs() < 1.0, "follows the hand");
        for (rows, to) in [(0.7, 2), (2.1, 3), (50.0, 7), (-50.0, 0), (0.0, 1), (3.0, 4)] {
            assert_eq!(m.step([below(rows), None], [true, false]), [Event::Arrange(0, Part::Wrap, to)]);
            s.arrange(Part::Wrap, to);
            m.set(panel(&s, None));
            assert_eq!(s.bar[to].0, Part::Wrap);
            assert!(m.step([below(rows), None], [true, false]).is_empty(), "settled");
        }
        // The other hand can't drag one too, and losing the panel for a moment doesn't drop it.
        let other = spot(&m, close, 0.0);
        assert_eq!(m.step([None, other], [true, true]), [Event::Hover(1)]);
        assert!(m.lifted(wrap) && !m.lifted(close));
        m.step([below(3.0), None], [false; 2]);
        assert!(!m.lifted(wrap) && m.rect(wrap) == m.items[wrap].rect);
    }

    #[test]
    fn ticking_a_control_is_a_click() {
        let mut m = ready(PANEL, panel(&on_page(Page::Bar), None));
        let pin = m.items.iter().position(|i| i.text == "Pin").unwrap();
        let events = m.step([at(&m, pin, 0.5), None], [true, false]);
        assert!(events.contains(&Event::Click(Action::Flip(Switch::Has(Part::Pin)))));
    }

    #[test]
    fn every_setting_is_on_one_page() {
        let all: Vec<Action> = Page::ALL.into_iter().flat_map(|p| panel(&on_page(p), None)).filter_map(|i| i.action).filter(|a| !matches!(a, Action::Page(_))).collect();
        assert!(all.iter().enumerate().all(|(i, a)| !all[..i].contains(a)), "none twice");
        // Sliders, switches, then a handle and a checkbox for each of the bar's controls.
        assert_eq!(all.len(), 9 + 11 + Part::ALL.len() * 2);
    }

    #[test]
    fn every_setting_is_explained_by_its_own_name() {
        for i in Page::ALL.into_iter().flat_map(|p| panel(&on_page(p), None)) {
            let Some(action) = i.action.filter(|a| !matches!(a, Action::Page(_))) else { continue };
            let (name, _) = explain(action).unwrap_or_else(|| panic!("{} isn't explained", i.text));
            assert!(name == i.text || i.look == Look::Handle, "{name} is called {}", i.text);
        }
    }

    #[test]
    fn explanations_stay_until_something_else_is_pointed_at() {
        let s = on_page(Page::Moving);
        let mut m = ready(PANEL, panel(&s, None));
        let spot = |m: &Menu, text: &str| at(m, m.items.iter().position(|i| i.text == text).unwrap(), 0.5);
        let (glide, level, page) = (spot(&m, "Glide"), spot(&m, "Keep level"), spot(&m, "Pointing"));
        let mut go = |p: Option<Vec2>, down: bool| {
            m.step([p, None], [down, false]);
            m.set(panel(&s, m.about));
            m.items.last().filter(|i| i.look == Look::About).map(|i| i.text.clone())
        };
        assert_eq!(go(None, false), None);
        for p in [glide, None, page] {
            assert_eq!(go(p, false).as_deref(), Some("Glide"));
        }
        assert_eq!(go(level, false).as_deref(), Some("Keep level"));
        assert_eq!(go(level, true).as_deref(), Some("Keep level"));
        assert_eq!(go(glide, true).as_deref(), Some("Keep level"), "still dragging that one");
        go(page, false);
        assert_eq!(go(page, true), None, "a new page starts without one");
    }

    #[test]
    fn changing_page_takes_things_out_of_the_other_hand() {
        let find = |m: &Menu, text: &str| m.items.iter().position(|i| i.text == text).unwrap();
        for (page, held) in [(Page::Moving, "Glide"), (Page::Bar, "Move Pin")] {
            for hand in 0..2 {
                let mut m = ready(PANEL, panel(&on_page(page), None));
                let both = |a, b| if hand == 0 { [a, b] } else { [b, a] };
                let (thing, to) = (at(&m, find(&m, held), 0.5), at(&m, find(&m, "Pointing"), 0.5));
                m.step(both(thing, to), [hand == 0, hand == 1]);
                assert!(m.holding(hand));
                assert!(m.step(both(thing, to), [true; 2]).contains(&Event::Click(Action::Page(Page::Pointing))));
                m.set(panel(&on_page(Page::Pointing), None));
                let far = thing.map(|p| p + Vec2::new(0.1, 0.0));
                let events = m.step(both(far, to), [true; 2]);
                assert!(!m.holding(hand) && events.iter().all(|e| matches!(e, Event::Hover(_))), "{events:?}");
                assert!((0..m.items.len()).all(|i| !m.lifted(i)));
            }
        }
    }

    #[test]
    fn a_button_without_text_says_what_it_is_after_a_second() {
        for text in [false, true] {
            let mut m = ready(BAR, full(0.0, false, 1.0, false, text));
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
            assert_eq!(point(1, false, 0.1), None);
            assert_eq!(point(6, false, 1.1), (!text).then_some(6));
            m.dirty = false;
            m.cancel();
            assert!(m.tip.is_none() && m.dirty);
        }
    }

    #[test]
    fn a_button_clicks_once_per_press() {
        let mut m = ready(BAR, full(0.0, false, 1.0, false, true));
        let aim = [at(&m, 6, 0.5), None];
        assert_eq!(m.step(aim, [true, false]), [Event::Hover(0), Event::Press(0), Event::Click(Action::Pin)]);
        assert!(m.step(aim, [true, false]).is_empty());
        m.step(aim, [false; 2]);
        assert!(m.step(aim, [true, false]).contains(&Event::Click(Action::Pin)));
    }

    #[test]
    fn trigger_held_before_arriving_does_nothing() {
        let mut m = ready(BAR, full(0.0, false, 1.0, false, true));
        m.step([None; 2], [true, false]);
        assert_eq!(m.step([at(&m, 6, 0.5), None], [true, false]), [Event::Hover(0)]);
    }

    #[test]
    fn sliders_follow_the_hand_even_past_their_ends() {
        let mut m = ready(BAR, popped(0.0, false, true));
        let i = m.items.len() - 1;
        assert!(m.step([at(&m, i, 0.5), None], [true, false]).contains(&Event::Slide(Knob::Arc, 90.0)));
        assert!(m.step([at(&m, i, 1.5), None], [true, false]).contains(&Event::Slide(Knob::Arc, 180.0)));
        assert!(m.holding(0));
        m.step([None; 2], [false; 2]);
        assert!(!m.holding(0));
    }

    #[test]
    fn sliders_fit_wherever_their_buttons_are() {
        for n in 0..Part::ALL.len() * 8 {
            let (text, above, place) = (n % 2 == 0, n / 2 % 2 == 0, n / 8);
            let (part, knob) = if n / 4 % 2 == 0 { (Part::Curve, Knob::Arc) } else { (Part::Opacity, Knob::Opacity) };
            let mut s = with_text(text);
            s.arrange(part, place);
            let mut m = ready(BAR, bar(&s, &screen(90.0, false), false, Some(knob), 1.0, above));
            m.back = bar_back(&s, 1.0, above);
            let n = m.items.len();
            assert_eq!((n, m.items[n - 2].look), (11, Look::Popup));
            assert!(matches!(m.items[n - 1].look, Look::Slider(v) if (v - 0.5).abs() < 0.001) && m.items[n - 1].action == Some(Action::Set(knob)));
            assert_eq!(m.items[n - 1].text, m.items[place + 1].text);
            let [x, y, w, h] = m.items[n - 2].rect;
            assert!(x >= 0.0 && y >= 0.0 && x + w <= m.size.0 && y + h <= m.size.1);
            assert!(if above { y + h < m.back[1] } else { y > m.back[1] + m.back[3] }, "on the side away from the screen");
            for across in [0.01, 0.5, 0.99] {
                let p = at(&m, n - 1, across).unwrap();
                assert!(m.covers(p));
                assert_eq!(m.at(p * Vec2::from(m.size)), Some(n - 1), "over the arrow tab");
            }
            assert_eq!(bar(&s, &screen(0.0, false), false, Some(knob), 0.9, above).len(), 9, "not while the bar's moving");
            s.bar[place].1 = false;
            assert_eq!(bar(&s, &screen(0.0, false), false, Some(knob), 1.0, above).len(), 8);
        }
    }

    #[test]
    fn sliders_come_and_go() {
        const CURVE: Option<usize> = Some(1);
        const OPACITY: Option<usize> = Some(3);
        const PIN: Option<usize> = Some(6);
        const SLIDER: Option<usize> = Some(10);
        // Points hands at things, with the trigger or without, then lets time pass. Gives whether it's showing.
        fn frame(m: &mut Menu, on: [Option<usize>; 2], trigger: [bool; 2], seconds: f32) -> bool {
            m.step(on.map(|i| i.and_then(|i| at(m, i, 0.5))), trigger);
            m.wait(seconds);
            m.back = bar_back(&with_text(false), 1.0, false);
            m.set(bar(&with_text(false), &screen(90.0, false), false, m.popup.map(|p| p.0), 1.0, false));
            m.items.len() == 11
        }
        fn press(m: &mut Menu, i: Option<usize>) -> bool {
            frame(m, [i, None], [true, false], 0.01);
            frame(m, [i, None], [false; 2], 0.01)
        }
        let mut m = ready(BAR, full(90.0, false, 1.0, false, false));
        assert!(!frame(&mut m, [CURVE, None], [false; 2], 0.5), "pointing isn't enough");
        assert!(press(&mut m, CURVE) && !press(&mut m, CURVE), "one press shows it, another puts it away");

        assert!(press(&mut m, CURVE));
        assert!(frame(&mut m, [CURVE, None], [false; 2], 5.0) && m.tip.is_none(), "stays while pointed at");
        assert!(frame(&mut m, [None; 2], [false; 2], 0.6), "time to cross the gap");
        assert!(frame(&mut m, [SLIDER, None], [false; 2], 5.0));
        assert!(frame(&mut m, [None; 2], [false; 2], 0.6));
        assert!(!frame(&mut m, [None; 2], [false; 2], 0.6), "goes by itself");
        assert!(!frame(&mut m, [CURVE, None], [false; 2], 0.1), "and doesn't come back by itself");

        assert!(press(&mut m, CURVE) && !press(&mut m, PIN), "using something else puts it away");

        assert!(press(&mut m, CURVE) && press(&mut m, OPACITY), "one takes over from the other");
        assert_eq!(m.items[10].action, Some(Action::Set(Knob::Opacity)));
        assert!(!frame(&mut m, [CURVE, None], [false; 2], 1.1), "the other's button doesn't keep it");
        assert!(press(&mut m, OPACITY) && !press(&mut m, OPACITY));

        // Not out of the hand that's dragging it, wherever that goes and whatever the other one does.
        assert!(press(&mut m, CURVE) && frame(&mut m, [SLIDER, None], [true, false], 0.1));
        assert!(frame(&mut m, [None; 2], [true, false], 5.0));
        for other in [PIN, CURVE, OPACITY] {
            assert!(frame(&mut m, [SLIDER, other], [true, true], 0.1));
            assert!(frame(&mut m, [SLIDER, other], [true, false], 0.1));
        }
        assert!(frame(&mut m, [None; 2], [false; 2], 0.6) && !frame(&mut m, [None; 2], [false; 2], 0.6));

        assert!(press(&mut m, CURVE));
        m.cancel();
        assert!(!frame(&mut m, [None; 2], [false; 2], 0.0), "gone when the bar comes back");
    }

    #[test]
    fn the_bar_slides_out_with_its_arrow_on_the_end() {
        for above in [false, true] {
            let mut m = Menu::new(BAR);
            let set = |m: &mut Menu| {
                m.back = bar_back(&with_text(true), m.eased(), above);
                m.set(full(90.0, false, m.eased(), above, true));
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
        let mut m = ready(BAR, full(10.0, false, 1.0, false, true));
        m.dirty = false;
        m.set(full(10.0, false, 1.0, false, true));
        assert!(!m.dirty);
        m.set(full(10.0, true, 1.0, false, true));
        assert!(m.dirty);
    }
}
