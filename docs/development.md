# Working on Panorama

`src/engine.rs` runs everything in VR, and `src/main.rs` is the settings window on the desktop. How it's all meant to behave is in [design.md](design.md).

You need Rust with the MSVC toolchain. Start SteamVR, then:

    cargo run --release                      # main monitor; add -- --monitor 2 for another
    cargo test                               # no headset needed
    cargo test -- --include-ignored          # adds a scripted, invisible run in SteamVR (needs openvr_api.dll on the PATH, and Panorama closed)

## Checking and measuring

    cargo run --release -- --window                   # just the settings window for five seconds, no VR
    cargo run --release -- --bench 5                  # capture timing only, no VR
    cargo run --release -- --hidden                   # the whole app with nothing visible, for measuring
    cargo run --release --example preview -- FOLDER   # draw the keyboard and menus to files (the folder has to exist)
    cargo run --release --example windows             # check capturing and uncovering windows, out of sight
    cargo run --release --example pattern             # moving bar for judging smoothness; add -- --fps 60
    cargo run --release --example vrcheck             # check pointing, cursor and bindings invisibly (add -- --pointing while Panorama is open)
    cargo run --release --example costs               # CPU cost of each SteamVR call (--input takes over bindings, so not while Panorama is open)
    tools\compare.ps1                                 # CPU, RAM and GPU cost of whichever overlay is running, kept in a table

The pictures in the README come from the `preview` example. `tools/icon.py` draws the icon.

## Making a release

1. Raise `version` in `Cargo.toml`, so logs say which build someone has, and run `cargo test`, which updates `Cargo.lock` too.
2. Run `tools\package.ps1`. It makes `dist\Panorama-VERSION.zip`, with the app, its instructions from `tools/release-readme.txt` and the licences of everything it uses.
