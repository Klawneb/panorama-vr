//! What pointing, clicking, grabbing and resizing do. No SteamVR or Windows calls, so it can be tested alone.
use glam::{Quat, Vec2, Vec3};

const PUSH_SPEED: f32 = 1.5;
const RESIZE_SPEED: f32 = 3.0;
pub const WIDTH_RANGE: (f32, f32) = (0.3, 6.0);
const MAX_DISTANCE: f32 = 10.0;
const MIN_DISTANCE: f32 = 0.15;
/// Seconds for a held screen to all but reach where the hand is putting it.
pub const GLIDE_DEFAULT: f32 = 0.35;
pub const GLIDE_RANGE: (f32, f32) = (0.05, 0.8);
/// Turning settles a little sooner than moving, or the screen feels loose on its pivot.
const TURN_FASTER: f32 = 1.25;
/// Nobody means to leave a screen this few degrees crooked, so taking hold of it straightens it.
const STRAIGHT_ENOUGH: f32 = 2.0;
/// The top of the Face me slider, where held screens face the viewer however the hand turns them.
pub const FACE_ALWAYS: f32 = 45.0;
/// The cursor holds still this long after a press so double clicks land, unless the hand clearly moves away.
const FREEZE_SECONDS: f32 = 0.29;
const FREEZE_DISTANCE: f32 = 0.02;
const STICK_DEADZONE: f32 = 0.2;
const NOTCHES_PER_SECOND: f32 = 12.0;
/// A wheel notch is 120. Sending quarters scrolls smoothly without flooding apps.
const WHEEL_STEP: f32 = 30.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub pos: Vec3,
    pub rot: Quat,
}

