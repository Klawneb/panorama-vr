//! When the wrist menu shows. No SteamVR calls.
use crate::interact::Pose;
use crate::menu::{GAUGES, WRIST};
use glam::{Quat, Vec3};

/// Once showing, it takes this many more degrees to go away, so it can't flicker at the edge.
const SLACK: f32 = 10.0;
const FADE_SECONDS: f32 = 0.12;
/// It can't be left further than this from the controller.
pub const REACH: f32 = 0.35;

/// Past this it's too edge-on to read or point at.
const EDGE_ON: f32 = 85.0;

/// Whether the wrist is twisted to within `range` degrees of turning the menu towards the viewer's head.
/// Only rotation around the menu's long side counts, which lies along the forearm, so the angle the arm is held at
/// doesn't use up any of the range. Where they're looking doesn't matter.
pub fn shows(already: bool, menu: &Pose, head: Vec3, range: f32) -> bool {
    let slack = if already { SLACK } else { 0.0 };
    let toward = menu.rot.inverse() * (head - menu.pos);
    let twist = toward.y.atan2(toward.z).abs().to_degrees();
    let facing = toward.angle_between(Vec3::Z).to_degrees();
    twist < range + slack && facing < (EDGE_ON + slack).min(89.0)
}

pub fn fade(alpha: f32, shows: bool, dt: f32) -> f32 {
    let step = dt / FADE_SECONDS;
    (alpha + if shows { step } else { -step }).clamp(0.0, 1.0)
}

/// The same spot on the other wrist.
pub fn mirror(p: &Pose) -> Pose {
    Pose { pos: Vec3::new(-p.pos.x, p.pos.y, p.pos.z), rot: Quat::from_xyzw(p.rot.x, -p.rot.y, -p.rot.z, p.rot.w) }
}

/// From where the menu without gauges is, which is what's saved, to where its whole picture is. That has space for them
/// on top, so its middle is higher.
pub fn whole(p: &Pose, width: f32) -> Pose {
    Pose { pos: p.pos + rise(p, width), ..*p }
}

/// The other way.
pub fn without_gauges(p: &Pose, width: f32) -> Pose {
    Pose { pos: p.pos - rise(p, width), ..*p }
}

fn rise(p: &Pose, width: f32) -> Vec3 {
    p.rot * Vec3::Y * (GAUGES / 2.0 * width / WRIST.0 as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    const HEAD: Vec3 = Vec3::new(0.0, 1.6, 0.0);

    /// A menu half a metre ahead, its long side level, twisted away and then with the arm angled.
    fn menu(twist: f32, arm: f32) -> Pose {
        let rot = Quat::from_rotation_y(arm.to_radians()) * Quat::from_rotation_x(twist.to_radians());
        Pose { pos: HEAD + Vec3::new(0.0, 0.0, -0.5), rot }
    }

    #[test]
    fn depends_on_the_twist() {
        assert!(shows(false, &menu(0.0, 0.0), HEAD, 45.0) && shows(false, &menu(-40.0, 0.0), HEAD, 45.0));
        assert!(!shows(false, &menu(50.0, 0.0), HEAD, 45.0) && !shows(false, &menu(-50.0, 0.0), HEAD, 45.0));
        assert!(!shows(false, &menu(180.0, 0.0), HEAD, 45.0));
    }

    #[test]
    fn the_angle_of_the_arm_uses_up_none_of_the_range() {
        assert!((-80..=80).step_by(10).all(|arm| shows(false, &menu(0.0, arm as f32), HEAD, 20.0)));
        assert!(!shows(false, &menu(0.0, 88.0), HEAD, 20.0), "edge-on");
        assert!(!shows(true, &menu(0.0, 100.0), HEAD, 90.0), "facing away");
    }

    #[test]
    fn holds_on_a_little_once_shown() {
        assert!(shows(true, &menu(50.0, 0.0), HEAD, 45.0));
        assert!(!shows(true, &menu(57.0, 0.0), HEAD, 45.0));
    }

    #[test]
    fn the_other_wrist_is_a_mirror_image() {
        let left = Settings::default().wrist_place;
        let right = mirror(&left);
        let flip = |v: Vec3| Vec3::new(-v.x, v.y, v.z);
        // Same place, facing and upright, with text still reading left to right.
        assert!(right.pos.distance(flip(left.pos)) < 1e-6);
        assert!((right.rot * Vec3::Z).distance(flip(left.rot * Vec3::Z)) < 1e-5);
        assert!((right.rot * Vec3::Y).distance(flip(left.rot * Vec3::Y)) < 1e-5);
        assert!((right.rot * Vec3::X).distance(-flip(left.rot * Vec3::X)) < 1e-5);
        assert_eq!(mirror(&right), left);
    }

    /// The default spot, with the left hand a little below eye level and its forearm turned `across` the body.
    fn default_shows(across: f32, twist: f32) -> bool {
        let rot = Quat::from_rotation_y(-across.to_radians()) * Quat::from_rotation_z(twist.to_radians());
        let hand = Pose { pos: HEAD + Vec3::new(-0.05, -0.3, -0.4), rot };
        let s = Settings::default();
        shows(false, &hand.then(&s.wrist_place), HEAD, s.wrist_angle)
    }

    #[test]
    fn the_default_spot_takes_a_deliberate_twist() {
        for across in [0.0, 30.0, 50.0, 70.0, 90.0] {
            // Held naturally, or rolled a little or the wrong way: never, wherever the arm points.
            assert!((-25..180).step_by(5).all(|t| !default_shows(across, t as f32)), "{across}");
        }
        // Underside turned up: from much the same twist, whether the forearm is half or fully across the body.
        assert!([50.0, 70.0, 90.0].iter().all(|a| default_shows(*a, -50.0) && default_shows(*a, -90.0)));
    }

    #[test]
    fn space_for_gauges_does_not_move_the_buttons() {
        let s = Settings::default();
        let whole_menu = whole(&s.wrist_place, s.wrist_width);
        let bottom = |p: &Pose, tall: f32| p.pos - p.rot * Vec3::Y * (tall / 2.0 * s.wrist_width / WRIST.0 as f32);
        let tall = WRIST.1 as f32;
        assert!(bottom(&whole_menu, tall).distance(bottom(&s.wrist_place, tall - GAUGES)) < 1e-6);
        assert!(without_gauges(&whole_menu, s.wrist_width).pos.distance(s.wrist_place.pos) < 1e-6);
    }

    #[test]
    fn fades_in_and_out() {
        assert_eq!(fade(0.0, true, 1.0), 1.0);
        assert_eq!(fade(1.0, false, 1.0), 0.0);
        assert!((fade(0.0, true, 0.06) - 0.5).abs() < 1e-5);
    }
}
