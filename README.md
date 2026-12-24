# Panorama

A lightweight SteamVR desktop overlay for Windows 11, made to replace XSOverlay for personal use.

Priorities, in order: smooth capture, simple curve control, low RAM and CPU use.

## Decisions

- Native Rust, with no game engine or embedded browser.
- Whole monitors or single windows, several at once if wanted.
- Every screen has its own curve that stays put when it moves. "Wrap around me" matches the curve to the viewer's distance.
- Grip grabs at any time, with no edit mode. Trigger clicks, the stick pushes and pulls, grip plus trigger resizes.
- Double-press X on the left controller shows or hides everything except pinned screens. Rebindable in SteamVR.
- Capture stops while everything is hidden.
- While nothing is pointed at or held, controllers are read about 30 times a second instead of every headset frame, because asking SteamVR is most of the CPU cost. The desktop picture has its own thread and keeps its full rate.
- The keyboard opens and closes with the screens, and whether it was open is remembered. The wrist menu or a screen's bar opens it, and a tab on its top edge closes it. The bar and tab only appear while pointing nearby. No space on the keyboard itself goes to anything but keys.
- The keyboard is a full one without the number pad: F keys, Insert to Page Down, and arrows in their usual shape. It follows whichever layout Windows is using.
- The keyboard must react instantly: keys highlight on hover and fire on trigger-down, with sound and haptics, using both lasers. Compact layout.
- The wrist menu has the time, the date, how long SteamVR has been running and a few buttons. Each of the first three can be turned off, and the menu gets shorter when there's less to show. It's fixed to a spot on the left controller (or the right, as a setting), which can be moved by gripping it with the other hand. It only shows while the wrist is twisted to turn that spot towards the viewer's head. Only rotation around the forearm counts, and not where they're looking, so it can be used from the corner of an eye or lying down. How much twist is a setting. It works while screens are hidden, which can be turned off.
- Each screen has a small arrow tab on its bottom edge. Pressing it slides a bar of controls out from behind the screen like a drawer, with the arrow on its end, which spins round to show it goes back. It curves with the screen. Which way it was left is remembered. When the keyboard is in the way, it comes out of the top edge instead. Text on its buttons can be turned off in the settings, which leaves just the icons and makes it smaller. Pointing at one for a second then shows its text beside it.
- Curve and Opacity on that bar each pop a slider out beside them, over whatever's there. It goes away a second after it was last pointed at, or when anything else on the bar or the same button is pressed, but never while it's being dragged.
- Which controls that bar has, and their order, are settings: a list with a checkbox for each, and handles to drag them by. Top to bottom there is left to right on the bar. With all of them off, there's no arrow tab either.
- Every screen has its own opacity, from solid down to 10%, so it can't be lost. Its bar, the laser and the pointer stay solid. A new screen starts solid.
- Pinned screens stay up when the rest are hidden, but can't be clicked until everything is shown again. Recenter moves them; opening doesn't.
- Add screen on the wrist menu always adds one, beside the first. It shows a monitor that isn't on a screen yet, or if they all are, a copy of the main one and a list of monitors and windows to pick from. Source on a screen's bar opens the same list. Pointing at it and moving the stick scrolls it, as fast as the desktop scrolls. Windows are listed with their taskbar icons.
- Clicking or scrolling on a window's screen brings that window in front of whatever covers it on the desktop. If something still covers that spot, the click isn't sent, so it can't land on the wrong app. There's only one mouse, so using a window's screen moves it on the desktop too.
- A window's screen closes when the window does. Next time, it comes back if the window is open. Its menus are cut off where they go past the window's edge.
- Only the screen last pointed at or clicked moves the mouse.
- Blocking game input while pointing at a screen is a setting, off by default.
- Not included: media controls, battery levels, notifications, saved layouts, browser, speech-to-text. Screen positions are remembered relative to the viewer's head and the way they've turned, and restored that way on every open. Looking up or down never moves them. Lying on one side turns the layout to match.