impl Pose {
    pub fn then(&self, local: &Pose) -> Pose {
        Pose { pos: self.pos + self.rot * local.pos, rot: (self.rot * local.rot).normalize() }
    }
    pub fn to_local(&self, world: &Pose) -> Pose {
        let inv = self.rot.inverse();
        Pose { pos: inv * (world.pos - self.pos), rot: (inv * world.rot).normalize() }
    }
    pub fn forward(&self) -> Vec3 {
        self.rot * Vec3::NEG_Z
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Hit {
    /// (0, 0) is the top left of the screen.
    pub uv: Vec2,
    pub point: Vec3,
    pub normal: Vec3,
}

impl Hit {
    pub fn inside(&self) -> bool {
        self.uv.cmpge(Vec2::ZERO).all() && self.uv.cmple(Vec2::ONE).all()
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Hand {
    pub pose: Option<Pose>,
    pub hit: Option<Hit>,
    /// Left, right, middle.
    pub buttons: [bool; 3],
    /// The trigger again, but at the lighter pull used for typing.
    pub typing: bool,
    pub grab: bool,
    pub stick: Vec2,
}

#[derive(Clone, Copy, Debug)]
pub struct Placement {
    pub pose: Pose,
    pub width: f32,
}

impl Placement {
    /// Where a hand's laser meets this as a flat panel, from the front. Carries on past the edges, where `uv` leaves 0 to 1.
    /// `aspect` is width over height.
    pub fn meet(&self, aspect: f32, hand: &Pose) -> Option<Hit> {
        let normal = self.pose.rot * Vec3::Z;
        let closing = hand.forward().dot(normal);
        let distance = (self.pose.pos - hand.pos).dot(normal) / closing;
        if closing > -1e-3 || distance <= 0.0 {
            return None;
        }
        let point = hand.pos + hand.forward() * distance;
        let local = self.pose.rot.inverse() * (point - self.pose.pos) / self.width;
        Some(Hit { uv: Vec2::new(local.x + 0.5, 0.5 - local.y * aspect), point, normal })
    }

    /// The same when it's curved by `arc` degrees, as SteamVR curves things.
    pub fn meet_curved(&self, aspect: f32, arc: f32, hand: &Pose) -> Option<Hit> {
        if arc < 0.1 {
            return self.meet(aspect, hand);
        }
        // It's part of a cylinder standing around a point in front of its middle.
        let arc = arc.to_radians();
        let radius = self.width / arc;
        let hand = self.pose.to_local(hand);
        let (from, along) = (hand.pos - Vec3::Z * radius, hand.forward());
        let flat = |v: Vec3| Vec2::new(v.x, v.z);
        let (a, b) = (flat(along).length_squared(), flat(from).dot(flat(along)));
        let inside = b * b - a * (flat(from).length_squared() - radius * radius);
        if a < 1e-6 || inside < 0.0 {
            return None;
        }
        // The far side is the one whose front faces the hand.
        let distance = (inside.sqrt() - b) / a;
        if distance <= 0.0 {
            return None;
        }
        let at = from + along * distance;
        let uv = Vec2::new(0.5 + at.x.atan2(-at.z) / arc, 0.5 - at.y / self.width * aspect);
        let normal = self.pose.rot * (Vec3::new(-at.x, 0.0, -at.z) / radius);
        Some(Hit { uv, point: self.pose.pos + self.pose.rot * (at + Vec3::Z * radius), normal })
    }

    /// The opposite: where a spot on it is, 0 to 1 across and down.
    pub fn spot(&self, aspect: f32, arc: f32, uv: Vec2) -> Hit {
        let (x, y) = ((uv.x - 0.5) * self.width, (0.5 - uv.y) * self.width / aspect);
        let (at, normal) = if arc < 0.1 {
            (Vec3::new(x, y, 0.0), Vec3::Z)
        } else {
            let radius = self.width / arc.to_radians();
            let (sin, cos) = (x / radius).sin_cos();
            (Vec3::new(radius * sin, y, radius * (1.0 - cos)), Vec3::new(-sin, 0.0, cos))
        };
        Hit { uv, point: self.pose.pos + self.pose.rot * at, normal: self.pose.rot * normal }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Effect {
    Move(Vec2),
    Button(usize, bool),
    Wheel(i32),
    Haptic(usize, f32),
    /// The user let go of the screen and it has come to rest.
    Placed,
}

#[derive(Clone, Copy, Debug)]
enum Mode {
    Idle,
    Press { hand: usize, button: usize },
    Grab { hand: usize, offset: Pose, resize: Option<(Vec3, Vec3, f32)> },
}

pub struct Interaction {
    mode: Mode,
    active: usize,
    was: [([bool; 3], bool); 2],
    cursor: Option<Smooth>,
    frozen: Option<(Vec2, f32)>,
    wheel: f32,
    glide: Option<Glide>,
    pub glide_seconds: f32,
    /// Smallest and largest it can be resized to.
    pub widths: (f32, f32),
}

impl Default for Interaction {
    fn default() -> Self {
        // Counted as already held, so a button that's down when a screen appears does nothing.
        Interaction { mode: Mode::Idle, active: 1, was: [([true; 3], true); 2], cursor: None, frozen: None, wheel: 0.0, glide: None, glide_seconds: GLIDE_DEFAULT, widths: WIDTH_RANGE }
    }
}

impl Interaction {
    pub fn new(glide_seconds: f32) -> Self {
        Interaction { glide_seconds, ..Default::default() }
    }

    /// The hand whose laser is drawn and which controls the mouse.
    pub fn active(&self) -> usize {
        self.active
    }

    /// Where the mouse has been put, which is steadier than where the hand points. None while the screen's held.
    pub fn aimed(&self) -> Option<Vec2> {
        if matches!(self.mode, Mode::Grab { .. }) {
            return None;
        }
        self.frozen.map(|f| f.0).or(self.cursor.as_ref().map(|c| c.value))
    }

    /// The hand that's dragging, or holding the screen, until it lets go.
    pub fn busy_hand(&self) -> Option<usize> {
        match self.mode {
            Mode::Press { hand, .. } | Mode::Grab { hand, .. } => Some(hand),
            Mode::Idle => None,
        }
    }

    /// Whether this hand is holding the screen to move or resize it.
    pub fn held_by(&self, hand: usize) -> bool {
        matches!(self.mode, Mode::Grab { hand: h, .. } if h == hand)
    }

    /// Ends everything in progress: releases a held mouse button and finishes any glide at once.
    pub fn cancel(&mut self, screen: &mut Placement) -> Vec<Effect> {
        let mut out = Vec::new();
        if let Mode::Press { button, .. } = self.mode {
            out.push(Effect::Button(button, false));
        }
        if let Some(g) = &self.glide {
            screen.pose = g.target;
            out.push(Effect::Placed);
        }
        *self = Interaction { active: self.active, glide_seconds: self.glide_seconds, widths: self.widths, ..Default::default() };
        out
    }

    /// Turns the screen to face the viewer where it is, unless a hand has it.
    pub fn face(&mut self, upright: Upright, screen: &Placement) {
        if !matches!(self.mode, Mode::Grab { .. }) {
            let glide = self.glide.get_or_insert(Glide::at(screen.pose));
            glide.target.rot = upright.facing_from(&glide.target);
        }
    }

    pub fn step(&mut self, dt: f32, hands: &[Hand; 2], upright: Upright, screen: &mut Placement) -> Vec<Effect> {
        let mut out = Vec::new();
        let was = self.was;
        self.was = [(hands[0].buttons, hands[0].grab), (hands[1].buttons, hands[1].grab)];
        match self.mode {
            Mode::Idle => self.idle(dt, hands, was, upright, screen, &mut out),
            Mode::Press { hand, button } => {
                self.aim(dt, &hands[hand], &mut out);
                if !hands[hand].buttons[button] {
                    out.push(Effect::Button(button, false));
                    self.mode = Mode::Idle;
                }
            }
            Mode::Grab { hand, offset, resize } => {
                let glide = self.glide.get_or_insert(Glide::at(screen.pose));
                self.mode = grab(dt, hand, &hands[hand], offset, resize, upright, screen, &mut glide.target, self.widths);
            }
        }
        // Carries on after letting go, until the screen reaches where it was put.
        if let Some(g) = &mut self.glide {
            let settled = g.step(dt, self.glide_seconds, &mut screen.pose);
            if settled && !matches!(self.mode, Mode::Grab { .. }) {
                screen.pose = g.target;
                self.glide = None;
                out.push(Effect::Placed);
            }
        }
        out
    }

    fn idle(&mut self, dt: f32, hands: &[Hand; 2], was: [([bool; 3], bool); 2], upright: Upright, screen: &Placement, out: &mut Vec<Effect>) {
        // A press must start on the screen. Sweeping across it with the trigger already held does nothing.
        let pressed = |h: usize| (0..3).find(|b| hands[h].buttons[*b] && !was[h].0[*b]);
        let grabbed = |h: usize| hands[h].grab && !was[h].1;
        let on = |h: usize| hands[h].hit.is_some();
        let previous = self.active;
        let acting = [self.active, 1 - self.active].into_iter().find(|&h| on(h) && (pressed(h).is_some() || grabbed(h)));
        if let Some(h) = acting {
            self.active = h;
        } else if !on(self.active) && on(1 - self.active) {
            self.active = 1 - self.active;
        }
        if self.active != previous {
            (self.cursor, self.frozen) = (None, None);
        }
        let h = self.active;
        let hand = &hands[h];
        let Some(hit) = hand.hit else {
            (self.cursor, self.frozen) = (None, None);
            return;
        };
        if grabbed(h) {
            if let Some(pose) = hand.pose {
                self.mode = Mode::Grab { hand: h, offset: hold(&pose, &screen.pose, upright), resize: None };
                self.glide = Some(Glide::at(screen.pose));
                out.push(Effect::Haptic(h, 0.35));
                return;
            }
        }
        if let Some(button) = pressed(h) {
            // Within a double click, stay on the exact spot of the first press.
            if !self.frozen.is_some_and(|(at, _)| at.distance(hit.uv) < FREEZE_DISTANCE) {
                let at = self.cursor.as_ref().map_or(hit.uv, |c| c.value);
                self.frozen = Some((at, FREEZE_SECONDS));
                out.push(Effect::Move(at));
            } else if let Some(f) = &mut self.frozen {
                f.1 = FREEZE_SECONDS;
            }
            out.push(Effect::Button(button, true));
            out.push(Effect::Haptic(h, 0.15));
            self.mode = Mode::Press { hand: h, button };
            return;
        }
        self.aim(dt, hand, out);
        self.scroll(dt, hand.stick, out);
    }

    fn aim(&mut self, dt: f32, hand: &Hand, out: &mut Vec<Effect>) {
        let Some(hit) = hand.hit else { return };
        let cursor = self.cursor.get_or_insert(Smooth::new(hit.uv));
        let to = cursor.step(hit.uv, dt);
        if let Some((at, left)) = &mut self.frozen {
            *left -= dt;
            if *left > 0.0 && at.distance(hit.uv) < FREEZE_DISTANCE {
                return;
            }
            self.frozen = None;
        }
        out.push(Effect::Move(to));
    }

    fn scroll(&mut self, dt: f32, stick: Vec2, out: &mut Vec<Effect>) {
        let speed = scroll_speed(stick);
        if speed == 0.0 {
            self.wheel = 0.0;
            return;
        }
        self.wheel += speed * 120.0 * dt;
        let steps = (self.wheel / WHEEL_STEP).trunc();
        if steps != 0.0 {
            self.wheel -= steps * WHEEL_STEP;
            out.push(Effect::Wheel((steps * WHEEL_STEP) as i32));
        }
    }
}

/// Wheel notches a second for how far a stick is pushed. Up is positive.
pub fn scroll_speed(stick: Vec2) -> f32 {
    let y = stick.y;
    if y.abs() < STICK_DEADZONE || y.abs() < stick.x.abs() {
        return 0.0;
    }
    let t = (y.abs() - STICK_DEADZONE) / (1.0 - STICK_DEADZONE);
    y.signum() * t * t * NOTCHES_PER_SECOND
}

/// A weighted, never-overshooting spring: motion starts and stops gently instead of snapping to the hand.
struct Glide {
    target: Pose,
    speed: Vec3,
    spin: Vec3,
}

impl Glide {
    fn at(pose: Pose) -> Self {
        Glide { target: pose, speed: Vec3::ZERO, spin: Vec3::ZERO }
    }

    /// Moves `pose` toward the target. True once it's as good as there.
    fn step(&mut self, dt: f32, seconds: f32, pose: &mut Pose) -> bool {
        // A critically damped spring is within 5% of its target after 4.74 / stiffness seconds.
        let stiffness = 4.74 / seconds.max(0.01);
        let gap = spring(pose.pos - self.target.pos, &mut self.speed, stiffness, dt);
        let mut turn = pose.rot * self.target.rot.inverse();
        if turn.w < 0.0 {
            turn = -turn;
        }
        let twist = spring(turn.to_scaled_axis(), &mut self.spin, stiffness * TURN_FASTER, dt);
        pose.pos = self.target.pos + gap;
        pose.rot = (Quat::from_scaled_axis(twist) * self.target.rot).normalize();
        gap.length() < 5e-4 && twist.length() < 1e-3 && self.speed.length() < 5e-3 && self.spin.length() < 1e-2
    }
}

/// Exact solution, so it behaves the same at any frame rate.
fn spring(gap: Vec3, speed: &mut Vec3, stiffness: f32, dt: f32) -> Vec3 {
    let decay = (-stiffness * dt).exp();
    let push = *speed + gap * stiffness;
    let next = (gap + push * dt) * decay;
    *speed = (*speed - push * stiffness * dt) * decay;
    next
}

/// While one hand holds something, either stick pushes and pulls it, and the free one does nothing else.
/// With both hands holding something, each keeps its own.
pub fn share_sticks(hands: &mut [Hand; 2], holding: [bool; 2]) {
    if holding[0] == holding[1] {
        return;
    }
    let holder = holding[1] as usize;
    let free = std::mem::take(&mut hands[1 - holder].stick);
    if free.y.abs() > hands[holder].stick.y.abs() {
        hands[holder].stick = free;
    }
}

/// Where a screen is relative to the hand taking hold of it.
fn hold(hand: &Pose, screen: &Pose, upright: Upright) -> Pose {
    hand.to_local(&Pose { pos: screen.pos, rot: upright.unsettle(screen) })
}

#[allow(clippy::too_many_arguments)]
fn grab(dt: f32, index: usize, hand: &Hand, mut offset: Pose, resize: Option<(Vec3, Vec3, f32)>, upright: Upright, screen: &mut Placement, goal: &mut Pose, widths: (f32, f32)) -> Mode {
    if !hand.grab {
        return Mode::Idle;
    }
    // Tracking lost for a moment: hold still until it's back.
    let Some(pose) = hand.pose else { return Mode::Grab { hand: index, offset, resize } };
    if hand.buttons[0] {
        let (from, direction, width) = resize.unwrap_or((pose.pos, pose.forward(), screen.width));
        let moved = (pose.pos - from).dot(direction);
        screen.width = (width * (moved * RESIZE_SPEED).exp()).clamp(widths.0, widths.1);
        return Mode::Grab { hand: index, offset, resize: Some((from, direction, width)) };
    }
    if resize.is_some() {
        // The hand moved while resizing, so take hold again from where it is now.
        offset = hold(&pose, goal, upright);
    }
    if hand.stick.y.abs() > STICK_DEADZONE {
        let distance = -offset.pos.z;
        let to = distance * (hand.stick.y * PUSH_SPEED * dt).exp();
        offset.pos.z = -to.clamp(MIN_DISTANCE.min(distance), MAX_DISTANCE.max(distance));
    }
    let target = pose.then(&offset);
    *goal = Pose { pos: target.pos, rot: upright.settle(&target) };
    Mode::Grab { hand: index, offset, resize: None }
}

/// Keeps held screens from ending up slightly crooked, or not quite facing the viewer.
#[derive(Clone, Copy, Debug, Default)]
pub struct Upright {
    /// The direction they level themselves against. Zero leaves them as they are.
    pub up: Vec3,
    /// They're held level until rolled this many degrees. Under half a degree is off.
    pub within: f32,
    /// Where the viewer's head is.
    pub head: Vec3,
    /// They're held facing the head until turned this many degrees away. Under half a degree is off, and `FACE_ALWAYS` never lets go.
    pub facing: f32,
}

impl Upright {
    /// How far `rot` is rolled from level in radians, and how much that means, 0 to 1.
    fn tilt(&self, rot: Quat) -> (f32, f32) {
        let normal = rot * Vec3::Z;
        let level = self.up.cross(normal);
        // Facing straight up or down, "level" has no meaning, so the hold fades out on the way there.
        let firm = ((level.length() - 0.3) / 0.3).clamp(0.0, 1.0);
        let right = rot * Vec3::X;
        (normal.dot(level.cross(right)).atan2(level.dot(right)), firm)
    }

    /// How far `rot` is rolled from level, and how far it can roll before it shows. In radians.
    fn roll(&self, rot: Quat) -> Option<(f32, f32)> {
        let (roll, firm) = self.tilt(rot);
        (self.within >= 0.5 && firm > 0.0).then_some((roll, self.within.to_radians() * firm))
    }

    /// How far a screen is turned away from the viewer in radians, and the way to turn it back.
    fn away(&self, pose: &Pose) -> (f32, Vec3) {
        let normal = pose.rot * Vec3::Z;
        let to = (self.head - pose.pos).normalize_or(normal);
        let axis = normal.cross(to);
        // Facing exactly backwards, any way round will do.
        (axis.length().atan2(normal.dot(to)), axis.try_normalize().unwrap_or(pose.rot * Vec3::Y))
    }

    /// Facing the viewer from where it is, and level.
    pub fn facing_from(&self, pose: &Pose) -> Quat {
        let (away, axis) = self.away(pose);
        let rot = turned(pose.rot, axis, away);
        let (roll, firm) = self.tilt(rot);
        rolled(rot, -roll * firm)
    }

    /// How a screen sits when the hand has put it at `held`.
    fn settle(&self, held: &Pose) -> Quat {
        if self.facing >= FACE_ALWAYS {
            return self.facing_from(held);
        }
        let mut rot = held.rot;
        if self.facing >= 0.5 {
            let (away, axis) = self.away(held);
            rot = turned(rot, axis, away - ease_out(away, self.facing.to_radians()));
        }
        self.roll(rot).map_or(rot, |(roll, within)| rolled(rot, ease_out(roll, within) - roll))
    }

    /// The opposite: how the hand would have turned a screen that sits like this, so that taking hold of it doesn't move it.
    fn unsettle(&self, screen: &Pose) -> Quat {
        let mut rot = screen.rot;
        if let Some((roll, within)) = self.roll(rot) {
            let to = if roll.abs() < STRAIGHT_ENOUGH.to_radians() { 0.0 } else { before_easing(roll, within) };
            rot = rolled(rot, to - roll);
        }
        if self.facing >= 0.5 {
            let (away, axis) = self.away(&Pose { rot, ..*screen });
            let within = self.facing.to_radians();
            // Closer than this it was most likely meant to face them, and they've moved a little since.
            let to = if away < within / 2.0 { 0.0 } else { before_easing(away, within) };
            rot = turned(rot, axis, away - to);
        }
        rot
    }
}

fn turned(rot: Quat, axis: Vec3, by: f32) -> Quat {
    (Quat::from_axis_angle(axis, by) * rot).normalize()
}

fn rolled(rot: Quat, by: f32) -> Quat {
    (rot * Quat::from_rotation_z(by)).normalize()
}

/// Nothing up to `within`, then gradually catches up with the hand by three times that.
fn ease_out(angle: f32, within: f32) -> f32 {
    let t = ((angle.abs() - within) / (within * 2.0)).clamp(0.0, 1.0);
    if t >= 1.0 {
        return angle;
    }
    // Starts still and arrives at the hand's own speed.
    (within * t * t * (7.0 - 4.0 * t)).copysign(angle)
}

/// The opposite of `ease_out`.
fn before_easing(angle: f32, within: f32) -> f32 {
    let (mut low, mut high) = (0.0, angle.abs().max(within * 3.0));
    for _ in 0..24 {
        let mid = (low + high) / 2.0;
        if ease_out(mid, within) < angle.abs() { low = mid } else { high = mid }
    }
    high.copysign(angle)
}

/// One Euro filter: steady when the hand is still, immediate when it moves.
struct Smooth {
    value: Vec2,
    raw: Vec2,
    speed: f32,
}

impl Smooth {
    fn new(at: Vec2) -> Self {
        Smooth { value: at, raw: at, speed: 0.0 }
    }
    fn step(&mut self, to: Vec2, dt: f32) -> Vec2 {
        let dt = dt.max(1e-4);
        let blend = |cutoff: f32| 1.0 - (-std::f32::consts::TAU * cutoff * dt).exp();
        self.speed += (to.distance(self.raw) / dt - self.speed) * blend(3.0);
        self.raw = to;
        self.value = self.value.lerp(to, blend(2.5 + 40.0 * self.speed));
        self.value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const DT: f32 = 1.0 / 120.0;

    fn screen() -> Placement {
        Placement { pose: Pose { pos: Vec3::new(0.0, 1.5, -1.5), rot: Quat::IDENTITY }, width: 1.8 }
    }
    fn hand_at(pos: Vec3, uv: Option<Vec2>) -> Hand {
        Hand {
            pose: Some(Pose { pos, rot: Quat::IDENTITY }),
            hit: uv.map(|uv| Hit { uv, point: Vec3::ZERO, normal: Vec3::Z }),
            ..Default::default()
        }
    }
    fn right(uv: Vec2) -> [Hand; 2] {
        [Hand::default(), hand_at(Vec3::new(0.0, 1.5, 0.0), Some(uv))]
    }
    fn buttons(e: &[Effect]) -> Vec<Effect> {
        e.iter().copied().filter(|e| matches!(e, Effect::Button(..))).collect()
    }
    fn moves(e: &[Effect]) -> Vec<Effect> {
        e.iter().copied().filter(|e| matches!(e, Effect::Move(..))).collect()
    }
    const KEEP: Upright = Upright { up: Vec3::Y, within: 10.0, head: Vec3::ZERO, facing: 0.0 };
    const FACE: Upright = Upright { head: Vec3::new(0.0, 1.5, 0.0), facing: 15.0, ..KEEP };
    const MID: Vec2 = Vec2::new(0.5, 0.5);

    #[test]
    fn curves_the_way_steamvr_does() {
        // What SteamVR said about pointing at a real overlay from its centre, 2 metres away.
        let screen = Placement { pose: Pose { pos: Vec3::new(0.0, 1.5, -2.0), rot: Quat::IDENTITY }, width: 1.92 };
        let from = Vec3::new(0.0, 1.5, 0.0);
        let aim = |x: f32, y: f32| Pose { pos: from, rot: Quat::from_rotation_arc(Vec3::NEG_Z, Vec3::new(x, y, -2.0).normalize()) };
        let hit = screen.meet_curved(16.0 / 9.0, 90.0, &aim(0.8, 0.0)).unwrap();
        assert!(hit.uv.distance(Vec2::new(0.89410484, 0.5)) < 1e-3, "{}", hit.uv);
        assert!(hit.point.distance(Vec3::new(0.709268, 1.5, -1.77317)) < 1e-3, "{}", hit.point);
        assert!(hit.normal.distance(Vec3::new(-0.5802686, 0.0, 0.81442523)) < 1e-2, "{}", hit.normal);
        let up = screen.meet_curved(16.0 / 9.0, 90.0, &aim(0.0, 0.4)).unwrap();
        assert!(up.uv.distance(Vec2::new(0.5, 0.12962961)) < 1e-3, "{}", up.uv);
        // Hardly curved is as good as flat.
        let (a, b) = (screen.meet_curved(1.8, 0.2, &aim(0.5, 0.2)).unwrap(), screen.meet(1.8, &aim(0.5, 0.2)).unwrap());
        assert!(a.uv.distance(b.uv) < 1e-3 && a.point.distance(b.point) < 2e-3);
    }

    #[test]
    fn click_presses_and_releases_once() {
        let (mut i, mut s) = (Interaction::default(), screen());
        let mut h = right(MID);
        i.step(DT, &h, KEEP, &mut s);
        h[1].buttons[0] = true;
        assert_eq!(buttons(&i.step(DT, &h, KEEP, &mut s)), [Effect::Button(0, true)]);
        assert!(buttons(&i.step(DT, &h, KEEP, &mut s)).is_empty());
        h[1].buttons[0] = false;
        assert_eq!(buttons(&i.step(DT, &h, KEEP, &mut s)), [Effect::Button(0, false)]);
    }

    #[test]
    fn trigger_held_before_reaching_the_screen_does_nothing() {
        let (mut i, mut s) = (Interaction::default(), screen());
        let mut h = [Hand::default(), hand_at(Vec3::ZERO, None)];
        i.step(DT, &h, KEEP, &mut s);
        h[1].buttons[0] = true;
        h[1].grab = true;
        i.step(DT, &h, KEEP, &mut s);
        h[1].hit = right(MID)[1].hit;
        let e = i.step(DT, &h, KEEP, &mut s);
        assert!(buttons(&e).is_empty() && matches!(i.mode, Mode::Idle));
    }

    #[test]
    fn jitter_during_a_double_click_does_not_move_the_cursor() {
        let (mut i, mut s) = (Interaction::default(), screen());
        i.step(DT, &right(MID), KEEP, &mut s);
        let mut seen = Vec::new();
        for frame in 0..24 {
            let mut h = right(MID + Vec2::splat(if frame % 2 == 0 { 0.004 } else { -0.004 }));
            h[1].buttons[0] = frame < 6 || (12..18).contains(&frame);
            seen.extend(i.step(DT, &h, KEEP, &mut s));
        }
        assert_eq!(buttons(&seen).len(), 4);
        assert_eq!(moves(&seen).len(), 1);
    }

    #[test]
    fn dragging_follows_the_hand_at_once_and_survives_leaving_the_edge() {
        let (mut i, mut s) = (Interaction::default(), screen());
        i.step(DT, &right(MID), KEEP, &mut s);
        let mut h = right(MID);
        h[1].buttons[0] = true;
        i.step(DT, &h, KEEP, &mut s);
        h[1].hit.as_mut().unwrap().uv = Vec2::new(0.6, 0.5);
        assert_eq!(moves(&i.step(DT, &h, KEEP, &mut s)).len(), 1);
        h[1].hit = None;
        assert!(i.step(DT, &h, KEEP, &mut s).is_empty());
        h[1].buttons[0] = false;
        assert_eq!(buttons(&i.step(DT, &h, KEEP, &mut s)), [Effect::Button(0, false)]);
    }

    #[test]
    fn grabbing_does_not_jump_and_then_follows_the_hand() {
        let (mut i, mut s) = (Interaction::default(), screen());
        let mut h = right(MID);
        i.step(DT, &h, KEEP, &mut s);
        h[1].grab = true;
        for _ in 0..10 {
            i.step(DT, &h, KEEP, &mut s);
        }
        assert!(s.pose.pos.distance(screen().pose.pos) < 1e-4);
        h[1].pose.as_mut().unwrap().pos.x += 0.5;
        for _ in 0..120 {
            i.step(DT, &h, KEEP, &mut s);
        }
        assert!((s.pose.pos.x - 0.5).abs() < 1e-3);
        h[1].grab = false;
        assert_eq!(i.step(DT, &h, KEEP, &mut s), [Effect::Placed]);
    }

    #[test]
    fn stick_pushes_away_while_held() {
        let (mut i, mut s) = (Interaction::default(), screen());
        let mut h = right(MID);
        i.step(DT, &h, KEEP, &mut s);
        h[1].grab = true;
        h[1].stick.y = 1.0;
        for _ in 0..60 {
            assert!(!i.step(DT, &h, KEEP, &mut s).iter().any(|e| matches!(e, Effect::Wheel(_))));
        }
        assert!(s.pose.pos.z < -2.0, "{:?}", s.pose.pos);
    }

    #[test]
    fn either_stick_moves_what_one_hand_holds() {
        let sticks = |left: f32, right: f32, holding| {
            let mut h = [Hand::default(); 2];
            (h[0].stick.y, h[1].stick.y) = (left, right);
            share_sticks(&mut h, holding);
            [h[0].stick.y, h[1].stick.y]
        };
        for y in [1.0, -1.0] {
            assert_eq!(sticks(y, 0.0, [false, true]), [0.0, y]);
            assert_eq!(sticks(0.0, y, [false, true]), [0.0, y]);
            assert_eq!(sticks(y, 0.0, [true, false]), [y, 0.0]);
            assert_eq!(sticks(0.0, y, [true, false]), [y, 0.0]);
        }
        // Both together are no faster than one, and hands with a screen each, or none, keep their own.
        assert_eq!(sticks(1.0, 1.0, [true, false]), [1.0, 0.0]);
        assert_eq!(sticks(1.0, -0.5, [true, true]), [1.0, -0.5]);
        assert_eq!(sticks(1.0, -0.5, [false, false]), [1.0, -0.5]);
    }

    #[test]
    fn resizing_keeps_position_never_clicks_and_never_jumps_after() {
        let (mut i, mut s) = (Interaction::default(), screen());
        let mut h = right(MID);
        i.step(DT, &h, KEEP, &mut s);
        h[1].grab = true;
        i.step(DT, &h, KEEP, &mut s);
        h[1].buttons[0] = true;
        let mut seen = i.step(DT, &h, KEEP, &mut s);
        h[1].pose.as_mut().unwrap().pos.z -= 0.2;
        seen.extend(i.step(DT, &h, KEEP, &mut s));
        assert!(s.width > 3.0 && s.pose.pos.distance(screen().pose.pos) < 1e-4);
        h[1].buttons[0] = false;
        for _ in 0..60 {
            seen.extend(i.step(DT, &h, KEEP, &mut s));
        }
        assert!(s.pose.pos.distance(screen().pose.pos) < 1e-3);
        assert!(buttons(&seen).is_empty());
    }

    fn roll(deg: f32) -> Quat {
        Quat::from_rotation_z(deg.to_radians())
    }
    fn degrees(rot: Quat) -> f32 {
        KEEP.roll(rot).unwrap().0.to_degrees()
    }
    fn settle(upright: Upright, rot: Quat) -> Quat {
        upright.settle(&Pose { rot, ..screen().pose })
    }
    /// Degrees from facing the viewer.
    fn away(p: &Pose) -> f32 {
        FACE.away(p).0.to_degrees()
    }

    #[test]
    fn a_moved_screen_still_faces_the_viewer() {
        let (mut i, mut s) = (Interaction::default(), screen());
        let mut h = right(MID);
        // Held low and to the side, pointing up at it.
        let from = Vec3::new(0.25, 1.1, -0.2);
        h[1].pose = Some(Pose { pos: from, rot: Quat::from_rotation_arc(Vec3::NEG_Z, (s.pose.pos - from).normalize()) });
        i.step(DT, &h, FACE, &mut s);
        h[1].grab = true;
        i.step(DT, &h, FACE, &mut s);
        // Swung round, moved and pushed away, all without meaning to turn it.
        let p = h[1].pose.as_mut().unwrap();
        (p.pos, p.rot) = (p.pos + Vec3::new(0.15, 0.1, 0.0), Quat::from_rotation_y(-0.7) * p.rot);
        h[1].stick.y = 1.0;
        (0..40).for_each(|_| drop(i.step(DT, &h, FACE, &mut s)));
        h[1].stick.y = 0.0;
        (0..120).for_each(|_| drop(i.step(DT, &h, FACE, &mut s)));
        assert!(s.pose.pos.distance(screen().pose.pos) > 0.8, "{}", s.pose.pos);
        assert!(away(&s.pose) < 0.1 && degrees(s.pose.rot).abs() < 0.1, "{} {}", away(&s.pose), degrees(s.pose.rot));
    }

    #[test]
    fn turning_a_screen_far_enough_eases_it_away_from_the_viewer() {
        for turn in [Quat::from_rotation_y as fn(f32) -> Quat, Quat::from_rotation_x] {
            let all: Vec<f32> = (0..=600).map(|i| away(&Pose { rot: settle(FACE, turn((i as f32 / 10.0).to_radians())), ..screen().pose })).collect();
            assert!(all[..=149].iter().all(|a| *a < 0.05) && (all[450] - 45.0).abs() < 0.1 && (all[600] - 60.0).abs() < 0.1);
            assert!(all.windows(2).all(|w| (-0.05..0.25).contains(&(w[1] - w[0]))), "{all:?}");
        }
        let off = Upright { facing: 0.0, ..FACE };
        assert!(settle(off, Quat::from_rotation_y(0.05)).angle_between(Quat::from_rotation_y(0.05)) < 1e-3);
    }

    #[test]
    fn taking_hold_again_keeps_an_angle_that_was_meant() {
        for deg in [-60.0f32, -20.0, 5.0, 10.0, 30.0] {
            for turn in [Quat::from_rotation_y as fn(f32) -> Quat, Quat::from_rotation_x] {
                let (mut i, mut s) = (Interaction::default(), screen());
                s.pose.rot = turn(deg.to_radians()) * roll(15.0);
                let was = s.pose.rot;
                let mut h = right(MID);
                i.step(DT, &h, FACE, &mut s);
                h[1].grab = true;
                (0..120).for_each(|_| drop(i.step(DT, &h, FACE, &mut s)));
                if deg.abs() < 7.5 {
                    assert!(away(&s.pose) < 0.1, "{deg} became {}", away(&s.pose));
                } else {
                    assert!(s.pose.rot.angle_between(was).to_degrees() < 0.2, "{deg} became {}", away(&s.pose));
                }
            }
        }
    }

    #[test]
    fn always_facing_ignores_the_wrist() {
        let always = Upright { facing: FACE_ALWAYS, ..FACE };
        for rot in [roll(70.0), Quat::from_rotation_y(2.0), Quat::from_rotation_x(-1.0) * roll(-40.0), Quat::from_rotation_y(std::f32::consts::PI)] {
            assert!(settle(always, rot).angle_between(Quat::IDENTITY) < 2e-3, "{rot}");
        }
        // Straight overhead, or right on top of the viewer, is still a place.
        for pos in [FACE.head + Vec3::Y, FACE.head] {
            assert!(always.settle(&Pose { pos, rot: roll(10.0) }).is_normalized());
        }
    }

    #[test]
    fn asking_a_screen_to_face_you_turns_it_on_the_spot() {
        let (mut i, mut s) = (Interaction::default(), screen());
        s.pose = Pose { pos: Vec3::new(1.0, 2.2, -1.0), rot: Quat::from_rotation_y(0.5) * roll(25.0) };
        let (pos, h) = (s.pose.pos, [Hand::default(); 2]);
        // Whatever the sliders say.
        i.face(Upright { within: 0.0, facing: 0.0, ..FACE }, &s);
        let placed = (0..240).flat_map(|_| i.step(DT, &h, FACE, &mut s)).filter(|e| *e == Effect::Placed).count();
        assert!(placed == 1 && s.pose.pos.distance(pos) < 1e-4);
        assert!(away(&s.pose) < 0.1 && degrees(s.pose.rot).abs() < 0.1);
    }

    #[test]
    fn small_rolls_stay_level_and_bigger_ones_ease_out() {
        for deg in [0.0, 4.0, -9.0] {
            assert!(settle(KEEP, roll(deg)).angle_between(Quat::IDENTITY) < 1e-3);
        }
        for deg in [30.0, 60.0, -75.0, 170.0] {
            assert!(settle(KEEP, roll(deg)).angle_between(roll(deg)) < 1e-3);
        }
        // Every tenth of a degree the hand turns moves the screen the same way, and never by a jump.
        let all: Vec<f32> = (0..=500).map(|i| degrees(settle(KEEP, roll(i as f32 / 10.0)))).collect();
        assert!(all.windows(2).all(|w| (-0.01..0.22).contains(&(w[1] - w[0]))), "{all:?}");
        // Lying on your side, "level" follows the head instead.
        let lying = Upright { up: roll(90.0) * Vec3::Y, ..KEEP };
        assert!(settle(lying, roll(84.0)).angle_between(roll(90.0)) < 1e-3);
        let off = Upright { within: 0.0, ..KEEP };
        assert_eq!(settle(off, roll(3.0)), roll(3.0));
    }

    #[test]
    fn levelling_fades_out_towards_facing_straight_up() {
        let tilted = |pitch: f32| Quat::from_rotation_x(pitch.to_radians()) * roll(8.0);
        let left = |pitch: f32| settle(KEEP, tilted(pitch)).angle_between(tilted(pitch)).to_degrees();
        assert!((left(40.0) - 8.0).abs() < 0.1 && left(85.0) < 1e-2);
        let all: Vec<f32> = (0..=900).map(|i| left(i as f32 / 10.0)).collect();
        assert!(all.windows(2).all(|w| (w[1] - w[0]).abs() < 0.3), "{all:?}");
    }

    #[test]
    fn taking_hold_again_keeps_the_tilt_it_was_left_at() {
        for deg in [-25.0, -5.0, 4.0, 15.0, 28.0, 50.0] {
            let (mut i, mut s) = (Interaction::default(), screen());
            s.pose.rot = roll(deg);
            let mut h = right(MID);
            i.step(DT, &h, KEEP, &mut s);
            for _ in 0..3 {
                h[1].grab = true;
                (0..60).for_each(|_| drop(i.step(DT, &h, KEEP, &mut s)));
                // Resizing takes hold again too.
                h[1].buttons[0] = true;
                (0..5).for_each(|_| drop(i.step(DT, &h, KEEP, &mut s)));
                (h[1].buttons[0], h[1].grab) = (false, false);
                (0..120).for_each(|_| drop(i.step(DT, &h, KEEP, &mut s)));
            }
            assert!((degrees(s.pose.rot) - deg).abs() < 0.1, "{deg} became {}", degrees(s.pose.rot));
        }
    }

    #[test]
    fn hardly_crooked_screens_straighten_when_held() {
        let (mut i, mut s) = (Interaction::default(), screen());
        s.pose.rot = roll(1.0);
        let mut h = right(MID);
        i.step(DT, &h, KEEP, &mut s);
        h[1].grab = true;
        (0..120).for_each(|_| drop(i.step(DT, &h, KEEP, &mut s)));
        assert!(degrees(s.pose.rot).abs() < 0.01);
    }

    #[test]
    fn the_other_hand_takes_over_by_clicking() {
        let (mut i, mut s) = (Interaction::default(), screen());
        let mut h = [hand_at(Vec3::ZERO, Some(Vec2::new(0.1, 0.1))), hand_at(Vec3::ZERO, Some(MID))];
        i.step(DT, &h, KEEP, &mut s);
        assert_eq!(i.active(), 1);
        h[0].buttons[0] = true;
        let e = i.step(DT, &h, KEEP, &mut s);
        assert_eq!(i.active(), 0);
        assert_eq!(e[..2], [Effect::Move(Vec2::new(0.1, 0.1)), Effect::Button(0, true)]);
    }

    #[test]
    fn full_stick_scrolls_about_twelve_notches_a_second() {
        let (mut i, mut s) = (Interaction::default(), screen());
        let mut h = right(MID);
        h[1].stick.y = 1.0;
        let total: i32 = (0..120).flat_map(|_| i.step(DT, &h, KEEP, &mut s))
            .map(|e| if let Effect::Wheel(w) = e { w } else { 0 }).sum();
        assert!((1380..=1440).contains(&total), "{total}");
    }

    #[test]
    fn hiding_mid_drag_releases_the_button() {
        let (mut i, mut s) = (Interaction::default(), screen());
        let mut h = right(MID);
        i.step(DT, &h, KEEP, &mut s);
        h[1].buttons[1] = true;
        i.step(DT, &h, KEEP, &mut s);
        assert_eq!(i.cancel(&mut s), [Effect::Button(1, false)]);
        assert!(buttons(&i.step(DT, &h, KEEP, &mut s)).is_empty());
    }

    /// Grabs, then moves the hand 0.5 m right in one frame.
    fn yank(i: &mut Interaction, s: &mut Placement) -> [Hand; 2] {
        let mut h = right(MID);
        i.step(DT, &h, KEEP, s);
        h[1].grab = true;
        i.step(DT, &h, KEEP, s);
        h[1].pose.as_mut().unwrap().pos.x += 0.5;
        h
    }

    #[test]
    fn a_held_screen_eases_in_and_out_without_overshooting() {
        let (mut i, mut s) = (Interaction::default(), screen());
        let h = yank(&mut i, &mut s);
        let mut xs = vec![0.0];
        for _ in 0..60 {
            i.step(DT, &h, KEEP, &mut s);
            xs.push(s.pose.pos.x);
        }
        let steps: Vec<f32> = xs.windows(2).map(|w| w[1] - w[0]).collect();
        let fastest = steps.iter().cloned().fold(0.0, f32::max);
        assert!(steps[0] < fastest * 0.5, "starts gently");
        assert!(steps.iter().all(|d| *d >= -1e-5) && xs.iter().all(|x| *x <= 0.5001), "never overshoots");
        assert!(xs[(GLIDE_DEFAULT / DT) as usize] > 0.47, "arrives on time");
    }

    #[test]
    fn letting_go_finishes_the_glide_then_reports_once() {
        let (mut i, mut s) = (Interaction::default(), screen());
        let mut h = yank(&mut i, &mut s);
        i.step(DT, &h, KEEP, &mut s);
        h[1].grab = false;
        let at_release = s.pose.pos.x;
        let mut placed = 0;
        for _ in 0..240 {
            placed += i.step(DT, &h, KEEP, &mut s).iter().filter(|e| **e == Effect::Placed).count();
        }
        assert!(at_release < 0.1 && (s.pose.pos.x - 0.5).abs() < 1e-3 && placed == 1);
    }

    #[test]
    fn hiding_mid_glide_puts_the_screen_where_it_was_heading() {
        let (mut i, mut s) = (Interaction::default(), screen());
        let h = yank(&mut i, &mut s);
        i.step(DT, &h, KEEP, &mut s);
        assert_eq!(i.cancel(&mut s), [Effect::Placed]);
        assert!((s.pose.pos.x - 0.5).abs() < 1e-3);
    }

    #[test]
    fn glide_is_the_same_at_any_frame_rate() {
        let end = |fps: u32| {
            let (mut g, mut p) = (Glide::at(screen().pose), Pose { pos: Vec3::ZERO, rot: Quat::from_rotation_y(1.0) });
            (0..fps / 10).for_each(|_| { g.step(1.0 / fps as f32, 0.25, &mut p); });
            p
        };
        let (a, b) = (end(70), end(120));
        assert!(a.pos.distance(b.pos) < 1e-3 && a.rot.angle_between(b.rot) < 2e-3);
    }

    #[test]
    fn spots_are_where_pointing_finds_them() {
        let screen = Placement { pose: Pose { pos: Vec3::new(0.3, 1.5, -2.0), rot: Quat::from_rotation_y(0.4) * Quat::from_rotation_x(-0.2) }, width: 1.9 };
        for arc in [0.0, 45.0, 90.0, 180.0] {
            for uv in [Vec2::new(0.5, 0.5), Vec2::new(0.1, 0.9), Vec2::new(0.95, 0.2)] {
                let spot = screen.spot(16.0 / 9.0, arc, uv);
                let from = screen.pose.pos + screen.pose.rot * Vec3::new(0.05, 0.02, 0.5);
                let hand = Pose { pos: from, rot: Quat::from_rotation_arc(Vec3::NEG_Z, (spot.point - from).normalize()) };
                let hit = screen.meet_curved(16.0 / 9.0, arc, &hand).unwrap();
                assert!(hit.uv.distance(uv) < 1e-3 && hit.point.distance(spot.point) < 1e-3 && hit.normal.distance(spot.normal) < 1e-2, "{arc} {uv}: {hit:?} {spot:?}");
            }
        }
    }

    #[test]
    fn the_shown_cursor_is_where_clicks_land() {
        let (mut i, mut s) = (Interaction::default(), screen());
        let mut last = None;
        let mut step = |i: &mut Interaction, h: [Hand; 2]| {
            for e in i.step(DT, &h, KEEP, &mut s) {
                if let Effect::Move(at) = e {
                    last = Some(at);
                }
            }
            assert_eq!(i.aimed(), last);
        };
        step(&mut i, right(MID));
        for n in 0..40 {
            // A press part way through, which holds it still while the hand shakes.
            let mut h = right(MID + Vec2::new(0.004 * (n % 3) as f32, 0.0));
            h[1].buttons[0] = (10..20).contains(&n);
            step(&mut i, h);
        }
        let mut h = right(MID);
        h[1].grab = true;
        i.step(DT, &h, KEEP, &mut s);
        assert_eq!(i.aimed(), None);
    }

    #[test]
    fn flat_panels_are_met_from_the_front_only() {
        let panel = Placement { pose: Pose { pos: Vec3::new(0.0, 1.0, -2.0), rot: Quat::IDENTITY }, width: 2.0 };
        let hand = |to: Vec3| {
            let pos = Vec3::new(0.0, 1.0, 0.0);
            Pose { pos, rot: Quat::from_rotation_arc(Vec3::NEG_Z, (to - pos).normalize()) }
        };
        let hit = panel.meet(2.0, &hand(Vec3::new(0.5, 1.25, -2.0))).unwrap();
        assert!(hit.uv.distance(Vec2::new(0.75, 0.25)) < 1e-5 && hit.inside(), "{hit:?}");
        assert!(!panel.meet(2.0, &hand(Vec3::new(0.5, 1.6, -2.0))).unwrap().inside());
        assert!(panel.meet(2.0, &hand(Vec3::new(0.0, 1.0, 1.0))).is_none());
        let behind = Pose { pos: Vec3::new(0.0, 1.0, -3.0), rot: Quat::from_rotation_y(std::f32::consts::PI) };
        assert!(panel.meet(2.0, &behind).is_none());
    }
}
