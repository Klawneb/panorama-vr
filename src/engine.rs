//! The part that runs once per headset frame: reads controllers, moves things, passes clicks to where they belong.
use crate::capture;
use crate::clock;
use crate::cursor::{Cursors, Pointer};
use crate::floating::{linger, Panel, Tab, PANEL_WIDTHS};
use crate::input::Input;
use crate::interact::{share_sticks, Effect, Hand, Hit, Interaction, Pose, Upright};
use crate::laser::{End, Laser};
use crate::menu::{self, Action, Event};
use crate::monitor::{self, Monitor};
use crate::mouse;
use crate::paint::{Kit, KEYBOARD};
use crate::screen::{self, Screen};
use crate::settings::{Knob, SavedScreen, Settings, Switch, MAX_ARC, WRIST_WIDTHS};
use crate::stats::{self, Stats};
use crate::typing::{self, Feel, Typing};
use crate::vr::{self, Result, Vr};
use crate::wrist;
use glam::{Quat, Vec2, Vec3};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Direct3D11::ID3D11Device;

/// Between looks at the controllers while nothing's being used. Asking SteamVR about them is most of what we cost.
const RESTING_POLL: Duration = Duration::from_millis(30);
/// How long after the last use to go on running at the headset's rate. Outlasts glides, fades and bars going away.
const REST_AFTER: i64 = 15_000_000;
/// Between checks for SteamVR closing, which is slow to ask.
const QUIT_CHECK: i64 = 2_500_000;
const KEYBOARD_ASPECT: f32 = KEYBOARD.0 as f32 / KEYBOARD.1 as f32;

/// From the control window.
pub enum Command {
    Set(Knob, f32),
    Switch(Switch, bool),
    Do(Action),
    ResetWrist,
}

/// For the control window to show.
#[derive(Clone, PartialEq)]
pub struct View {
    pub settings: Settings,
    pub visible: bool,
    /// The screen that curve and size are for.
    pub focus: usize,
}

impl View {
    pub fn knob(&self, k: Knob) -> f32 {
        match (k, self.settings.screens.get(self.focus)) {
            (Knob::Arc, Some(s)) => s.arc,
            (Knob::Width, Some(s)) => s.width,
            _ => self.settings.knob(k),
        }
    }
}

/// Things a hand can point at.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Target {
    Screen(usize),
    Bar(usize),
    Keyboard,
    KeyboardTab,
    Panel,
    PanelTab,
    Wrist,
}

impl Target {
    /// Matches the overlays' sort orders, so what's drawn on top is what gets pointed at.
    fn layer(self) -> u32 {
        match self {
            Target::Screen(_) => 0,
            Target::Wrist => 2,
            _ => 1,
        }
    }
}

fn topmost(from: Vec3, all: impl Iterator<Item = (Target, Hit)>) -> Option<(Target, Hit)> {
    let key = |(t, h): &(Target, Hit)| (-(t.layer() as f32), from.distance_squared(h.point));
    all.min_by(|a, b| key(a).partial_cmp(&key(b)).unwrap_or(std::cmp::Ordering::Equal))
}

/// Where the viewer is and what their hands are doing.
#[derive(Clone, Copy, Default)]
struct Body {
    head: Option<Pose>,
    /// Device number and position of each controller.
    controllers: [Option<(u32, Pose)>; 2],
    hands: [Hand; 2],
    toggled: bool,
}

pub struct Engine {
    vr: Vr,
    /// None in a rehearsal, whose hands can point but have no buttons.
    input: Option<Input>,
    body: Body,
    device: ID3D11Device,
    kit: Rc<Kit>,
    /// One for each of `settings.screens`, in the same order.
    screens: Vec<Screen>,
    focus: usize,
    lasers: [Laser; 2],
    cursors: Cursors,
    typing: Typing,
    typing_tab: Tab,
    /// The settings panel, while it's open.
    panel: Option<(Panel, Tab)>,
    wrist: Panel,
    wrist_alpha: f32,
    wrist_shows: bool,
    /// Time, date, time in VR, and when they were read.
    clock: (String, String, String, i64),
    in_vr_since: Instant,
    stats: Arc<Mutex<Stats>>,
    settings: Settings,
    /// The viewer's position and heading when screens were last opened. Places are saved relative to it.
    anchor: Pose,
    /// Whether `anchor` has been set since screens were last opened.
    placed: bool,
    pointing: [bool; 2],
    pressed: [[bool; 3]; 2],
    /// Mouse buttons we're holding down.
    mouse: [bool; 3],
    visible: bool,
    /// What a rehearsal would have done with the mouse.
    sent: Vec<Effect>,
}

fn buzz(input: &Option<Input>, hand: usize, strength: f32) {
    if let Some(i) = input {
        i.buzz(hand, strength);
    }
}

impl Engine {
    /// `settings` needs at least one screen.
    pub fn new(vr: Vr, settings: Settings, stats: Arc<Mutex<Stats>>) -> Result<Engine> {
        let text = |e: windows::core::Error| e.to_string();
        let device = capture::create_device(vr.adapter_index()).map_err(text)?;
        let kit = Kit::new(&device).map_err(text)?;
        let screens = settings.screens.iter().map(|s| Screen::new(&vr, &kit, s, settings.glide)).collect::<Result<Vec<_>>>()?;
        let mut wrist = Panel::new(&vr, &kit, "panorama.wrist", menu::WRIST, 2)?;
        wrist.mover.widths = WRIST_WIDTHS;
        let mut engine = Engine {
            vr,
            input: if vr.ghost { None } else { Some(Input::new(vr)?) },
            body: Body::default(),
            screens,
            focus: 0,
            lasers: [Laser::new(&vr, &device, "left", settings.laser)?, Laser::new(&vr, &device, "right", settings.laser)?],
            cursors: Cursors::new(&device),
            typing: Typing::new(&vr, &kit, "panorama.keyboard", settings.glide)?,
            typing_tab: Tab::new(&vr, &kit, "panorama.keyboard.close")?,
            panel: None,
            wrist,
            wrist_alpha: 0.0,
            wrist_shows: false,
            clock: Default::default(),
            in_vr_since: clock::vr_started(),
            device,
            kit,
            stats,
            settings,
            anchor: Pose { pos: Vec3::new(0.0, 1.5, 0.0), rot: Quat::IDENTITY },
            placed: false,
            pointing: [false; 2],
            pressed: [[true; 3]; 2],
            mouse: [false; 3],
            visible: false,
            sent: Vec::new(),
        };
        engine.set(Knob::Glide, engine.settings.glide)?;
        engine.reset_wrist();
        Ok(engine)
    }

    pub fn view(&self) -> View {
        View { settings: self.settings.clone(), visible: self.visible, focus: self.focus }
    }

