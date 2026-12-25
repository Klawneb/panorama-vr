# <img src="assets/icon.png" width="40" alt=""> Panorama

Panorama is a lightweight desktop overlay for SteamVR on Windows 11. It displays monitors and individual application windows as curved, repositionable screens inside any SteamVR application, with laser pointer input and a full virtual keyboard.

It is designed to leave system resources to the game: **about 65 MB of RAM and under 2% of a single CPU core** while displaying a monitor. Panorama is a single native process, written in Rust directly on the Windows and OpenVR APIs.

**[Download the latest release](../../releases/latest)**

<img src="docs/images/screen-controls.png" width="720" alt="Screen toolbar: Curve, Wrap around me, Opacity, Face me, Source, Pin, Keyboard and Close, with the opacity slider open">

## Features

- Low resource usage, with a download under 1 MB (see [Performance](#performance))
- Multiple simultaneous screens, each showing a monitor or a single window
- Curvature, size and opacity set per screen, with automatic curvature based on viewing distance
- Direct manipulation: screens can be moved and resized at any time, with adjustable smoothing and auto-levelling
- Mouse input from either controller: left, right and middle click, drag and scroll
- Virtual keyboard with two-handed input, haptics and support for the active Windows keyboard layout
- Wrist-mounted menu for common actions and in-headset settings
- Optional CPU, GPU, RAM and VRAM usage on the wrist menu
- Pinned screens, which remain visible while the others are hidden
- Optional blocking of game input while pointing at a screen
- Persistent layout, restored relative to the user's position and heading

## Performance

Typical usage while displaying one monitor, with no interaction:

| Resource | Usage |
|---|---|
| Memory | About 65 MB |
| CPU | 1 to 2% of one core |
| GPU | Under 0.5% |
| Video memory | About 125 MB |
| Processes | 1 |

Measured with [`tools/compare.ps1`](tools/compare.ps1) on a Ryzen 7 9800X3D and GeForce RTX 5080, over 22 to 30 second samples. Usage varies with hardware, the number of screens and how often their content changes, and CPU usage is higher while pointing or typing.

Hidden screens are not captured, and controller polling drops to about 30 Hz when nothing is being pointed at or held.

## Requirements

| | |
|---|---|
| Operating system | Windows 11. Version 24H2 or later is needed for capture above 60 fps. |
| Runtime | SteamVR |
| Controllers | Meta Quest Touch. Other controllers have no default bindings and must be configured in SteamVR. |

## Installation

1. Download the latest release and extract the entire archive.
2. Start SteamVR.
3. Run `panorama.exe`.

The executable is not code-signed, so Windows SmartScreen may show a warning on first launch. Select **More info**, then **Run anyway**.

On launch, the primary monitor appears in VR and a settings window opens on the desktop. Closing the settings window exits Panorama.

To uninstall, delete the extracted folder and `%APPDATA%\Panorama`.

## Controls

Default bindings for Quest Touch controllers:

| Action | Input |
|---|---|
| Show or hide all screens | Double-press X |
| Left click, drag | Trigger |
| Right click | B (right) or Y (left) |
| Middle click | Thumbstick press |
| Scroll | Thumbstick up or down |
| Move | Hold grip |
| Adjust distance | Thumbstick while holding grip |
| Resize | Hold grip and trigger, then move the hand forward or back |
| Open the wrist menu | Rotate the underside of the left wrist towards you |

Bindings can be changed in SteamVR's controller settings, under Panorama.

## Usage

### Wrist menu

<img src="docs/images/wrist-menu.png" width="480" alt="Wrist menu with the time, date, session length, CPU, GPU, RAM and VRAM usage, and buttons for Hide, Keyboard, Recenter, Add screen and Settings">

The wrist menu shows or hides screens, opens the keyboard, recenters the layout, adds screens and opens the settings. To reposition it, grip it with the opposite hand. It can also be assigned to the right wrist.

CPU, GPU, RAM and VRAM usage can each be shown on it. They are off by default, and are turned on under **System usage** in the settings or in the desktop window. GPU and VRAM usage are for the graphics card that SteamVR uses.

### Screen toolbar

Each screen has a toolbar, opened with the arrow tab on its bottom edge.

| Control | Function |
|---|---|
| Curve | Adjusts the curvature |
| Wrap around me | Matches the curvature to the viewing distance, so the whole screen is equidistant from the viewer |
| Opacity | Adjusts the opacity, from 10% to 100% |
| Face me | Rotates the screen to face the viewer and levels it |
| Source | Selects the monitor or window to display |
| Pin | Keeps the screen visible while others are hidden. Pinned screens ignore input until the others are shown again. |
| Keyboard | Opens or closes the keyboard |
| Close | Removes the screen |

Controls can be reordered or removed in the settings.

### Keyboard

<img src="docs/images/keyboard.png" width="720" alt="Virtual keyboard with function keys, navigation keys, and Copy and Paste keys">

The keyboard follows the active Windows layout and accepts input from both controllers. Tapping Shift, Ctrl, Alt or Win applies it to the next key only. Holding it applies it to every key typed with the other hand.

### Settings

<img src="docs/images/settings.png" width="480" alt="Settings panel, showing the page for selecting and ordering toolbar controls">

Settings are available from the wrist menu, and most are also in the desktop window. They cover movement, pointing, the keyboard, the wrist menu, system usage and the screen toolbar. Pointing at a setting in VR displays a description of it.

## Architecture

- **Capture** uses Windows.Graphics.Capture. Frames stay on the GPU: each is copied into a ring of shared Direct3D 11 textures and submitted to the SteamVR compositor as an OpenVR overlay.
- **Capture is independent of input.** New frames are submitted as they arrive, on a separate thread from controller handling.
- **The interface** is drawn with Direct2D and DirectWrite.
- **Input** is sent to Windows through `SendInput`, and controllers are read through SteamVR Input.

See [docs/design.md](docs/design.md) for detailed behaviour and design decisions.

## Building from source

Requires Rust with the MSVC toolchain.

```
cargo build --release
```

The executable and the files it needs are written to `target\release`. See [docs/development.md](docs/development.md) for testing, profiling and packaging.

## Troubleshooting

Errors and crashes are logged to `%APPDATA%\Panorama\log.txt`. When opening an issue, please include this file, your headset model and the steps to reproduce the problem.

## Licence

Panorama is released under the [MIT licence](LICENSE). The OpenVR header and library in `vendor/openvr` are distributed under Valve's own licence.
