# Controls

Every key and pointer gesture the terminal takes for itself. Everything not
listed here goes to the program on the other end, which is why the list is
worth knowing: a key that is bound here is a key your editor never sees, and
a click that is taken here is a click it never receives.

The chord modifier is `Alt`, and `Cmd` on macOS.

Every other key held with `Alt` reaches the program as an escape followed by
the key, which is what a shell reads as Meta: `Alt`+`.` fills in the last
argument, `Alt`+`Backspace` rubs out the word behind the cursor. On macOS the
`Option` key composes characters instead, as it does in Terminal and iTerm2,
so the same bindings are typed there by pressing `Esc` and then the key.

## Channels

| Key | What it does |
|---|---|
| `Alt`+digit | Bring that channel to the screen |
| `Alt`+`Shift`+digit | Move the channel on screen to that slot |
| `Ctrl`+`Shift`+`T` | New channel |
| `Shift`+`Alt`+`T` | Pick where one new channel goes: a page of the configured SSH servers and localhost takes a free slot, a digit connects, `Tab` ticks "make this the default connection", `Esc` steps back and then cancels |
| `Ctrl`+`Shift`+`W` | Close this channel |
| `Ctrl`+`PageUp` / `PageDown` | Previous / next channel |
| `Ctrl`+`Shift`+`Left` / `Right` | Move the channel on screen one slot |
| `Alt`+`PageUp` / `PageDown` | Page the bank |
| `Ctrl`+`Shift`+`B` | Fold the bank away, or bring it back. Under an OSD chassis, show the channels over the glass, or take them away. Under the `sidebar` chassis, fold its list away, or bring it back |
| `Ctrl`+`Shift`+`O` | On a tmux window, step to its next pane |
| `Alt`+`Shift`+`D` | Let the bank on view go: detach a tmux attachment, close an SSH connection |

Switching channels degausses, the way changing input on real hardware did.

The digit `0` on its own means channel 10. Digits are typed one at a time,
and the chord fires the moment no longer slot number could still match what
you have typed. Let go of the chord modifier to fire it early. So on a bank
of nine, `Alt` then `3` switches immediately, while on a bank of thirty it
waits to see whether a second digit is coming. The digit chords name the
numerals engraved on the bank while one is drawn, and the channel itself
where none is. Only the pager keys need a bank on show, the drawn bank, an
OSD chassis's page or the `sidebar`'s list, having nothing to step without
one.

Paging over another screenful of the same bank leaves the channel on screen
alone, so a bank of more slots than the window fits can be read through
without interrupting anything. Paging onto another bank's slots switches to
that bank, on the channel it was last showing: it is the band switch it looks
like, and a band comes back to the station it was left on. A bank whose last
channel has since exited comes back on the first slot it still holds, and one
holding no channel at all comes back to no signal, where `Ctrl`+`Shift`+`T`
starts the next one.

`Ctrl`+`Shift`+`T` fills the first empty slot above the channel on screen,
so an empty slot left between two groups of channels stays empty while the
group past it grows. Only when no slot above is free does it take the lowest
empty one. Pressing an empty slot starts a channel in it: a shell on the home
bank, a new window of the session on a tmux bank, another channel of the
connection on an SSH bank.

A tmux or SSH bank heads each page with an unnumbered title row reading
`tmux -CC # @<host>` or `user@host`; the home bank has none. The row is a
label, not a channel: no digit names it and it is never on the air.
Pressing it raises a card naming the key that lets the bank go,
`detach: Alt+Shift+D` or `disconnect: Alt+Shift+D`, and paging onto the bank
raises a card with its identity. A key the appliance cannot answer raises a
card saying why, for a moment: a shell that will not start, a connection
that is over, a tmux window with no free slot, a setting that could not be
saved. The log on stderr has the detail.

A channel on the home bank reads the title its shell or program sets, and
the window's title bar reads the same as the channel on screen. While a
channel has set no title, or has cleared the one it set, it reads the name
of the program in its foreground instead: `zsh` at the prompt, `vim` while
vim runs. A title the program sets later takes the name's place. On Windows, where a console
has no foreground program, the name is that of the newest process started
under the channel's shell, or the shell's own. A tmux window reads the name
tmux gives it, and an SSH channel the connection's `user@host`.

A channel's title longer than its window reads from the first letter, unless
it ends in a path, as a shell's working directory does (`~/src/robco-term`, or
`user@host: ~/src/robco-term`): then it reads from the last letter. Rest the
pointer on the window and the title scrolls a character at a time until its
other end shows, and holds there; moving off brings it back.

