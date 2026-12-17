# ::rcsettings::ui::form - the rows, and what a row does when it is moved.
#
# Every widget writes the moment it changes: there is no Apply button, because
# the running terminal watches the config file and is itself the preview. A
# slider therefore has to write repeatedly while it is dragged, which is what
# the debounce below is for: the pointer produces motion events far faster
# than a file wants rewriting, so a drag coalesces into one write every 150 ms
# and one more the instant the button comes up.
#
# What a row shows is never a widget's own memory of what it was set to. After
# any model call the row is repainted from ::rcsettings::model::effective,
# which is the file's value if the file pins the key and its base's
# otherwise. That is the only way the display can be right about a key the
# user just set back to its base: the minimal edit removed the key, and what
# stands in its place is the base's value, not the value that was typed.
#
# The numeric ranges below are affordances of this window and not schema. The
# terminal clamps and interprets what it reads; a range here only says how far
# a slider travels. A value outside a range that arrives by hand-editing the
# file is displayed, not corrected.

package require Tcl 9
package require Tk

namespace eval ::rcsettings::ui::form {
    namespace export init page refresh_table refresh_all \
        maybe_fetch_system_fonts

    # tab -> its columns, each a list of {group-title rows}, where rows is a
    # flat list of {table.key kind label argument} quadruples. Keys the docs
    # mark as read by nothing in this build are absent on purpose:
    # general.show_menubar, general.use_custom_command, general.custom_command
    # and screen.blinking_cursor would be three controls that move nothing and
    # one that lies about a cursor that does not blink. `screen.name` is
    # absent too, being the screen picker at the head of the Screen tab
    # rather than a row.
    #
    # The screen and the chassis are chosen separately, so each has a tab:
    # the screen picker governs every group of the Screen tab and nothing
    # else, and the Shell row heads the Chassis tab. The font size and the
    # bank's width are the user's and no choice moves them; they sit where
    # people look for them.
    #
    # `frame.` names the moulding around the glass, which is the chassis's
    # while one is drawn and the screen's own while none is: one group, whose
    # rows write whichever of the two is showing (`row_table`). The Shell
    # row offers `none` beside the shells, which is `chassis.shown`.
    variable Layout {
        screen {
            {
                {Picture} {
                    screen.background_color color "Background"      {}
                    screen.font_color       color "Phosphor"        {}
                    screen.brightness       frac  "Brightness"      {}
                    screen.contrast         frac  "Contrast"        {}
                    screen.ambient_light    frac  "Ambient light"   {}
                    screen.saturation_color frac  "Saturation"      {}
                    screen.chroma_color     frac  "Chroma"          {}
                    screen.window_opacity   frac  "Window opacity"  {}
                }
                {Type} {
                    screen.font_name    font  "Font"         {}
                    general.font_size   size  "Font size"    {6 128}
                    screen.font_source  bool  "Also offer installed system fonts"
                        {system_fonts bundled_fonts}
                    screen.font_width   named "Font width"
                        {1.0 "Standard" 1.25 "Wide, as the PET and Apple \]\[ drew it"}
                    screen.line_spacing frac  "Line spacing" {}
                    screen.margin       frac  "Margin"       {}
                }
            }
            {
                {Effects} {
                    screen.flickering       frac "Flickering"       {}
                    screen.horizontal_sync  frac "Horizontal sync"  {}
                    screen.static_noise     frac "Static noise"     {}
                    screen.jitter           frac "Jitter"           {}
                    screen.rgb_shift        frac "RGB shift"        {}
                    screen.glowing_line     frac "Glowing line"     {}
                    screen.burn_in          frac "Burn-in"          {}
                    screen.bloom            frac "Bloom"            {}
                    screen.screen_curvature frac "Screen curvature" {}
                    screen.rasterization    enum "Rasterization"    {}
                }
            }
        }
        chassis {
            {
                {Chassis Style and bank} {
                    chassis.shell             shell "Shell"             {}
                    chassis.channel_indicator enum  "Channel indicator" {}
                    chassis.channel_display   enum  "Channel display"   {}
                    chassis.bank_font_name    font  "Bank font"         {}
                    general.led_characters    int   "LED characters"    {1 40}
                }
            }
            {
                {Moulding} {
                    frame.frame_size      frac  "Frame size"    {}
                    frame.screen_radius   frac  "Corner radius" {}
                    frame.frame_color     color "Frame colour"  {}
                    frame.frame_shininess frac  "Shininess"     {}
                }
            }
        }
        window {
            {
                {Size} {
                    general.window_scaling scale "Window scaling" {0.4 3.0}
                }
                {Smoothness and cost} {
                    general.effects_frame_skip int  "Effects frame skip" {1 10}
                    general.bloom_quality      frac "Bloom quality"      {}
                    general.burn_in_quality    frac "Burn-in quality"    {}
                }
            }
            {
                {When you drag to select} {
                    general.selection_model bool "Between-character selection (rio)"
                        {rio konsole}
                }
                {When you resize the window} {
                    general.show_terminal_size bool "Show terminal size" {}
                }
            }
        }
        channels {
            {
                {New channels start on} {
                    _ ssh "" {}
                }
                {Channels you open from now on} {
                    general.grapheme_clustering bool "Grapheme clustering" {}
                    _ note "Channels already open keep the widths they were drawn with." {}
                }
            }
        }
        critters {
            {
                {When they visit} {
                    critters.enabled bool  "Let them visit" {}
                    critters.timing  enum  "Timing"         {}
                    critters.minutes scale "Minutes"        {1.0 120.0}
                }
            }
            {
                {Who visits} {
                    critters.dolphins   bool "Dolphins"    {}
                    critters.ducks      bool "Ducks"       {}
                    critters.swan       bool "Swan"        {}
                    critters.whale      bool "Whale"       {}
                    critters.ship       bool "Ship"        {}
                    critters.monster    bool "Sea monster" {}
                    critters.pacman     bool "Pac-Man"     {}
                    critters.locomotive bool "Locomotive"  {}
                }
            }
        }
        serial {
            {
                {The line} {
                    serial.enabled bool   "Slow the line" {}
                    serial.baud    choice "Baud"
                        {300 1200 2400 4800 9600 19200 38400 57600 115200}
                }
            }
        }
    }

