# Installing and running

## Installing

The [releases page](https://github.com/overseers-desk/robco-term/releases) carries a `.deb` for Debian and Ubuntu, a self-contained tarball, a Windows `.exe`, and a macOS disk image.

**On Windows** there is nothing to install. The release carries one file, `robco-term-<version>-windows-x86_64.exe`, and everything the terminal needs is inside it, the settings window included. Put it where you like and run it.

**On macOS** (Apple Silicon) the release carries `robco-term-<version>-macos-arm64.dmg`. [macOS first launch](release.md#macos-first-launch) says how to open it the first time.

**On Linux** the `.deb` installs with `sudo dpkg -i`. The tarball unpacks into one directory; unpack it wherever you like and run `bin/robco-term`. [BUILD.md](../BUILD.md) builds either from a checkout, or installs into a prefix.

## Will it run here

**Linux, today.** X11 is what is wired and measured; on Wayland the window runs.

**Windows and macOS (Apple Silicon), today.**

You need a GPU the graphics layer can reach. It picks a backend on its own, and reports which one it chose in the first lines of its log. `WGPU_BACKEND` overrides the choice if the automatic one misbehaves, which on Mesa is worth trying with `vulkan` before anything else.

The window never goes under an 80 by 24 terminal. The floor is the room that grid takes at the font you have configured, inside the screen margin and the frame, plus the channel bank beside it, so a larger face raises it: on the shipped profile it comes to 1219 by 665, and the first window opens no smaller.

## First run

Just run `robco-term`. There is no configuration to do first, and no config file exists until you write one. Use `Shift`+right-click or `Ctrl`+`Shift`+`,` (`Cmd`+`,` on macOS) to open the settings window; [config.md](config.md) is the file underneath it.

## Command line

`robco-term --help` lists them all. The ones worth knowing before you read it: `-e <cmd>` runs a command instead of your shell and swallows every argument after itself, so put it last; `--program` does the same for a plain program with no arguments; `--workdir` sets the starting directory, which without it is the directory `robco-term` was started from on Linux and Windows, and your home directory on macOS, as in Terminal.app; `--fullscreen`, `--profile` and `--settings` do what they say; `--default-settings` starts from the built-in defaults without reading your config file; and `--dump-settings` prints the defaults, built-in screens, chassis kits, bundled fonts and value lists as TOML for external tools, the settings window among them, with `--list-renderable-fonts` beside it for the machine's own monospace families, the ones this terminal's renderer can actually load.

A second `robco-term` does not start a second application. It hands its request to the one already running, which opens another window and exits.

## Status

Channels and tmux control mode work against live tmux; the core passes the conformance suite bar the 8-bit cases xterm fails.

Known gaps, so you find them here rather than by hitting them. Font size has no keyboard binding, only a config key. The cursor does not blink, and the icon is a placeholder. Built-in SSH reads `~/.ssh/config`, but compares glob and negation host patterns literally and refuses a server presenting a certificate host key, each of which costs a spurious refusal and never a false accept; [ssh.md](ssh.md) carries the full contract.

MIT licensed, in `LICENSE`. The bundled faces keep their own licences, beside each one under `crates/core/assets/fonts/`.
