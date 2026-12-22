# Grand Theft Drone VI

Real FPV for GTA VI on [PengVIn](https://radicle.network/nodes/iris.radicle.network/rad%3Az2K8fticzSEZb5PF9YDFk2GHY3V3b), and on Vodka and LARP through ViceHook (Linux and Windows). Fly with your own RC radio or a gamepad, in free roam and in the game's drone races.

- Own flight physics: rates, gravity, power, drag, and wind that follows the game's weather
- In races it flies the game's own drone. In free roam it is an invisible camera drone you can start anywhere
- Radios and gamepads are read directly, with live bars and rebinding in the menu
- An on-screen display you can arrange: home arrow, speed, height, sticks, horizon and more
- Motor sound made by the mod, which follows the throttle
- One settings file on Vodka / LARP for keys, rates, display layout and controls, with keys you can rebind in the menu

## What you need
- **PengVIn** (Linux), or **Vodka / LARP** with ViceHook (Linux under Proton, or Windows).
- An RC radio in USB Joystick mode (EdgeTX), or a gamepad.

Made and tested with game version 1.0.2.1 and a Radiomaster Pocket. Other versions, radios and gamepads may work but have not been tested much.

> **The Vodka / LARP version is new.** It is tested on Linux, in Vodka and in LARP under Proton. On Windows it works the same way but has not been tested yet: please open an issue and say if it works for you.

## Install on PengVIn
1. Download `grand-theft-drone-vi.zip` from this repo's **Releases** page and unpack it into `~/.local/share/PengVIn/mods/`. You should end up with:

   ```
   ~/.local/share/PengVIn/mods/fpv-drone/libfpv_drone.so
   ~/.local/share/PengVIn/mods/fpv-drone/mod.toml
   ```
2. **With a radio**, start the game like this, or your sticks will also move your character:

   ```
   SDL_GAMECONTROLLER_IGNORE_DEVICES=0x1209/0x4f54 ~/.local/share/PengVIn/current/pengvin run --game /path/to/GTA6
   ```

   This is for EdgeTX radios. For another radio, run `lsusb` and use its ID: `1209:4f54` becomes `0x1209/0x4f54`. Gamepad players don't need this.

Your settings are kept by PengVIn, and the keys can be changed in PengVIn's own key settings.

| Key | |
|---|---|
| F10 | Start or stop flying |
| Shift + F10 | Back to the launch spot |
| F11 | Menu. Tab switches between Rates, OSD and Controls |

## Install on Vodka or LARP
1. You need `ViceHook.dll` in the `mods` folder beside `vodka.exe` (or LARP's). If you already use the Kerosene mod menu, you have it. If not, get it from either place:
   - **ViceHook:** on its [releases page](https://github.com/0x000NULL/vicehook/releases/latest), download `ViceHook-<version>-windows-x64.zip` (the big one; the other zips are for developers). Open it and copy only `bin/ViceHook.dll` into the `mods` folder. You can also run its `install.bat` (or `sh install.sh` on Linux), which finds the mods folder itself and asks which menu you want: choose none if you only want this mod.
   - **Kerosene:** download it from [kerosene.gg/download](https://kerosene.gg/download) or its [GitHub releases](https://github.com/ACDevkit/Kerosene/releases). It comes with `ViceHook.dll`.
2. Download `grand-theft-drone-vi-vodka.zip` from the **Releases** page and put `GrandTheftDroneVI.asi` in the same `mods` folder, beside `ViceHook.dll`. That is all: no other files or settings are needed, on Linux or Windows.
   To update, replace the `.asi`; your `.ini` is kept.
3. The first start makes `GrandTheftDroneVI.ini` beside it. It holds the keys and all your settings: rates, display layout and controls. The menu writes it too, so edit it while the game is closed.

Vodka uses F10 itself, so the keys are different here. Change them on the menu's **Keys** page (Enter, then the new key, Shift/Ctrl/Alt allowed), or in the `[keys]` part of the ini.

| Key | |
|---|---|
| F2 | Start or stop flying |
| Shift + F2 | Back to the launch spot |
| F11 | Menu. Tab switches between Rates, OSD, Controls and Keys |

Put the throttle down to arm, then up to fly.

### How it draws
The menu, display and messages are drawn into the game's own picture by the mod itself: it hooks the Direct3D 12 swap chain's Present, as overlays such as ReShade do. Under Proton the same calls go through vkd3d-proton, so one way works on Linux and Windows. ViceHook's own overlay window is not used, so the game stays in full screen and the menu looks the same as on PengVIn. It works alongside other Direct3D 12 overlays such as Menyoo DX12.

If you see no menu, look in `ViceHook.log` in the `mods` folder: it says whether the hooks went in, and why not if they did not.

## If your controller is not found
F11, then Controls, says what is wrong. On PengVIn, if Linux does not let you read it, your user needs access to `/dev/input`: most systems give that by themselves, some want you in the `input` group.

## Build it yourself
You need Rust 1.98 or newer. For PengVIn, in this folder:

```
cargo build --release
mkdir -p ~/.local/share/PengVIn/mods/fpv-drone
cp target/release/libfpv_drone.so mod.toml ~/.local/share/PengVIn/mods/fpv-drone/
```

For ViceHook, with the `x86_64-pc-windows-gnu` target and MinGW installed:

```
cargo build --release --target x86_64-pc-windows-gnu
cp target/x86_64-pc-windows-gnu/release/fpv_drone.dll /path/to/vodka/mods/GrandTheftDroneVI.asi
```

Everything but `src/pengvin.rs` and `src/pads.rs` (PengVIn, Linux) and `src/vicehook.rs`, `src/pads_win.rs` and `src/dx12.rs` (ViceHook, Windows) is shared, so another loader needs only those files of its own.

`examples/dx12_demo.rs` tries the Direct3D 12 drawing without the game: build it with `cargo build --release --target x86_64-pc-windows-gnu --example dx12_demo` and run the `.exe` on Windows or under Proton. It opens a window drawn like a game, with a sample menu drawn into it.

## License
GPL-3.0-or-later. Not affiliated with Rockstar Games or Take-Two. Contains no game files.

The Vodka / LARP version draws its text in Inter SemiBold (`fonts/`), by the Inter Project Authors (https://github.com/rsms/inter), under the SIL Open Font License 1.1 (`fonts/OFL.txt`).
