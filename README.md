# <img src="assets/icon.png" width="40" alt=""> Panorama

Panorama is a lightweight desktop overlay for SteamVR. It puts your Windows desktop on curved screens that you can grab and move around while you're in a SteamVR game. Each screen shows a whole monitor or a single window, and you can have as many as you like.

It's a small native app written in Rust, with no game engine or browser inside it, so it uses little CPU and memory. Screens you've hidden aren't captured at all.

**[Download the latest version](../../releases/latest)**

## What you need

- Windows 11. Before version 24H2, the picture may be limited to 60 fps.
- SteamVR
- Quest Touch controllers. Others have no default buttons yet, so you'd have to set them all up in SteamVR's controller settings.

## Starting it

1. Extract the whole zip to a folder.
2. Start SteamVR.
3. Open `panorama.exe`. It isn't signed, so Windows may warn you about it. Choose "More info", then "Run anyway".

Your main monitor appears in front of you, and a small settings window opens on the desktop. Closing that window closes Panorama.

## Using it

Point at a screen and pull the trigger to click. Hold grip to pick it up and move it, which works at any time. Double-press X to hide everything, and again to bring it back.

| To do this | Use |
|---|---|
| Show or hide everything | Double-press X |
| Click or drag | Trigger |
| Right click | B, or Y on the left |
| Middle click | Press the stick |
| Scroll | Stick up or down |
| Move a screen, menu or the keyboard | Hold grip |
| Push or pull it | Stick, while holding grip |
| Resize it | Hold grip and trigger, and move your hand forward or back |

You can change these in SteamVR's controller settings, under Panorama.

### Wrist menu

Twist the underside of your left wrist towards you to open it. Add screen gives you another screen, and Recenter brings them all back in front of you. If the menu is in an awkward place, grip it with your other hand and move it.

<img src="docs/images/wrist-menu.png" width="480" alt="The wrist menu, with the time, the date, time in VR, and buttons for Hide, Keyboard, Recenter, Add screen and Settings">

### Screen controls

The small arrow on a screen's bottom edge slides these out. Wrap around me curves the screen so that all of it is the same distance from you. Source changes which monitor or window it shows. A pinned screen stays up when you hide the rest, though you can't click it until they're back.

<img src="docs/images/screen-controls.png" width="720" alt="A screen's controls: Curve, Wrap around me, Opacity, Face me, Source, Pin, Keyboard and Close, with the opacity slider open">

### Keyboard

It uses whichever layout Windows is using, and you can type with both hands. The trigger only needs a light pull. Tap Shift, Ctrl, Alt or Win to use it for the next key, or hold it while you type with the other hand.

<img src="docs/images/keyboard.png" width="720" alt="The keyboard, with function keys, arrows, and Copy and Paste keys">

### Settings

Settings is on the wrist menu. You can change how screens move, how far the laser reaches, how loud the keys are, and which buttons a screen has. Point at a setting to see what it does.

<img src="docs/images/settings.png" width="480" alt="The settings, on the page for choosing and reordering a screen's controls">

## If something goes wrong

Open an issue with your headset, what you were doing, and `log.txt` from `%APPDATA%\Panorama`. Your settings are in the same folder.

To remove Panorama, delete the folder you extracted and `%APPDATA%\Panorama`.

## Building it yourself

With Rust and its MSVC toolchain installed, start SteamVR and run `cargo run --release`. There's more in [docs/development.md](docs/development.md), and the thinking behind how it all works is in [docs/design.md](docs/design.md).

## Licence

[MIT](LICENSE). `vendor/openvr` holds Valve's OpenVR header and DLL, under their own licence.
