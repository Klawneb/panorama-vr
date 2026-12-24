//! Menus and close tabs as they exist in VR.
use crate::interact::{Effect, Hand, Hit, Interaction, Placement, Pose, Upright, WIDTH_RANGE};
use crate::menu::{Event, Item, Menu};
use crate::paint::{Kit, Painter, TAB};
use crate::vr::{Overlay, Result, Vr};
use glam::{Quat, Vec3};
use std::rc::Rc;

const STILL: Placement = Placement { pose: Pose { pos: Vec3::ZERO, rot: Quat::IDENTITY }, width: 1.0 };

/// A flat menu.
pub struct Panel {
    pub overlay: Overlay,
    painter: Painter,
    pub menu: Menu,
    pub mover: Interaction,
    /// Relative to the controller if it's attached to one.
    pub placement: Placement,
    /// Its curve in degrees, and the one used for pointing at it.
    arc: [f32; 2],
    pub device: Option<u32>,
    pub shown: bool,
}

impl Panel {
    pub fn new(vr: &Vr, kit: &Rc<Kit>, key: &str, size: (u32, u32), order: u32) -> Result<Panel> {
        let overlay = vr.create_overlay(key, "Panorama menu", order, false)?;
        overlay.set_premultiplied()?;
        overlay.set_shape(size.0 as f32, size.1 as f32)?;
        let painter = Painter::new(kit, size).map_err(|e| e.to_string())?;
        Ok(Panel { overlay, painter, menu: Menu::new(size), mover: Interaction::default(), placement: STILL, arc: [0.0; 2], device: None, shown: false })
    }

    /// If a hand's holding something, pointing doesn't change until it lets go. Otherwise a slider that changes the curve
    /// would move under the hand that's dragging it.
    pub fn bend(&mut self, arc: f32) -> Result<()> {
        if !(0..2).any(|h| self.menu.holding(h)) {
            self.arc[1] = arc;
        }
        if std::mem::replace(&mut self.arc[0], arc) != arc {
            self.overlay.set_arc(arc)?;
        }
        Ok(())
    }

    pub fn aspect(&self) -> f32 {
        self.menu.size.0 / self.menu.size.1
    }

    /// Where a hand points at it. `hand` is relative to whatever the menu's attached to.
    pub fn hit(&self, i: usize, hand: &Pose) -> Option<Hit> {
        // A slider that's being dragged follows the hand past its ends.
        let free = self.menu.holding(i);
        self.placement.meet_curved(self.aspect(), self.arc[1], hand).filter(|h| self.shown && (free || self.menu.covers(h.uv)))
    }

    /// The hand must stay with it until it lets go.
    pub fn has(&self, hand: usize) -> bool {
        self.mover.busy_hand() == Some(hand) || self.menu.holding(hand)
    }

    /// Moves the overlay to where `placement` says.
    pub fn place(&self) -> Result<()> {
        self.overlay.set_width(self.placement.width)?;
        match self.device {
            Some(d) => self.overlay.attach(d, &self.placement.pose),
            None => self.overlay.set_transform(&self.placement.pose.into()),
        }
    }

    pub fn set(&mut self, items: Vec<Item>) -> Result<()> {
        self.menu.set(items);
        if std::mem::take(&mut self.menu.dirty) {
            self.overlay.submit(&self.painter.menu(&self.menu).map_err(|e| e.to_string())?)?;
        }
        Ok(())
    }

    /// Call after `set`, so there's something to see.
    pub fn show(&mut self) -> Result<()> {
        if !self.shown {
            self.overlay.show()?;
            self.shown = true;
        }
        Ok(())
    }

    /// True if it was still gliding somewhere, and is now there.
    pub fn hide(&mut self) -> Result<bool> {
        let placed = self.stop();
        if self.shown {
            self.overlay.hide()?;
            self.shown = false;
        }
        Ok(placed)
    }

    pub fn stop(&mut self) -> bool {
        self.menu.cancel();
        self.mover.cancel(&mut self.placement).contains(&Effect::Placed)
    }

