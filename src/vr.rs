//! The small part of OpenVR this app uses, called through the C function tables.
use std::ffi::{c_char, c_void, CStr, CString};
use crate::interact::{Hit, Pose as Place};
use glam::{Mat3, Quat, Vec2, Vec3};
use windows::core::{s, w, Interface, PCSTR};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

include!(concat!(env!("OUT_DIR"), "/slots.rs"));

pub type Result<T> = std::result::Result<T, String>;

const APP_OVERLAY: i32 = 2;
const APP_BACKGROUND: i32 = 3;
pub(crate) const STANDING: i32 = 1;
const TEXTURE_DIRECTX: i32 = 0;
const COLOR_GAMMA: i32 = 1;
const EVENT_QUIT: u32 = 700;
const FLAG_PREMULTIPLIED: i32 = 1 << 21;
const FLAG_IGNORE_TEXTURE_ALPHA: i32 = 1 << 22;

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct Matrix34(pub [[f32; 4]; 3]);

impl From<Matrix34> for Place {
    fn from(m: Matrix34) -> Place {
        let m = m.0;
        let col = |c: usize| Vec3::new(m[0][c], m[1][c], m[2][c]);
        Place { pos: col(3), rot: Quat::from_mat3(&Mat3::from_cols(col(0), col(1), col(2))).normalize() }
    }
}

