# RobCo Terminal

**A terminal for everyday work, with retro themes, built-in SSH, and `tmux -CC`.**

[**Download RobCo Terminal**](https://github.com/overseers-desk/robco-term/releases/latest) · Linux, Windows, macOS (Apple Silicon)

![RobCo Terminal with a green phosphor screen and a numbered channel bank](screenshots/robco-term-bank.jpg)

- **Switch channels by number.** Jump straight to a channel with `Alt`+digit (`Cmd` on macOS).
- **Open several remote shells over one connection.** Try `robco-term --ssh user@host`. [Built-in SSH](docs/ssh.md)
- **Pick up where you left off.** Run `tmux -CC` locally or over SSH. Your tmux windows become channels and keep their numbers when you reattach. [tmux controls](docs/controls.md#on-an-attachment)

## Pick a look

Choose amber phosphor, Commodore blue, neon at midnight, or flat E-Ink. Tune the glow and curvature, swap the chassis, or make a theme of your own.

<a href="screenshots/amdek-video-310a-reborn.jpg"><img src="screenshots/amdek-video-310a-reborn.jpg" width="32%" alt="Amdek Video 310A Reborn, warm amber text on curved glass"></a>
<a href="screenshots/chiba-city.jpg"><img src="screenshots/chiba-city.jpg" width="32%" alt="Chiba City, cyan phosphor with a soft halo"></a>
<a href="screenshots/ocean-drive.jpg"><img src="screenshots/ocean-drive.jpg" width="32%" alt="Ocean Drive, pastel text against purple phosphor"></a>

<a href="assets/screens/amdek-video-310a-reborn.jpeg"><img src="settings/ui/screens/amdek-video-310a-reborn.png" width="32%" alt="Amdek inspiration, an amber monitor on an electronics workbench"></a>
<a href="assets/screens/chiba-city.jpeg"><img src="settings/ui/screens/chiba-city.png" width="32%" alt="Chiba City inspiration, a rain-soaked street lit in cyan"></a>
<a href="assets/screens/ocean-drive.jpeg"><img src="settings/ui/screens/ocean-drive.png" width="32%" alt="Ocean Drive inspiration, pink Art Deco hotels at dusk"></a>

*Amdek Video 310A Reborn, Chiba City, and Ocean Drive, with the artwork shown in the screen picker.* [All screenshots](screenshots/)

## Get started

Grab the `.deb` or tarball on Linux, run the `.exe` on Windows, or open the `.dmg` on Apple Silicon. RobCo Terminal requires a GPU. The macOS build is unsigned. [macOS first launch](docs/release.md#macos-first-launch) · [Build from source](BUILD.md)

- `Ctrl`+`Shift`+`T` opens a channel. `Ctrl`+`Shift`+`F` searches its scrollback.
- `Ctrl`+`Shift`+`B` switches on and off the list of channels (tabs) on the left side.
- Use `Shift`+right-click or `Ctrl`+`Shift`+`,` (`Cmd`+`,` on macOS) to try themes live. You can also edit config and see changes on save. [Settings](docs/settings-gui.md) · [Custom screens](docs/config.md#your-own-screens)

[Controls](docs/controls.md) · [Configuration](docs/config.md) · [MIT license](LICENSE)

CRT visuals inspired by [cool-retro-term](https://github.com/Swordfish90/cool-retro-term). Terminal emulation powered by [Rio](https://github.com/raphamorim/rio). Visuals borrowed from [Cool-Retro-Term](https://github.com/swordfish90/cool-retro-term)
