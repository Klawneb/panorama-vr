//! Controllers, through SteamVR's rebindable actions.
use crate::interact::Hand;
use crate::vr::{call, ivrapplications as apps, ivrinput as slot, Pose, Result, Vr, STANDING};
use glam::Vec2;
use std::ffi::{c_char, CString};

/// Above every game's action sets, so the game stops seeing the same buttons.
const BLOCK_GAME: i32 = 0x0100_0000;

#[repr(C)]
#[derive(Default)]
struct Digital { active: bool, origin: u64, state: bool, changed: bool, time: f32 }
#[repr(C)]
#[derive(Default)]
struct Analog { active: bool, origin: u64, xyz: [f32; 3], delta: [f32; 3], time: f32 }
#[repr(C)]
#[derive(Default)]
struct PoseData { active: bool, origin: u64, pose: Pose }
#[repr(C)]
#[derive(Default)]
struct ActiveSet { set: u64, device: u64, secondary: u64, padding: u32, priority: i32 }

pub struct Input {
    vr: Vr,
    main: u64,
    screen: u64,
    hands: [u64; 2],
    toggle: u64,
    pose: u64,
    haptic: u64,
    buttons: [u64; 3],
    typing: u64,
    grab: u64,
    stick: u64,
    /// For each hand's click, right click, middle click, type and grab: see `press`.
    stale: [[bool; 5]; 2],
}

/// Whether a button counts as down. One that was already down when we started listening is `stale` until it's let
/// go, or holding the trigger while something appears would press it.
fn press(stale: &mut bool, active: bool, down: bool) -> bool {
    *stale = !active || (*stale && down);
    down && !*stale
}

impl Input {
    pub fn new(vr: Vr) -> Result<Input> {
        let folder = std::env::current_exe().map_err(|e| e.to_string())?.parent().unwrap().to_path_buf();
        let path = |p: &str| CString::new(folder.join(p).to_string_lossy().replace('/', "\\")).unwrap();
        let (manifest, actions) = (path("panorama.vrmanifest"), path("input\\actions.json"));
        unsafe {
            // Gives the bindings a fixed name in SteamVR's settings. Lasts until SteamVR closes.
            call!(vr.applications, apps::AddApplicationManifest, (*const c_char, bool) -> i32, manifest.as_ptr(), true);
            call!(vr.applications, apps::IdentifyApplication, (u32, *const c_char) -> i32, std::process::id(), c"panorama.overlay".as_ptr());
            let e = call!(vr.input, slot::SetActionManifestPath, (*const c_char) -> i32, actions.as_ptr());
            if e != 0 {
                return Err(format!("SteamVR couldn't read the controller bindings in {actions:?} (error {e})"));
            }
        }
        let get = |slot: usize, name: &str| {
            let (c, mut h) = (CString::new(name).unwrap(), 0u64);
            match unsafe { call!(vr.input, slot, (*const c_char, *mut u64) -> i32, c.as_ptr(), &mut h) } {
                0 => Ok(h),
                e => Err(format!("SteamVR doesn't know the action {name} (error {e})")),
            }
        };
        let action = |n: &str| get(slot::GetActionHandle, n);
        Ok(Input {
            vr,
            main: get(slot::GetActionSetHandle, "/actions/main")?,
            screen: get(slot::GetActionSetHandle, "/actions/screen")?,
            hands: [get(slot::GetInputSourceHandle, "/user/hand/left")?, get(slot::GetInputSourceHandle, "/user/hand/right")?],
            toggle: action("/actions/main/in/toggle")?,
            pose: action("/actions/main/in/pose")?,
            haptic: action("/actions/main/out/haptic")?,
            buttons: [action("/actions/screen/in/click")?, action("/actions/screen/in/rightclick")?, action("/actions/screen/in/middleclick")?],
            typing: action("/actions/screen/in/type")?,
            grab: action("/actions/screen/in/grab")?,
            stick: action("/actions/screen/in/stick")?,
            stale: [[true; 5]; 2],
        })
    }

    /// Call once per frame. `block` says which hands' buttons to keep from the game.
    pub fn update(&mut self, screens_open: bool, block: [bool; 2]) {
        let hand = |i: usize| ActiveSet {
            set: self.screen,
            device: self.hands[i],
            priority: if block[i] { BLOCK_GAME } else { 0 },
            ..Default::default()
        };
        let sets = [ActiveSet { set: self.main, ..Default::default() }, hand(0), hand(1)];
        let count = if screens_open { 3 } else { 1 };
        if !screens_open {
            self.stale = [[true; 5]; 2];
        }
        unsafe { call!(self.vr.input, slot::UpdateActionState, (*const ActiveSet, u32, u32) -> i32, sets.as_ptr(), size_of::<ActiveSet>() as u32, count) };
    }

    fn digital(&self, action: u64, device: u64) -> Digital {
        let mut d = Digital::default();
        unsafe { call!(self.vr.input, slot::GetDigitalActionData, (u64, *mut Digital, u32, u64) -> i32, action, &mut d, size_of::<Digital>() as u32, device) };
        d
    }

    pub fn toggled(&self) -> bool {
        let d = self.digital(self.toggle, 0);
        d.active && d.state && d.changed
    }

    /// Whether SteamVR has the toggle and this hand's click bound to a connected controller.
    pub fn bound(&self) -> (bool, [bool; 2]) {
        (self.digital(self.toggle, 0).active, self.hands.map(|h| self.digital(self.buttons[0], h).active))
    }

    /// Everything but where the hand is pointing.
    pub fn hand(&mut self, i: usize) -> Hand {
        let device = self.hands[i];
        let (mut p, mut a) = (PoseData::default(), Analog::default());
        unsafe {
            call!(self.vr.input, slot::GetPoseActionDataForNextFrame, (u64, i32, *mut PoseData, u32, u64) -> i32,
                self.pose, STANDING, &mut p, size_of::<PoseData>() as u32, device);
            call!(self.vr.input, slot::GetAnalogActionData, (u64, *mut Analog, u32, u64) -> i32,
                self.stick, &mut a, size_of::<Analog>() as u32, device);
        }
        let [click, right, middle] = self.buttons;
        let data = [click, right, middle, self.typing, self.grab].map(|a| self.digital(a, device));
        let mut stale = self.stale[i].iter_mut();
        let [click, right, middle, typing, grab] = data.map(|d| press(stale.next().unwrap(), d.active, d.state));
        Hand {
            pose: (p.active && p.pose.valid).then(|| p.pose.matrix.into()),
            hit: None,
            buttons: [click, right, middle],
            typing: typing || click,
            grab,
            stick: if a.active { Vec2::new(a.xyz[0], a.xyz[1]) } else { Vec2::ZERO },
        }
    }

    pub fn buzz(&self, hand: usize, strength: f32) {
        if strength <= 0.0 {
            return;
        }
        unsafe {
            call!(self.vr.input, slot::TriggerHapticVibrationAction, (u64, f32, f32, f32, f32, u64) -> i32,
                self.haptic, 0.0, 0.01, 150.0, strength.min(1.0), self.hands[hand])
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_button_already_down_waits_to_be_let_go() {
        let mut stale = true;
        // Not listening, listening with it still down, let go, pressed again.
        let steps = [(false, false), (true, true), (true, true), (true, false), (true, true), (true, true)];
        assert_eq!(steps.map(|(active, down)| press(&mut stale, active, down)), [false, false, false, false, true, true]);
    }
}
