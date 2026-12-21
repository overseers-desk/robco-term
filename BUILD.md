# Building and packaging

What the build requires, how to build and install from a checkout, why it is arranged this way, and what each package route does underneath.

## Toolchains

Rust 1.93.1 or newer (developed on 1.97.1), and a C++ compiler for the terminal core's SIMD dependency. The SSH stack's crypto (`ring`) uses the same C toolchain and links statically, adding no requirement of its own; on Windows its build also wants `nasm`.

At run time the installed binary wants libstdc++; on Debian and Ubuntu the `.deb` declares it for you.

## Platforms

The stack was chosen for the three desktop markets: the terminal core speaks ConPTY, the GPU layer covers Metal and D3D from the same shader source, and the config paths are implemented for all three. The terminal cannot be cross-compiled from Linux, because the C++ dependency needs a native toolchain; `.github/workflows/ci.yml` proves that build on every push instead, alongside the settings toolchain (`settings/zipfs/build-selfcontained.ps1 -Embed`), the exe that embeds its payload, and the payload proved from inside it with `--settings-selftest`. Its Linux job builds the tarball and the `.deb` on a pinned `ubuntu-24.04`, the package's glibc floor. Push a version tag and `.github/workflows/release.yml` builds that one exe and attaches it, bare, to the tag's release; its macOS job builds the terminal and the self-contained settings image on `macos-latest`, bundles them into `RobCo Terminal.app` via `packaging/macos/bundle.sh`, and attaches the result as a `.dmg`.

A local Windows build needs Rust and a C++ compiler for the terminal, plus `nasm` for `ring`'s assembly, same as the rest of this page; `cargo build --release -p robco-app` produces a `robco-term.exe` that spawns a separately built `robco-settings.exe` for right-click; the shipped shape embeds the settings program instead (`--features embedded-settings`, fed by the `-Embed` run below). Either way the settings side needs its own toolchain instead of Tcl/Tk installed anywhere: Visual Studio with the C++ toolset (for `nmake` and `cl`, found via `vswhere`), plus `tar` and `curl` (both in Windows 10 1803 and later). `settings/zipfs/build-selfcontained.ps1` runs the from-source Tcl/Tk build and the link itself; its header has the full account, the Windows twin of `build-selfcontained.sh` below.

## What is inside the binary

Fonts, shaders, presets and the noise texture are compiled in, which is what makes the installation a handful of files and relocatable. The inventory and its reasoning live in `crates/xtask/src/install.rs`'s module doc.

## Routes

Every route below is Linux, and builds the same artifacts from a checkout:

```console
$ git clone https://github.com/overseers-desk/robco-term
$ cd robco-term
```

Each install command below builds a release binary first if you have not already, which is the slow part on a cold checkout. Each then runs the copy it just installed in a scrubbed environment and checks it starts, so a command that prints a path has already proved that path works.

**Into a prefix.** The plain install, for `~/.local` or `/usr/local` or anywhere else:

```console
$ cargo run -p xtask -- install --prefix ~/.local
installed robco-term <version> to <home>/.local
  <home>/.local/bin/robco-term
  <home>/.local/share/applications/robco-term.desktop
  <home>/.local/share/icons/hicolor/256x256/apps/robco-term.png
  ...
  checked: robco-term <version> runs from the prefix with a clean HOME
```

Binary, desktop entry, icon and font licences: that is the whole installation. Everything else lives inside the binary, which runs from wherever you put it. The command warns you if the prefix's `bin` is off your `PATH`, since the desktop entry launches by name. `--destdir` stages under another root for packaging. `--settings-binary` installs the settings window beside the terminal; without it the install has none.

**As a tarball**, to move to another machine of the same architecture:

```console
$ cargo run -p xtask -- dist --out-dir dist --settings-binary <image>
wrote dist/robco-term-<version>-linux-x86_64.tar.gz (94.4 MiB)
```

`--settings-binary` is required: it names the self-contained robco-settings image that `settings/zipfs/build-selfcontained.sh` builds from static Tcl/Tk, because a tarball promises to run on a host with nothing installed. The tarball unpacks into one directory holding the same files. Unpack it wherever you like and run `bin/robco-term`.