    # tab -> a sentence under that tab's groups, for a tab whose rows do
    # less than their labels promise. A note states a limit of the thing
    # being configured, never how a widget works.
    variable Notes {
        channels {A channel under tmux -CC control takes its windows from\
            tmux rather than from this list.}
        serial {A local shell only. Output reaching the glass from an SSH\
            channel, or from a tmux window under tmux -CC, has been read off\
            its transport before this terminal holds it, and is not slowed.}
    }

    # id ("table.key") -> the row's widgets and what it needs to write itself.
    variable Rows [dict create]
    # The order rows were built in, per tab, so a repaint follows the page.
    variable Order [dict create]
    # The rows that describe a bank, which has nothing to describe while no
    # chassis is drawn.
    variable BankRows {
        chassis.channel_indicator chassis.channel_display chassis.bank_font_name
        general.led_characters
    }

    # The screen picker's frame, and the name its radio buttons share.
    variable Picker ""
    variable Choice ""
    # The widget variables, one element per row, named by id.
    variable Value
    array set Value {}
    # Pending debounced writes, id -> after token.
    variable Pending
    array set Pending {}
    # Raised while a repaint is writing widget variables. Every -command and
    # -textvariable trace fires on a programmatic write exactly as it does on
    # a user's, so without this a repaint would write the file back out.
    variable Repainting 0

    variable StatusCmd ""
    variable WroteCmd ""

    # The installed-system-fonts catalogue: empty and unfetched until the
    # user asks for it (screen.font_source set to system_fonts) on a tab
    # whose picker would show it. Fetched is what tells "nothing installed"
    # apart from "never asked"; Fetching guards the one blocking exec against
    # a second tab visit landing while the first is still running, and is the
    # thing an error resets so the next visit tries again.
    variable SystemFonts {}
    variable SystemFontsFetched 0
    variable SystemFontsFetching 0
}

# $statuscmd is called with a message and a boolean saying whether it is an
# error; $wrotecmd is called after every write this form lands, so the window
# can re-note the file's mtime and not mistake its own edit for a hand edit.
proc ::rcsettings::ui::form::init {statuscmd wrotecmd} {
    variable StatusCmd
    variable WroteCmd
    set StatusCmd $statuscmd
    set WroteCmd $wrotecmd
}

proc ::rcsettings::ui::form::say {msg {isError 0}} {
    variable StatusCmd
    if {$StatusCmd ne ""} { {*}$StatusCmd $msg $isError }
}

# The two things a row needs a style for, neither of them decoration. The
# pinned dot is one glyph in a fixed-width column at the head of every row,
# and on a row the file does not pin it is drawn in the tab's own background
# rather than removed, so the column holds its width either way. The reset
# control is flat and unbordered because a page of twenty-six rows would
# otherwise read as a wall of buttons; it is disabled and not hidden on an
# unpinned row, a control that vanishes moving every column beside it.
proc ::rcsettings::ui::form::styles {} {
    ttk::style configure Pin.TLabel -anchor center
    ttk::style configure Unpinned.TLabel -anchor center \
        -foreground [ttk::style lookup TLabel -background]
    ttk::style configure Reset.TButton -relief flat -borderwidth 0 \
        -padding {4 0}
}

# ---------------------------------------------------------------- the page --

# Build $tab's whole page under $parent and return the widget to pack.
#
# The body scrolls for the window whose type has been scaled past what the
# screen holds; at ordinary sizes every tab fits. A ttk::frame cannot
# scroll, so the classic pairing applies: a canvas scrolls, and the frame of
# rows rides inside it as a window item whose width is pinned to the
# canvas's.
proc ::rcsettings::ui::form::page {parent tab} {
    variable Layout
    variable Order
    dict set Order $tab {}

    ttk::frame $parent.page_$tab
    set outer $parent.page_$tab

    # The canvas asks for the space the rows want rather than taking Tk's
    # 10c by 7c default, which is narrower than a row and shorter than any
    # of the tabs. Both numbers are multiples of the line the text
    # actually measures, so the window opens the same shape at 100% and at
    # 300%, where a pixel count would open a third of the size.
    set line [font metrics TkDefaultFont -linespace]
    set canvas $outer.canvas
    canvas $canvas -highlightthickness 0 -borderwidth 0 \
        -width [expr {56 * $line}] -height [expr {32 * $line}] \
        -background [ttk::style lookup TFrame -background] \
        -yscrollcommand [list ::rcsettings::ui::form::scrolled $outer.sb]
    ttk::scrollbar $outer.sb -orient vertical -command [list $canvas yview]
    grid $canvas   -row 0 -column 0 -sticky nsew
    grid $outer.sb -row 0 -column 1 -sticky ns
    grid columnconfigure $outer 0 -weight 1
    grid rowconfigure    $outer 0 -weight 1

    set body $canvas.body
    ttk::frame $body -padding {12 10 12 12}
    set item [$canvas create window 0 0 -anchor nw -window $body]
    bind $body <Configure> [list ::rcsettings::ui::form::fit_body $canvas]
    bind $canvas <Configure> \
        [list ::rcsettings::ui::form::fit_window $canvas $item %w]
    wheel_scrolls $canvas $body

    # The screen picker heads the Screen tab, every row of which is the
    # screen's.
    if {$tab eq "screen"} { screen_picker $body }

    # Columns side by side, each a stack of groups, so a long tab stands in a
    # window half its height.
    set cols $body.cols
    ttk::frame $cols
    pack $cols -side top -fill x
    set c 0
    set n 0
    foreach column [dict get $Layout $tab] {
        set col $cols.c$c
        ttk::frame $col
        grid $col -row 0 -column $c -sticky new \
            -padx [expr {$c ? {10 0} : {0 0}}]
        grid columnconfigure $cols $c -weight 1 -uniform col
        incr c
        foreach {title rows} $column {
            set g $col.g[incr n]
            ttk::labelframe $g -text $title -padding {10 6 10 8}
            pack $g -side top -fill x -pady {0 10}
            grid columnconfigure $g 2 -weight 1
            set r 0
            foreach {key kind label arg} $rows {
                set rowtable ""
                regexp {^(\w+)\.(.+)$} $key - rowtable key
                build_row $g $r $rowtable $key $kind $label $arg $tab
                incr r
            }
        }
    }
    variable Notes
    if {[dict exists $Notes $tab]} {
        # Wrapped against the canvas's own width, which is what the rows
        # above are laid out in; a fixed pixel wraplength would break at the
        # scaling this window is built to survive.
        ttk::label $body.note -text [dict get $Notes $tab] \
            -wraplength [expr {32 * [font metrics TkDefaultFont -linespace]}] \
            -justify left -padding {2 0 2 4}
        pack $body.note -side top -fill x
    }
    refresh_table $tab
    return $outer
}

