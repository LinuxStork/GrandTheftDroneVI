# Grand Theft Drone VI

<p align="center"><img src="logo.jpeg" alt="Grand Theft Drone VI logo" width="320"></p>

Real FPV for GTA VI on [PengVIn](https://radicle.network/nodes/iris.radicle.network/rad%3Az2K8fticzSEZb5PF9YDFk2GHY3V3b), and on Vodka and LARP through ViceHook (Linux and Windows). Fly with your own RC radio or a gamepad, in free roam and in the game's drone races.

- Three drones with real-world numbers: a 25 g micro whoop, a 6S 5 inch, and a 3.2 kg 10 inch bomber that explodes when it crashes
- Own flight physics: rates, gravity, power, drag, and wind that follows the game's weather
- People notice the drone: they turn to look, film it, cheer, fold their arms or cower, and if you follow them they walk off or sprint away. Each has a temper of their own
- In races it flies the game's own drone. In free roam it is an invisible camera drone you can start anywhere
- Radios and gamepads are read directly, with live bars and rebinding in the menu
- An on-screen display you can arrange: home arrow, speed, height, sticks, horizon and more
- Motor sound made by the mod, which follows the throttle and the drone's size
- One settings file on Vodka / LARP for keys, rates, display layout and controls, with keys you can rebind in the menu

## What you need
- **PengVIn** (Linux), or **Vodka / LARP** with ViceHook (Linux under Proton, or Windows).
- An RC radio in USB Joystick mode (EdgeTX), or a gamepad.

Made and tested with game version 1.0.2.1 and a Radiomaster Pocket. Other versions, radios and gamepads may work but have not been tested much.

> **The Vodka / LARP version is new.** It is tested on Linux, in Vodka and in LARP under Proton, with ViceHook 0.29.2. On Windows it has not been tested yet: please open an issue and say if it works for you.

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
| F11 | Menu. Tab switches between Drones, Rates, OSD, Settings and Controls |

## Install on Vodka or LARP
1. You need `ViceHook.dll` in the `mods` folder beside `vodka.exe` (or LARP's). If you already use the Kerosene mod menu, you have it. If not, get it from either place:
   - **ViceHook:** on its [releases page](https://github.com/0x000NULL/vicehook/releases/latest), download `ViceHook-<version>-windows-x64.zip` (the big one; the other zips are for developers). Open it and copy only `bin/ViceHook.dll` into the `mods` folder. You can also run its `install.bat` (or `sh install.sh` on Linux), which finds the mods folder itself and asks which menu you want: choose none if you only want this mod.
   - **Kerosene:** download it from [kerosene.gg/download](https://kerosene.gg/download) or its [GitHub releases](https://github.com/ACDevkit/Kerosene/releases). It comes with `ViceHook.dll`.
2. Download `grand-theft-drone-vi-vodka.zip` from the **Releases** page and put `GrandTheftDroneVI.asi` in the same `mods` folder, beside `ViceHook.dll`. On Linux, also turn on one ViceHook setting (below).
   To update, replace the `.asi`; your `.ini` is kept.
3. The first start makes `GrandTheftDroneVI.ini` beside it. It holds the keys and all your settings: rates, display layout and controls. The menu writes it too, so edit it while the game is closed.

Vodka uses F10 itself, so the keys are different here. Change them on the menu's **Keys** page (Enter, then the new key, Shift/Ctrl/Alt allowed), or in the `[keys]` part of the ini.

| Key | |
|---|---|
| F2 | Start or stop flying |
| Shift + F2 | Back to the launch spot |
| F11 | Menu. Tab switches between Drones, Rates, OSD, Settings, Controls and Keys |

Put the throttle down to arm, then up to fly.

## The menu
- **Drones:** pick the drone. Power and Air drag change it from how it is built (1 is as built).
- **Rates:** a preset or your own rates, with their curves.
- **OSD:** what the display shows, and where.
- **Settings:** camera tilt and field of view, the game drone's grainy camera look, sound, wind, and how much people react (People labels shows over each person what they think of the drone).
- **Controls** (and **Keys** on Vodka / LARP): your radio or gamepad, and the keys.

| Drone | Weight | Thrust to weight | Top speed | |
|---|---|---|---|---|
| Micro whoop (65 mm, 1S) | 25 g | 3.2 : 1 | about 35 km/h | Floaty, the wind throws it around, bounces off walls |
| 5 inch 6S | 650 g | 9.5 : 1 | about 170 km/h | Fast and punchy freestyle |
| 10 inch bomber | 3.2 kg | 3 : 1 | about 100 km/h | Heavy and slow to turn. After a second in the air its bomb is live, and a crash sets it off; a new one waits where you started |

### On Linux: make ViceHook draw into the game's picture
The menu and display are drawn by ViceHook. Under Proton it draws in a window of its own over the game, in software, which looks blurry and doubled. Make a file `ViceHook.ini` beside `ViceHook.dll` (or add to it) with:

```ini
[overlay]
in_frame=1
```

ViceHook then draws into the game's own picture: sharp, no window, and Kerosene's menu too. On Windows it should not be needed, but it does no harm. Use a recent ViceHook (0.29 or newer): older ones draw lines and text less well. If something is wrong, `ViceHook.log` in the `mods` folder says what.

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

Everything but `src/pengvin.rs` and `src/pads.rs` (PengVIn, Linux) and `src/vicehook.rs` and `src/pads_win.rs` (ViceHook, Windows) is shared, so another loader needs only those files of its own.

## Changes
See [CHANGELOG.md](CHANGELOG.md) for what each version added.

## License
GPL-3.0-or-later. Not affiliated with Rockstar Games or Take-Two. Contains no game files.
