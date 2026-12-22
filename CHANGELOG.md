# Changelog

## 0.12.1

A few bomber tweaks.

### Fixed
- **The bomber blew up as soon as it appeared.** Drones started about a metre in the air, so the bomber dropped, hit the ground, and its bomb went off before you had flown.
  - The bomb now goes live only after the drone has been armed and in the air for a full second without touching anything.
  - Before that, a hit is only an ordinary crash. Once live, it stays live until it goes off.
  - A new bomber, or going back to the launch spot, starts with the bomb safe again.
- **Every drone started too high above the ground.** The start spot was taken from your character's position, which the game gives at the hips, about a metre up.
  - Drones are now set down on the ground below that spot, resting on their own size.
  - With no ground within 3 m (on a roof edge, say), they start where they used to.

## 0.12.0

### New
- **Three drones**, with numbers like real ones. Pick one on the menu's new Drones page:
  - **Micro whoop** (65 mm, 1S, 25 g): slow and floaty, about 35 km/h. The wind throws it around, and it bounces off walls instead of crashing.
  - **5 inch 6S** (650 g, 9.5 : 1 thrust): fast and punchy freestyle, about 170 km/h.
  - **10 inch bomber** (3.2 kg, 3 : 1 thrust): heavy, slow to turn and keeps its momentum. Any crash sets off its bomb, a big blast. A new one waits where you started.
  - Each drone sounds like its size: the whoop whines, the 10 inch hums low.
- **People react to the drone.** Each person has a temper of their own:
  - Calm ones mostly ignore it.
  - Curious ones film it on their phone, take photos or cheer.
  - Grumpy ones fold their arms.
  - Timid ones cower.
  - Following someone closely makes them walk off. Some sprint away at full speed, and anyone runs if it nearly hits them.
- **People labels** (Settings page, off by default): shows over each person their temper, how much they have noticed the drone and how scared they are.

### Changed
- **New menu layout.** Tab goes through Drones, Rates, OSD, Settings, then Controls (and Keys on Vodka / LARP).
  - Drones has the drone pick, plus Power, Air drag and Gravity.
  - Settings has the camera, sound, wind and people options.
- **Power and Air drag** are now multipliers of the chosen drone's own numbers (1 is as built), so they are back to 1.
- **Crash speed** is no longer a setting: each drone has its own.

## 0.11.0
- **Vodka / LARP:** the menu and display are drawn by ViceHook again. The mod's own Direct3D drawing is removed.
- **Linux:** with `in_frame=1` in `ViceHook.ini`, ViceHook draws sharp, into the game's own picture (see the README).
- Messages are drawn by the mod, so nothing pops out of fullscreen when you start flying.

## 0.10.0
- **Vodka / LARP:** the menu drawn into the game's Direct3D 12 picture, working under Proton on Linux.

## 0.9.0
- **Vodka and LARP support** through ViceHook.
- **One settings file** (`GrandTheftDroneVI.ini`) for keys, rates, display layout and controls.
- **Keys** you can rebind in the menu.

## 0.8.0
- First release, for PengVIn:
  - FPV flight with an RC radio or a gamepad, in free roam and in the game's drone races.
  - Own physics with rates, gravity, power, drag and weather wind.
  - An on-screen display you can arrange.
  - Motor sound made by the mod.