- A held screen moves like it has a little weight: it eases in and out, never overshoots, and finishes gliding after release. The Glide slider sets how long that takes.
- A held screen or keyboard stays level until it's rolled past a few degrees, then eases out to match the hand. The Keep level slider sets how many, and 0 turns it off. Something left at an angle keeps it when it's next picked up. "Level" follows the head when that's tilted a long way, for lying on one side.
- A held screen, keyboard or menu keeps facing the viewer until it's turned past a number of degrees, then eases out to match the hand. The Keep facing me slider sets how many. 0 turns it off, and at the top it always faces them and stays level, however the hand turns. It only turns while it's held, never as the viewer moves about. Picked up again, something left at less than half that angle goes back to facing them, and anything more keeps its angle.
- Face me on a screen's bar turns it to face the viewer, and level, without moving it.
- The laser fades from the hand to nothing before the screen. The Laser slider sets how far it reaches, and 0 turns the beam off.
- The laser ends in Windows' own mouse pointer, enlarged: whichever one Windows is showing, so it's a hand over links and a bar over text. The small one is left out of the picture meanwhile. Its tip is exactly where a click lands. Panorama's own menus have an arrow, or a hand over buttons. The Cursor size slider sets how big it is.
- Everything in VR shares one look, set by the constants at the top of `src/paint.rs`: dark panels with a thin outline, rounded tiles, Windows' own icons, and green only for what's on or how much. Tabs grow out of the edge of what they belong to.
- The settings in VR are split into pages, listed with icons down the left: Moving, Pointing, Keyboard, Wrist menu and Screen controls. The panel stays the same size on all of them, and the last one used is remembered. A strip along the bottom explains whichever setting was last pointed at, and starts empty on each page. New settings need an explanation in `explain` in `src/menu.rs`, of two lines at most.
- Anything that's a matter of taste gets a setting with a good default.

## Steps

1. One curved monitor with measured frame timing (done)
2. Grab, resize, laser mouse, show/hide (done)
3. Keyboard (done)
4. Wrist menu, settings in VR, several screens, and a bar on each screen for curve, pin and close (built, needs trying in the headset)
5. Single windows (built, needs trying in the headset)

## Controls (Quest Touch)

| Do this | With |
|---|---|
| Show or hide | Double-press X |
| Click, drag | Trigger |
| Right click | B, or Y on the left |
| Middle click | Press the stick |
| Scroll | Stick up or down |
| Open the wrist menu | Twist the underside of your left wrist towards you |
| Move a screen, menu or keyboard | Hold grip |
| Push and pull | Either stick while holding grip |
| Resize | Hold grip and trigger, move the hand forward or back |
| Type | Trigger, with either hand. A lighter pull than clicking |
| Shift, Ctrl, Alt, Win | Tap for the next key only, or hold while typing with the other hand |

Change them in SteamVR's controller settings, under Panorama. Defaults are in `assets/input`. Settings are saved in `%APPDATA%\Panorama\settings.txt`, and errors and crashes in `log.txt` beside it.

## Running

Start SteamVR, then:

    cargo run --release                         # main monitor; --monitor 2 for another
    cargo run --release -- --bench 5            # capture timing only, no VR
    cargo run --release --example vrcheck       # check pointing, cursor and bindings invisibly (add -- --pointing while Panorama is open)
    cargo run --release -- --window             # just the settings window, no VR
    cargo run --release --example costs         # CPU cost of each SteamVR call (--input takes over bindings, so not while Panorama is open)
    cargo run --release --example preview -- FOLDER   # draw the keyboard and menus to files
    cargo run --release --example windows       # check capturing and uncovering windows, out of sight
    cargo run --release -- --hidden             # the whole app with nothing visible, for measuring
    cargo test                                  # add -- --include-ignored for a scripted, invisible run in SteamVR (needs openvr_api.dll on the PATH)
    tools\compare.ps1                           # CPU, RAM and GPU cost of whichever overlay is running, kept in a table
    cargo run --release --example pattern       # moving bar for judging smoothness; --fps 60

## Sending it to someone

    tools\package.ps1

This makes `dist\Panorama-VERSION.zip`, with everything a tester needs. Raise `version` in `Cargo.toml` first, so the log says which build they have. Their instructions are in `tools/tester-readme.txt`. Only Touch controllers have default bindings.

`vendor/openvr` holds Valve's OpenVR header and DLL under their own licence.