proc ::rcsettings::ui::form::fit_body {canvas} {
    $canvas configure -scrollregion [$canvas bbox all]
}

# The body is as wide as the canvas, so rows fill the page rather than
# hugging their own requested width, and only the height ever scrolls.
proc ::rcsettings::ui::form::fit_window {canvas item width} {
    $canvas itemconfigure $item -width $width
    fit_body $canvas
}

# The wheel over any descendant of the body scrolls the page. Tk 9 delivers
# X11 wheel presses as both <MouseWheel> with a %D and the historical
# Button-4/5, and binding the canvas alone would leave the wheel dead
# everywhere the rows actually are, so the binding goes on the body's
# bindtags and is inherited by every widget built into it.
proc ::rcsettings::ui::form::wheel_scrolls {canvas body} {
    set tag Wheel[string map {. _} $canvas]
    bind $tag <MouseWheel> \
        [list ::rcsettings::ui::form::wheel $canvas %D]
    bind $tag <Button-4> [list $canvas yview scroll -3 units]
    bind $tag <Button-5> [list $canvas yview scroll  3 units]
    bindtags $canvas [linsert [bindtags $canvas] end $tag]
    bind $body <Map> [list ::rcsettings::ui::form::inherit_wheel $body $tag]
}

proc ::rcsettings::ui::form::inherit_wheel {w tag} {
    if {$tag ni [bindtags $w]} {
        bindtags $w [linsert [bindtags $w] end $tag]
    }
    foreach child [winfo children $w] { inherit_wheel $child $tag }
}

proc ::rcsettings::ui::form::wheel {canvas delta} {
    $canvas yview scroll [expr {$delta > 0 ? -3 : 3}] units
}

# ----------------------------------------------------------------- the rows --