    /// `hands` only have a hit if they're pointing at this. Also says whether it's come to rest somewhere new.
    pub fn frame(&mut self, dt: f32, hands: &[Hand; 2], upright: Upright, buzz: impl Fn(usize, f32)) -> Result<(Vec<Event>, bool)> {
        let before = self.placement;
        let held = self.mover.busy_hand();
        // The mover only hears about the trigger while it's holding the menu, when it means resize.
        let moving = [0, 1].map(|i| Hand { buttons: [hands[i].buttons[0] && held == Some(i), false, false], ..hands[i] });
        let mut placed = false;
        for e in self.mover.step(dt, &moving, upright, &mut self.placement) {
            match e {
                Effect::Haptic(h, s) => buzz(h, s),
                Effect::Placed => placed = true,
                _ => {}
            }
        }
        if before.pose != self.placement.pose || before.width != self.placement.width {
            self.place()?;
        }
        Ok((self.press(hands, buzz), placed))
    }

    /// Just the buttons, for menus that can't be moved by themselves.
    pub fn press(&mut self, hands: &[Hand; 2], buzz: impl Fn(usize, f32)) -> Vec<Event> {
        let held = self.mover.busy_hand();
        let aim = [0, 1].map(|i| hands[i].hit.filter(|_| held != Some(i)).map(|h| h.uv));
        let events = self.menu.step(aim, hands.map(|h| h.buttons[0]));
        for e in &events {
            match e {
                Event::Hover(h) => buzz(*h, 0.08),
                Event::Press(h) => buzz(*h, 0.3),
                Event::Arrange(h, ..) => buzz(*h, 0.15),
                _ => {}
            }
        }
        events
    }
}

/// A close tab, which appears while its owner is pointed at.
pub struct Tab {
    overlay: Overlay,
    painter: Painter,
    place: Placement,
    hover: Option<bool>,
    shown: bool,
    /// Seconds left before it goes away.
    linger: f32,
    was: [bool; 2],
}

impl Tab {
    pub fn new(vr: &Vr, kit: &Rc<Kit>, key: &str) -> Result<Tab> {
        let overlay = vr.create_overlay(key, "Panorama close button", 1, false)?;
        overlay.set_premultiplied()?;
        overlay.set_shape(TAB.0 as f32, TAB.1 as f32)?;
        let painter = Painter::new(kit, TAB).map_err(|e| e.to_string())?;
        Ok(Tab { overlay, painter, place: STILL, hover: None, shown: false, linger: 0.0, was: [true; 2] })
    }

    pub fn hit(&self, hand: &Pose) -> Option<Hit> {
        self.place.meet(TAB.0 as f32 / TAB.1 as f32, hand).filter(|h| self.shown && h.inside())
    }

    /// `over` says which hands point at it, `near` whether any points at its owner. True when it's clicked.
    pub fn frame(&mut self, dt: f32, hands: &[Hand; 2], over: [bool; 2], near: bool, (pose, width): (Pose, f32)) -> Result<bool> {
        self.linger = linger(self.linger, near || over[0] || over[1], dt);
        let was = std::mem::replace(&mut self.was, hands.map(|h| h.buttons[0]));
        if self.linger <= 0.0 {
            self.hide()?;
            return Ok(false);
        }
        self.place = Placement { pose, width };
        self.overlay.set_width(width)?;
        self.overlay.set_transform(&pose.into())?;
        let hover = Some(over[0] || over[1]);
        if self.hover != hover {
            self.overlay.submit(&self.painter.close_tab(hover == Some(true)).map_err(|e| e.to_string())?)?;
            self.hover = hover;
        }
        if !self.shown {
            self.overlay.show()?;
            self.shown = true;
        }
        Ok((0..2).any(|i| over[i] && hands[i].buttons[0] && !was[i]))
    }

    pub fn destroy(self) {
        self.overlay.destroy();
    }

    pub fn hide(&mut self) -> Result<()> {
        self.linger = 0.0;
        if self.shown {
            self.overlay.hide()?;
            self.shown = false;
        }
        Ok(())
    }
}

/// Seconds left to show something that's only there while it's pointed at.
pub fn linger(left: f32, pointed: bool, dt: f32) -> f32 {
    if pointed { 1.0 } else { (left - dt).max(0.0) }
}

/// How wide a pixel of the settings panel is to begin with.
pub const PANEL_PIXEL: f32 = 0.55 / 1000.0;
/// Sizes the settings panel can be.
pub const PANEL_WIDTHS: (f32, f32) = (WIDTH_RANGE.0, 1.5);