`Ctrl`+`Shift`+`Left` / `Right` swap the channel on screen with its
neighbour, and take an empty slot outright. The first slot and the last are
walls: a step past either leaves the bank as it stands.

A channel's window dragged onto another window of the same bank page is
stored there, as `Alt`+`Shift`+digit stores it: an empty slot takes it and
an occupied one swaps the two. While the button is down, the windows the
drop would change show its outcome, dimmer than any channel in the bank.
Let go anywhere else and the bank stands as it was.

To send the channel on screen to another page, page the bank there with
`Alt`+`PageUp` / `PageDown` and press `Alt`+`Shift`+digit: the digit names a
slot on the page on view, and the channel lands there.

No store, by key or by drag, moves the channel the destination picker or a
connection's question stands on, or lands on that channel's slot.

## The OSD chassis

Three chassis draw nothing around the tube: `multisync`, `trinitron` and
`ceefax` (`chassis.name` in [config.md](config.md), or the Chassis row in
the settings window). No bank stands beside the glass, and
`Ctrl`+`Shift`+`B` shows the channels over the glass instead, each chassis
in the manner of the set it is named for. The glass keeps its full size,
and the session's text stays where it is under what is shown. Each letters
what it shows in its own face, `chassis.bank_font_name` in
[config.md](config.md).

### `multisync`