# One row: the pinned dot, the label, the control, a readout where the control
# has no number of its own, and the reset arrow. Five columns for every row of
# every group, so the controls line up down the page.
proc ::rcsettings::ui::form::build_row {g r table key kind label arg page} {
    variable Rows
    variable Order
    variable Value
    set id $table.$key
    if {$kind eq "note"} {
        ttk::label $g.note_$r -text $label -justify left -wraplength \
            [expr {24 * [font metrics TkDefaultFont -linespace]}]
        grid $g.note_$r -row $r -column 0 -columnspan 5 -sticky w -pady {4 0}
        return
    }
    if {$kind eq "ssh"} {
        set list $g.ssh
        ::rcsettings::ui::ssh_page::build $list
        grid $list -row $r -column 0 -columnspan 5 -sticky ew
        return
    }

    set pin $g.pin_$key
    ttk::label $pin -text "•" -width 2 -style Unpinned.TLabel
    ttk::label $g.lbl_$key -text $label -anchor w
    set readout $g.val_$key
    # A minimum rather than a width: the font size readout runs longer than
    # a number.
    ttk::label $readout -width -8 -anchor e -text ""
    set reset $g.rst_$key
    ttk::button $reset -text "↺" -width 2 -style Reset.TButton \
        -takefocus 0 -command [list ::rcsettings::ui::form::on_reset $id]

    set row [dict create table $table key $key kind $kind arg $arg \
        pin $pin readout $readout reset $reset names {}]
    set Value($id) ""

    switch -exact -- $kind {
        frac - scale {
            # A fraction is the schema's own 0.0 to 1.0; the handful of keys
            # that are not fractions carry their travel in the layout.
            set from [expr {$kind eq "frac" ? 0.0 : [lindex $arg 0]}]
            set to   [expr {$kind eq "frac" ? 1.0 : [lindex $arg 1]}]
            set w $g.ctl_$key
            ttk::scale $w -orient horizontal -from $from -to $to \
                -variable ::rcsettings::ui::form::Value($id) \
                -command [list ::rcsettings::ui::form::on_slide $id]
            # The button coming up ends the gesture, so the pending write is
            # brought forward rather than waited out: the terminal repaints
            # the moment the drag stops, not 150 ms later.
            bind $w <ButtonRelease-1> [list ::rcsettings::ui::form::on_drop $id]
            dict set row from $from
            dict set row to $to
        }
        int {
            lassign $arg from to
            set w $g.ctl_$key
            ttk::spinbox $w -from $from -to $to -increment 1 -width 6 \
                -textvariable ::rcsettings::ui::form::Value($id) \
                -command [list ::rcsettings::ui::form::on_spin $id]
            bind $w <Return>   [list ::rcsettings::ui::form::on_spin $id]
            bind $w <FocusOut> [list ::rcsettings::ui::form::on_spin $id]
            dict set row from $from
            dict set row to $to
            dict set row painted ""
        }
        size {
            # The font size is two controls in one row. A scalable face takes
            # a number of pixels, general.font_size. A pixel face takes one
            # of the sizes it is drawn at and a magnification of 1 or 2,
            # screen.pixel_size and screen.pixel_scale, the radio buttons
            # standing where the scalable arm's readout stands. Both arms are
            # built once; refresh_row shows the chosen face's.
            lassign $arg from to
            set w $g.ctl_$key
            ttk::frame $w
            ttk::spinbox $w.n -from $from -to $to -increment 1 -width 6 \
                -textvariable ::rcsettings::ui::form::Value($id) \
                -command [list ::rcsettings::ui::form::on_spin $id]
            bind $w.n <Return>   [list ::rcsettings::ui::form::on_spin $id]
            bind $w.n <FocusOut> [list ::rcsettings::ui::form::on_spin $id]
            ttk::combobox $w.px -state readonly -width 7 -exportselection 0
            bind $w.px <<ComboboxSelected>> \
                [list ::rcsettings::ui::form::on_pixel_size $id]
            set scale $g.scale_$key
            ttk::frame $scale
            foreach m {1 2} {
                ttk::radiobutton $scale.x$m -text "×$m" -value $m \
                    -variable ::rcsettings::ui::form::Value(screen.pixel_scale) \
                    -command [list ::rcsettings::ui::form::on_pixel_scale $id]
                pack $scale.x$m -side left -padx {8 0}
            }
            # A face drawn twice, as Terminess is, shows both arms at once,
            # one line each, behind a choice of drawing that writes
            # screen.font_name; the drawing not in use is greyed and keeps
            # its values.
            set twin $g.twin_$key
            ttk::frame $twin
            grid columnconfigure $twin 2 -weight 1
            foreach {mode text} {bitmap Bitmap outline Outline} {
                ttk::radiobutton $twin.$mode -text $text -value $mode \
                    -variable ::rcsettings::ui::form::Value(drawing) \
                    -command [list ::rcsettings::ui::form::on_drawing $id]
            }
            ttk::combobox $twin.px -state readonly -width 7 -exportselection 0
            bind $twin.px <<ComboboxSelected>> \
                [list ::rcsettings::ui::form::on_pixel_size $id %W]
            ttk::frame $twin.scale
            foreach m {1 2} {
                ttk::radiobutton $twin.scale.x$m -text "×$m" -value $m \
                    -variable ::rcsettings::ui::form::Value(screen.pixel_scale) \
                    -command [list ::rcsettings::ui::form::on_pixel_scale $id]
                pack $twin.scale.x$m -side left -padx {8 0}
            }
            ttk::spinbox $twin.n -from $from -to $to -increment 1 -width 6 \
                -textvariable ::rcsettings::ui::form::Value($id) \
                -command [list ::rcsettings::ui::form::on_spin $id]
            bind $twin.n <Return>   [list ::rcsettings::ui::form::on_spin $id]
            bind $twin.n <FocusOut> [list ::rcsettings::ui::form::on_spin $id]
            ttk::label $twin.readout -anchor e
            grid $twin.bitmap  -row 0 -column 0 -sticky w -padx {0 8}
            grid $twin.px      -row 0 -column 1 -sticky w -pady 1
            grid $twin.scale   -row 0 -column 3 -sticky e
            grid $twin.outline -row 1 -column 0 -sticky w -padx {0 8}
            grid $twin.n       -row 1 -column 1 -sticky w -pady 1
            grid $twin.readout -row 1 -column 3 -sticky e
            dict set row from $from
            dict set row to $to
            dict set row painted ""
            dict set row scale $scale
            dict set row twin $twin
        }
        bool {
            # arg is empty for a plain TOML boolean, whose two states this
            # checkbutton carries as 1/0 and refresh_row translates against
            # true/false. A two-element arg is a key the dump writes as a
            # string enum of two names rather than a boolean (screen's
            # font_source is one, telling apart which flag printed the font
            # catalogue), and those two names are the on/off values verbatim,
            # with no translation on refresh.
            lassign [expr {$arg eq "" ? "1 0" : $arg}] on off
            set w $g.ctl_$key
            ttk::checkbutton $w -variable ::rcsettings::ui::form::Value($id) \
                -onvalue $on -offvalue $off -text $label \
                -command [list ::rcsettings::ui::form::on_toggle $id]
        }
        named {
            # A number offered as a few named settings: the arg pairs each
            # value with the words the menu shows for it.
            set w $g.ctl_$key
            ttk::combobox $w -state readonly -exportselection 0 \
                -values [dict values $arg]
            bind $w <<ComboboxSelected>> \
                [list ::rcsettings::ui::form::on_pick $id]
            dict set row names [dict keys $arg]
        }
        enum - choice - shell {
            # `enum` is a key the schema states as an enum, and its names
            # come from the dump's own list. `choice` is a key of ordinary
            # type whose usable values are a convention rather than a
            # schema fact, and the row states them itself: serial's baud is
            # the rates a wire ran at, over an integer the terminal would
            # take any value of.
            set names [expr {$kind eq "choice" ? $arg
                : [::rcsettings::model::enum $key]}]
            if {$kind eq "shell"} { lappend names none }
            set w $g.ctl_$key
            ttk::combobox $w -state readonly -values $names -exportselection 0
            bind $w <<ComboboxSelected>> \
                [list ::rcsettings::ui::form::on_pick $id]
            dict set row names $names
        }
        font {
            # A menu rather than a combobox, so that it tears off: its dashed
            # line makes it a window of its own that stays open while face
            # after face is tried on the running terminal. fill_font_menu
            # puts the faces in once the row is registered.
            set w $g.ctl_$key
            ttk::menubutton $w -menu $w.menu
            menu $w.menu -tearoff 1 -title $label
        }
        color {
            # A swatch is the colour, so it is a canvas filled with it rather
            # than a button labelled with a hex string. ttk has no background
            # option to fill a label with an arbitrary colour per widget,
            # which is why this one control is not a ttk widget.
            set w $g.ctl_$key
            # The edge is a fixed neutral grey rather than a colour of the
            # window's: a swatch has to have an outline to be a swatch at all,
            # and a value of #000000 against a light background otherwise has
            # no edge to show where it ends.
            canvas $w -width 56 -height 18 -highlightthickness 1 \
                -highlightbackground #808080 \
                -borderwidth 0 -cursor hand2
            bind $w <Button-1> [list ::rcsettings::ui::form::on_colour $id]
            # The code is typed beside the swatch: the picker is for choosing
            # by eye, and a colour already known as a code goes in here.
            set code $g.hex_$key
            ttk::entry $code -width 8 \
                -textvariable ::rcsettings::ui::form::Value($id)
            bind $code <Return>   [list ::rcsettings::ui::form::on_hex $id]
            bind $code <FocusOut> [list ::rcsettings::ui::form::on_hex $id]
            dict set row code $code
            dict set row painted ""
        }
        default { error "unknown row kind \"$kind\" for $id" }
    }
    dict set row control $w

    # A control with no readout takes the readout's column too, and a
    # checkbutton, which carries its own words, the label's as well, so a
    # long one does not widen every label beside it.
    grid $pin -row $r -column 0 -sticky w
    if {$kind ne "bool"} {
        grid $g.lbl_$key -row $r -column 1 -sticky w -padx {0 10}
    }
    switch -exact -- $kind {
        bool {
            grid $w -row $r -column 1 -columnspan 3 -sticky w -pady 1
        }
        enum - shell - named - font {
            grid $w -row $r -column 2 -columnspan 2 -sticky ew -pady 1 \
                -padx {0 4}
        }
        choice {
            grid $w -row $r -column 2 -columnspan 2 -sticky w -pady 1
        }
        int {
            grid $w -row $r -column 2 -sticky w -pady 1
            grid $readout -row $r -column 2 -columnspan 2 -sticky e \
                -padx {8 4}
        }
        size {
            # The readout and the magnification share the control's cell
            # from the far side, one of them showing at a time; a face drawn
            # twice takes the whole of it with its two lines.
            grid $w -row $r -column 2 -sticky w -pady 1
            grid $readout -row $r -column 2 -columnspan 2 -sticky e \
                -padx {8 4}
            grid [dict get $row scale] -row $r -column 2 -columnspan 2 \
                -sticky e -padx {8 4}
            grid [dict get $row twin] -row $r -column 2 -columnspan 2 \
                -sticky ew -padx {0 4}
        }
        color {
            grid $w -row $r -column 2 -pady 1 -sticky w
            grid [dict get $row code] -row $r -column 3 -sticky e -padx {8 4}
        }
        default {
            grid $w -row $r -column 2 -pady 1 -sticky ew
            grid $readout -row $r -column 3 -sticky e -padx {8 4}
        }
    }
    grid $reset -row $r -column 4 -sticky e

    dict set Rows $id $row
    dict lappend Order $page $id
    if {$kind eq "font"} { fill_font_menu $id }
}

