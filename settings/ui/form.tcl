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
    # else, and the Chassis row heads the Chassis tab. The font size and the
    # bank's width are the user's and no choice moves them; they sit where
    # people look for them.
    #
    # A font row's argument is the lists it offers, a menu each. The
    # screen's Font row offers three behind a radio that shows one of them
    # and writes nothing; a face chosen from a list writes it with the
    # screen.font_source and screen.outline_only that list stands for. The
    # bank is lettered in dot matrix, so the Bank font row offers the bitmap
    # faces alone.
    #
    # `frame.` names the moulding around the glass, which is the chassis's
    # while one is drawn and the screen's own while none is: one group, whose
    # rows write whichever of the two is showing (`row_table`). The Chassis
    # row offers the chassis names, the drawn ones and the OSD ones, and
    # under it the chosen one's description.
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
                    screen.font_name    font  "Font"         {bitmap outline system}
                    general.font_size   size  "Size"         {6 128}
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
                    chassis.name              chassis "Chassis"           {}
                    chassis.channel_indicator enum  "Channel indicator" {}
                    chassis.channel_display   enum  "Channel display"   {}
                    chassis.bank_font_name    font  "Bank font"         {bitmap}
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
                {Reflections} {
                    critters.new_vegas_flash bool "Distant Atomic Flash" {}
                    critters.chiba_patrol bool "Patrol Lights Below" {}
                    critters.robco_breach bool "Containment Breach" {}
                    critters.summer_thunderstorm bool "Summer Thunderstorm" {}
                    critters.midnight_express bool "Midnight Express" {}
                    critters.volcanic_tremor bool "Volcanic Tremor" {}
                    critters.helicopter_searchlight bool "Helicopter Searchlight" {}
                    critters.tram_28 bool "Tram 28" {}
                    critters.orbital_reentry bool "Orbital Re-entry" {}
                    critters.photographic_flash bool "Photographic Flash" {}
                    critters.auroral_substorm bool "Auroral Substorm" {}
                    _ note "Reflections may include bright flashes." {}
                }
            }
            {
                {When they visit} {
                    critters.enabled bool  "Let them visit" {}
                    critters.timing  enum  "Timing"         {}
                    critters.minutes scale "Minutes"        {1.0 120.0}
                    _ note "All checked items take turns on any screen." {}
                    _ note "Ctrl+Shift+R previews the next one." {}
                }
                {ASCII figures} {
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
    # The rows that describe the drawn bank, which has nothing to describe
    # under an OSD chassis. LED characters and Bank font are not among
    # them: the OSD bank cuts its titles to the one and letters them in the
    # other.
    variable BankRows {
        chassis.channel_indicator chassis.channel_display
    }
    # The rows that name a face for the bank, which has none to name under
    # a chassis that letters it in the screen's own font.
    variable BankFontRows {chassis.bank_font_name}

    # The screen picker's frame, and the name its radio buttons share.
    variable Picker ""
    variable Choice ""
    # The size the pictures in the screens/ folder beside this file are made
    # at, and the photos already read, file name -> image ("" for a screen
    # with no picture).
    variable PictureSize {480 270}
    variable Pictures [dict create]
    variable Here [file dirname [file normalize [info script]]]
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

    # The machine's installed faces (::rcsettings::model::installed) are
    # unfetched until the Font row's System list is the one showing on the
    # Screen tab. Fetched is what tells "nothing installed" apart from "never
    # asked"; Fetching guards the one blocking exec against a second tab
    # visit landing while the first is still running, and is the thing an
    # error resets so the next visit tries again.
    variable SystemFontsFetched 0
    variable SystemFontsFetching 0

    # The Font row's radio: which of the bitmap, outline and system menus it
    # shows. It is the config's own answer (font_kind) except after the
    # radio is moved, which writes nothing: KindPick holds that choice with
    # the font_name and font_source it was made against, and stands until
    # either moves or a face is chosen.
    variable FontKind ""
    variable KindPick {}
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
                incr r [build_row $g $r $rowtable $key $kind $label $arg $tab]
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
# every group, so the controls line up down the page. Returns the number of
# grid lines the row took, which is two for a font row with a choice of lists
# and for the Chassis row with its description, and one for every other.
proc ::rcsettings::ui::form::build_row {g r table key kind label arg page} {
    variable Rows
    variable Order
    variable Value
    set id $table.$key
    if {$kind eq "note"} {
        ttk::label $g.note_$r -text $label -justify left -wraplength \
            [expr {24 * [font metrics TkDefaultFont -linespace]}]
        grid $g.note_$r -row $r -column 0 -columnspan 5 -sticky w -pady {4 0}
        return 1
    }
    if {$kind eq "ssh"} {
        set list $g.ssh
        ::rcsettings::ui::ssh_page::build $list
        grid $list -row $r -column 0 -columnspan 5 -sticky ew
        return 1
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
            # The font size follows the Font row's lists. A bitmap face takes
            # one of the sizes it is drawn at and a magnification of 1 or 2,
            # screen.pixel_size and screen.pixel_scale, the radio buttons
            # standing where the readout stands. An outline or system face
            # takes a number of pixels, general.font_size, and a system face
            # whose file carries bitmap strikes takes it in a box that also
            # drops down those strikes' sizes. Every arm is built once;
            # refresh_row shows the one in use.
            lassign $arg from to
            set w $g.ctl_$key
            ttk::frame $w
            ttk::spinbox $w.n -from $from -to $to -increment 1 -width 6 \
                -textvariable ::rcsettings::ui::form::Value($id) \
                -command [list ::rcsettings::ui::form::on_spin $id]
            ttk::combobox $w.sys -width 6 -exportselection 0 \
                -textvariable ::rcsettings::ui::form::Value($id)
            foreach box [list $w.n $w.sys] {
                bind $box <Return>   [list ::rcsettings::ui::form::on_spin $id]
                bind $box <FocusOut> [list ::rcsettings::ui::form::on_spin $id]
            }
            bind $w.sys <<ComboboxSelected>> \
                [list ::rcsettings::ui::form::on_spin $id]
            ttk::combobox $w.px -state readonly -width 6 -exportselection 0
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
            dict set row from $from
            dict set row to $to
            dict set row painted ""
            dict set row scale $scale
        }
        bool {
            # arg is empty for a plain TOML boolean, whose two states this
            # checkbutton carries as 1/0 and refresh_row translates against
            # true/false. A two-element arg is a key the dump writes as a
            # string enum of two names rather than a boolean (general's
            # selection_model is one), and those two names are the on/off
            # values verbatim, with no translation on refresh.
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
        enum - choice - chassis {
            # `enum` is a key the schema states as an enum, and its names
            # come from the dump's own list. `choice` is a key of ordinary
            # type whose usable values are a convention rather than a
            # schema fact, and the row states them itself: serial's baud is
            # the rates a wire ran at, over an integer the terminal would
            # take any value of.
            set names [expr {$kind eq "choice" ? $arg
                : [::rcsettings::model::enum $key]}]
            set w $g.ctl_$key
            ttk::combobox $w -state readonly -values $names -exportselection 0
            bind $w <<ComboboxSelected>> \
                [list ::rcsettings::ui::form::on_pick $id]
            dict set row names $names
        }
        font {
            # A menu rather than a combobox, so that it tears off: its dashed
            # line makes it a window of its own that stays open while face
            # after face is tried on the running terminal. A row with a
            # choice of lists has a menu per list, each torn off on its own,
            # and the radio above them shows one; fill_font_menu puts each
            # list's faces in once the row is registered.
            set w $g.ctl_$key
            if {[llength $arg] == 1} {
                ttk::menubutton $w -menu $w.menu
                menu $w.menu -tearoff 1 -title $label
                dict set row menus [lindex $arg 0] $w
            } else {
                ttk::frame $w
                foreach k $arg {
                    ttk::menubutton $w.$k -menu $w.$k.menu
                    menu $w.$k.menu -tearoff 1 -title $label \
                        -tearoffcommand ::rcsettings::ui::form::on_font_torn
                    dict set row menus $k $w.$k
                }
                set kinds $g.kinds_$key
                ttk::frame $kinds
                foreach k $arg {
                    ttk::radiobutton $kinds.$k -text [string totitle $k] \
                        -value $k -variable ::rcsettings::ui::form::FontKind \
                        -command [list ::rcsettings::ui::form::on_font_kind $id]
                    pack $kinds.$k -side left -padx {0 12}
                }
                dict set row kinds $kinds
            }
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
        enum - chassis - named - font {
            # A font row with a choice of lists has the choice on the
            # label's line and the menu on the line below.
            set line $r
            if {[dict exists $row kinds]} {
                grid [dict get $row kinds] -row $r -column 2 -columnspan 2 \
                    -sticky w -pady 1
                incr line
            }
            grid $w -row $line -column 2 -columnspan 2 -sticky ew -pady 1 \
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
            # from the far side, one of them showing at a time.
            grid $w -row $r -column 2 -sticky w -pady 1
            grid $readout -row $r -column 2 -columnspan 2 -sticky e \
                -padx {8 4}
            grid [dict get $row scale] -row $r -column 2 -columnspan 2 \
                -sticky e -padx {8 4}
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
    set lines [expr {[dict exists $row kinds] ? 2 : 1}]

    if {$kind eq "chassis"} {
        # The chosen chassis's description in a frame titled with its name,
        # as the screen picker shows a screen that has no picture, wrapped
        # to the width the row's columns give it. The frame is as tall as
        # the longest description needs whichever is chosen, so the rows
        # below stay put as the choice moves; the probe, never shown, is
        # what measures each one.
        set about $g.about_$key
        ttk::labelframe $about -text ""
        ttk::frame $about.hold
        pack propagate $about.hold 0
        pack $about.hold -fill both -expand 1
        ttk::label $about.text -justify left -anchor nw
        pack $about.text -in $about.hold -fill both -expand 1 -padx 6 -pady 4
        ttk::label $about.probe -justify left
        bind $about <Configure> [list ::rcsettings::ui::form::wrap_about \
            $about [dict get $row names] %w]
        grid $about -row [expr {$r + $lines}] -column 1 -columnspan 3 \
            -sticky ew -pady {2 4} -padx {0 4}
        dict set row about $about
        incr lines
    }

    dict set Rows $id $row
    dict lappend Order $page $id
    if {$kind eq "font"} {
        foreach k $arg { fill_font_menu $id $k }
    }
    return $lines
}

proc ::rcsettings::ui::form::wrap_about {about names width} {
    set wrap [expr {max($width - 24, 1)}]
    if {[$about.text cget -wraplength] eq $wrap} { return }
    $about.text configure -wraplength $wrap
    $about.probe configure -wraplength $wrap
    set tallest 0
    foreach name $names {
        $about.probe configure \
            -text [::rcsettings::model::chassis_description $name]
        set tallest [expr {max($tallest, [winfo reqheight $about.probe])}]
    }
    $about.hold configure -height [expr {$tallest + 8}]
}

# The list a font row shows: its one list, or for the screen's Font row the
# one its radio has chosen.
proc ::rcsettings::ui::form::row_kind {id} {
    variable Rows
    set kinds [dict get $Rows $id arg]
    expr {[llength $kinds] > 1 ? [font_kind] : [lindex $kinds 0]}
}

# Which list the screen's Font row shows: the one the radio was last moved
# to, while the face and source it was moved against still stand and no
# face has been chosen since, and otherwise the list holding the config's
# face. A bundled face under font_source = system_fonts is on its bundled
# list, which is where it can be seen chosen.
proc ::rcsettings::ui::form::font_kind {} {
    variable KindPick
    set font [::rcsettings::model::effective screen font_name]
    set source [::rcsettings::model::effective screen font_source]
    if {[llength $KindPick] && [lrange $KindPick 1 2] eq [list $font $source]} {
        return [lindex $KindPick 0]
    }
    set KindPick {}
    return [::rcsettings::model::face_kind $font]
}

# A list's faces, as {key label} pairs. The key is what the file persists and
# the label what the terminal shows for it, which are not the same string for
# the bundled faces (TERMINESS_SCALED prints as "Terminess"). Terminess is on
# both bundled lists, one catalogue row on each: TERMINESS_SCALED on Bitmap,
# TERMINESS on Outline.
proc ::rcsettings::ui::form::font_list {kind} {
    if {$kind eq "system"} {
        return [lmap f [::rcsettings::model::installed] { lrange $f 0 1 }]
    }
    set want [expr {$kind eq "bitmap" ? "true" : "false"}]
    set out {}
    foreach f [::rcsettings::model::fonts] {
        lassign $f key label - low
        if {$low eq $want} { lappend out [list $key $label] }
    }
    return $out
}

# What the Bank font row shows for a face its list does not carry: the face's
# label where anything lists it, else the name the file gives. A name nothing
# lists is what the file says, and the terminal falls back to its default
# face without rewriting the file; showing it is more honest than showing the
# face that will actually be drawn. The screen's Font row shows a face only
# in a list that carries it, and its other menus' boxes stand empty.
proc ::rcsettings::ui::form::face_label {name} {
    foreach list [list [::rcsettings::model::fonts] [::rcsettings::model::installed]] {
        set f [lsearch -inline -index 0 -exact $list $name]
        if {$f ne ""} { return [lindex $f 1] }
    }
    return $name
}

# The menubutton of $id's $kind list, by default the one its radio shows.
proc ::rcsettings::ui::form::font_button {id {kind ""}} {
    variable Rows
    if {$kind eq ""} { set kind [row_kind $id] }
    dict get $Rows $id menus $kind
}

# Fill $id's $kind menu from that list. Each entry is a radiobutton carrying
# its catalogue key on the menu's own variable, which holds the face the file
# names only while this list carries it, so a face is marked in its own list
# and in no other; and the bundled JetBrains Mono and a system install of it,
# which print the same words, are still two keys. A copy torn off the menu is
# a clone Tk keeps in step with it, so a torn-off System menu gains the
# machine's faces once they are read.
proc ::rcsettings::ui::form::fill_font_menu {id kind} {
    variable Rows
    set m [[font_button $id $kind] cget -menu]
    $m delete 0 end
    set names {}
    set labels {}
    foreach pair [font_list $kind] {
        lassign $pair key label
        $m add radiobutton -label $label -value $key \
            -variable ::rcsettings::ui::form::Value($id/$kind) \
            -command [list ::rcsettings::ui::form::on_font $id $kind]
        lappend names $key
        lappend labels $label
    }
    fit_menu $m
    dict set Rows $id lists $kind [list $names $labels]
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
# the Font row's radio. A no-op unless all three hold: nobody has fetched
# yet, the Font row's radio is on System, and the Screen tab, where that row
# is, is the one now showing. The exec is blocking, like every other write
# in this file, so the status line is what tells the user something is
# happening before it lands.
proc ::rcsettings::ui::form::maybe_fetch_system_fonts {tab} {
    variable SystemFontsFetched
    variable SystemFontsFetching
    if {$SystemFontsFetched || $SystemFontsFetching} { return }
    if {[font_kind] ne "system"} { return }
    if {$tab ne "screen"} { return }
    set SystemFontsFetching 1
    say "reading installed fonts…"
    if {[catch {::rcsettings::model::system_fonts} fonts]} {
        say "cannot read installed fonts: $fonts" 1
        set SystemFontsFetching 0
        return
    }
    set SystemFontsFetched 1
    set SystemFontsFetching 0
    update_font_menus
}

# The rows the installed faces reach: the Font row's System list, re-resolved
# against what is now offered, which is how a persisted system face, shown by
# its bare name until the faces are read, gets its entry back; and the size
# row, which offers a system face's strike sizes.
proc ::rcsettings::ui::form::update_font_menus {} {
    variable Rows
    if {[dict exists $Rows screen.font_name]} {
        fill_font_menu screen.font_name system
        refresh_row screen.font_name
    }
    if {[dict exists $Rows general.font_size]} { refresh_row general.font_size }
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
    expr {[::rcsettings::model::is_drawn [::rcsettings::model::chassis]]
        ? "chassis" : "screen"}
}

# A chassis brings its kit, so the chassis row's write moves every chassis row
# and the whole page is repainted after it.
proc ::rcsettings::ui::form::set_value {id value} {
    variable Rows
    set row [dict get $Rows $id]
    if {[dict get $row kind] eq "chassis"} {
        if {[write $id [list ::rcsettings::model::set_chassis $value]]} {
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
    if {[dict get $row kind] eq "size" && [font_kind] eq "bitmap"} {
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
    if {[dict get $row kind] eq "chassis"} {
        if {![::rcsettings::model::pinned chassis name]} { return }
        set_value $id [::rcsettings::model::base chassis name]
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

proc ::rcsettings::ui::form::on_pixel_size {id} {
    variable Repainting
    variable Rows
    if {$Repainting} { return }
    set box [dict get $Rows $id control].px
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

# A Font menu was torn off into $win. At most one such window stays open,
# for the radio closes it when it moves, so this remembers the one.
proc ::rcsettings::ui::form::on_font_torn {menu win} {
    variable TornFont
    set TornFont $win
}

# The Font row's radio moved: it closes the Font menu window torn off from
# the list it was on, shows another list's menu and writes nothing, the face
# on the glass staying until one is chosen from a list. The radio holds the
# list until then.
proc ::rcsettings::ui::form::on_font_kind {id} {
    variable Repainting
    variable TornFont
    variable FontKind
    variable KindPick
    variable Rows
    if {$Repainting} { return }
    if {[info exists TornFont]} {
        catch {destroy $TornFont}
        unset TornFont
    }
    set KindPick [list $FontKind \
        [::rcsettings::model::effective screen font_name] \
        [::rcsettings::model::effective screen font_source]]
    maybe_fetch_system_fonts screen
    refresh_row $id
    if {[dict exists $Rows general.font_size]} { refresh_row general.font_size }
}

proc ::rcsettings::ui::form::on_toggle {id} {
    variable Repainting
    variable Value
    if {$Repainting} { return }
    set_value $id $Value($id)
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

# A face chosen from $id's $kind menu, its radiobutton having put its key in
# the menu's variable already. On the screen's Font row the list it was
# chosen from is written with it, in one write: System is font_source's
# system_fonts and the other two its bundled_fonts; a face from Outline is
# drawn from its outlines and never from the bitmap strikes it embeds,
# outline_only true, and one from Bitmap or System as its file draws it,
# strikes at their own sizes, which are the sizes the System list's size box
# offers. The radio then shows the list the face was chosen from, which a
# torn-off menu can be other than the one it showed.
proc ::rcsettings::ui::form::on_font {id kind} {
    variable Repainting
    variable Rows
    variable Value
    variable KindPick
    if {$Repainting} { return }
    set face $Value($id/$kind)
    if {![dict exists $Rows $id kinds]} {
        set_value $id $face
        return
    }
    set KindPick {}
    write $id [list ::rcsettings::model::set_values screen font_name $face \
        font_source [expr {$kind eq "system" ? "system_fonts" : "bundled_fonts"}] \
        outline_only [expr {$kind eq "outline"}]]
    if {[dict exists $Rows general.font_size]} { refresh_row general.font_size }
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
    variable FontKind
    set row [dict get $Rows $id]
    set table [row_table $row]
    set key [dict get $row key]
    set w [dict get $row control]

    if {[catch {::rcsettings::model::effective $table $key} value]} {
        say "cannot read $table.$key: $value" 1
        return
    }
    set pinned [::rcsettings::model::pinned $table $key]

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
                lassign [::rcsettings::model::face_size \
                    [::rcsettings::model::effective screen font_name]] design - sizes
                set kind [font_kind]
                set readout [dict get $row readout]
                set scale [dict get $row scale]
                pack forget $w.n $w.sys $w.px
                if {$kind eq "bitmap"} {
                    # A size the face is not drawn at is its design size,
                    # which is what the terminal draws.
                    set size [::rcsettings::model::effective screen pixel_size]
                    if {$size ni $sizes} { set size $design }
                    pack $w.px -side left
                    $w.px configure -values $sizes
                    $w.px set $size
                    set Value(screen.pixel_scale) \
                        [::rcsettings::model::effective screen pixel_scale]
                    grid remove $readout
                    grid $scale
                    set pinned [expr {[::rcsettings::model::pinned screen pixel_size]
                        || [::rcsettings::model::pinned screen pixel_scale]}]
                } else {
                    if {$kind eq "system" && [llength $sizes]} {
                        $w.sys configure -values $sizes
                        pack $w.sys -side left
                    } else {
                        pack $w.n -side left
                    }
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
            font {
                # Each menu marks the face, and its box names it, only when
                # its own list carries it. The Bank font row, with one list,
                # names a face it does not carry as face_label says; the
                # Font row leaves the box of every list but the face's own
                # empty, and shows the menu of the list its radio is on.
                set multi [dict exists $row kinds]
                dict for {k button} [dict get $row menus] {
                    lassign [dict get $row lists $k] names labels
                    set i [lsearch -exact $names $value]
                    if {$i >= 0} {
                        set Value($id/$k) $value
                        $button configure -text [lindex $labels $i]
                    } elseif {$multi} {
                        set Value($id/$k) ""
                        $button configure -text ""
                    } else {
                        set Value($id/$k) $value
                        $button configure -text [face_label $value]
                    }
                }
                if {$multi} {
                    set FontKind [row_kind $id]
                    foreach button [dict values [dict get $row menus]] {
                        pack forget $button
                    }
                    pack [font_button $id $FontKind] -fill x
                }
                [dict get $row readout] configure -text ""
            }
            enum - choice - chassis {
                # A name the list does not carry is what the file says, and
                # is shown as it is.
                set i [lsearch -exact [dict get $row names] $value]
                if {$i >= 0} {
                    $w current $i
                } else {
                    $w set $value
                }
                [dict get $row readout] configure -text ""
                if {[dict exists $row about]} {
                    set about [dict get $row about]
                    $about configure -text $value
                    $about.text configure \
                        -text [::rcsettings::model::chassis_description $value]
                }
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
        $w state [expr {[::rcsettings::model::is_drawn [::rcsettings::model::chassis]]
            ? "!disabled" : "disabled"}]
    }
    variable BankFontRows
    if {$id in $BankFontRows} {
        $w state [expr {[::rcsettings::model::is_screen_font [::rcsettings::model::chassis]]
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
    # To the right, the checked screen's picture, or where it has none its
    # description in a frame titled with its name, in a box of the
    # pictures' size whichever it shows, so the rows keep their width as the
    # choice moves.
    variable PictureSize
    lassign $PictureSize w h
    ttk::frame $f.about -width $w -height $h
    pack propagate $f.about 0
    ttk::label $f.about.show -anchor nw
    ttk::labelframe $f.about.box -text ""
    ttk::label $f.about.box.text -wraplength [expr {$w - 24}] \
        -justify left -anchor nw
    pack $f.about.box.text -fill both -expand 1 -padx 6 -pady 4
    grid $f.about -row 0 -column 2 -rowspan [expr {max($row, 1)}] \
        -sticky nw -padx {12 0} -pady 2
    set Picker $f
}

proc ::rcsettings::ui::form::show_picture {} {
    variable Picker
    variable Choice
    if {![winfo exists $Picker.about]} { return }
    set photo [picture [::rcsettings::model::screen_file $Choice]]
    pack forget $Picker.about.show $Picker.about.box
    if {$photo ne ""} {
        $Picker.about.show configure -image $photo
        pack $Picker.about.show -fill both -expand 1
    } else {
        $Picker.about.box configure -text $Choice
        $Picker.about.box.text configure \
            -text [::rcsettings::model::screen_description $Choice]
        pack $Picker.about.box -fill both -expand 1
    }
}

# The photo of screens/<file>.png, read on its first showing, or "" where
# there is no such picture.
proc ::rcsettings::ui::form::picture {file} {
    variable Pictures
    variable Here
    if {$file eq ""} { return "" }
    if {![dict exists $Pictures $file]} {
        set path [file join $Here screens $file.png]
        dict set Pictures $file \
            [expr {[file exists $path] ? [image create photo -file $path] : ""}]
    }
    return [dict get $Pictures $file]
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
    show_picture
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