    /// Runs until SteamVR or the control window closes. `changed` hears about every new `View`.
    pub fn run(mut self, commands: Receiver<Command>, changed: impl Fn(View)) -> Result<()> {
        self.show()?;
        self.listen(commands, changed)?;
        self.stop_interacting()?;
        self.hide()
    }

    fn listen(&mut self, commands: Receiver<Command>, changed: impl Fn(View)) -> Result<()> {
        let mut seen = self.view();
        changed(seen.clone());
        let start = stats::now();
        let (mut last, mut checked, mut asked, mut used) = (start, start, start, start);
        loop {
            // New pictures of the desktop don't wait for this loop, so it can rest while they're only being watched.
            let busy = last - used < REST_AFTER;
            let paced = busy && self.vr.wait_frame();
            if !paced {
                std::thread::sleep(if busy { Duration::from_millis(8) } else { RESTING_POLL });
            }
            let now = stats::now();
            if now - asked > QUIT_CHECK {
                asked = now;
                if self.vr.quitting() {
                    return Ok(());
                }
            }
            let dt = ((now - last) as f32 / 1e7).clamp(0.0, 0.1);
            last = now;
            if now - checked > 10_000_000 {
                checked = now;
                if let Err(e) = self.follow_monitors() {
                    crate::log::note(e);
                }
                if self.typing.open {
                    self.typing.relabel();
                }
            }
            loop {
                match commands.try_recv() {
                    Ok(c) => self.command(c)?,
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return Ok(()),
                }
            }
            self.frame(dt)?;
            if self.in_use() {
                used = now;
            }
            if self.settings != seen.settings || self.visible != seen.visible || self.focus != seen.focus {
                seen = self.view();
                changed(seen.clone());
            }
        }
    }

    /// Whether anything's being pointed at, held or shown on the wrist.
    fn in_use(&self) -> bool {
        self.wrist.shown || self.pointing.contains(&true) || (0..2).any(|h| self.kept_by(h).is_some())
    }

    fn frame(&mut self, dt: f32) -> Result<()> {
        let holding = [0, 1].map(|h| self.holds(h));
        // Either stick moves what's held, so the game shouldn't see the free one either.
        let block = self.pointing.map(|p| (p || holding.contains(&true)) && self.settings.block);
        if let Some(input) = &mut self.input {
            input.update(self.visible || self.wrist.shown, block);
            self.body.toggled = input.toggled();
        }
        if self.body.toggled {
            self.toggle()?;
        }
        if !self.visible && !self.settings.wrist_while_hidden && !self.wrist.shown {
            return Ok(());
        }
        // Tests set their own.
        if !cfg!(test) {
            (self.body.head, self.body.controllers) = self.vr.tracked();
        }
        let Some(head) = self.body.head else { return Ok(()) };
        if self.visible && !self.placed {
            self.recenter(&head, false)?;
        }
        if !self.vr.ghost && self.vr.dashboard_open() {
            return self.stop_interacting();
        }
        let worn = self.settings.right_wrist as usize;
        let wearer = self.show_wrist(dt, &head, self.body.controllers[worn])?;
        if !self.visible && !self.wrist.shown {
            self.pointing = [false; 2];
            return self.hide_lasers();
        }

        if let Some(input) = &mut self.input {
            self.body.hands = [input.hand(0), input.hand(1)];
        } else if !cfg!(test) {
            self.body.hands = self.body.controllers.map(|c| Hand { pose: c.map(|c| c.1), ..Default::default() });
        }
        let mut hands = self.body.hands;
        share_sticks(&mut hands, holding);
        let upright = Upright { up: vr::head_up(&head), within: self.settings.level };
        let mut on: [Option<(Target, Option<Hit>)>; 2] = [None; 2];
        for i in 0..2 {
            let Some(pose) = hands[i].pose else { continue };
            // The menu can't be used by the hand it's on.
            let wearer = wearer.filter(|_| i != worn);
            on[i] = match self.kept_by(i) {
                // Whatever a hand is dragging or pressing keeps it, even if the laser strays.
                Some(t) => Some((t, self.hit(t, i, &pose, wearer.as_ref()))),
                None => topmost(pose.pos, self.targets().filter_map(|t| Some((t, self.hit(t, i, &pose, wearer.as_ref())?)))).map(|(t, h)| (t, Some(h))),
            };
        }
        self.pointing = on.map(|o| o.is_some());
        let at = |t: Target| on.map(|o| o.is_some_and(|(x, _)| x == t));
        // Each thing only sees the hands pointing at it.
        let only = |t: Target| [0, 1].map(|i| Hand { hit: on[i].filter(|o| o.0 == t).and_then(|o| o.1), ..hands[i] });
        let feel = Feel { sound: self.settings.sound, buzz: self.settings.buzz * 2.0 };
        let mut events: Vec<(Event, usize)> = Vec::new();
        let mut closed = false;

        self.step_screens(dt, &hands, &on, upright, &head, &feel, &mut events)?;

        if self.typing.open {
            let input = &self.input;
            let placed = self.typing.frame(dt, &only(Target::Keyboard), upright, &feel, |h, s| buzz(input, h, s))?;
            self.settings.keyboard_width = self.typing.placement.width;
            if placed {
                self.remember_keyboard();
            }
            let near = at(Target::Keyboard).contains(&true);
            let place = typing::closer_place(&self.typing.placement, KEYBOARD_ASPECT, KEYBOARD.0);
            if self.typing_tab.frame(dt, &hands, at(Target::KeyboardTab), near, place)? {
                self.set_keyboard(false)?;
            }
        }
        if let Some((panel, tab)) = &mut self.panel {
            let input = &self.input;
            let (pressed, _) = panel.frame(dt, &only(Target::Panel), upright, |h, s| buzz(input, h, s * feel.buzz))?;
            events.extend(pressed.into_iter().map(|e| (e, 0)));
            panel.set(menu::panel(&self.settings))?;
            let near = at(Target::Panel).contains(&true);
            closed = tab.frame(dt, &hands, at(Target::PanelTab), near, typing::closer_place(&panel.placement, panel.aspect(), menu::PANEL.0))?;
        }
        if closed {
            self.close_panel()?;
        }
        if let Some(wearer) = wearer {
            // It moves along with the controller, so it's dragged relative to that.
            let local = only(Target::Wrist).map(|h| Hand { pose: h.pose.map(|p| wearer.to_local(&p)), stick: Vec2::ZERO, ..h });
            let input = &self.input;
            let (pressed, placed) = self.wrist.frame(dt, &local, Upright::default(), |h, s| buzz(input, h, s * feel.buzz))?;
            events.extend(pressed.into_iter().map(|e| (e, self.focus)));
            if placed {
                self.remember_wrist()?;
            }
        }

        // The screen whose mouse pointer a laser is showing instead.
        let mut replaced = None;
        for i in 0..2 {
            let end = on[i].and_then(|(t, hit)| self.laser_end(t, i, hit?, wearer.as_ref()));
            if let Some((Target::Screen(s), _)) = on[i].filter(|_| end.is_some()) {
                replaced = replaced.or(Some(s).filter(|s| *s == self.focus));
            }
            self.lasers[i].update(&hands[i], end, head.pos)?;
        }
        self.replace_pointer(replaced);
        // Last, because these can add and remove screens.
        for (event, screen) in events {
            match event {
                Event::Click(a) => self.act(a, screen)?,
                Event::Slide(k, v) => self.set_on(k, v, screen)?,
                _ => {}
            }
        }
        Ok(())
    }