# The font catalogue, as the dump lists it, in the groups a font menu shows:
# {key label} pairs for the bundled faces, then, once fetched and while the
# box offering them is ticked, for the installed system faces. The key is
# what the file persists and the label what the terminal shows for it, which
# are not the same string for the bundled faces (TERMINESS_SCALED prints as
# "Terminess"). A face drawn twice is one entry, its pixel drawing's key; the
# Font size row chooses between the drawings.
proc ::rcsettings::ui::form::font_groups {} {
    variable SystemFonts
    set bundled {}
    foreach f [::rcsettings::model::fonts] {
        lassign $f key label - low
        if {$low ne "true" && [::rcsettings::model::twin $key] ne ""} { continue }
        lappend bundled [list $key $label]
    }
    set groups [list $bundled]
    if {[::rcsettings::model::effective screen font_source] eq "system_fonts"
            && [llength $SystemFonts]} {
        lappend groups [lmap f $SystemFonts { lrange $f 0 1 }]
    }
    return $groups
}

# Refill $id's menu from the catalogue, a separator between its groups. Each
# entry is a radiobutton carrying its catalogue key, so the face the file
# names is the one marked, and the bundled JetBrains Mono and a system
# install of it, which print the same words, are still two keys. A copy torn
# off the menu is a clone Tk keeps in step with it.
proc ::rcsettings::ui::form::fill_font_menu {id} {
    variable Rows
    set row [dict get $Rows $id]
    set m [[dict get $row control] cget -menu]
    $m delete 0 end
    set names {}
    set labels {}
    foreach group [font_groups] {
        if {[llength $names]} { $m add separator }
        foreach pair $group {
            lassign $pair key label
            $m add radiobutton -label $label -value $key \
                -variable ::rcsettings::ui::form::Value($id) \
                -command [list ::rcsettings::ui::form::on_font $id]
            lappend names $key
            lappend labels $label
        }
    }
    fit_menu $m
    dict set row names $names
    dict set row labels $labels
    dict set Rows $id $row
}

# X11 does not scroll a menu taller than the screen: it is posted at the top
# edge and the entries past the bottom one cannot be reached. So the menu is
# broken into columns, a new one starting at the first entry that would sit
# below the screen.
proc ::rcsettings::ui::form::fit_menu {m} {
    set room [expr {[winfo screenheight $m]
        - 2 * [font metrics TkMenuFont -linespace]}]
    for {set i 0} {$i <= [$m index end]} {incr i} {
        if {[$m type $i] eq "radiobutton" && [$m yposition $i] > $room} {
            $m entryconfigure $i -columnbreak 1
        }
    }
}

# ----------------------------------------------------- system font fetch --

# Called on a notebook tab change (with the newly-selected tab) and from
# the checkbox's own toggle. A no-op unless all three hold:
# nobody has fetched yet, the box is actually checked, and the page looking
# at a font picker is the one now showing. The exec is blocking, like every
# other write in this file, so the status line is what tells the user
# something is happening before it lands.
proc ::rcsettings::ui::form::maybe_fetch_system_fonts {tab} {
    variable SystemFonts
    variable SystemFontsFetched
    variable SystemFontsFetching
    if {$SystemFontsFetched || $SystemFontsFetching} { return }
    if {[::rcsettings::model::effective screen font_source] ne "system_fonts"} {
        return
    }
    if {$tab ni {screen chassis}} { return }
    set SystemFontsFetching 1
    say "reading installed fonts…"
    if {[catch {::rcsettings::model::system_fonts} fonts]} {
        say "cannot read installed fonts: $fonts" 1
        set SystemFontsFetching 0
        return
    }
    set SystemFonts $fonts
    set SystemFontsFetched 1
    set SystemFontsFetching 0
    update_font_menus
}

# The two pickers whose menu is the catalogue: screen.font_name and
# chassis.bank_font_name. Each is refilled and re-resolved against what is
# now offered, which is how a persisted system face, shown by its bare name
# while the installed faces are not offered, gets its entry back once they are.
proc ::rcsettings::ui::form::update_font_menus {} {
    variable Rows
    foreach id {screen.font_name chassis.bank_font_name} {
        if {![dict exists $Rows $id]} { continue }
        fill_font_menu $id
        refresh_row $id
    }
}

# ------------------------------------------------------------ what a row does --

# Writing through the model, with the one failure this window can meet: the
# config directory is not writable, or the rename lost a race. The row is
# repainted either way, so what the user sees after a failed write is what the
# file actually holds and not the value they aimed at.
proc ::rcsettings::ui::form::write {id script} {
    if {[catch {uplevel 1 $script} err]} {
        say "cannot write [::rcsettings::model::path]: $err" 1
        refresh_row $id
        return 0
    }
    variable WroteCmd
    if {$WroteCmd ne ""} { {*}$WroteCmd }
    refresh_row $id
    return 1
}

# The table a row writes. A `frame.` row is the moulding around the glass,
# the chassis's while one is drawn and the screen's own while none is,
# the split `Config::raw_frame_size` makes on the terminal's side.
proc ::rcsettings::ui::form::row_table {row} {
    set table [dict get $row table]
    if {$table ne "frame"} { return $table }
    expr {[::rcsettings::model::effective chassis shown] eq "true"
        ? "chassis" : "screen"}
}

# The Shell row stands for two keys, so it is pinned when either is.
proc ::rcsettings::ui::form::shell_pinned {} {
    expr {[::rcsettings::model::pinned chassis shell]
        || [::rcsettings::model::pinned chassis shown]}
}