**As a Debian package:**

```console
$ dpkg-buildpackage -us -uc -b
dpkg-deb: building package 'robco-term' in '../robco-term_<version>_amd64.deb'.
```

Then `sudo dpkg -i ../robco-term_<version>_amd64.deb`; the artifacts land in the parent directory, which is dpkg-buildpackage's convention. It builds without root. `-b` builds the binary package alone and `-us -uc` leave it unsigned; without them dpkg-buildpackage also builds a source package, and ends in an error wherever a GnuPG keystore holds no key for the changelog's maintainer. One caveat worth stating: the dependency versions are the ones on the machine that built the package, so a package built on a newer distribution declares bounds an older one cannot satisfy. Build it where you will install it.

The build goes through `debian/rules`, which stages the layout via `cargo run -p xtask -- stage-deb`. debhelper strips the binary, and `--no-automatic-dbgsym` keeps what it removes out of a package of its own, debug information being no part of what this project distributes; `dh_shlibdeps` reads the C dependencies out of the built binary rather than a hand-kept list; the settings window ships as Tcl sources running on the distribution's own `tcl9.0`/`tk9.0`, declared in `debian/control`.

## Checking an install

On a machine with no desktop session:

```console
$ unset WAYLAND_DISPLAY
$ xvfb-run -a ~/.local/bin/robco-term -e sleep 5
[INFO app::gpu] swapchain format Bgra8Unorm
[INFO app::window] wgpu adapter NVIDIA GeForce RTX 2070 SUPER on Vulkan
[INFO app::window] glass: CASCADIA_MONO at 24px x1 scale, 77x28 cells, preset <home>/.cache/robco-term/preset/robco.slangp
[INFO app::window] channel 1 on page 0 exited
[INFO app::window] the last channel is gone; closing
```

Two of those lines are the ones to look for, and yours will name your own hardware. `wgpu adapter` is the appliance reporting which GPU and backend it got. `glass:` is it reporting that it built a grid, in which face, at how many columns and rows. The rest is startup and shutdown noise. Unsetting `WAYLAND_DISPLAY` matters: with a live Wayland socket in the environment the window goes to your real desktop instead of the virtual display.

`cargo run -p xtask -- verify <path-to-binary>` walks a built binary through the window and CLI contract item by item and tells you which parts the machine it runs on honours. It is the fastest honest answer to "does this work here".

## Symbols, for a build you intend to debug

Nothing this project distributes carries debug information. The deb is stripped by debhelper, `xtask dist` strips the tarball, and the Windows and macOS artifacts never held any. Symbols come from building here.

Two levels answer two different questions.

A crash log asks where a frame was. Line tables answer that, and the release profile already carries them, so `addr2line` resolves a logged frame to file and line against any build that has not been stripped. `cargo build --release` is the whole recipe.

A debugger asks what a variable held. That takes full DWARF, which the release profile deliberately omits:

```bash
CARGO_PROFILE_RELEASE_DEBUG=2 cargo build --release
```

The override lives in the environment rather than in `Cargo.toml`, so a local choice cannot follow the tree into a release. It costs several times the binary's size, in sections the loader does not page in. The C++ dependencies are a separate matter: `cc` passes `-g` whenever the profile carries any debug information, so their full DWARF is present either way, and it is the bulk of what an unstripped build weighs.

Either build above produces a binary and no package. `cargo run -p xtask -- install --prefix <dir>` puts that binary in place as it stands, symbols and all, because `install` does not strip; `dist` is the route that does.

A package is its own command, and debhelper strips unless told otherwise. `nostrip` alone keeps the line tables and the C++ dependencies' own DWARF:

```bash
DEB_BUILD_OPTIONS=nostrip dpkg-buildpackage -us -uc -b
```

Both switches together carry the full DWARF for this project's own code into the package as well:

```bash
DEB_BUILD_OPTIONS=nostrip CARGO_PROFILE_RELEASE_DEBUG=2 dpkg-buildpackage -us -uc -b
```

The package name has no field for any of this. A debug build overwrites the ordinary one at the same path, so read the size rather than the name: measured here, 120.8 MB against 24 MB stripped.
