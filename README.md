# Grand Theft Drone VI

Real FPV for GTA VI on [PengVIn](https://radicle.network/nodes/iris.radicle.network/rad%3Az2K8fticzSEZb5PF9YDFk2GHY3V3b). Fly with your own RC radio or a gamepad, in free roam and in the game's drone races.

- Own flight physics: rates, gravity, power, drag, and wind that follows the game's weather
- In races it flies the game's own drone. In free roam it is an invisible camera drone you can start anywhere
- Radios and gamepads are read directly, with live bars and rebinding in the menu
- An on-screen display you can arrange: home arrow, speed, height, sticks, horizon and more
- Motor sound made by the mod, which follows the throttle

## What you need
- Linux and a working PengVIn. Windows is not supported.
- An RC radio in USB Joystick mode (EdgeTX), or a gamepad.

Made and tested with game version 1.0.2.1 and a Radiomaster Pocket. Other versions, radios and gamepads may work but have not been tested much.

## Install
1. Close the game.
2. Download `grand-theft-drone-vi.zip` from this repo's **Releases** page and unpack it into `~/.local/share/PengVIn/mods/`. You should end up with:

   ```
   ~/.local/share/PengVIn/mods/fpv-drone/libfpv_drone.so
   ~/.local/share/PengVIn/mods/fpv-drone/mod.toml
   ```
3. **With a radio**, start the game like this, or your sticks will also move your character:

   ```
   SDL_GAMECONTROLLER_IGNORE_DEVICES=0x1209/0x4f54 ~/.local/share/PengVIn/current/pengvin run --game /path/to/GTA6
   ```

   This is for EdgeTX radios. For another radio, run `lsusb` and use its ID: `1209:4f54` becomes `0x1209/0x4f54`. Gamepad players don't need this.

## Keys
| Key | |
|---|---|
| F10 | Start or stop flying |
| Shift + F10 | Back to the launch spot |
| F11 | Menu. Tab switches between Rates, OSD and Controls |

Put the throttle down to arm, then up to fly.

## If your controller is not found
F11, then Controls, says what is wrong. If Linux does not let you read it, your user needs access to `/dev/input`: most systems give that by themselves, some want you in the `input` group.

## Build it yourself
You need Rust 1.98 or newer. In this folder:

```
cargo build --release
mkdir -p ~/.local/share/PengVIn/mods/fpv-drone
cp target/release/libfpv_drone.so mod.toml ~/.local/share/PengVIn/mods/fpv-drone/
```

The controller code is all in `src/pads.rs`, and `src/osd.rs`, `src/controls.rs` and `src/sim.rs` do not depend on PengVIn, for anyone who wants to port it before I do.

## License
GPL-3.0-or-later. Not affiliated with Rockstar Games or Take-Two. Contains no game files.
