# How Panorama is meant to work

Priorities, in order: smooth capture, simple curve control, low RAM and CPU use.

These are the decisions behind it. Update them when one changes.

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
- The wrist menu can also show how much of the CPU, GPU, RAM and VRAM is in use, in a row between the time and the buttons. Each has its own setting, and all start off. Turning them on makes the menu taller at the top, so the buttons stay where they were. GPU and VRAM are for the graphics card SteamVR uses, and GPU is its busiest part, like Task Manager. They're read once a second on their own thread, as drivers can take longer than a frame to answer, and not at all while they're all off.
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
- The settings in VR are split into pages, listed with icons down the left: Moving, Pointing, Keyboard, Wrist menu, System usage and Screen controls. The panel stays the same size on all of them, and the last one used is remembered. A strip along the bottom explains whichever setting was last pointed at, and starts empty on each page. New settings need an explanation in `explain` in `src/menu.rs`, of two lines at most.
- Anything that's a matter of taste gets a setting with a good default.