    /// Where a hand's laser stops and the pointer it has there. None if the other hand has the screen it's on.
    fn laser_end(&mut self, t: Target, hand: usize, hit: Hit, wearer: Option<&Pose>) -> Option<End> {
        let over = |menu: &menu::Menu| if menu.hover[hand].is_some() || menu.holding(hand) { Pointer::Hand } else { Pointer::Arrow };
        let mut at = hit;
        let (pointer, place) = match t {
            Target::Screen(i) => {
                let s = &self.screens[i];
                if s.interaction.active() != hand {
                    return None;
                }
                if let Some(uv) = s.interaction.aimed() {
                    at = s.placement.spot(s.aspect(), self.settings.screens[i].arc, uv);
                }
                (if i == self.focus { Pointer::Current } else { Pointer::Arrow }, s.placement.pose)
            }
            Target::Bar(i) => (over(&self.screens[i].bar.menu), self.screens[i].bar.placement.pose),
            // Keys light up, so the arrow is enough, and hides less of them.
            Target::Keyboard => (Pointer::Arrow, self.typing.placement.pose),
            Target::KeyboardTab => (Pointer::Hand, self.typing.placement.pose),
            Target::Panel => self.panel.as_ref().map(|(p, _)| (over(&p.menu), p.placement.pose))?,
            Target::PanelTab => (Pointer::Hand, self.panel.as_ref()?.0.placement.pose),
            Target::Wrist => (over(&self.wrist.menu), wearer?.then(&self.wrist.placement.pose)),
        };
        Some(End { point: at.point, normal: at.normal, up: place.rot * Vec3::Y, shape: self.cursors.get(pointer), size: self.settings.cursor })
    }

    /// Leaves Windows' own small pointer out of this screen's picture, and puts it back in the others.
    fn replace_pointer(&mut self, screen: Option<usize>) {
        for (i, s) in self.screens.iter_mut().enumerate() {
            s.leave_pointer_out(screen == Some(i));
        }
    }

    fn hide_lasers(&mut self) -> Result<()> {
        self.replace_pointer(None);
        self.lasers.iter_mut().try_for_each(Laser::hide)
    }

    #[allow(clippy::too_many_arguments)]
    fn step_screens(&mut self, dt: f32, hands: &[Hand; 2], on: &[Option<(Target, Option<Hit>)>; 2], upright: Upright, head: &Pose, feel: &Feel, events: &mut Vec<(Event, usize)>) -> Result<()> {
        let was = std::mem::replace(&mut self.pressed, hands.map(|h| h.buttons));
        let pressed = [0, 1].map(|h: usize| (0..3).any(|b| hands[h].buttons[b] && !was[h][b]));
        let over = on.map(|o| match o {
            Some((Target::Screen(i), _)) => Some(i),
            _ => None,
        });
        self.focus = screen::focus(self.focus, self.mouse.contains(&true), over, pressed);
        if !self.visible {
            return Ok(());
        }
        let keyboard = self.typing.open.then_some(self.typing.placement);
        for i in 0..self.screens.len() {
            let only = |t: Target| [0, 1].map(|h| Hand { hit: on[h].filter(|o| o.0 == t).and_then(|o| o.1), ..hands[h] });
            let s = &mut self.screens[i];
            if s.monitor.is_none() {
                continue;
            }
            let before = s.placement;
            let effects = s.interaction.step(dt, &only(Target::Screen(i)), upright, &mut s.placement);
            if before.width != s.placement.width {
                self.settings.screens[i].width = s.placement.width;
                s.overlay.set_width(s.placement.width)?;
            }
            if before.pose != s.placement.pose {
                s.overlay.set_transform(&s.placement.pose.into())?;
            }

            let near = on.iter().flatten().any(|o| o.0 == Target::Screen(i) || o.0 == Target::Bar(i));
            let was = s.bar_linger;
            s.bar_linger = linger(was, near, dt);
            if s.bar_linger > 0.0 {
                // Decided once each time, or it would jump about as the viewer moves.
                if was <= 0.0 || !s.bar.shown {
                    let below = screen::bar_place(&s.placement, s.aspect(), false);
                    s.bar_above = keyboard.is_some_and(|k| screen::covered(&below, head.pos, &k, KEYBOARD_ASPECT));
                }
                s.bar.placement = screen::bar_place(&s.placement, s.aspect(), s.bar_above);
                s.bar.place()?;
                let input = &self.input;
                let pressed = s.bar.press(&only(Target::Bar(i)), |h, x| buzz(input, h, x * feel.buzz));
                events.extend(pressed.into_iter().map(|e| (e, i)));
                let saved = &self.settings.screens[i];
                // Already how it should be when it appears.
                s.bar.menu.slide(self.settings.full_bar, if s.bar.shown { dt } else { 1.0 });
                let out = s.bar.menu.eased();
                s.bar.menu.back = menu::bar_back(out, s.bar_above);
                s.bar.set(menu::bar(saved.arc, saved.pinned, self.typing.open, out, s.bar_above))?;
                // The same circle as the screen, so they stay joined all the way along.
                s.bar.bend(saved.arc * s.bar.placement.width / s.placement.width)?;
                s.bar.show()?;
            } else {
                s.bar.hide()?;
            }
            self.apply(i, effects);
        }
        Ok(())
    }

    /// Shows or hides the wrist menu as the wrist turns. Gives the controller it's on while it's showing.
    fn show_wrist(&mut self, dt: f32, head: &Pose, controller: Option<(u32, Pose)>) -> Result<Option<Pose>> {
        let allowed = self.visible || self.settings.wrist_while_hidden;
        let world = controller.map(|(_, c)| c.then(&self.wrist.placement.pose));
        let s = &self.settings;
        // Never pulled out from under a hand that's using it.
        let used = (0..2).any(|h| self.wrist.has(h));
        self.wrist_shows = world.is_some_and(|w| used || (allowed && wrist::shows(self.wrist_shows, &w, head.pos, s.wrist_angle)));
        let alpha = wrist::fade(self.wrist_alpha, self.wrist_shows, dt);
        if alpha != self.wrist_alpha {
            self.wrist_alpha = alpha;
            self.wrist.overlay.set_alpha(alpha)?;
        }
        let Some((device, pose)) = controller.filter(|_| alpha > 0.0) else {
            self.hide_wrist()?;
            return Ok(None);
        };
        if self.wrist.device != Some(device) {
            self.wrist.device = Some(device);
            self.wrist.place()?;
        }
        let now = stats::now();
        if now - self.clock.3 > 5_000_000 {
            let (time, date) = clock::now();
            self.clock = (time, date, clock::in_vr(self.in_vr_since.elapsed()), now);
        }
        self.wrist.set(menu::wrist(&self.clock.0, &self.clock.1, &self.clock.2, self.visible, &self.settings, self.panel.is_some(), self.free_monitor().is_some()))?;
        self.wrist.show()?;
        Ok(Some(pose))
    }