A 90s NEC MultiSync monitor's on-screen menu. `Ctrl`+`Shift`+`B` raises a
page of the bank as a column on a dark plate, against the left edge of the
text, and takes the keys under
[Working the page](#working-the-page).

Each row is a slot: its number, then its channel's title, cut to
`general.led_characters` cells as a strip's window cuts it. An empty slot
shows its number alone. The channel on screen is set brighter than the
other rows. A border round one row marks the selection. A tmux or SSH
bank's title row heads each of its pages. The foot reads the page on view
and the page count, counted across every bank, and a number being typed
shows at its left, `1-`, set brighter.

A page holds as many rows as the glass fits, so a taller window shows more
of the bank at once. The column is lettered in Unifont, which carries
Japanese and most other scripts, unless `chassis.bank_font_name` names
another face. Its size is twice the face's own pixels at the display's
scale, and does not follow the screen's font.

### `ceefax`

BBC Ceefax teletext of the 80s. `Ctrl`+`Shift`+`B` raises a channel index
page, an opaque 40 x 25 Teletext page centred on the glass, and takes the
keys under [Working the page](#working-the-page).

The header reads ` P100  CEEFAX 100  Mon 21 Dec  10:42:07 `, the date and
the clock the wall clock's, the clock ticking each second. Under it stands
a double-height `CHANNELS`, with the page on view and the page count at the
right. Then come the page's slots, each its number and its channel's
title, cut to `general.led_characters` cells or to the page's width: the
channel on screen in yellow, the selection on a blue bar, and a tmux or
SSH bank's title in cyan heading each of its pages. The Fastext row at the
foot names the keys in their colours: red Prev (`PageUp`), green Next
(`PageDown`), yellow Enter, cyan Exit (`Esc`). A number being typed takes
the header's page number, ` P1-   CEEFAX 100`, where a Teletext set showed
the digits of a page asked for.

A page holds 20 slots. On a glass too short for 25 rows the page keeps its
header, title and Fastext row and holds as many slots as are left. It is
lettered in Unscii's 8 x 8 cell, magnified by the largest whole multiples
that fit the page on the glass, never more than twice as tall as wide.

### `trinitron`

An early-90s European Sony Trinitron TV. `Ctrl`+`Shift`+`B` raises its
programme table at the glass's top left, in green 8 x 8 blocks on a dark
plate the session shows faintly through, and takes the keys under
[Working the page](#working-the-page).

The header reads `PROGRAMME TABLE` with the clock (`10:42`) at the right,
the wall clock's, turning each minute, and a rule under it. Then come the
page's slots, each its number and its channel's title, cut to
`general.led_characters` cells or to what the glass holds across: the
channel on screen brighter and marked `►`, the selection on a green bar,
and a tmux or SSH bank's title heading each of its pages. The foot reads
the page on view and the page count, counted across every bank. A number
being typed stands in the clock's place, `1-`, brighter.

A page holds as many slots as the glass fits rows, so a taller window
lists more at once. The face is magnified three times at the display's
scale, or fewer where the glass is too narrow for the header.

### Working the page

The `multisync`'s column, the `ceefax`'s page and the `trinitron`'s
programme table are worked alike. The rows carry their slot numbers, 1 to
99, counted on across pages, so the `ceefax`'s second page reads 21 to 40,
and the `multisync`'s, on a glass that fits 17 rows, 18 to 34. A slot
keeps its number when a resize changes how many rows a page holds. These
are the numbers `Alt`+digit and `Alt`+`Shift`+digit name with no bank
drawn, whether the page is up or not.

The page comes up on the page that holds the channel on screen, with the
selection on that channel. A bank's title row is skipped by the
selection. While the page is up it takes these keys:

| Key | What it does |
|---|---|
| `Up` / `Down` | Move the selection one row. At the page's edge the page turns with it. The first slot and the last row of the bank's last page are walls |
| `PageUp` / `PageDown`, alone or with `Alt` | Turn the page, and move the selection a page with it. Turning past a bank's last page, or back past its first, brings the neighbouring bank on view, with the selection on the channel that bank last showed |
| `Enter` | Bring the selected channel to the screen. On an empty slot, start a channel in it, as pressing an empty slot does |
| `Shift`+`Enter` | Move the channel on screen to the selected slot. An occupied slot swaps the two |
| A digit | Type a channel's number, as on a TV's remote. The page shows the digit with a dash, `1-`, while a second may follow. A second digit brings the channel of the two at once; so does the first after a pause, or at once when no longer number could begin with it. `0` alone means 10 |
| `Alt`+digit | Bring the channel of that number to the screen, whichever page is on view |
| `Alt`+`Shift`+digit | Move the channel on screen to the slot of that number |
| `Esc`, or `Ctrl`+`Shift`+`B` | Take the page down. Nothing has changed. While a number is being typed, `Esc` lets the number go instead and the page stays up |

A typed number names a slot on the bank on view, as `Alt`+digit does, and
waits the same pause. While it is being typed, `Enter` brings it at once
rather than the selected row, and any key but a digit, `Esc` aside, lets
it go and then does what it does.

While the OSD is up, right-click anywhere or use the [Settings keyboard shortcut](#windows) to open Settings. Other keys do nothing. The OSD keeps keyboard input,
pastes and mouse events on the glass from reaching the program.
The selection and find line stay as they were. Raised
over the find line, a connection's question or the destination picker's
page, the page takes the keys ahead of them and leaves them standing, and
they have the keys again once it is down. The page is not worked by the
pointer.

Turning the page changes only what the page shows. The channel on screen
stays until a choice is made, also when the page on view belongs to
another bank, so `Esc` leaves everything as it was. A drawn bank switches
banks the moment it pages onto one; the page waits for `Enter`.

`Enter`, `Shift`+`Enter`, a typed number and the two digit chords are
choices, and `Enter` on the channel already on screen counts as one. When
a choice lands, the glass shows what was chosen and the next key is the
program's; what the chassis shows after it is under
[After a choice](#after-a-choice).

A choice that cannot land leaves the page up as it was. A typed number and
`Alt`+digit cannot land on a number with no channel. `Shift`+`Enter` and
`Alt`+`Shift`+digit cannot land on another bank's page, because a channel
does not leave its bank.

The page follows the channels while it is up: one that opens, exits or
takes a new title shows there at once. A resized window measures the page
again and keeps the selection on view. If the bank on view goes, by a
detach or a closed connection, the view returns to the bank on screen.
Choosing another chassis takes the page down, and under a drawn chassis
the drawn bank stands.

### After a choice

- `multisync`: the column fades at once, the row of the chosen channel
  last, and is gone within half a second. The column showed which channel
  was chosen, so nothing more does. A choice made with the column down
  shows a small plate in the top-right corner with the number and title of
  the channel now on screen, which holds for three seconds and fades. So
  does a move to another slot, from the column or not, since the screen
  itself stays as it was.
- `ceefax`: the page goes at once, and the number of the channel now on
  screen shows in the top-right corner in yellow Teletext double height,
  holds for three seconds and fades. A choice made with the page down shows
  the number the same way.
- `trinitron`: the table goes at once, and the number of the channel now
  on screen shows in the top-right corner in green 8 x 8 blocks about a
  tenth of the glass high, holds for three seconds and fades. A choice
  made with the table down shows the number the same way.

The corner shows a channel only on the user's own channel commands:
`Alt`+digit, `Alt`+`Shift`+digit, `Ctrl`+`PageUp` / `PageDown`,
`Ctrl`+`Shift`+`Left` / `Right`, and `Enter` or `Shift`+`Enter` on the
page. A step of `Ctrl`+`PageUp` / `PageDown` that finds no other channel
to go to shows nothing, nor does one made with the page up. A channel
exiting, a tmux event or anything else that changes the channel on screen
shows nothing.

With the page down, while `Alt`+digit or `Alt`+`Shift`+digit waits for a
second digit, the `ceefax` and the `trinitron` show the digit typed in the
corner, `1-`, which becomes the channel's number when the chord lands and
goes if it cannot. The `multisync` shows nothing.

Only the user raises anything here; the terminal never does so of its own
accord. All of it is drawn over the glass and never into the grid, so a
copy of the screen holds only what the session sent. Under a drawn chassis
`Ctrl`+`Shift`+`B` folds the bank, and nothing shows the channels over the
glass, folded or not.

## The sidebar chassis

The `sidebar` chassis (`chassis.name` in [config.md](config.md), or the
Chassis row in the settings window) draws nothing around the tube either,
but it is not an OSD chassis: the channel bank is a list on the glass
itself, along the left edge of the screen, and is always there unless folded.
The Bank font setting sets its face and cell size. By default it follows
the screen font.

Each row is a slot: its number, then its channel's title, cut to
`general.led_characters` cells. The channel on screen is shown in inverse
video. An empty slot shows its number alone, dim. When the bank has more
than one page, the last row reads the page on view and the page count,
`1/5`.

`Ctrl`+`Shift`+`B` folds the list away and the session takes the whole
glass, and brings it back; the session is resized each time. The page keys,
`Alt`+`PageUp` / `PageDown`, turn the list a page without changing
the channel on screen.

Click a row or type its slot number with `Alt` held to switch to that
channel or open one in an empty slot. The shortcut works while the sidebar
is folded. Release `Alt` to commit a number that could still take another
digit. The wheel over the list does nothing and is not reported to the
program. The program sees only the columns to the right of the list, and a
selection or a copy of the screen never takes the list.

The rule between the list and the session drags. Held, it follows the
pointer a column at a time and the session's edge moves with it; let go,
the width it stands at is written to `general.led_characters`, as a drawn
bank's seam writes it.

## Windows

| Key | What it does |
|---|---|
| `Ctrl`+`Shift`+`N` | New window |
| `Ctrl`+`Shift`+`Q` | Close this window |
| `Ctrl`+`Shift`+`,` on Linux and Windows, `Cmd`+`,` on macOS | Open Settings |
| `Ctrl`+`Shift`+`.` | Open or close the screen font menu. Choose a face to try it immediately. The menu stays open while you type in the terminal. |
| `Ctrl`+`Shift`+`R` | Preview a checked [critter or reflection](config.md#critters) on any screen. Press again to cycle through the others. |
| `F11` | Fullscreen, with or without modifiers |

`F11` ignores its modifiers, so the same key works for a hand used to
Konsole's `Ctrl`+`Shift`+`F11` and one used to a bare `F11`.

The chassis is the window's handle: drag the bezel, the margin around the
text, or the bank's casting, and the window moves. Where the text is, a drag
selects.

## Copying and pasting

| Key | What it does |
|---|---|
| `Ctrl`+`Shift`+`C` | Copy the selection to the clipboard |
| `Ctrl`+`Shift`+`V` | Paste the clipboard |
| Double-click | Select the word under the pointer |
| Triple-click | Select the whole line under the pointer, wrapping and all |

A mark stays with the channel it was made on. Switch away and the mark
waits there rather than following you or being thrown away, and it is back
on the glass when you return. A channel whose scrollback has filled up
loses its mark instead, because the lines it named have started falling off
the top and a mark over the wrong words looks exactly like a mark over the
right ones.

There are two selections here, as there are in every X11 terminal.
Selecting text with the mouse fills the *primary* selection, and the middle
button pastes it: that pair is a gesture of its own, and it leaves the
clipboard alone, so a run marked to paste two lines down does not cost you
what you copied ten minutes ago. `Ctrl`+`Shift`+`C` is what puts the
selection on the *clipboard*, where a browser or an editor looks for it,
and `Ctrl`+`Shift`+`V` is what reads it back. On macOS and Windows, which
have one pasteboard between them and no primary selection, the middle
button pastes the last selection made in this window and the pasteboard
stays where you left it.

Holding `Ctrl` while you middle-click forces bracketed paste onto a program
that did not ask for it. Hold `Ctrl`+`Alt` while you drag to select a
rectangle instead of a run of lines, and `Ctrl` alone (`Cmd` on macOS) to
copy a wrapped command as one unbroken run.

Right-click to open [Settings](settings-gui.md). A program tracking the mouse receives right-clicks on its grid. In that case, hold `Shift` as you right-click or right-click the channel bank, sidebar or frame.

Which model the drag itself follows is `general.selection_model`
([config.md](config.md)): `konsole`, the default, points at a cell and grows
a range of cells; `rio` points at the seam between two cells, so a drag
begun on the right half of a character leaves that character out, and it
brings rio's own word separators and its bracket-matching double click.

On macOS `Ctrl`+click is the right-click, as it is in every Mac terminal,
so it opens the settings window and reaches a mouse-tracking program the
same way the button itself does. That is why `Cmd` and not `Ctrl` holds
the unbroken copy there.

## Links

| Gesture | What it does |
|---|---|
| `Ctrl`+click on a link | Open it with the system's own handler |

`Cmd`+click on macOS, where `Ctrl`+click is the secondary click. A link is
a URL, an e-mail address, or a hyperlink a program declared with OSC 8:
`www.example.com` opens as `http://`, an address as `mailto:`, a hyperlink
as the URI the program gave, whatever text it showed. The terminal starts
`xdg-open`, `open` or the Windows URL handler and never learns which
browser answered.

While the key is held and the pointer rests on a link, the link is
underlined and the pointer becomes a hand; let the key go or move off, and
both go. They answer to the text under the pointer, so a scroll or output
that carries a link out from under a resting pointer takes them with it,
and one that carries a link under it brings them. The underline is the
glass's own: a copy of the screen carries no mark the session did not send.

The press is the same one that copies a wrapped run unbroken, so what the
hand does next decides: a click that stays on its cell opens the link, a
drag selects its text and opens nothing. The link gesture works even when a program tracks the mouse. Away from links, the program receives the click unless you hold `Shift`.

## The menu bar, on macOS

| Key | What it does |
|---|---|
| `Cmd`+`,` | Open the settings window |
| `Cmd`+`H` | Hide the application |
| `Cmd`+`Option`+`H` | Hide every other application |
| `Cmd`+`Q` | Close the terminal |

macOS draws a menu bar for every application, and these are its items'
shortcuts rather than keys the glass reads: the menu takes them before the
grid sees them. Nothing here exists on Linux or Windows, which draw no such
bar.

## Searching

| Key | What it does |
|---|---|
| `Ctrl`+`Shift`+`F` | Open the find line |
| `Enter` | The next hit, down the history |
| `Shift`+`Enter` | The previous hit, back up it |
| `Esc` | Close the find line and clear the hit |

The find line is a `Find:` prompt on the glass, on the channel it was
raised on, and it takes every key while it stands: what you type is the
text to look for, and `Enter` walks the hits rather than sending a newline
anywhere. The text is looked for literally and without regard to case, so
`.` is a full stop and `ERROR` finds `error`.

Leaving the channel takes the line down, since a line that swallows every
key has no business standing on a screen you are not looking at. The line
opens with the last thing you looked for already in it, ready to be stepped
with `Enter` or typed over.

`Enter` steps forward from the last hit, or from the cursor when there is
no last hit, and wraps once when it reaches the end of the scrollback;
`Shift`+`Enter` walks the same list the other way. A hit is marked the way
a selection is marked, and the view moves the least it can to bring it onto
the screen, so a hit two rows above the top brings those two rows down
rather than jumping.

The query is drawn on the channel's own grid, which is where every other
thing this terminal says to you is drawn. It is therefore in the scrollback
like anything else, and hits on the find line's own rows are the query
reading itself back: those are stepped over, never shown.

## Scrollback

| Key | What it does |
|---|---|
| `Shift`+`Up` / `Down` | Scroll a line |
| `Shift`+`PageUp` / `PageDown` | Scroll a screen |

These move the view only on the primary screen. A full-screen program such
as an editor or a pager is drawn on the alternate screen, which has no
history behind it, so there the same keys are the program's own.

## Screen height

| Key | What it does |
|---|---|
| `Ctrl`+`Shift`+`1` to `4` | Tell the program on this channel its screen is that many glassfuls tall; the same digit again turns where the glass sits on it |
| `Ctrl`+`Shift`+`Up` / `Down` | Move the glass a line over the screen and its scrollback |

A channel starts one glassful tall. Taller, the glass shows part of the
screen, its viewport, and where the viewport sits turns with each repeat of
the digit: on the cursor, moved the least that shows it; on the bottom, the
lowest row anything is drawn on, which is where a program such as Claude
Code keeps its status line; or on the top row. A card says the height and
the alignment at each press. The viewport moves when the row it sits on
moves, so a pan by hand holds until then, and typing brings it back.

`Ctrl`+`Shift`+`Up` and `Down` are the terminal's on either screen, where
the wheel and `Shift`+`Up` belong to a full-screen program. The height,
the alignment and where the viewport sits are the channel's own: a channel
you switch back to is where you left it, and all three end with it. Nothing
is written to the config file. A tmux window's size is tmux's, so there the
digit only says so.

## On an attachment

Control mode needs tmux 3.3 or later on the machine running the server.
Hyperlinks in a tmux window need tmux 3.4 or later.

The channel you type `tmux -CC` in stays on its own bank as the
attachment's carrier. Its pty carries the control-mode protocol itself, so
while the attachment lasts it takes no key, but it takes the air like any
channel: its strip reads the attachment, `tmux -CC # @host`, and its screen
shows where the attach was typed, with a plate over it naming the key that
detaches. The session's windows fill a bank of their own from slot 01,
under the title row. Each window keeps the slot it was left on: the slot is recorded on the
tmux server as the window's `@robco-term-channel` option, so a later attach,
from this machine or another, finds the bank as it was arranged, empty slots
included. A window with no slot recorded, or whose slot another window
holds, takes the lowest empty one. `Alt`+`Shift`+`D` with that bank in
view, or with the carrier on the air, detaches the client, and the carrier
comes back live. An attachment that ends any other way leaves its reason on
the carrier: the strip reads `tmux -CC ended:` and tmux's own words, such
as `no sessions` from an attach with no server, or the line that broke the
protocol, or `no reason given` where tmux said nothing, as it does when its
server is killed. The plate repeats it over the carrier's screen, and both
go once you type there. A client the terminal starts itself, for another
session it finds on a local server, has no channel: its bank stands on the
wire alone and goes when the client does. That happens on Linux, where
every other session on a local server gets a bank too; elsewhere, and over
ssh, you get each session you attach, one per channel you type the attach
into. There is no status bar to read, because the bank is doing that job.
Nothing is lost if the terminal dies mid-session: run `tmux -CC` again and
every session comes back with its windows and their titles. Typing `tmux -CC` at a session
that already has a bank opens a second one; tmux allows a second client and
the terminal does not refuse it.

Each tmux window gets one channel, and a window split into panes shows
only its active pane there; the others are not drawn. Keys typed at that
channel reach the pane through tmux's `send-keys`, which skips tmux's own
key bindings, so the prefix chords for moving between panes, `Ctrl`+`B`
then `o` or an arrow, arrive at the program in the pane and change nothing
in tmux. `Ctrl`+`Shift`+`O` steps the window to its next pane instead,
wrapping after the last, and the channel follows, showing the new active
pane in the same place. It follows the same way when the active pane
changes elsewhere, such as through `tmux select-pane` or another tmux
client.

`Ctrl`+`Shift`+`B` folds the bank away and the well takes the whole
window, the chassis standing around it; the same chord brings the bank back
at its configured width. It is this window's state and not a setting: a
reload leaves a folded bank folded, and a new window opens with its bank.
The digit chords keep naming channels while the bank is folded, as they do
under an OSD chassis and the `sidebar`. Under an OSD chassis there is no
bank to fold, and the chord shows the channels as
[that chassis](#the-osd-chassis) does instead. Under the
[`sidebar`](#the-sidebar-chassis) the list is what folds, and the session
takes the whole glass.

## Not bound

Font size is a config key rather than a keystroke; see
[config.md](config.md). Nothing here binds `Ctrl`+letter, so `Ctrl`+`C`,
`Ctrl`+`D` and the readline chords reach the program untouched.

## Moving a chord

Every chord in this document is a shipped default, and the `[bindings]`
table of the config file lays its own rows over them: a row on the same key
and modifiers replaces a chord, a row on new ones adds one, and a chord a
program wants back is bound to `pass`. `F11` is the one key the table does
not reach. The table, the key names and the action names are in
[config.md](config.md).
