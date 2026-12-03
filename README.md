# Kid Icarus Uprising PS5 Port

Play **Kid Icarus: Uprising** on a homebrew-enabled PS5 at **4K and 60 FPS**, from
your own copy of the game.

<p align="center">
  <img src="docs/ps5/title-menu.jpg" alt="The port's title menu" width="720">
</p>

The port runs the 3DS game through [UprisingHack](https://github.com/patricksmill/UprisingHack)'s
Zakuro emulator core and 3dsrecomp's native code, on the PS5's own Vulkan driver,
with a single widescreen picture, DualSense controls and its own title menu.

## Features

- **Plays straight from your own `.3ds`**: put the decrypted USA cartridge image
  in the app's folder. Nothing is extracted or converted.
- **4K at 60 FPS**, including ground battles and boss fights, with the game's own
  60 FPS patch applied in memory. 1440p is in Settings.
- **One widescreen picture**: the 3DS's two screens are arranged into one, menus
  included (the PC port's menu layout).
- **DualSense controls**: left stick to move, right stick to aim, and optional
  **gyro aiming** (L3 + R3 turns it on and off, with a pop-up).
- **Stereo audio** with steady timing.
- **Little shader stutter**: shaders are built in reusable parts on background
  threads and kept between runs, so a new area's first visit only dips briefly and
  later visits stay at 60.
- **18 achievements** with a styled banner, a chime and a list on the title menu.
- **On-screen keyboard** for names, in the menu's style.
- **Title menu** with Play, Achievements, Settings and Exit.

## Screenshots

Captured on a PS5.

<p align="center">
  <img src="docs/ps5/gyro-flight.jpg" alt="Flying with gyro aiming on" width="400">
  <img src="docs/ps5/sky-battle.jpg" alt="An air battle" width="400">
</p>
<p align="center">
  <img src="docs/ps5/city-flight.jpg" alt="Flying over the city" width="400">
  <img src="docs/ps5/ground-battle.jpg" alt="A ground battle" width="400">
</p>
<p align="center">
  <img src="docs/ps5/grenade.jpg" alt="A grenade on the ground" width="400">
  <img src="docs/ps5/boss-fire.jpg" alt="A boss fight" width="400">
</p>

<p align="center">
  <img src="docs/ps5/achievement-banner.png" alt="An achievement unlocking" width="720">
</p>

<p align="center">
  <img src="docs/ps5/keyboard.jpg" alt="The on-screen keyboard" width="560">
</p>

## Controls

| Button | In battle | In menus |
| --- | --- | --- |
| Left stick | Move | Move the cursor |
| Right stick | Aim | |
| L1 / L2 | Fire (3DS L) | |
| R1 / R2 | 3DS R | |
| Cross / Circle | 3DS A / B | Confirm / back |
| Square | 3DS Y | 3DS Y |
| Triangle | Use the power | 3DS X (e.g. Category) |
| Touchpad click | First-person view | 3DS Select |
| L3 + R3 | Gyro aiming on/off | |
| Options | Pause (3DS Start) | 3DS Start |
| Options + touchpad | Quit to the PS5 home screen | |

## Achievements

| Achievement | How |
| --- | --- |
| First Flight | Start your first battle. |
| Off to a Flying Start | Clear Chapter 1. |
| Rising Angel | Clear Chapter 5. |
| Medusa's Downfall | Clear Chapter 9. |
| Halfway to Heaven | Clear Chapter 15. |
| Against the Odds | Clear Chapter 20. |
| Uprising | Clear Chapter 25. |
| Veteran Angel | Clear 10 chapters. |
| Seasoned Soldier | Clear 25 chapters. |
| Power Player | Use 25 powers in battle. |
| Steady Hands | Aim with the gyro for 5 minutes. |
| Treasure Hunter | Visit Palutena's Treasure Hunt. |
| Weapon Smith | Visit the Fuse Weapons altar. |
| Collector | Open the Idol collection. |
| Turn Up the Heat | Visit the Fiend's Cauldron. |
| Dedicated | Play for 1 hour. |
| Devoted | Play for 10 hours. |
| Goddess's Champion | Unlock every other achievement. |

Achievements are the port's own (a homebrew title cannot award PlayStation
trophies). They are saved on the console beside the game's saves.

## What you need

- A PS5 that runs homebrew.
- Your own **decrypted USA** copy of Kid Icarus: Uprising (`0004000000030100`), as a
  single `.3ds` file.

## Getting it on your PS5

This repository holds the port's source. **It contains none of Nintendo's code or
art**, and no prebuilt `eboot.bin`: the fast native code is translated from the
game itself, so it has to be made from your own cartridge image.

Building today needs a PC with the PS5 homebrew toolchain; the steps are in
[`kiu/ps5/README.md`](kiu/ps5/README.md). In short: 3dsrecomp generates the native
code from your `.3ds`, it is compiled for the PS5, linked with the port into the
title `PPSA99423`, and copied to `/data/homebrew/PPSA99423` with your `.3ds` beside
it. A plug-and-play version that needs no PC is the goal for a later release.

The title art, icon, backdrop and achievement pictures are made locally from art you
supply (`kiu/ps5/title-art.py` and the `ps5_menu_assets` example). Without them the
port builds with a plain title screen and icon.

## Credits

- **KongaTime**: the PS5 port and its PS5 homebrew tooling.
- **Patrick Mill**: [UprisingHack](https://github.com/patricksmill/UprisingHack), the
  Kid Icarus: Uprising PC port this is built on.
- **fearkov**: Zakuro, the 3DS emulator core.
- The 3dsrecomp static recompiler.

The PC port's original README is in [`docs/UPSTREAM-README.md`](docs/UPSTREAM-README.md).

## License

MIT, as UprisingHack (see [LICENSE](LICENSE)).

Kid Icarus is a trademark of Nintendo. This is an unofficial fan project, not
affiliated with or endorsed by Nintendo or Sony. Use only a copy of the game you own.