    fn hide_wrist(&mut self) -> Result<()> {
        self.wrist_alpha = 0.0;
        self.wrist_shows = false;
        if self.wrist.hide()? {
            self.remember_wrist()?;
        }
        Ok(())
    }

    fn targets(&self) -> impl Iterator<Item = Target> {
        let n = if self.visible { self.screens.len() } else { 0 };
        let rest = [Target::Keyboard, Target::KeyboardTab, Target::Panel, Target::PanelTab, Target::Wrist];
        (0..n).flat_map(|i| [Target::Screen(i), Target::Bar(i)]).chain(rest)
    }

    /// `wearer` is where the controller with the wrist menu is, if this hand can use the menu.
    fn hit(&self, t: Target, hand: usize, pose: &Pose, wearer: Option<&Pose>) -> Option<Hit> {
        match t {
            Target::Screen(i) => self.screens[i].monitor.and_then(|_| self.screens[i].overlay.hit(pose.pos, pose.forward())),
            Target::Bar(i) => self.screens[i].bar.hit(hand, pose),
            Target::Keyboard => self.typing.open.then(|| self.typing.overlay.hit(pose.pos, pose.forward())).flatten(),
            Target::KeyboardTab => self.typing_tab.hit(pose),
            Target::Panel => self.panel.as_ref()?.0.hit(hand, pose),
            Target::PanelTab => self.panel.as_ref()?.1.hit(pose),
            Target::Wrist => {
                let wearer = wearer?;
                let hit = self.wrist.hit(hand, &wearer.to_local(pose))?;
                Some(Hit { point: wearer.pos + wearer.rot * hit.point, normal: wearer.rot * hit.normal, ..hit })
            }
        }
    }

    /// Whether a hand is moving something the sticks can push and pull, so not the wrist menu.
    fn holds(&self, hand: usize) -> bool {
        self.typing.mover.held_by(hand)
            || self.panel.as_ref().is_some_and(|p| p.0.mover.held_by(hand))
            || self.screens.iter().any(|s| s.interaction.held_by(hand))
    }

    /// What a hand is in the middle of using.
    fn kept_by(&self, hand: usize) -> Option<Target> {
        if self.wrist.has(hand) {
            return Some(Target::Wrist);
        }
        if self.panel.as_ref().is_some_and(|p| p.0.has(hand)) {
            return Some(Target::Panel);
        }
        if self.typing.has(hand) {
            return Some(Target::Keyboard);
        }
        self.screens.iter().enumerate().find_map(|(i, s)| match () {
            _ if s.interaction.busy_hand() == Some(hand) => Some(Target::Screen(i)),
            _ if s.bar.has(hand) => Some(Target::Bar(i)),
            _ => None,
        })
    }

    /// Only the focused screen moves the mouse.
    fn apply(&mut self, screen: usize, effects: Vec<Effect>) {
        let focused = screen == self.focus;
        for e in effects {
            match e {
                Effect::Move(_) | Effect::Button(..) | Effect::Wheel(_) if self.vr.ghost => {
                    if focused {
                        self.sent.push(e);
                    }
                }
                Effect::Move(uv) if focused => {
                    if let Some(m) = self.screens[screen].monitor {
                        let (x, y) = mouse::pixel(&m.rect, uv.x, uv.y);
                        mouse::move_to(x, y);
                    }
                }
                Effect::Button(b, true) if focused => {
                    self.mouse[b] = true;
                    mouse::button(b, true);
                }
                Effect::Button(b, false) if self.mouse[b] && focused => {
                    self.mouse[b] = false;
                    mouse::button(b, false);
                }
                Effect::Wheel(n) if focused => mouse::wheel(n),
                Effect::Haptic(hand, strength) => buzz(&self.input, hand, strength * self.settings.buzz * 2.0),
                Effect::Placed => {
                    self.settings.screens[screen].place = self.anchor.to_local(&self.screens[screen].placement.pose);
                    self.save();
                }
                _ => {}
            }
        }
    }

    fn stop_interacting(&mut self) -> Result<()> {
        self.hide_wrist()?;
        self.let_go()
    }

    /// Drops everything but the wrist menu, which may be what asked for it.
    fn let_go(&mut self) -> Result<()> {
        for i in 0..self.screens.len() {
            let s = &mut self.screens[i];
            s.bar_linger = 0.0;
            s.bar.hide()?;
            let effects = s.interaction.cancel(&mut s.placement);
            if effects.contains(&Effect::Placed) {
                s.overlay.set_transform(&s.placement.pose.into())?;
            }
            self.apply(i, effects);
        }
        if self.typing.stop() {
            self.remember_keyboard();
        }
        self.typing_tab.hide()?;
        if let Some((panel, tab)) = &mut self.panel {
            panel.stop();
            tab.hide()?;
        }
        self.pointing = [0, 1].map(|h| self.wrist.has(h));
        // While the wrist menu's up they're still needed, and the next frame sees to them.
        if self.wrist.shown { Ok(()) } else { self.hide_lasers() }
    }

    fn command(&mut self, c: Command) -> Result<()> {
        match c {
            Command::Set(knob, value) => self.set(knob, value),
            Command::Switch(switch, on) => self.switch(switch, on),
            Command::Do(action) => self.act(action, self.focus),
            Command::ResetWrist => {
                self.hide_wrist()?;
                let normal = Settings::default();
                (self.settings.wrist_place, self.settings.wrist_width) = (normal.wrist_place, normal.wrist_width);
                self.reset_wrist();
                self.save();
                Ok(())
            }
        }
    }