impl From<Place> for Matrix34 {
    fn from(p: Place) -> Matrix34 {
        let r = Mat3::from_quat(p.rot);
        let row = |i: usize| [r.x_axis[i], r.y_axis[i], r.z_axis[i], p.pos[i]];
        Matrix34([row(0), row(1), row(2)])
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Pose {
    pub matrix: Matrix34,
    velocity: [f32; 3],
    angular: [f32; 3],
    result: i32,
    pub valid: bool,
    connected: bool,
}

#[repr(C)]
struct Texture {
    handle: *mut c_void,
    kind: i32,
    color: i32,
}

#[repr(C, align(8))]
struct Event([u8; 256]);
const EVENT_SIZE: u32 = 64;

/// OpenVR's function tables. They're fixed after init and OpenVR locks internally,
/// so the capture thread can submit while the UI thread changes settings.
#[derive(Clone, Copy)]
pub struct Vr {
    dll: HMODULE,
    system: *const *const c_void,
    overlay: *const *const c_void,
    pub(crate) input: *const *const c_void,
    pub(crate) applications: *const *const c_void,
    /// For rehearsals: overlays are fully transparent, and separate from those of a copy that's in use.
    pub ghost: bool,
}
unsafe impl Send for Vr {}
unsafe impl Sync for Vr {}

macro_rules! call {
    ($table:expr, $slot:expr, ($($t:ty),*) -> $r:ty, $($a:expr),* $(,)?) => {{
        let f: unsafe extern "system" fn($($t),*) -> $r = std::mem::transmute(*$table.add($slot));
        f($($a),*)
    }};
}
pub(crate) use call;

unsafe fn export(dll: HMODULE, name: PCSTR) -> Result<*const c_void> {
    GetProcAddress(dll, name).map(|f| f as *const c_void).ok_or_else(|| "openvr_api.dll is missing a function".into())
}

impl Vr {
    /// Connects to a running SteamVR. Never launches it.
    pub fn connect() -> Result<Vr> {
        unsafe {
            let dll = LoadLibraryW(w!("openvr_api.dll")).map_err(|e| format!("Couldn't load openvr_api.dll: {e}"))?;
            type Init = unsafe extern "C" fn(*mut i32, i32) -> isize;
            type Shutdown = unsafe extern "C" fn();
            type Get = unsafe extern "C" fn(*const c_char, *mut i32) -> isize;
            type Describe = unsafe extern "C" fn(i32) -> *const c_char;
            let init: Init = std::mem::transmute(export(dll, s!("VR_InitInternal"))?);
            let shutdown: Shutdown = std::mem::transmute(export(dll, s!("VR_ShutdownInternal"))?);
            let get: Get = std::mem::transmute(export(dll, s!("VR_GetGenericInterface"))?);
            let describe: Describe = std::mem::transmute(export(dll, s!("VR_GetVRInitErrorAsEnglishDescription"))?);
            let text = |e: i32| CStr::from_ptr(describe(e)).to_string_lossy().into_owned();

            // An overlay app would start SteamVR; a background app only succeeds if it's already up.
            let mut err = 0;
            init(&mut err, APP_BACKGROUND);
            if err != 0 {
                return Err(format!("SteamVR isn't running. Start it, then open Panorama again.\n\n({})", text(err)));
            }
            shutdown();
            init(&mut err, APP_OVERLAY);
            if err != 0 {
                return Err(format!("SteamVR refused the connection: {}", text(err)));
            }
            let table = |version: &CStr| {
                let mut err = 0;
                let p = get(version.as_ptr(), &mut err) as *const *const c_void;
                if err != 0 || p.is_null() {
                    return Err(format!("This SteamVR doesn't support {version:?}. Try updating it."));
                }
                Ok(p)
            };
            Ok(Vr {
                dll,
                system: table(ivrsystem::VERSION)?,
                overlay: table(ivroverlay::VERSION)?,
                input: table(ivrinput::VERSION)?,
                applications: table(ivrapplications::VERSION)?,
                ghost: false,
            })
        }
    }

    pub fn shutdown(&self) {
        unsafe {
            if let Ok(f) = export(self.dll, s!("VR_ShutdownInternal")) {
                std::mem::transmute::<_, unsafe extern "C" fn()>(f)();
            }
        }
    }

    /// The graphics adapter driving the headset. Textures have to live there.
    pub fn adapter_index(&self) -> Option<u32> {
        let mut index = -1i32;
        unsafe { call!(self.system, ivrsystem::GetDXGIOutputInfo, (*mut i32) -> (), &mut index) };
        u32::try_from(index).ok()
    }

    /// Where the head and both controllers are, with each controller's device number.
    pub fn tracked(&self) -> (Option<Place>, [Option<(u32, Place)>; 2]) {
        let mut poses = [Pose::default(); 64];
        unsafe {
            call!(self.system, ivrsystem::GetDeviceToAbsoluteTrackingPose, (i32, f32, *mut Pose, u32) -> (),
                STANDING, 0.0, poses.as_mut_ptr(), poses.len() as u32);
        }
        let at = |i: u32| poses.get(i as usize).filter(|p| p.valid).map(|p| Place::from(p.matrix));
        let hands = [1, 2].map(|role: i32| {
            let i = unsafe { call!(self.system, ivrsystem::GetTrackedDeviceIndexForControllerRole, (i32) -> u32, role) };
            at(i).map(|p| (i, p))
        });
        (at(0), hands)
    }

    pub fn head(&self) -> Option<Matrix34> {
        let mut poses = [Pose::default(); 64];
        unsafe {
            call!(self.system, ivrsystem::GetDeviceToAbsoluteTrackingPose, (i32, f32, *mut Pose, u32) -> (),
                STANDING, 0.0, poses.as_mut_ptr(), poses.len() as u32);
        }
        poses[0].valid.then_some(poses[0].matrix)
    }

    /// Drains pending events. Returns true once SteamVR is closing.
    pub fn quitting(&self) -> bool {
        let mut event = Event([0; 256]);
        let mut quit = false;
        unsafe {
            while call!(self.system, ivrsystem::PollNextEvent, (*mut Event, u32) -> bool, &mut event, EVENT_SIZE) {
                if u32::from_ne_bytes(event.0[..4].try_into().unwrap()) == EVENT_QUIT {
                    call!(self.system, ivrsystem::AcknowledgeQuit_Exiting, () -> (), );
                    quit = true;
                }
            }
        }
        quit
    }

    fn check(&self, what: &str, err: i32) -> Result<()> {
        if err == 0 {
            return Ok(());
        }
        let name = unsafe {
            let p = call!(self.overlay, ivroverlay::GetOverlayErrorNameFromEnum, (i32) -> *const c_char, err);
            CStr::from_ptr(p).to_string_lossy().into_owned()
        };
        Err(format!("{what}: {name}"))
    }

    /// Waits for the start of the next headset frame. False if SteamVR couldn't do it.
    pub fn wait_frame(&self) -> bool {
        unsafe { call!(self.overlay, ivroverlay::WaitFrameSync, (u32) -> i32, 50) == 0 }
    }

    /// SteamVR's idea of whether the headset's being worn. 1 and 2 are yes.
    pub fn activity(&self) -> i32 {
        unsafe { call!(self.system, ivrsystem::GetTrackedDeviceActivityLevel, (u32) -> i32, 0) }
    }

    pub fn dashboard_open(&self) -> bool {
        unsafe { call!(self.overlay, ivroverlay::IsDashboardVisible, () -> bool, ) }
    }

    /// `opaque` ignores the texture's alpha, which is meaningless in captured frames.
    pub fn create_overlay(&self, key: &str, name: &str, order: u32, opaque: bool) -> Result<Overlay> {
        let key = if self.ghost { format!("rehearsal.{key}") } else { key.into() };
        let (key, name) = (CString::new(key).unwrap(), CString::new(name).unwrap());
        let mut handle = 0u64;
        self.check("CreateOverlay", unsafe {
            call!(self.overlay, ivroverlay::CreateOverlay, (*const c_char, *const c_char, *mut u64) -> i32,
                key.as_ptr(), name.as_ptr(), &mut handle)
        })?;
        let overlay = Overlay { vr: *self, handle };
        self.check("SetOverlayFlag", unsafe {
            call!(self.overlay, ivroverlay::SetOverlayFlag, (u64, i32, bool) -> i32, handle, FLAG_IGNORE_TEXTURE_ALPHA, opaque)
        })?;
        self.check("SetOverlaySortOrder", unsafe {
            call!(self.overlay, ivroverlay::SetOverlaySortOrder, (u64, u32) -> i32, handle, order)
        })?;
        if self.ghost {
            overlay.set_alpha(0.0)?;
        }
        Ok(overlay)
    }
}

#[derive(Clone, Copy)]
pub struct Overlay {
    pub vr: Vr,
    pub handle: u64,
}

impl Overlay {
    pub fn show(&self) -> Result<()> {
        self.vr.check("ShowOverlay", unsafe { call!(self.vr.overlay, ivroverlay::ShowOverlay, (u64) -> i32, self.handle) })
    }

    /// For textures drawn with Direct2D, whose colours are already multiplied by alpha.
    pub fn set_premultiplied(&self) -> Result<()> {
        self.vr.check("SetOverlayFlag", unsafe {
            call!(self.vr.overlay, ivroverlay::SetOverlayFlag, (u64, i32, bool) -> i32, self.handle, FLAG_PREMULTIPLIED, true)
        })
    }

    pub fn hide(&self) -> Result<()> {
        self.vr.check("HideOverlay", unsafe { call!(self.vr.overlay, ivroverlay::HideOverlay, (u64) -> i32, self.handle) })
    }

    /// SteamVR works out the overlay's shape for `hit` from this, not from its texture.
    pub fn set_shape(&self, width: f32, height: f32) -> Result<()> {
        self.vr.check("SetOverlayMouseScale", unsafe {
            call!(self.vr.overlay, ivroverlay::SetOverlayMouseScale, (u64, *const [f32; 2]) -> i32, self.handle, &[width, height])
        })
    }

    pub fn set_alpha(&self, alpha: f32) -> Result<()> {
        let alpha = if self.vr.ghost { 0.0 } else { alpha };
        self.vr.check("SetOverlayAlpha", unsafe {
            call!(self.vr.overlay, ivroverlay::SetOverlayAlpha, (u64, f32) -> i32, self.handle, alpha)
        })
    }

    /// Width of one texel divided by its height, for stretching a texture.
    pub fn set_texel_aspect(&self, aspect: f32) -> Result<()> {
        self.vr.check("SetOverlayTexelAspect", unsafe {
            call!(self.vr.overlay, ivroverlay::SetOverlayTexelAspect, (u64, f32) -> i32, self.handle, aspect)
        })
    }

    /// Where a ray meets the overlay, following its curve.
    pub fn hit(&self, from: Vec3, direction: Vec3) -> Option<Hit> {
        #[repr(C)]
        struct Ray { from: [f32; 3], direction: [f32; 3], origin: i32 }
        #[repr(C)]
        #[derive(Default)]
        struct Found { point: [f32; 3], normal: [f32; 3], uv: [f32; 2], distance: f32 }
        let ray = Ray { from: from.into(), direction: direction.into(), origin: STANDING };
        let mut found = Found::default();
        let ok = unsafe {
            call!(self.vr.overlay, ivroverlay::ComputeOverlayIntersection, (u64, *const Ray, *mut Found) -> bool, self.handle, &ray, &mut found)
        };
        // SteamVR also reports overlays behind the ray.
        (ok && found.distance > 0.0).then(|| Hit {
            // SteamVR counts up from the bottom edge.
            uv: Vec2::new(found.uv[0], 1.0 - found.uv[1]),
            point: found.point.into(),
            normal: found.normal.into(),
        })
    }

    pub fn set_width(&self, metres: f32) -> Result<()> {
        self.vr.check("SetOverlayWidthInMeters", unsafe {
            call!(self.vr.overlay, ivroverlay::SetOverlayWidthInMeters, (u64, f32) -> i32, self.handle, metres)
        })
    }

    /// `arc` is how much of a circle the screen bends through, in degrees. 0 is flat.
    pub fn set_arc(&self, arc: f32) -> Result<()> {
        self.vr.check("SetOverlayCurvature", unsafe {
            call!(self.vr.overlay, ivroverlay::SetOverlayCurvature, (u64, f32) -> i32, self.handle, arc / 360.0)
        })
    }

    pub fn arc(&self) -> Result<f32> {
        let mut c = 0.0f32;
        self.vr.check("GetOverlayCurvature", unsafe {
            call!(self.vr.overlay, ivroverlay::GetOverlayCurvature, (u64, *mut f32) -> i32, self.handle, &mut c)
        })?;
        Ok(c * 360.0)
    }

    pub fn set_transform(&self, m: &Matrix34) -> Result<()> {
        self.vr.check("SetOverlayTransformAbsolute", unsafe {
            call!(self.vr.overlay, ivroverlay::SetOverlayTransformAbsolute, (u64, i32, *const Matrix34) -> i32, self.handle, STANDING, m)
        })
    }

    /// Fixes the overlay to a controller. SteamVR then moves it with no delay.
    pub fn attach(&self, device: u32, place: &Place) -> Result<()> {
        let m = Matrix34::from(*place);
        self.vr.check("SetOverlayTransformTrackedDeviceRelative", unsafe {
            call!(self.vr.overlay, ivroverlay::SetOverlayTransformTrackedDeviceRelative, (u64, u32, *const Matrix34) -> i32, self.handle, device, &m)
        })
    }

    pub fn destroy(self) {
        unsafe { call!(self.vr.overlay, ivroverlay::DestroyOverlay, (u64) -> i32, self.handle) };
    }

    pub fn submit(&self, texture: &ID3D11Texture2D) -> Result<()> {
        let t = Texture { handle: texture.as_raw(), kind: TEXTURE_DIRECTX, color: COLOR_GAMMA };
        self.vr.check("SetOverlayTexture", unsafe {
            call!(self.vr.overlay, ivroverlay::SetOverlayTexture, (u64, *const Texture) -> i32, self.handle, &t)
        })
    }
}

/// Arc that puts every part of a `width` metre screen the same distance from the viewer.
pub fn wrap_arc(width: f32, distance: f32) -> f32 {
    (width / distance.max(0.1)).to_degrees()
}

/// The viewer's position and the way they've turned, which screens are arranged around. How far up or
/// down they're looking never counts. Only lying on one side tilts it, so screens are the right way up.
pub fn heading(head: &Place) -> Place {
    let [right, up, back] = [Vec3::X, Vec3::Y, Vec3::Z].map(|v| head.rot * v);
    // Near straight up or down, where they're looking says little about which way they've turned, but their right still does.
    let back = if back.y.abs() > 0.7 { right.cross(Vec3::Y) } else { back };
    let turned = Quat::from_rotation_y(back.x.atan2(back.z));
    let on_side = right.y.abs() > 60f32.to_radians().sin();
    Place { pos: head.pos, rot: if on_side { turned * Quat::from_rotation_z(right.y.atan2(up.y)) } else { turned } }
}

/// Where something should go to be right in front of the viewer now. Upright unless they're lying
/// down or looking far up or down, when it tilts with them.
pub fn viewpoint(head: &Place) -> Place {
    let back = head.rot * Vec3::Z;
    if back.y.abs() > 0.7 || head_up(head) != Vec3::Y {
        return *head;
    }
    Place { pos: head.pos, rot: Quat::from_rotation_y(back.x.atan2(back.z)) }
}

/// "Up" for levelling screens: the room's, or the head's when it's tilted past 37 degrees.
pub fn head_up(head: &Place) -> Vec3 {
    let right = head.rot * Vec3::X;
    if right.y.abs() > 37f32.to_radians().sin() { head.rot * Vec3::Y } else { Vec3::Y }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head(rot: Quat) -> Place {
        Place { pos: Vec3::new(1.0, 1.6, 2.0), rot }
    }

    #[test]
    fn arranges_around_heading_and_ignores_small_tilts() {
        let turned = Quat::from_rotation_y(90f32.to_radians());
        let nodding = turned * Quat::from_rotation_x(-0.3) * Quat::from_rotation_z(0.2);
        let v = viewpoint(&head(nodding));
        assert!((v.rot * Vec3::Y).distance(Vec3::Y) < 1e-4);
        let ahead = v.then(&Place { pos: Vec3::new(0.0, 0.0, -1.5), rot: Quat::IDENTITY }).pos;
        assert!(ahead.distance(Vec3::new(-0.5, 1.6, 2.0)) < 0.1, "{ahead}");
    }

    #[test]
    fn looking_up_or_down_never_moves_screens() {
        for turn in [-170f32, -60.0, 0.0, 35.0, 120.0] {
            let turned = Quat::from_rotation_y(turn.to_radians());
            for pitch in -89..=100 {
                let rot = turned * Quat::from_rotation_x((pitch as f32).to_radians());
                assert!(heading(&head(rot)).rot.angle_between(turned) < 2e-3, "{turn} {pitch}");
                // Heads are never perfectly straight. A little tilt may turn screens slightly but never raises them.
                let v = heading(&head(rot * Quat::from_rotation_z(0.2))).rot;
                assert!(v.angle_between(turned) < 0.21 && (v * Vec3::Y).distance(Vec3::Y) < 1e-4, "{turn} {pitch}");
            }
            // On their side, up is wherever the top of their head is, and still not where they're looking.
            for side in [-85f32, 80.0] {
                let lying = turned * Quat::from_rotation_z(side.to_radians());
                let nodding = turned * Quat::from_rotation_x(0.3) * Quat::from_rotation_z(side.to_radians());
                assert!(heading(&head(lying)).rot.angle_between(lying) < 2e-3);
                assert!(heading(&head(nodding)).rot.angle_between(lying) < 2e-3);
            }
        }
    }

    #[test]
    fn follows_the_head_when_lying_down() {
        for rot in [Quat::from_rotation_x(1.2), Quat::from_rotation_z(1.4)] {
            assert_eq!(viewpoint(&head(rot)).rot, rot);
        }
    }

    #[test]
    fn matrices_convert_both_ways() {
        let p = head(Quat::from_rotation_y(0.7) * Quat::from_rotation_x(0.3));
        let q = Place::from(Matrix34::from(p));
        assert!(p.pos.distance(q.pos) < 1e-5 && p.rot.angle_between(q.rot) < 1e-3);
    }

    #[test]
    fn wrapping_matches_openvr_radius_formula() {
        let (width, r) = (2.0, 1.5);
        let expected = width / (2.0 * std::f32::consts::PI * r);
        assert!((wrap_arc(width, r) / 360.0 - expected).abs() < 1e-6);
    }
}