# A shell brings its kit, so the shell row's write moves every chassis row
# and the whole page is repainted after it.
proc ::rcsettings::ui::form::set_value {id value} {
    variable Rows
    set row [dict get $Rows $id]
    if {[dict get $row kind] eq "shell"} {
        if {[write $id [list ::rcsettings::model::set_shell $value]]} {
            refresh_all
        }
        return
    }
    write $id [list ::rcsettings::model::set_value \
        [row_table $row] [dict get $row key] $value]
}

proc ::rcsettings::ui::form::on_reset {id} {
    variable Rows
    set row [dict get $Rows $id]
    set table [row_table $row]
    set key [dict get $row key]
    if {[dict get $row kind] eq "size" && [pixel_face]} {
        set keys [lmap k {pixel_size pixel_scale} {
            if {![::rcsettings::model::pinned screen $k]} { continue }
            set k
        }]
        foreach k $keys {
            if {![write $id [list ::rcsettings::model::reset screen $k]]} {
                return
            }
        }
        if {[llength $keys]} { say "screen.[join $keys { and screen.}] reset" }
        return
    }
    if {[dict get $row kind] eq "shell"} {
        if {![shell_pinned]} { return }
        set_value $id [expr {[::rcsettings::model::base chassis shown] eq "true"
            ? [::rcsettings::model::base chassis shell] : "none"}]
    } elseif {![::rcsettings::model::pinned $table $key]} {
        return
    } elseif {![write $id [list ::rcsettings::model::reset $table $key]]} {
        return
    }
    say "$table.$key reset"
}

# A slider being dragged: the readout follows the pointer at once, because a
# number that lagged the handle would read as the window being slow, and the
# file is written on a timer behind it.
proc ::rcsettings::ui::form::on_slide {id value} {
    variable Repainting
    variable Pending
    if {$Repainting} { return }
    show_number $id $value
    if {[info exists Pending($id)]} { after cancel $Pending($id) }
    set Pending($id) [after 150 [list ::rcsettings::ui::form::flush_slide $id]]
}

proc ::rcsettings::ui::form::on_drop {id} {
    variable Pending
    if {[info exists Pending($id)]} {
        after cancel $Pending($id)
        unset Pending($id)
    }
    flush_slide $id
}

proc ::rcsettings::ui::form::flush_pending {} {
    variable Pending
    foreach id [array names Pending] {
        after cancel $Pending($id)
        flush_slide $id
    }
}

# Two decimals, because a slider's pixel is worth about a hundredth of its
# travel and the file is a document a person reads: 0.35 is a value someone
# chose, 0.3499999940395355 is a widget's internal state leaking into it.
proc ::rcsettings::ui::form::flush_slide {id} {
    variable Pending
    variable Value
    array unset Pending $id
    set_value $id [format %.2f $Value($id)]
}

proc ::rcsettings::ui::form::on_spin {id} {
    variable Repainting
    variable Rows
    variable Value
    if {$Repainting} { return }
    set row [dict get $Rows $id]
    set v [string trim $Value($id)]
    # Text still as the file gave it is no edit, and the clamp below is this
    # window's range rather than the terminal's: tabbing past a value the
    # seam or a hand set outside it leaves that value alone.
    if {$v eq [dict get $row painted]} { return }
    # A spinbox is typable, so it can hold anything. Nonsense is not written
    # and not corrected in place either; the row is repainted, which puts the
    # value the file holds back in the box.
    if {![string is integer -strict $v]} { refresh_row $id; return }
    if {$v < [dict get $row from]} { set v [dict get $row from] }
    if {$v > [dict get $row to]}   { set v [dict get $row to] }
    set_value $id $v
}