    /// `i` is the screen the button belongs to, for those that do.
    fn act(&mut self, action: Action, i: usize) -> Result<()> {
        let i = i.min(self.screens.len() - 1);
        match action {
            Action::Toggle => self.toggle(),
            Action::Recenter if self.visible => self.recenter_now(),
            Action::Recenter => self.show(),
            Action::Front => {
                self.stop_interacting()?;
                self.settings.keyboard_place = None;
                self.settings.screens[0].place = SavedScreen::new(1).place;
                for i in 1..self.screens.len() {
                    self.settings.screens[i].place = screen::beside(&self.settings.screens[0], i);
                }
                self.recenter_now()
            }
            Action::AddScreen => self.add_screen(),
            Action::Settings if self.panel.is_some() => self.close_panel(),
            Action::Settings => self.open_panel(),
            Action::Wrap => {
                let Some(head) = self.head() else { return Ok(()) };
                let p = &self.screens[i].placement;
                let arc = vr::wrap_arc(p.width, head.pos.distance(p.pose.pos)).min(MAX_ARC);
                self.set_on(Knob::Arc, arc, i)
            }
            Action::Pin => {
                self.settings.screens[i].pinned ^= true;
                self.save();
                Ok(())
            }
            Action::Close => self.close_screen(i),
            // While everything's hidden, asking for the keyboard means wanting to see it.
            Action::Flip(Switch::Keyboard) if !self.visible => {
                self.settings.keyboard = true;
                self.show()
            }
            Action::Flip(s) => self.switch(s, !self.settings.switch(s)),
            Action::Set(_) => Ok(()),
        }
    }

    fn switch(&mut self, switch: Switch, on: bool) -> Result<()> {
        match switch {
            Switch::BlockGame => self.settings.block = on,
            Switch::Keyboard => return self.set_keyboard(on),
            Switch::WristWhileHidden => self.settings.wrist_while_hidden = on,
            Switch::WristTimer => self.settings.wrist_timer = on,
            Switch::FullBar => self.settings.full_bar = on,
            Switch::RightWrist => {
                self.hide_wrist()?;
                self.settings.right_wrist = on;
                self.reset_wrist();
            }
        }
        self.save();
        Ok(())
    }

    fn set(&mut self, knob: Knob, v: f32) -> Result<()> {
        self.set_on(knob, v, self.focus)
    }

    fn set_on(&mut self, knob: Knob, v: f32, i: usize) -> Result<()> {
        let i = i.min(self.screens.len() - 1);
        match knob {
            Knob::Arc => {
                self.settings.screens[i].arc = v;
                return self.screens[i].overlay.set_arc(v);
            }
            Knob::Width => {
                self.settings.screens[i].width = v;
                self.screens[i].placement.width = v;
                return self.screens[i].overlay.set_width(v);
            }
            Knob::Glide => {
                self.settings.glide = v;
                let panel = self.panel.iter_mut().map(|p| &mut p.0.mover);
                let movers = self.screens.iter_mut().map(|s| &mut s.interaction).chain(panel).chain([&mut self.typing.mover, &mut self.wrist.mover]);
                movers.for_each(|m: &mut Interaction| m.glide_seconds = v);
            }
            Knob::Level => self.settings.level = v,
            Knob::Laser => {
                self.settings.laser = v;
                return self.lasers.iter_mut().try_for_each(|l| l.set_reach(v));
            }
            Knob::Cursor => self.settings.cursor = v,
            Knob::Opacity => {
                self.settings.opacity = v;
                return self.typing.overlay.set_alpha(v);
            }
            Knob::Sound => self.settings.sound = v,
            Knob::Buzz => self.settings.buzz = v,
            Knob::WristAngle => self.settings.wrist_angle = v,
        }
        Ok(())
    }

    fn head(&self) -> Option<Pose> {
        if self.vr.ghost { self.body.head } else { self.vr.head().map(Pose::from) }
    }

    /// Rehearsals mustn't touch the user's settings.
    fn save(&self) {
        if !self.vr.ghost {
            self.settings.save();
        }
    }

    // Wrist

    /// Puts the menu where settings say, on whichever wrist they say.
    fn reset_wrist(&mut self) {
        let place = self.settings.wrist_place;
        self.wrist.placement.pose = if self.settings.right_wrist { wrist::mirror(&place) } else { place };
        self.wrist.placement.width = self.settings.wrist_width;
        // Attached again when it next shows.
        self.wrist.device = None;
    }

    fn remember_wrist(&mut self) -> Result<()> {
        let p = &mut self.wrist.placement;
        p.pose.pos = p.pose.pos.clamp_length_max(wrist::REACH);
        self.settings.wrist_place = if self.settings.right_wrist { wrist::mirror(&p.pose) } else { p.pose };
        self.settings.wrist_width = p.width;
        self.save();
        if self.wrist.device.is_some() { self.wrist.place() } else { Ok(()) }
    }

    // Keyboard

    fn remember_keyboard(&mut self) {
        self.settings.keyboard_place = Some(self.anchor.to_local(&self.typing.placement.pose));
        self.save();
    }

    /// Opens or closes the keyboard, and remembers which for next time.
    fn set_keyboard(&mut self, on: bool) -> Result<()> {
        self.settings.keyboard = on;
        if on && self.visible && !self.typing.open {
            self.open_keyboard()?;
        } else if !on {
            self.close_keyboard()?;
        }
        self.save();
        Ok(())
    }

    fn open_keyboard(&mut self) -> Result<()> {
        self.place_keyboard()?;
        self.typing.overlay.set_alpha(self.settings.opacity)?;
        self.typing.open()?;
        self.screens.iter_mut().for_each(|s| s.bar_linger = 0.0);
        Ok(())
    }

    fn close_keyboard(&mut self) -> Result<()> {
        self.typing_tab.hide()?;
        if self.typing.open && self.typing.close()? {
            self.remember_keyboard();
        }
        Ok(())
    }

    fn place_keyboard(&mut self) -> Result<()> {
        self.typing.placement.width = self.settings.keyboard_width;
        let pose = self.settings.keyboard_place.map(|p| self.anchor.then(&p)).unwrap_or_else(|| {
            let head = self.head().unwrap_or(self.anchor);
            typing::default_place(&head, &self.screens[0].placement, self.screens[0].aspect())
        });
        self.typing.place(pose)
    }

    // Settings panel

    fn open_panel(&mut self) -> Result<()> {
        if !self.visible {
            self.show()?;
        }
        let mut panel = Panel::new(&self.vr, &self.kit, "panorama.settings", menu::PANEL, 1)?;
        panel.mover.widths = PANEL_WIDTHS;
        panel.mover.glide_seconds = self.settings.glide;
        panel.placement.width = 0.55;
        panel.placement.pose = self.panel_place();
        panel.place()?;
        panel.set(menu::panel(&self.settings))?;
        panel.show()?;
        self.panel = Some((panel, Tab::new(&self.vr, &self.kit, "panorama.settings.close")?));
        Ok(())
    }

    fn panel_place(&self) -> Pose {
        let head = self.head().unwrap_or(self.anchor);
        vr::viewpoint(&head).then(&Pose { pos: Vec3::new(0.0, -0.05, -0.8), rot: Quat::IDENTITY })
    }

