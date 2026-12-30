# Configuring RobCo Terminal

The terminal reads one TOML file, watches it, and reloads the moment it is
saved. Everything below is about that file. Two hands write it: the
settings window that `Shift`+right-click opens (`robco-settings`,
shipped beside the terminal; see [`settings-gui.md`](settings-gui.md)), and
whatever you write text in, because editing the file directly is just as
supported: change a number, save, and watch the glass change while the
editor is still open.

This document is for the person doing either. If instead you are writing a
program of your own that edits the file on a user's behalf (a dotfiles
script, another settings GUI, a linter), the rules your writer has to obey
are in [`config-format.md`](config-format.md).

## Where the file is

| Platform | Path |
|---|---|
| Linux | `$XDG_CONFIG_HOME/robco-term/config.toml`, or `~/.config/robco-term/config.toml` |
| macOS | `~/Library/Application Support/robco-term/config.toml` |
| Windows | `%APPDATA%\robco-term\config.toml` |

Nothing creates it for you at install time, and a fresh install does not have
one. That is not a broken state: a missing file means every setting takes its
default, which is the appliance you see on first launch. Create the file when
you have something to say. The terminal makes the directory itself so the
watch has something to watch, so you can create the file inside it at any
point in a running session and the next save will land.

Two other locations, for orientation. Under `robco-term` in your cache
directory the terminal writes the shader preset it generates at startup;
every byte of it comes from constants inside the binary, so deleting it costs
one regeneration and loses nothing. Under `robco-term` in your data
directory it writes crash backtraces. Neither is configuration and neither
needs backing up.

## How an edit reaches the glass

Save the file. That is the whole procedure.

The terminal watches the file's *directory*, so it survives the
write-to-temp-then-rename that careful editors do, and it reloads on its own.
You do not need to restart it or signal it. If you would rather force a
reload anyway (from a script, say, after generating the file), send the
process `SIGUSR1` on Linux and macOS.

If the file you saved does not parse, the terminal keeps the settings it
already had and logs the parse error. It does not fall back to defaults and
it does not go blank, so a stray bracket costs you the edit, not the session.
Fix it and save again.

Most edits are a uniform pushed into a running shader, which is why they look
instantaneous. A handful rebuild the filter chain instead, because they
change the shape of the pipeline rather than a number inside it: the rebuild
is quick, but it clears whatever phosphor burn-in had accumulated, so the
ghost of your last screenful starts over. Those keys are:

`general.window_scaling`, `general.font_size`, `general.bloom_quality`,
`general.burn_in_quality`, `general.led_characters`, `screen.font_name`,
`screen.font_source`, `screen.font_width`, `screen.line_spacing`, `screen.margin`,
`screen.frame_size`, `chassis.name`, `chassis.channel_indicator`,
`chassis.channel_display`, `chassis.frame_size`, `chassis.bank_font_name`.

Nothing else about them is special. If you are not chasing a burn-in trail
across an edit, you will not notice the difference.

## The file is a diff, and two keys say what it is a diff against

Every setting has a built-in default, so a key you do not write takes it. A
useful config file is three or four lines long, not two hundred.

The subtlety worth reading twice: `[screen]` has a `name` key, and it is not
a label. **It selects which built-in screen the rest of that table is
measured against.**

```toml
[screen]
name = "Deep Blue"
bloom = 0.9
```

That is the whole Deep Blue screen with one value moved, not the default
screen wearing Deep Blue's name. Change `name` to `"Commodore 64"` and every
screen key you did *not* pin now resolves to Commodore 64's value instead of
Deep Blue's; the line you did pin stays where you put it. A `name` matching
no built-in screen is fine and means what a name always means for a look you
made yourself: the shipped default is the base, and your keys sit on top.

`[chassis]` works the same way through its `name` key: the name picks the
chassis, and the rest of the table is measured against the kit that chassis
comes with, its channel indicator, channel display, bezel and bank face.

```toml
[chassis]
name = "slide-rule"
```

