# Panorama

<img src="assets/icon.png" width="96" alt="">

Your Windows desktop in SteamVR, on curved screens you can grab and move. It's a small native overlay written in Rust, built to keep the picture smooth while using little CPU and memory.

- Show whole monitors or single windows, as many as you want, each with its own size, curve and opacity.
- Grip to move a screen at any time. There's no edit mode.
- Type on a full keyboard that follows your Windows layout, with both hands.
- Twist your wrist for a menu with the time, your screens and the settings.
- Pin screens to keep them up while the rest are hidden.

## What you need

- Windows 11. On versions before 24H2, the picture may be limited to 60 fps.
- SteamVR.
- Quest Touch controllers. Others have no default buttons yet, so you'd have to set them all in SteamVR's controller settings.

## Starting it

Extract the whole release zip, start SteamVR, then open `panorama.exe`. Windows may warn that it doesn't recognise the app, because it isn't signed: choose "More info", then "Run anyway".

A small settings window opens on the desktop and your main monitor appears in VR. Closing that window closes Panorama.

## Controls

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

Change them in SteamVR's controller settings, under Panorama. Defaults are in `assets/input`.

Settings are saved in `%APPDATA%\Panorama\settings.txt`, and errors and crashes in `log.txt` beside it.

## Building

You need Rust with the MSVC toolchain. Start SteamVR, then:

    cargo run --release                      # main monitor; add -- --monitor 2 for another
    cargo test                               # no headset needed
    cargo test -- --include-ignored          # adds a scripted, invisible run in SteamVR (needs openvr_api.dll on the PATH)

`src/engine.rs` runs everything in VR, and `src/main.rs` is the settings window. How it's all meant to behave is in [docs/design.md](docs/design.md).

### Checking and measuring

    cargo run --release -- --window                   # just the settings window for five seconds, no VR
    cargo run --release -- --bench 5                  # capture timing only, no VR
    cargo run --release -- --hidden                   # the whole app with nothing visible, for measuring
    cargo run --release --example preview -- FOLDER   # draw the keyboard and menus to files
    cargo run --release --example windows             # check capturing and uncovering windows, out of sight
    cargo run --release --example pattern             # moving bar for judging smoothness; add -- --fps 60
    cargo run --release --example vrcheck             # check pointing, cursor and bindings invisibly (add -- --pointing while Panorama is open)
    cargo run --release --example costs               # CPU cost of each SteamVR call (--input takes over bindings, so not while Panorama is open)
    tools\compare.ps1                                 # CPU, RAM and GPU cost of whichever overlay is running, kept in a table

### Making a release

1. Raise `version` in `Cargo.toml`, so logs say which build someone has, and run `cargo test`, which updates `Cargo.lock` too.
2. Run `tools\package.ps1`. It makes `dist\Panorama-VERSION.zip`, with the app, its instructions from `tools/release-readme.txt` and the licences of everything it uses.

## Licence

Panorama is under the [MIT licence](LICENSE). `vendor/openvr` holds Valve's OpenVR header and DLL under their own licence.