    fn close_panel(&mut self) -> Result<()> {
        if let Some((mut panel, tab)) = self.panel.take() {
            panel.hide()?;
            panel.overlay.destroy();
            tab.destroy();
            self.save();
        }
        Ok(())
    }

    // Screens

    /// Puts screens back where they were relative to the viewer. Unless `all`, pinned ones that are already up stay put.
    fn recenter(&mut self, head: &Pose, all: bool) -> Result<()> {
        self.anchor = vr::heading(head);
        self.placed = true;
        for (s, saved) in self.screens.iter_mut().zip(&self.settings.screens) {
            if all || !s.placed {
                s.placement.pose = self.anchor.then(&saved.place);
                s.placed = true;
                s.overlay.set_transform(&s.placement.pose.into())?;
            }
        }
        if self.typing.open {
            self.place_keyboard()?;
        }
        Ok(())
    }

    fn recenter_now(&mut self) -> Result<()> {
        let Some(head) = self.head() else { return Ok(()) };
        self.recenter(&head, true)?;
        let place = self.panel_place();
        if let Some((panel, _)) = &mut self.panel {
            panel.placement.pose = place;
            panel.place()?;
        }
        Ok(())
    }

    fn toggle(&mut self) -> Result<()> {
        if self.visible { self.hide() } else { self.show() }
    }

    fn show(&mut self) -> Result<()> {
        self.visible = true;
        self.placed = false;
        if let Some(head) = self.head() {
            self.recenter(&head, false)?;
        }
        self.follow_monitors()?;
        if self.settings.keyboard {
            self.open_keyboard()?;
        }
        Ok(())
    }

    /// Hides everything but pinned screens. The wrist menu goes by itself if it should.
    fn hide(&mut self) -> Result<()> {
        self.let_go()?;
        // Only for now: `settings.keyboard` still says to bring it back next time.
        self.close_keyboard()?;
        self.close_panel()?;
        self.visible = false;
        for (s, saved) in self.screens.iter_mut().zip(&self.settings.screens) {
            if !saved.pinned {
                s.stop()?;
                s.placed = false;
            }
        }
        self.save();
        Ok(())
    }

    /// The first monitor that isn't on a screen yet.
    fn free_monitor(&self) -> Option<usize> {
        (1..=monitor::count()).find(|n| self.settings.screens.iter().all(|s| s.monitor != *n))
    }

    fn add_screen(&mut self) -> Result<()> {
        if !self.visible {
            self.show()?;
        }
        let Some(number) = self.free_monitor() else { return Ok(()) };
        let first = self.settings.screens[0];
        let saved = SavedScreen { monitor: number, pinned: false, place: screen::beside(&first, self.screens.len()), ..first };
        self.screens.push(Screen::new(&self.vr, &self.kit, &saved, self.settings.glide)?);
        self.settings.screens.push(saved);
        let new = self.screens.last_mut().unwrap();
        new.placement.pose = self.anchor.then(&saved.place);
        new.placed = true;
        new.overlay.set_transform(&new.placement.pose.into())?;
        self.save();
        self.follow_monitors()
    }

    /// Closing the only screen just hides it, so it keeps its place and there's always one to come back to.
    fn close_screen(&mut self, i: usize) -> Result<()> {
        if self.screens.len() == 1 {
            self.settings.screens[0].pinned = false;
            return self.hide();
        }
        self.stop_interacting()?;
        self.screens.remove(i).destroy();
        self.settings.screens.remove(i);
        self.focus = 0;
        self.save();
        self.follow_monitors()
    }