That is the whole Slide Rule chassis. The two tables resolve independently.
Any screen can sit in any chassis, which is the point of splitting them.

Built-in screen names, in the groups the settings window offers them under:

- **Imagination**: `New Vegas`, `RobCo Term`, `Chiba City`, `Ocean Drive`.
- **Modern**: `Dark Mode`, `Light Mode`, `Ghost Terminal`, `E-Ink`.
- **Reborn**: `Amdek Video 310A Reborn`, `IBM 3278 Reborn`, `Deep Blue`.
- **Retro emulation**: `Commodore 64`, `Commodore PET`, `Apple ][`,
  `Atari 400`, `IBM VGA 8x16`, `Sun SPARCstation`.

The group is where the window shows a screen, not a key: nothing in the
file names it.

Chassis names: `annunciator`, `slide-rule`, `switchboard`, `multisync`,
`trinitron`, `ceefax`, `sidebar`.

The first three are drawn around the tube, their bank of channels beside
the glass. The next three, the OSD chassis, draw no chassis: the tube
stands bare in its own moulding, and `Ctrl`+`Shift`+`B` shows the channels
over the glass, `multisync` as a monitor's on-screen menu, `ceefax` as a
Teletext index page, and `trinitron` as a TV's programme table
([controls.md](controls.md#the-osd-chassis)). The last, `sidebar`, draws
no chassis either, and keeps the channels as a list on the glass itself, in
the screen's own font, which `Ctrl`+`Shift`+`B` folds away and brings back
([controls.md](controls.md#the-sidebar-chassis)). The settings
window's Chassis row offers every chassis, and under the row stands a description
of the chassis chosen.

## Profiles

A **profile** is a whole appliance kept under a name of your own: a screen
and the chassis it stands in, and nothing else. General settings are yours,
not a profile's, so putting on a different look never re-fits your LED bank
or changes your window scaling.

A profile is a file: `config.<name>.toml`, sitting beside `config.toml` in
the same directory. It holds `[screen]` and `[chassis]` and no `[general]`.
Because it is read through the same loader as the main file, the two
selectors above apply inside it too. A saved profile is a built-in screen
and a chassis kit plus your overrides, exactly like the main file.

Start under one with `--profile`:

```console
$ robco-term --profile workshop
```

The name resolves in this order:

1. **A saved profile**: `config.workshop.toml` beside your config file. Both
   axes come from it; your general settings and everything else keep coming
   from `config.toml`.
2. **A screen**, built-in or your own: `robco-term --profile "Deep Blue"`
   puts that screen behind the glass and leaves the chassis standing.
3. **Neither**: the terminal refuses to start and prints the screen names
   it does know.

Refusing is deliberate: it is the answer that cannot quietly hand you the
wrong look under the right name.

The named look is applied on *every* load, not just at startup, so a live
edit to `config.toml` while running under `--profile` will not silently take
the profile back off. General keys are untouched by the overlay, which is why
editing one in `config.toml` still reaches a run launched under `--profile`.

`--default-settings` ignores your files entirely and starts from the built-in
defaults. Under it, `--profile` can only name a built-in screen. Saved
profiles and your own screens are user config, and that is what the flag is
refusing to read.

## Your own screens

A screen of your own is a file in a `screens` folder beside `config.toml`:

| Platform | Folder |
|---|---|
| Linux | `$XDG_CONFIG_HOME/robco-term/screens/`, or `~/.config/robco-term/screens/` |
| macOS | `~/Library/Application Support/robco-term/screens/` |
| Windows | `%APPDATA%\robco-term\screens\` |

The terminal only reads the folder; make it yourself. Each `.toml` file in
it is one screen, written as the built-in screens are:

```toml
[screen]
name = "Night Shift"
weight = 10
description = "Blue on black with a low glow, for late work."
background_color = "#000814"
font_color = "#5fa8ff"
bloom = 0.2
```

`name` is what `[screen] name` and `--profile` call it, and `description`
says what it is; both are required. Every other key is a `[screen]` key from
the list below, and a key the file leaves out takes the built-in base value,
not the default screen's. `weight` is optional: lighter comes first, and a
file with none goes after those with one, by file name.

A file that will not parse, has no `[screen]` table or no `name`, or takes a
name already offered by a built-in screen or by an earlier file (by file
name), is skipped, and the terminal says so on stderr. The other screens
and the running session are unaffected.

Adding, saving or deleting a file reaches the glass like an edit to
`config.toml`. The settings window offers your screens under **My screens**
when it opens, with a picture where a `.png` of the same name sits beside
the file (`night-shift.png` for `night-shift.toml`), and never writes a
screen file. The format is the built-in screens' own, so a built-in
screen's file copied into the folder under a new `name` is a screen of yours.

## The keys

Defaults below are the shipped ones: `[general]`'s own declarations,
`[screen]`'s from the `New Vegas` screen, `[chassis]`'s from the
Annunciator kit. Everything typed as a fraction runs `0.0` to `1.0` and is a
slider by nature, and the interesting values are usually not the ends.

### `[general]`

The knobs that belong to you rather than to a look. These survive every
profile switch.

| Key | Default | What it does |
|---|---|---|
| `effects_frame_skip` | `3` | How many frames the effects clock holds a value before jumping. The CRT animates at 60/skip Hz, so the shipped `3` is 20 Hz. Lower it for a faster-moving picture at more GPU cost. This is the cadence while somebody is at the glass; a window that has lost the keyboard, or has gone five minutes without a keystroke, click or scroll, holds its picture and animates at nothing at all until you come back. Output still arrives and still draws, and a critter waits for you rather than crossing an empty screen. |
| `window_scaling` | `1.0` | Scales the chassis and the picture's composition; the type is sized by `font_size`, or for a pixel face by `screen.pixel_size` and `screen.pixel_scale`, alone. |
| `font_size` | `24` | Height of a scalable face in pixels at the display's own scale, so 24 on a scale-2 panel is 48 device pixels. A pixel face ignores it: `screen.pixel_size` and `screen.pixel_scale` size that. |
| `show_terminal_size` | `true` | Whether the size badge appears in the well while you drag the window. |
| `bloom_quality` | `0.5` | Sizes the bloom framebuffer and sets the blur radius. Costs GPU; buys a smoother glow. |
| `burn_in_quality` | `0.5` | Sizes the burn-in accumulator. |
| `led_characters` | `12` | How many characters wide the bank's channel strips are. Dragging the seam between the bank and the screen well writes this key for you. On a window too small to hold both this and the terminal's floor, the strips draw narrower than this; the setting itself is not touched. Under the `sidebar` it is the width of the list's titles, in columns of the screen's grid, and dragging the rule between the list and the session writes it. |
| `compact_rows` | `false` | Show blank rows, including spaces, and rows of dashes or table borders at half height. Programs keep the same row and column counts. The main screen uses the space to show earlier output. The alternate screen has no scrollback, so the space stays empty below the last row. |
| `grapheme_clustering` | `false` | Whether the grid measures text by grapheme cluster, DEC private mode 2027. Off means one column per code point, the `wcwidth` layout whiptail, tmux and shell line editors assume, so their tables and boxes line up. On means an emoji written with a variation selector, a joiner or a skin tone takes one two-column slot, as ghostty and kitty do by default. A program can ask for cluster widths at runtime with `CSI ? 2027 h` whatever this key says; the key sets what it finds and what a reset returns to. |
| `selection_model` | `"konsole"` | Which house's selection model the pointer follows. `konsole` points at a cell and grows a range of cells. `rio` points at the seam between two cells, so a drag begun on the right half of a character leaves that character out; it brings rio's own word separators with it, and a double click on a bracket takes everything up to its partner. Read at the start of each gesture, so an edit reaches the next drag. |
| `show_menubar` | `false` | Present in the schema; nothing in this build reads it. The bar macOS draws for every application is the platform's own and answers to no key here. |
| `use_custom_command` | `false` | As above. Use `--program` or `-e` to run something other than your shell. |
| `custom_command` | `""` | As above. |

### `[screen]`

Everything behind the glass: the phosphor, the type, the geometry, and the
effects that age them.

| Key | Default | What it does |
|---|---|---|
| `name` | `"New Vegas"` | Selects the built-in screen the table is measured against. See above: this is not a label. |
| `background_color` | `"#000000"` | The unlit tube. |
| `font_color` | `"#ffbc40"` | The phosphor. |
| `brightness` | `0.5` | Overall picture brightness. |
| `contrast` | `0.8` | Picture contrast. |
| `ambient_light` | `0.05` | Room light falling on the glass, which is also what lifts the frame out of black. |
| `window_opacity` | `1.0` | Translucency of the whole window. |
| `saturation_color` | `0.2` | How far the phosphor colour pulls the picture toward itself. |
| `chroma_color` | `0.2` | Colour bleed. |
| `flickering` | `0.05` | Brightness flicker. |
| `horizontal_sync` | `0.0` | Horizontal sync wobble. |
| `static_noise` | `0.0` | Snow. |
| `jitter` | `0.0` | Per-frame positional jitter. |
| `rgb_shift` | `0.0` | Colour-channel separation. |
| `glowing_line` | `0.2` | The travelling scan line. |
| `burn_in` | `0.3` | How long a lit pixel's ghost survives after it goes dark. `0.0` turns the accumulator off. |
| `bloom` | `0.4` | Glow intensity. Its *quality* is `general.bloom_quality`. |
| `screen_curvature` | `0.2` | How far the tube bulges. Also what your clicks are mapped back through, so selection follows the curve. In a drawn chassis it also sets how wide the bezel must be, so the grid's size moves with it there. |
| `rasterization` | `"scanline_rasterization"` | Which scanline/pixel grid is laid over the type. One of `no_rasterization`, `scanline_rasterization`, `pixel_rasterization`, `subpixel_rasterization`, `modern_rasterization`. |
| `font_name` | `"IOSEVKA"` | The glyph face, by catalogue key (see below). A key naming nothing falls back to the shipped default rather than refusing to draw. |
| `pixel_size` | `0` | The size a pixel face is drawn at, in its own pixels: one of the sizes the face was drawn at, which the settings window offers (Terminess has nine, from 12 to 32; most faces have one). Any other value, `0` included, is the face's design size. A scalable face ignores it. |
| `pixel_scale` | `2` | How many logical pixels each of a pixel face's pixels covers. The magnification on the glass is this times the display's scale, to the nearest whole device pixel, so `1` on a scale-1.5 panel draws each pixel 2 device pixels wide. A scalable face ignores it. |
| `outline_only` | `false` | Draws a scalable face from its outline at every size, never from a bitmap the font file embeds for the size it lands on: Terminess carries such bitmaps at nine sizes, 24 among them. A pixel face ignores it. |
| `font_source` | `"bundled_fonts"` | `bundled_fonts` or `system_fonts`. Under `system_fonts`, `font_name` and `chassis.bank_font_name` may also name an installed face by its family name, and the terminal walks the machine's font directories at startup to resolve it. Under `bundled_fonts` it walks them only when it meets a character no bundled face covers. An installed BDF or PCF family (on Linux, `/usr/share/fonts/X11/misc` holds X11's) is offered as a pixel face, named by its family with any set width and added style (`Fixed`, `Fixed SemiCondensed`) and drawn at the sizes its files draw. |
| `font_width` | `1.0` | Cell width as a multiple of the face's own. Bitmap faces want pixel-exact ratios. |
| `line_spacing` | `0.1` | Extra height per row, as a fraction of the glyph height the face draws. |
| `margin` | `0.0` | Inset between the type and the bezel. |
| `frame_size` | `0.1` | The tube's own moulding. Its width comes off the grid's columns and rows. Governs only when no chassis is drawn, under `multisync`, `trinitron`, `ceefax` or `sidebar`. |
| `screen_radius` | `0.3` | Corner radius of that moulding, `4` to `120` pixels across the range. Governs only when no chassis is drawn, under `multisync`, `trinitron`, `ceefax` or `sidebar`. |
| `frame_color` | `"#2a241c"` | As above: the bare tube's moulding. |
| `frame_shininess` | `0.1` | As above. |
| `blinking_cursor` | `false` | Carried for schema parity. The cursor does not blink in this build regardless of the value. |

The four frame keys exist in both `[screen]` and `[chassis]` because a tube
has its own moulding and a chassis has another. Whichever is showing is the
one that governs: under a drawn chassis the `[chassis]` values win, and
under an OSD chassis (`multisync`, `trinitron`, `ceefax`) or the
`sidebar`, which draw none, the `[screen]` values do.

The bundled `font_name` keys are the `name`s `robco-term --dump-settings`
lists under `[[fonts]]`, the faces the settings window's Font menu offers.
One marked `low_resolution = true` there is a pixel face, sized by
`pixel_size` and `pixel_scale`; the rest are outline faces, sized by
`general.font_size`. A pixel face is drawn from its embedded strikes at
integer scale, so an 8-pixel face renders as 8-pixel pixels and not as a
blurred outline pretending to be one. On flat glass each of its pixels stands
where the grid put it, in any chassis, since a frame takes its width from the
grid's columns and rows. Curvature is the one setting that moves them, bending
the picture to the tube. Jitter and horizontal sync shake a pixel about its
place and RGB shift fringes it with colour, without moving it, and a
`general.window_scaling` other than 1 composes the picture at another
resolution, which softens a pixel where it stands.

### `[chassis]`

The chassis the tube is mounted in, and the way its bank marks which channel
is on air. The chassis is drawn outside the CRT chain, so it stays straight
while the picture behind the glass bulges. Its glass always sits inside a
frame, which takes a few columns and rows from the grid. An OSD chassis
(`multisync`, `trinitron`, `ceefax`) draws none of this: the tube stands in
its own moulding, and the channels are shown over the glass in the chassis's
`bank_font_name`. The `sidebar` keeps a list on the glass and also reads
`bank_font_name`.

| Key | Default | What it does |
|---|---|---|
| `name` | `"annunciator"` | Which chassis, and so which kit, paints the body: `annunciator`, `slide-rule`, `switchboard`, `multisync`, `trinitron`, `ceefax`, or `sidebar`. Note the hyphen. The last four draw no chassis: the first three show the channels over the glass on `Ctrl`+`Shift`+`B`, and `sidebar` keeps them as a list on the glass that the chord folds away. The last four read `bank_font_name` and take their moulding from `[screen]`. It also selects the kit the rest of the table is measured against. See above. |
| `channel_indicator` | `"glow"` | How the bank marks the live channel: `glow`, `pointer`, or `switch`. |
| `channel_display` | `"led"` | What the bank's channel windows are made of: `led` or `tape`. |
| `frame_size` | `0.3` | The chassis's bezel around the glass, whose width comes off the grid's columns and rows. The glass always sits inside the chassis's moulding, so a flat screen, or a short window, can show a wider bezel than a low value asks for, and gives up more cells to it than a curved one. |
| `screen_radius` | `0.2` | Corner radius of that bezel, `4` to `120` pixels across the range. |
| `frame_color` | `"#001735"` | Bezel colour. |
| `frame_shininess` | `0.3` | How hard the bezel's highlight is. |
| `bank_font_name` | `"COZETTE_SCALED"` | The face this chassis letters its channels in. Each chassis carries its own: the lamp chassis letter their strips in Cozette, `switchboard` stamps its tape in Departure Mono, `multisync` letters its column in `UNIFONT`, `trinitron` its programme table and corner number in `IBM_EGA_8x8`, and `ceefax` its page and corner number in `UNSCII_8_SCALED`. For `sidebar`, `"screen"` is the kit default and follows the screen font. A chosen face uses its own cell size, which sets the list's width and rows per page. An unknown font name falls back to the kit default. Bundled faces are listed under `[screen]`'s `font_name`. |

The chassis differ in more than colour: each has its own furniture, and
each comes with the indicator, display style, bezel and bank face it was
built around, which is what naming a chassis gives you. Mixing them works by
pinning the key you want different. A `slide-rule` chassis with
`channel_display = "tape"` is a legitimate config, just not a combination
anything shipped.

### `[ssh]`

Where a new session starts: on a local shell, or on one of the
pre-configured servers below. The settings window lists these as radios
on its New channels tab, localhost first, the checked radio being the
default; the picker on the glass (`docs/ssh.md`) sets the same `default` at
connect time, tick by tick. The terminal reads the table each time a
channel opens, so a change applies to the next channel opened, and a channel under
`tmux -CC` control is never affected (its windows come from tmux, not from
spawning).
`docs/ssh.md` carries the connection contract these rows feed.

| Key | Default | What it does |
|---|---|---|
| `default` | `""` | The `[[ssh.host]]` row new sessions start on, named by its destination as `--ssh` spells one: `user@` where the row names a user, `:port` where its port is not 22, so `vault`, `root@vault` and `root@vault:2222` name three different rows. Empty means localhost; a value naming no row is logged at launch and behaves as empty. Written by hand, by the settings window's radios, or by the picker's checkbox (`docs/ssh.md`). |
| `host` | `[]` | The server rows, written as `[[ssh.host]]` tables. Each carries `host` (the destination), `user` (empty leaves the account to `~/.ssh/config`, then to the invoking user's name), `port` (22 unless said otherwise, and 22 is a gap the config file may fill), and `key` (a key file path, tried ahead of the agent, `~/` meaning home). What a row leaves unsaid is what `~/.ssh/config` is allowed to fill, and what it says outranks that file: `docs/ssh.md` carries the whole precedence. |

```toml
[ssh]
default = "overseer@vault.example.com"

[[ssh.host]]
host = "vault.example.com"
user = "overseer"
port = 22
key = ""
```

### `[bindings]`

The terminal's own chords, as `docs/controls.md` lists them, and what a
hand that wants them elsewhere writes. Every chord in that document is a
shipped row; a row here with the same `key` and `with` replaces it, a row
on a new trigger adds one, and the later of two rows on one trigger stands.
An empty table, or none, is the shipped set exactly. What bytes a key sends
to the program is not here: that is the keytab, and a row's `esc` reaches
the same wire.

| Key | Default | What it does |
|---|---|---|
| `keys` | `[]` | The rows, an array of inline tables. Each carries `key`, `with`, and one of `action` or `esc`. `key` is a single character, matched to the key the layout produces and without regard to case (`"b"` and `"B"` are one binding, and on Dvorak it is the key that types a b), or a named key: `pageup`, `pagedown`, `home`, `end`, `insert`, `delete`, `enter`, `tab`, `escape`, `space`, `backspace`, `left`, `right`, `up`, `down`, `f1` to `f24`, and `digit` for any of the ten. A row naming what the layout produced is matched first. With Ctrl and Shift held, the comma and period keys also match `","` and `"."` when Shift changes their symbols. A row whose `key` is a digit, or `digit`, matches a number-row key by its place, whatever Shift or the layout makes of it. `with` is the modifiers held, joined by `\|`: `ctrl`, `shift`, `alt`, `super`, and `chord` for the chord modifier, which is `alt` here and `super` on macOS, the one spelling that lands on the same finger everywhere; `control`, `option`, `cmd` name the same keys. Empty is no modifier. `action` names what the chord does: `new_channel`, `close_channel`, `next_channel`, `prev_channel`, `move_channel_left`, `move_channel_right`, `page_bank_up`, `page_bank_down`, `detach_bank`, `select_channel`, `store_channel`, `open_picker`, `copy`, `paste`, `open_find`, `fold_bank`, `next_pane`, `new_window`, `close_window`, `open_settings`, `toggle_font_menu`, `preview_reflection`, `screen_height`, `pan_up`, `pan_down`; or one of the two unbinds, `pass`, which lets the key through to the program as if the terminal never had it, and `swallow`, which takes the key and sends nothing. `esc` instead writes an escape sequence to the program: the bytes after the leading `ESC`, so `"[15~"` is F5, spelled as TOML spells it (`\u001b` for a further escape byte; TOML has no `\x1b`). A row naming an unknown action, a key or modifier that does not parse, or both `action` and `esc` or neither, is logged and left out, the chord staying at its shipped meaning; a row with a field this table does not have is a parse error, and the file keeps its last good reading. |

```toml
[bindings]
keys = [
  { key = "b", with = "ctrl | shift", action = "fold_bank" },
  { key = "c", with = "ctrl | shift", action = "pass" },
  { key = "f5", esc = "[15~" },
]
```

### `[critters]`

Every so often something drawn walks across the glass and leaves. A whale
spouts, three ducks paddle past, a locomotive runs through. It is drawn over
the terminal's picture rather than into it, so text scrolls behind one, a
keystroke does not chase it away, and a selection copied across one gives
back what the session wrote. Each walking figure is off any cell it touches within
about a second, which is why the wide ones cross faster than the small ones,
and why there is no key here for how fast they go.

One critter per interval, counted from midnight. Shipped, it arrives at the
start of its interval, so at `minutes = 15` you get one at :00, :15, :30 and
:45 by the clock in your room, and catching one tells you the time. Under
`timing = "random"` it arrives at an unpredictable point inside the same
interval instead, so it still comes four times an hour but never when you
expect it.

An interval you were not there for brings nothing. A window counts as
unattended the moment it loses the keyboard, so an arrival held over would be
one waiting at the moment you came back, greeting every return.

| Key | Default | What it does |
|---|---|---|
| `enabled` | `true` | Whether anything crosses the glass at all. Off is the same silence as a build with none of this in it. |
| `timing` | `"clock"` | `clock` puts the arrival at the start of each interval, on the wall-clock mark; `random` puts it at an unpredictable point inside the same interval. |
| `minutes` | `15.0` | The minutes in one interval. The settings window's slider runs 1 to 120; the file takes any number, and anything under a second is read as a second. |
| `new_vegas_flash` | `false` | **Distant Atomic Flash**. White light through a motel window fades through amber over ten seconds. The desk shakes as the pressure wave arrives. |
| `chiba_patrol` | `false` | **Patrol Lights Below**. A passing patrol car casts red and blue light across a rain-streaked apartment window for seven seconds. |
| `robco_breach` | `false` | **Containment Breach**. An amber beacon sweeps a steel passage three times in nine seconds, catching the two lenses of the operator’s gas mask in turn. |
| `summer_thunderstorm` | `false` | **Summer Thunderstorm** (8 s). Two lightning bursts light a rain-streaked apartment. Thunder shakes the window a moment later. |
| `midnight_express` | `false` | **Midnight Express** (9 s). Warm carriage lights pass behind a headphone-wearing operator. A faint vibration follows the wheelsets. |
| `volcanic_tremor` | `false` | **Volcanic Tremor** (10 s). A basalt ridge glows red. Two tremors knock dust loose in the observatory. |
| `helicopter_searchlight` | `false` | **Helicopter Searchlight** (8 s). A searchlight sweeps through the blinds, hesitates over the desk and moves on. |
| `tram_28` | `false` | **Tram 28** (8 s). A passing tram interrupts the afternoon sun on Lisbon tiles. The desk rattles twice. |
| `orbital_reentry` | `false` | **Orbital Re-entry** (10 s). A white streak lights a Martian habitat. A delayed impact rattles the glass. |
| `photographic_flash` | `false` | **Photographic Flash** (6 s). A single flash catches the hanging negatives before the red safelight returns. |
| `auroral_substorm` | `false` | **Auroral Substorm** (10 s). Green and violet light ripples over a polar station and fades back into night. |
| `dolphins` | `true` | A pair leaping and going back in, asciiquarium's. |
| `ducks` | `true` | Three abreast, quacking down the line, asciiquarium's. |
| `swan` | `true` | asciiquarium's, and the only one that needs no animating to look alive. |
| `whale` | `true` | asciiquarium's, which swims a while and then blows. |
| `ship` | `true` | A three-master, asciiquarium's. |
| `monster` | `true` | The sea monster, its humps travelling down its back, asciiquarium's. |
| `pacman` | `true` | Chomping, with the ghost behind him, from jbanana's `anims`. He is being chased, so he only ever goes left. |
| `locomotive` | `true` | The D51 from `sl`, rods turning once a column as `sl` turns them. It has run right to left since 1993 and still does. |

Every checked item in **Critters** gets one turn before any repeats.
Reflections and walking figures share one rotation on every screen and
chassis. The order follows Settings, reflections first and then figures.
Both kinds of visit require `enabled = true` and end when the window loses
focus. The rooms and people are bundled artwork.

Press `Ctrl`+`Shift`+`R` to preview a checked item immediately. Press again
to cycle through all checked items. Previews have their own position in
the rotation. A scheduled visit waits while a preview is on screen and is skipped if its interval ends. The binding is
`preview_reflection`.

The [gallery of eight reflections](../screenshots/reflections.jpg) shows examples
on built-in and custom screens. Light screens pick up moving shadows while
dark screens catch the reflected light. Some effects and recordings contain
bright flashes or brief screen movement.

| Example screen | Recording | Still |
|---|---|---|
| New Vegas | [Distant Atomic Flash](../screenshots/new-vegas-flash.mp4) | [Afterglow](../screenshots/new-vegas-flash.png) |
| Chiba City | [Patrol Lights Below](../screenshots/chiba-patrol.mp4) | [Apartment](../screenshots/chiba-patrol.png) |
| RobCo Term | [Containment Breach](../screenshots/robco-breach.mp4) | [Passage](../screenshots/robco-breach.png) |

### `[serial]`

A terminal on a serial line took its characters at the speed of the wire, and
a screen arrived a line at a time rather than all at once. This table puts the
terminal back on one. It ships off, and off it costs nothing: the glass fills
as fast as the machine can fill it.

What is slowed is the reading and never the drawing. The terminal takes what
the rate has earned and leaves the rest in the tty's buffer, so the program
blocks once that fills, exactly as it would have. Everything liveable about
this follows from that. `Ctrl`+`C` stops the output because it stops the
program writing it. A copy of the screen holds what the screen holds. A search
of the scrollback reads everything that arrived. Nothing is queued anywhere
inside the terminal waiting to be drawn.

How far a program runs ahead of the picture is the buffer between them rather
than the rate: a Unix tty holds a few kilobytes, while on Windows the
terminal's own reader keeps as much as 64 KiB, which at 19200 is half a minute
of screen. The picture arrives at the rate on both.

It reaches a local shell and nothing else. A channel on SSH, and a tmux window
arriving through control mode, have had their bytes read off a transport
before they reach a grid, so metering them there would hold back bytes already
in hand instead of leaving them unread at the far end. The channel a
`tmux -CC` runs in is exempt for the same reason: its own PTY carries tmux's
protocol rather than a picture of a shell.

| Key | Default | What it does |
|---|---|---|
| `enabled` | `false` | Whether output is metered at all. Off is a build with none of this in it. |
| `baud` | `19200` | Bits a second. At eight data bits, no parity and one stop bit, a character is ten bits, so the terminal reads a tenth of this many bytes a second and 19200 fills an 80 by 25 screen in about a second. The settings window offers the standard rates from 300 to 115200; the file takes any number. |

## A worked example

```toml
# A quieter amber, in the wooden chassis.
[general]
font_size = 28
effects_frame_skip = 2

[screen]
name = "Amdek Video 310A Reborn"
flickering = 0.0
static_noise = 0.0
burn_in = 0.15

[chassis]
name = "slide-rule"
```

Five keys moved, one screen and one chassis named. Everything else comes from
that screen and that chassis's kit. That means every colour, every geometry,
and every effect not listed. That is what "the file is a diff" buys you: this file
still means the same thing after a release that retunes that screen, and it
still means the same thing if you copy it to another machine.