# A typed colour code, written as the file's three bytes. The leading # may be
# left off. Anything that is not a colour is not written; the row is
# repainted, which puts the file's value back in the box.
proc ::rcsettings::ui::form::on_hex {id} {
    variable Repainting
    variable Rows
    variable Value
    if {$Repainting} { return }
    set v [string trim $Value($id)]
    if {$v eq [dict get $Rows $id painted]} { return }
    if {[regexp {^[0-9a-fA-F]{6}$} $v]} { set v "#$v" }
    if {![regexp {^#[0-9a-fA-F]{6}$} $v]} { refresh_row $id; return }
    set_value $id [string tolower $v]
}

# Whether the face the screen names is a pixel face, which the font size row
# sizes by screen.pixel_size and screen.pixel_scale.
proc ::rcsettings::ui::form::pixel_face {} {
    expr {[lindex [::rcsettings::model::face_size \
        [::rcsettings::model::effective screen font_name]] 1] eq "true"}
}

proc ::rcsettings::ui::form::on_pixel_size {id {box ""}} {
    variable Repainting
    variable Rows
    if {$Repainting} { return }
    if {$box eq ""} { set box [dict get $Rows $id control].px }
    if {[scan [$box get] %d n] != 1} { return }
    write $id [list ::rcsettings::model::set_value screen pixel_size $n]
}

proc ::rcsettings::ui::form::on_pixel_scale {id} {
    variable Repainting
    variable Value
    if {$Repainting} { return }
    write $id [list ::rcsettings::model::set_value screen pixel_scale \
        $Value(screen.pixel_scale)]
}

# The row's dot, label and reset arrow, on its first line when it has two.
proc ::rcsettings::ui::form::top_line {row sticky pady} {
    set label [string map {.ctl_ .lbl_} [dict get $row control]]
    foreach w [list [dict get $row pin] $label [dict get $row reset]] {
        grid configure $w -sticky [expr {$w eq [dict get $row reset]
            ? [string map {w e} $sticky] : $sticky}] -pady $pady
    }
}

# Bitmap or Outline chosen for a face drawn twice: the screen's font becomes
# that drawing's catalogue key.
proc ::rcsettings::ui::form::on_drawing {id} {
    variable Repainting
    variable Rows
    variable Value
    if {$Repainting} { return }
    set font [::rcsettings::model::effective screen font_name]
    set pixel [expr {[lindex [::rcsettings::model::face_size $font] 1] eq "true"}]
    if {($Value(drawing) eq "bitmap") == $pixel} { return }
    set other [::rcsettings::model::twin $font]
    if {[dict exists $Rows screen.font_name]} {
        set_value screen.font_name $other
    } else {
        write $id [list ::rcsettings::model::set_value screen font_name $other]
    }
    refresh_row $id
}

proc ::rcsettings::ui::form::on_toggle {id} {
    variable Repainting
    variable Value
    if {$Repainting} { return }
    set_value $id $Value($id)
    # The checkbox only ever sits on the Screen tab, so opting in while
    # looking at it is opting in while the tab the fetch is gated on is
    # already the one showing: no need to ask the notebook which tab this is.
    if {$id eq "screen.font_source"} { maybe_fetch_system_fonts screen; update_font_menus }
}

proc ::rcsettings::ui::form::on_pick {id} {
    variable Repainting
    variable Rows
    if {$Repainting} { return }
    set row [dict get $Rows $id]
    set i [[dict get $row control] current]
    if {$i < 0} { return }
    set_value $id [lindex [dict get $row names] $i]
}

# A font menu's entry chosen, its radiobutton having put its key in the row's
# variable already.
proc ::rcsettings::ui::form::on_font {id} {
    variable Repainting
    variable Rows
    variable Value
    if {$Repainting} { return }
    set table [row_table [dict get $Rows $id]]
    set key [dict get $Rows $id key]
    # The face's entry stands for both its drawings, so choosing it while its
    # other drawing is in use keeps that drawing.
    if {[::rcsettings::model::twin $Value($id)] eq
            [::rcsettings::model::effective $table $key]} {
        refresh_row $id
        return
    }
    set_value $id $Value($id)
    if {$id eq "screen.font_name" && [dict exists $Rows general.font_size]} {
        refresh_row general.font_size
    }
}

proc ::rcsettings::ui::form::on_colour {id} {
    variable Rows
    set row [dict get $Rows $id]
    set current [::rcsettings::model::effective \
        [row_table $row] [dict get $row key]]
    set picked [tk_chooseColor -parent [dict get $row control] \
        -title [dict get $row key] \
        -initialcolor [expr {[valid_colour $current] ? $current : "#000000"}]]
    if {$picked eq ""} { return }
    set_value $id [hex $picked]
}

# tk_chooseColor answers in whatever width the display carries, which is
# 16 bits per channel on this one (#ffff81000000). The config file's colours
# are three bytes, so the answer is narrowed rather than written through.
proc ::rcsettings::ui::form::hex {colour} {
    lassign [winfo rgb . $colour] r g b
    return [format "#%02x%02x%02x" [expr {$r >> 8}] [expr {$g >> 8}] [expr {$b >> 8}]]
}

proc ::rcsettings::ui::form::valid_colour {text} {
    return [expr {![catch {winfo rgb . $text}]}]
}

# ------------------------------------------------------------------ repaint --

proc ::rcsettings::ui::form::refresh_all {} {
    variable Order
    foreach table [dict keys $Order] { refresh_table $table }
}

proc ::rcsettings::ui::form::refresh_table {tab} {
    variable Order
    if {$tab eq "screen"} { refresh_picker }
    foreach id [dict get $Order $tab] { refresh_row $id }
}

proc ::rcsettings::ui::form::refresh_row {id} {
    variable Rows
    variable Repainting
    variable Value
    set row [dict get $Rows $id]
    set table [row_table $row]
    set key [dict get $row key]
    set w [dict get $row control]

    if {[catch {::rcsettings::model::effective $table $key} value]} {
        say "cannot read $table.$key: $value" 1
        return
    }
    set pinned [::rcsettings::model::pinned $table $key]
    if {[dict get $row kind] eq "shell"} {
        set value [::rcsettings::model::shell]
        set pinned [shell_pinned]
    }

    incr Repainting
    try {
        switch -exact -- [dict get $row kind] {
            frac - scale {
                set Value($id) [expr {[string is double -strict $value] ? $value : 0}]
                show_number $id $Value($id)
            }
            int {
                set Value($id) $value
                dict set Rows $id painted $value
                [dict get $row readout] configure -text ""
            }
            size {
                set font [::rcsettings::model::effective screen font_name]
                lassign [::rcsettings::model::face_size $font] design low sizes
                set readout [dict get $row readout]
                set scale [dict get $row scale]
                set twin [dict get $row twin]
                set other [::rcsettings::model::twin $font]
                if {$other ne ""} {
                    # Both drawings, the one not in use greyed. The pixel
                    # drawing's sizes are listed whichever is in use.
                    set pixel [expr {$low eq "true" ? $font : $other}]
                    lassign [::rcsettings::model::face_size $pixel] pdesign - psizes
                    set size [::rcsettings::model::effective screen pixel_size]
                    if {$size ni $psizes} { set size $pdesign }
                    $twin.px configure -values [lmap s $psizes { string cat $s " px" }]
                    $twin.px set "$size px"
                    set Value(screen.pixel_scale) \
                        [::rcsettings::model::effective screen pixel_scale]
                    set Value($id) $value
                    dict set Rows $id painted $value
                    $twin.readout configure -text "$value px"
                    set Value(drawing) [expr {$low eq "true" ? "bitmap" : "outline"}]
                    set on [expr {$low eq "true" ? "!disabled" : "disabled"}]
                    set off [expr {$low eq "true" ? "disabled" : "!disabled"}]
                    foreach c [list $twin.px $twin.scale.x1 $twin.scale.x2] { $c state $on }
                    foreach c [list $twin.n $twin.readout] { $c state $off }
                    grid remove $w
                    grid remove $readout
                    grid remove $scale
                    grid $twin
                    top_line $row nw {6 0}
                    if {$low eq "true"} {
                        set pinned [expr {[::rcsettings::model::pinned screen pixel_size]
                            || [::rcsettings::model::pinned screen pixel_scale]}]
                    }
                } elseif {$low eq "true"} {
                    grid remove $twin
                    grid $w
                    top_line $row w 0
                    # A size the face is not drawn at is its design size,
                    # which is what the terminal draws.
                    set size [::rcsettings::model::effective screen pixel_size]
                    if {$size ni $sizes} { set size $design }
                    pack forget $w.n
                    pack $w.px -side left
                    $w.px configure -values [lmap s $sizes { string cat $s " px" }]
                    $w.px set "$size px"
                    set Value(screen.pixel_scale) \
                        [::rcsettings::model::effective screen pixel_scale]
                    grid remove $readout
                    grid $scale
                    set pinned [expr {[::rcsettings::model::pinned screen pixel_size]
                        || [::rcsettings::model::pinned screen pixel_scale]}]
                } else {
                    grid remove $twin
                    grid $w
                    top_line $row w 0
                    pack forget $w.px
                    pack $w.n -side left
                    set Value($id) $value
                    dict set Rows $id painted $value
                    $readout configure -text "$value px"
                    grid remove $scale
                    grid $readout
                }
            }
            bool {
                # A plain boolean (empty arg) is what the file spells
                # true/false, translated to the checkbutton's 1/0. A
                # two-name arg is already one of the checkbutton's own
                # on/off strings, so it goes into the variable plain.
                if {[dict get $row arg] eq ""} {
                    set Value($id) [expr {$value eq "true" ? 1 : 0}]
                } else {
                    set Value($id) $value
                }
                [dict get $row readout] configure -text ""
            }
            named {
                set i [lsearch -real -exact [dict get $row names] $value]
                if {$i >= 0} { $w current $i } else { $w set $value }
                [dict get $row readout] configure -text ""
            }
            enum - choice - shell - font {
                # A name the list does not carry is what the file says, and
                # the terminal falls back to its default face without
                # rewriting the file. Showing it is more honest than showing
                # the face that will actually be drawn.
                set i [lsearch -exact [dict get $row names] $value]
                if {[dict get $row kind] eq "font"} {
                    # The scalable drawing of a twin has no entry of its own;
                    # its pixel drawing's entry is the face's.
                    if {$i < 0} {
                        set twin [::rcsettings::model::twin $value]
                        set j [lsearch -exact [dict get $row names] $twin]
                        if {$j >= 0} {
                            set i $j
                            set value $twin
                        }
                    }
                    set Value($id) $value
                    $w configure -text [expr {$i >= 0
                        ? [lindex [dict get $row labels] $i] : $value}]
                } elseif {$i >= 0} {
                    $w current $i
                } else {
                    $w set $value
                }
                [dict get $row readout] configure -text ""
            }
            color {
                if {[valid_colour $value]} {
                    $w configure -background $value
                } else {
                    $w configure \
                        -background [ttk::style lookup TFrame -background]
                }
                set Value($id) $value
                dict set Rows $id painted $value
            }
        }
    } finally {
        incr Repainting -1
    }

    [dict get $row pin] configure \
        -style [expr {$pinned ? "Pin.TLabel" : "Unpinned.TLabel"}]
    [dict get $row reset] state [expr {$pinned ? "!disabled" : "disabled"}]
    variable BankRows
    if {$id in $BankRows} {
        $w state [expr {[::rcsettings::model::shell] eq "none"
            ? "disabled" : "!disabled"}]
    }
}

proc ::rcsettings::ui::form::show_number {id value} {
    variable Rows
    [dict get $Rows $id readout] configure -text [format %.2f $value]
}

# -------------------------------------------------------------- the screen --

# The built-in screens as radio buttons, one row per heading the dump gives
# them. A screen the user has changed stays the button of the screen it was
# built on.
proc ::rcsettings::ui::form::screen_picker {body} {
    variable Picker
    set f $body.screen
    ttk::frame $f
    pack $f -side top -fill x -pady {0 10}

    # The heading on the left; its screens wrap onto further lines when the
    # window is too narrow to hold them on one.
    grid columnconfigure $f 1 -weight 1
    set row 0
    foreach {heading screens} [::rcsettings::model::screen_groups] {
        ttk::label $f.h$row -text $heading -anchor nw
        set g $f.g$row
        ttk::frame $g
        grid $f.h$row -row $row -column 0 -sticky nw -padx {0 12} -pady 2
        grid $g -row $row -column 1 -sticky ew -pady 2
        set i 0
        foreach name $screens {
            ttk::radiobutton $g.r$i -text $name -value $name \
                -variable ::rcsettings::ui::form::Choice \
                -command [list ::rcsettings::ui::form::choose_screen $name]
            incr i
        }
        bind $g <Configure> [list ::rcsettings::ui::form::flow %W %w]
        incr row
    }
    # A fixed wrap width keeps the description column from resizing as the
    # choice moves; it is counted in line heights, like the notes above, so
    # it follows the font and scaling the window is built to survive.
    ttk::labelframe $f.about -text ""
    ttk::label $f.about.text \
        -wraplength [expr {20 * [font metrics TkDefaultFont -linespace]}] \
        -justify left -anchor nw
    pack $f.about.text -fill both -expand 1 -padx 6 -pady 4
    grid $f.about -row 0 -column 2 -rowspan [expr {max($row, 1)}] \
        -sticky nsew -padx {12 0} -pady 2
    set Picker $f
}

proc ::rcsettings::ui::form::show_description {} {
    variable Picker
    variable Choice
    if {![winfo exists $Picker.about]} { return }
    $Picker.about configure -text $Choice
    $Picker.about.text configure \
        -text [::rcsettings::model::screen_description $Choice]
}

# Lay a frame's children out left to right, starting a new line where the
# next one would pass the frame's width.
proc ::rcsettings::ui::form::flow {f width} {
    set gap 14
    set x 0
    set line 0
    set col 0
    foreach w [winfo children $f] {
        set need [winfo reqwidth $w]
        if {$col > 0 && $x + $gap + $need > $width} {
            incr line
            set col 0
            set x 0
        }
        if {$col > 0} { incr x $gap }
        place forget $w
        grid forget $w
        place $w -x $x -y [expr {$line * ([winfo reqheight $w] + 2)}]
        incr x $need
        incr col
    }
    set h [expr {($line + 1) * ([winfo reqheight [lindex [winfo children $f] 0]] + 2)}]
    if {[winfo reqheight $f] != $h} { $f configure -height $h }
}

# The canvas reports what share of the page is in view; the scrollbar stands
# only while some of it is not.
proc ::rcsettings::ui::form::scrolled {sb first last} {
    if {$first <= 0.0 && $last >= 1.0} {
        grid remove $sb
    } else {
        grid $sb
    }
    $sb set $first $last
}

# The picker marks the button of the screen the file stands on.
proc ::rcsettings::ui::form::refresh_picker {} {
    variable Picker
    variable Choice
    if {$Picker eq "" || ![winfo exists $Picker]} { return }
    set Choice [::rcsettings::model::screen_name]
    show_description
}

# Choosing a screen rewrites what every screen key falls back to, so
# everything is repainted after it.
proc ::rcsettings::ui::form::choose_screen {name} {
    variable WroteCmd
    if {[catch {::rcsettings::model::switch_screen $name} err]} {
        say "cannot write [::rcsettings::model::path]: $err" 1
        refresh_all
        return
    }
    if {$WroteCmd ne ""} { {*}$WroteCmd }
    say "screen is now $name"
    refresh_all
}