    /// Starts and stops captures to match which monitors there are. Windows swaps monitors around when a headset
    /// connects, which ends the old capture.
    fn follow_monitors(&mut self) -> Result<()> {
        // Briefly there may be no monitor at all. Try again next time.
        let Some(main) = monitor::find(1) else { return Ok(()) };
        self.stats.lock().unwrap().source = self.screens[0].number;
        let mut wanted: Vec<Option<Monitor>> = self.screens.iter().map(|s| monitor::find(s.number)).collect();
        if wanted.iter().all(Option::is_none) {
            wanted[0] = Some(main);
        }
        let mut result = Ok(());
        for ((s, saved), want) in self.screens.iter_mut().zip(&self.settings.screens).zip(wanted) {
            let want = want.filter(|_| self.visible || (saved.pinned && s.placed));
            if want == s.monitor {
                continue;
            }
            match want {
                Some(m) => result = result.and(s.start(&self.device, m, &self.stats)),
                None => s.stop()?,
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interact::Placement;

    fn towards(pos: Vec3, at: Vec3) -> Pose {
        Pose { pos, rot: Quat::from_rotation_arc(Vec3::NEG_Z, (at - pos).normalize()) }
    }

    impl Engine {
        fn run_for(&mut self, frames: usize) {
            for _ in 0..frames {
                self.vr.wait_frame();
                // As with real controllers, nothing's heard from the buttons unless something was up already.
                let real = self.body.hands;
                if !self.visible && !self.wrist.shown {
                    self.body.hands = real.map(|h| Hand { buttons: [false; 3], typing: false, grab: false, ..h });
                }
                self.frame(1.0 / 90.0).unwrap();
                self.body.hands = real;
            }
        }
        /// Points the right hand at a spot on something, 0 to 1 across and down.
        fn aim(&mut self, p: &Placement, aspect: f32, u: f32, v: f32) {
            let at = p.pose.then(&Pose { pos: Vec3::new((u - 0.5) * p.width, (0.5 - v) * p.width / aspect, 0.0), rot: Quat::IDENTITY }).pos;
            // From in front of it, so the hand is never on the wrong side.
            let from = at + p.pose.rot * Vec3::new(0.05, -0.05, 0.4);
            self.body.hands[1].pose = Some(towards(from, at));
            self.run_for(3);
        }
        fn trigger(&mut self, down: bool) {
            self.body.hands[1].buttons[0] = down;
            self.body.hands[1].typing = down;
            self.run_for(2);
        }
        fn click(&mut self) {
            self.trigger(true);
            self.trigger(false);
        }
        fn aim_item(&mut self, p: &Placement, size: (u32, u32), items: &[menu::Item], text: &str, across: f32) {
            let i = items.iter().find(|i| i.text == text).unwrap_or_else(|| panic!("no {text}"));
            let (w, h) = (size.0 as f32, size.1 as f32);
            self.aim(p, w / h, (i.rect[0] + i.rect[2] * across) / w, (i.rect[1] + i.rect[3] / 2.0) / h);
        }
        fn aim_bar(&mut self, text: &str, across: f32) {
            // The bar only appears once its screen has been pointed at.
            let s = &self.screens[0];
            let (p, aspect) = (s.placement, s.aspect());
            self.aim(&p, aspect, 0.5, 0.5);
            assert!(self.screens[0].bar.shown);
            let (p, items) = (self.screens[0].bar.placement, self.screens[0].bar.menu.items.clone());
            self.aim_item(&p, menu::BAR, &items, text, across);
        }
        fn aim_wrist(&mut self, text: &str) {
            let world = self.body.controllers[0].unwrap().1.then(&self.wrist.placement.pose);
            let p = Placement { pose: world, ..self.wrist.placement };
            let items = self.wrist.menu.items.clone();
            self.aim_item(&p, menu::WRIST, &items, text, 0.5);
        }
        fn press_wrist(&mut self, text: &str) {
            self.aim_wrist(text);
            self.click();
        }
        /// Holds the left wrist up so the menu faces the viewer, or lets it drop out of view.
        fn raise_wrist(&mut self, up: bool) {
            let head = self.body.head.unwrap();
            let facing = Pose { pos: head.pos + head.rot * Vec3::new(0.0, 0.0, if up { -0.4 } else { 0.4 }), rot: head.rot };
            let place = self.wrist.placement.pose;
            let rot = facing.rot * place.rot.inverse();
            // Attached to the headset, which is always there. It's invisible anyway.
            self.body.controllers[0] = Some((0, Pose { pos: facing.pos - rot * place.pos, rot }));
            self.run_for(20);
        }
    }

    /// The whole thing in SteamVR, invisibly, with made-up hands. Leaves the mouse, keyboard and settings alone.
    /// Needs SteamVR running, and openvr_api.dll on the PATH: `cargo test rehearsal -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn rehearsal() {
        let mut vr = Vr::connect().unwrap();
        vr.ghost = true;
        let settings = Settings { sound: 0.0, ..Default::default() }.with_monitor(None);
        let mut e = Engine::new(vr, settings, Default::default()).unwrap();
        let eyes = Vec3::new(0.0, 1.6, 0.0);
        e.body.head = Some(Pose { pos: eyes, rot: Quat::IDENTITY });
        e.show().unwrap();
        std::thread::sleep(Duration::from_millis(300));
        e.run_for(3);
        assert!(e.screens[0].monitor.is_some() && e.screens[0].placed);
        assert!(!e.wrist.shown && !e.screens[0].bar.shown, "nothing extra appears by itself");
        assert!(!e.in_use(), "only watching");

        // Mouse
        let (screen, aspect) = (e.screens[0].placement, e.screens[0].aspect());
        e.aim(&screen, aspect, 0.25, 0.75);
        e.run_for(30);
        let Some(Effect::Move(at)) = e.sent.last() else { panic!("{:?}", e.sent) };
        assert!(at.distance(Vec2::new(0.25, 0.75)) < 0.01, "{at}");
        e.sent.clear();
        e.click();
        let clicks: Vec<_> = e.sent.iter().filter(|x| matches!(x, Effect::Button(..))).collect();
        assert_eq!(clicks, [&Effect::Button(0, true), &Effect::Button(0, false)]);

        assert!(e.screens[0].pointer_out, "the laser's pointer replaces the small one");

        // Bar: starts small, with nothing where the rest would be
        e.sent.clear();
        e.aim_bar(menu::ARROW, 0.5);
        let hand = e.cursors.get(Pointer::Hand).unwrap();
        assert!(Rc::ptr_eq(&e.lasers[1].drawn.as_ref().unwrap().0, &hand), "a hand over buttons");
        assert!(!e.screens[0].pointer_out);
        assert!(e.pointing[1] && e.in_use() && e.screens[0].bar.menu.out == 0.0);
        let p = e.screens[0].bar.placement;
        e.aim(&p, menu::BAR.0 as f32 / menu::BAR.1 as f32, 0.2, 0.3);
        assert!(!e.pointing[1] && e.screens[0].bar.shown);
        for full in [true, false, true] {
            e.aim_bar(menu::ARROW, 0.5);
            e.trigger(true);
            e.run_for(20);
            assert!(e.settings.full_bar == full && e.screens[0].bar.shown);
            assert_eq!(e.screens[0].bar.menu.out, full as u8 as f32);
            e.trigger(false);
            assert_eq!(e.settings.full_bar, full);
        }
        e.aim_bar("Curve", 0.5);
        e.click();
        assert!((e.settings.screens[0].arc - 90.0).abs() < 2.0, "{}", e.settings.screens[0].arc);
        assert!((e.screens[0].overlay.arc().unwrap() - 90.0).abs() < 2.0);
        e.aim_bar("Wrap around me", 0.5);
        e.click();
        assert!((e.settings.screens[0].arc - vr::wrap_arc(1.8, 1.5)).abs() < 1.0, "{}", e.settings.screens[0].arc);
        assert!(!e.sent.iter().any(|x| matches!(x, Effect::Button(..))), "using the bar must not click the desktop");
        e.set(Knob::Arc, 0.0).unwrap();

        // Keyboard, from the bar and closed by its tab
        e.aim_bar("Keyboard", 0.5);
        e.click();
        assert!(e.typing.open && e.settings.keyboard);
        let k = e.typing.placement;
        e.aim(&k, KEYBOARD_ASPECT, 0.5, 0.5);
        let arrow = e.cursors.get(Pointer::Arrow).unwrap();
        assert!(Rc::ptr_eq(&e.lasers[1].drawn.as_ref().unwrap().0, &arrow), "an arrow over keys");
        let (tab, width) = typing::closer_place(&k, KEYBOARD_ASPECT, KEYBOARD.0);
        e.aim(&Placement { pose: tab, width }, 1.0, 0.5, 0.5);
        e.click();
        assert!(!e.typing.open && !e.settings.keyboard);

        // Moving a screen is remembered once it settles
        let before = e.settings.screens[0].place;
        e.aim(&screen, aspect, 0.5, 0.5);
        e.body.hands[1].grab = true;
        e.run_for(2);
        e.body.hands[1].pose.as_mut().unwrap().pos.x += 0.3;
        e.run_for(10);
        e.body.hands[1].grab = false;
        e.run_for(90);
        let moved = e.settings.screens[0].place.pos - before.pos;
        assert!(moved.distance(Vec3::new(0.3, 0.0, 0.0)) < 0.01, "{moved}");

        // The free hand's stick pushes and pulls it too, and doesn't scroll what that hand points at
        let far = |e: &Engine| e.screens[0].placement.pose.pos.distance(e.body.hands[1].pose.unwrap().pos);
        let start = far(&e);
        e.body.hands[0].pose = e.body.hands[1].pose;
        e.body.hands[1].grab = true;
        e.run_for(2);
        e.sent.clear();
        for (stick, further) in [(1.0, true), (-1.0, false)] {
            let from = far(&e);
            e.body.hands[0].stick.y = stick;
            e.run_for(30);
            e.body.hands[0].stick.y = 0.0;
            e.run_for(60);
            assert!((far(&e) - from).abs() > 0.2 && (far(&e) > from) == further, "{from} to {}", far(&e));
        }
        assert!((far(&e) - start).abs() < 0.05, "{start} to {}", far(&e));
        assert!(!e.sent.iter().any(|x| matches!(x, Effect::Wheel(_))));
        e.body.hands[1].grab = false;
        e.body.hands[0] = Hand::default();
        e.run_for(90);

        // Wrist menu: only when it's turned to face them
        e.raise_wrist(true);
        assert!(e.wrist.shown && e.wrist_alpha == 1.0 && e.wrist.menu.items[0].text.contains(':'));
        let looking = e.body.head.unwrap().rot;
        e.body.head.as_mut().unwrap().rot = Quat::from_rotation_y(1.5);
        e.run_for(20);
        assert!(e.wrist.shown && e.in_use(), "stays up when they look elsewhere");
        e.body.head.as_mut().unwrap().rot = looking;
        e.raise_wrist(false);
        assert!(!e.wrist.shown && e.in_use(), "still pointing at the screen");
        e.body.hands[1].pose = None;
        e.run_for(2);
        assert!(!e.in_use());

        // Settings panel, from the wrist
        e.raise_wrist(true);
        e.press_wrist("Settings");
        e.raise_wrist(false);
        let p = e.panel.as_ref().expect("settings should be open").0.placement;
        let items = menu::panel(&e.settings);
        e.aim_item(&p, menu::PANEL, &items, "Laser length", 0.3);
        e.click();
        assert!((e.settings.laser - 0.3).abs() < 0.02, "{}", e.settings.laser);
        let (tab, width) = typing::closer_place(&p, menu::PANEL.0 as f32 / menu::PANEL.1 as f32, menu::PANEL.0);
        e.aim(&Placement { pose: tab, width }, 1.0, 0.5, 0.5);
        e.click();
        assert!(e.panel.is_none());

        // Dragging the wrist menu along the arm
        e.raise_wrist(true);
        let before = e.settings.wrist_place.pos;
        let world = e.body.controllers[0].unwrap().1.then(&e.wrist.placement.pose);
        let p = Placement { pose: world, ..e.wrist.placement };
        e.aim(&p, menu::WRIST.0 as f32 / menu::WRIST.1 as f32, 0.3, 0.2);
        e.body.hands[1].grab = true;
        e.run_for(2);
        e.body.hands[1].pose.as_mut().unwrap().pos.x += 0.05;
        e.run_for(60);
        e.body.hands[1].grab = false;
        e.run_for(60);
        assert!(((e.settings.wrist_place.pos - before).length() - 0.05).abs() < 0.003, "{}", e.settings.wrist_place.pos - before);
        e.raise_wrist(false);

        // Opening while looking far up brings screens round to the viewer's heading, but no higher
        let level = e.body.head;
        let before = e.screens[0].placement.pose.pos - eyes;
        let turn = Quat::from_rotation_y(1.0);
        for pitch in [-1.3, 0.75, 0.85, 1.4] {
            e.toggle().unwrap();
            e.body.head = Some(Pose { pos: eyes, rot: turn * Quat::from_rotation_x(pitch) });
            e.toggle().unwrap();
            let now = e.screens[0].placement.pose.pos - eyes;
            assert!(now.distance(turn * before) < 0.01, "{pitch}: {now} not {}", turn * before);
        }
        e.toggle().unwrap();
        e.body.head = level;
        e.toggle().unwrap();
        assert!((e.screens[0].placement.pose.pos - eyes).distance(before) < 0.01);

        // Pinned screens stay up, and stay put when the rest comes back somewhere else
        e.aim_bar("Pin", 0.5);
        e.click();
        assert!(e.settings.screens[0].pinned);
        let there = e.screens[0].placement.pose;
        e.toggle().unwrap();
        e.sent.clear();
        e.aim(&Placement { pose: there, width: 1.8 }, aspect, 0.5, 0.5);
        e.click();
        assert!(!e.visible && e.screens[0].monitor.is_some() && e.sent.is_empty(), "stays up but isn't clickable");
        e.body.head = Some(Pose { pos: eyes, rot: Quat::from_rotation_y(1.0) });
        e.toggle().unwrap();
        assert_eq!(e.screens[0].placement.pose, there);
        e.body.hands[1].pose = None;
        e.raise_wrist(true);
        e.press_wrist("Recenter");
        assert!(e.screens[0].placement.pose.pos.distance(there.pos) > 0.5, "an explicit recenter moves it");

        // Hide and show from the wrist
        e.press_wrist("Hide");
        assert!(!e.visible && e.wrist.shown);
        e.run_for(2);
        e.press_wrist("Show");
        assert!(e.visible);

        // Taking a while to let go of the trigger doesn't press the button again
        for text in ["Hide", "Show"] {
            e.aim_wrist(text);
            e.body.hands[1].buttons[0] = true;
            for frame in 0..40 {
                e.run_for(1);
                assert_eq!(e.visible, text == "Show", "{text} undone on frame {frame}");
                assert!(e.wrist.shown && e.wrist_alpha == 1.0, "the menu blinked on frame {frame}");
            }
            e.trigger(false);
            assert_eq!(e.visible, text == "Show");
        }

        // Adding and closing
        let monitors = monitor::count();
        println!("{monitors} monitor(s)");
        e.run_for(2);
        e.press_wrist("Add screen");
        assert_eq!(e.screens.len(), monitors.min(2));
        if e.screens.len() == 2 {
            e.close_screen(1).unwrap();
            assert_eq!((e.screens.len(), e.settings.screens.len()), (1, 1));
        }
        e.raise_wrist(false);
        e.body.head = Some(Pose { pos: e.anchor.pos, rot: e.anchor.rot });
        e.aim_bar("Close", 0.5);
        e.click();
        assert!(!e.visible && e.screens.len() == 1 && e.screens[0].monitor.is_none());
        drop(e);
        vr.shutdown();
    }

    #[test]
    fn points_at_whatever_is_drawn_on_top() {
        let hit = |z: f32| Hit { uv: Vec2::ZERO, point: Vec3::new(0.0, 0.0, z), normal: Vec3::Z };
        let pick = |all: &[(Target, f32)]| topmost(Vec3::ZERO, all.iter().map(|(t, z)| (*t, hit(*z)))).map(|x| x.0);
        assert_eq!(pick(&[(Target::Screen(0), -2.0), (Target::Screen(1), -1.0)]), Some(Target::Screen(1)));
        assert_eq!(pick(&[(Target::Screen(0), -1.0), (Target::Keyboard, -1.5)]), Some(Target::Keyboard));
        assert_eq!(pick(&[(Target::Panel, -0.5), (Target::Bar(0), -1.5), (Target::Wrist, -0.7)]), Some(Target::Wrist));
        assert_eq!(pick(&[]), None);
    }
}
