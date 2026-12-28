# ::rcsettings::ui::app - the window, and the two things it owns that no row
# does: the snapshot Revert restores, and the watch on the file the rows are
# not the only writer of.
#
# There is no Apply button because there is nothing to apply: every row has
# already written, and the terminal has already redrawn. So the window closes
# with Close, as a window that applies at once does, and Revert puts back the
# bytes the file had when this window opened, leaving the window open. The
# snapshot is taken as bytes rather than as settings, so restoring it returns
# the user's comments, key order and spacing along with their values, and an
# absent file is restored by deleting the one this window created.
#
# The file is also editable by hand and by the terminal itself while this
# window is open, so the window re-reads on regaining focus. Focus is the
# cheapest moment that is always after the other writer finished: a poll would
# have to run forever to catch an edit nobody is about to look at.

package require Tcl 9
package require Tk

namespace eval ::rcsettings::ui::app {
    namespace export start

    # The config file exactly as this window found it, and whether it was
    # there at all. Revert restores both.
    variable Snapshot ""
    variable Existed 0
    # mtime and size of the file at the last read this window knows about.
    # Size joins mtime because mtime has one-second resolution on most
    # filesystems and a hand edit landing in the same second as ours would
    # otherwise be invisible.
    variable Stamp ""
    # The after token of the transient status message, so a second message
    # does not get wiped by the first one's expiry.
    variable StatusAfter ""
    variable Status ""
}

proc ::rcsettings::ui::app::start {{fontOnly 0}} {
    # Nothing is drawn until the model is up: a window that appeared and then
    # replaced itself with an error about an unreadable file would be worse
    # than the error alone.
    wm withdraw .
    styles

    # Shown and recorded rather than only shown: the window is withdrawn at
    # this point, and a message box that cannot be drawn - a display that
    # went away, an image whose Tk failed to load - would otherwise take
    # the reason with it.
    # The schema is the terminal's to state, so a window with no terminal
    # to ask has nothing to show and says so by name rather than opening
    # empty pages.
    if {[catch {::rcsettings::model::load_schema} err]} {
        ::rcsettings::diag::fatal \
            "Cannot find the RobCo Terminal program." $err
    }
    if {[catch {::rcsettings::model::init} err]} {
        ::rcsettings::diag::fatal \
            "Cannot read the configuration file." $err
    }

    if {$fontOnly} {
        ::rcsettings::ui::form::init ::rcsettings::ui::app::font_status {}
        set win [font_menu]
        bind $win <Destroy> [format {if {"%%W" eq "%s"} {exit}} $win]
        return
    }
    snapshot
    build
    note_stamp
    wm deiconify .
}

proc ::rcsettings::ui::app::font_menu {} {
    ::rcsettings::ui::form::page [ttk::frame .hidden] screen
    ::rcsettings::ui::form::maybe_fetch_system_fonts screen
    set button [::rcsettings::ui::form::font_button screen.font_name]
    set menu [$button cget -menu]
    if {[tk windowingsystem] eq "aqua"} {
        # Aqua has no tear-offs. Invoke the same entries from a floating list.
        set win [toplevel .fonts]
        wm title $win Font
        listbox $win.list -width 0 -height 20 -exportselection 0
        ttk::scrollbar $win.scroll -command [list $win.list yview]
        $win.list configure -yscrollcommand [list $win.scroll set]
        pack $win.scroll -side right -fill y
        pack $win.list -expand 1 -fill both
        for {set i 0} {$i <= [$menu index end]} {incr i} {
            $win.list insert end [$menu entrycget $i -label]
            if {[$menu entrycget $i -value] eq [::rcsettings::model::effective screen font_name]} {
                $win.list selection set $i
                $win.list see $i
            }
        }
        bind $win.list <<ListboxSelect>> [format {if {[%%W curselection] ne ""} {%s invoke [%%W curselection]}} $menu]
    } else {
        set win [tk::TearOffMenu $menu {*}[winfo pointerxy .]]
        wm transient $win {}
        wm deiconify $win
    }
    bind $win <Escape> {exit}
    bind $win <Control-Shift-greater> {exit}
    bind $win <Control-Shift-period> {exit}
    return $win
}

proc ::rcsettings::ui::app::font_status {message error} {
    if {$error} { tk_messageBox -icon error -message $message }
}

# The two styles this window needs for function, on the platform's own ttk
# theme: this window has no business theming itself when the terminal's own
# glass is what the user chose.
proc ::rcsettings::ui::app::styles {} {
    # The root is a plain Tk widget and does not follow ttk's background, so
    # it is told what the theme's own frames use.
    . configure -background [ttk::style lookup TFrame -background]
    # An error on the status line has to be readable as an error without the
    # message being read, so it is the one thing here that carries a colour.
    ttk::style configure StatusError.TLabel -foreground #b00020
    ::rcsettings::ui::form::styles
}

# The bytes Revert puts back, and whether there were any.
proc ::rcsettings::ui::app::snapshot {} {
    variable Snapshot
    variable Existed
    set path [::rcsettings::model::path]
    set Existed [file exists $path]
    set Snapshot [::tomledit::read_file $path]
}

proc ::rcsettings::ui::app::build {} {
    variable Status
    wm title . "RobCo Terminal Settings"
    # The window manager's close button keeps what has been written, because
    # every change is already on the glass and closing the window is not the
    # gesture that means "undo the afternoon".
    wm protocol . WM_DELETE_WINDOW [list ::rcsettings::ui::app::close_window]

    # The status line is built before the pages, because building a page
    # repaints its rows and a row that cannot be read reports through here.
    set Status .status
    # The width is asked for in characters rather than left to the text: the
    # line is empty at rest and its messages differ in length, and a label
    # that sized itself to each one would move the window's edge every time
    # something was said. Characters rather than pixels, so the reservation
    # follows the font at any scaling.
    ttk::label $Status -anchor w -width 40 -padding {8 3}
    ttk::separator .sep -orient horizontal
    ttk::frame .buttons -padding {10 8}
    ttk::button .buttons.revert -text "Revert" \
        -command [list ::rcsettings::ui::app::revert]
    ttk::button .buttons.close -text "Close" \
        -command [list ::rcsettings::ui::app::close_window]
    pack .buttons.close -side right
    pack .buttons.revert -side right -padx {0 8}

    ::rcsettings::ui::form::init \
        [list ::rcsettings::ui::app::say] [list ::rcsettings::ui::app::wrote]
    ::rcsettings::ui::ssh_page::init \
        [list ::rcsettings::ui::app::say] [list ::rcsettings::ui::app::wrote]

    ttk::notebook .nb -padding {8 8 8 0}
    foreach {tab title} {
        screen Screen chassis Chassis window Window channels {New channels}
        critters Critters serial {Serial line}
    } {
        .nb add [::rcsettings::ui::form::page .nb $tab] -text $title
    }

    # Landing on Screen is one of the three gates the system font
    # fetch is behind, so every tab change is a chance for it to run; the
    # proc itself is the one that decides whether the other two gates hold.
    bind .nb <<NotebookTabChanged>> [list ::rcsettings::ui::app::on_tab_changed]

    grid .nb      -row 0 -column 0 -sticky nsew
    grid .sep     -row 1 -column 0 -sticky ew
    grid .buttons -row 2 -column 0 -sticky ew
    grid $Status  -row 3 -column 0 -sticky ew
    grid columnconfigure . 0 -weight 1
    grid rowconfigure    . 0 -weight 1

    rest
    update_revert
    bind . <FocusIn> [list ::rcsettings::ui::app::on_focus %W]
    bind . <Escape> [list ::rcsettings::ui::app::close_window]
}

# The tab a page's own widget path names.
proc ::rcsettings::ui::app::current_tab {} {
    set w [.nb select]
    regsub {^\.nb\.page_} $w {} tab
    return $tab
}

proc ::rcsettings::ui::app::on_tab_changed {} {
    ::rcsettings::ui::form::maybe_fetch_system_fonts [current_tab]
}

# ------------------------------------------------------------ status line --

# The resting state, which is silence. Everything this line says is something
# that has just happened, so a line with nothing on it is a window with
# nothing to report rather than a window that has stopped saying it.
proc ::rcsettings::ui::app::rest {} {
    variable Status
    variable StatusAfter
    if {$StatusAfter ne ""} { after cancel $StatusAfter; set StatusAfter "" }
    $Status configure -style "" -text ""
}

proc ::rcsettings::ui::app::say {msg {isError 0}} {
    variable Status
    variable StatusAfter
    if {$Status eq "" || ![winfo exists $Status]} { return }
    if {$StatusAfter ne ""} { after cancel $StatusAfter }
    $Status configure -text $msg \
        -style [expr {$isError ? "StatusError.TLabel" : ""}]
    # An error stands until something else happens; a report of a write that
    # worked is not worth reading twice and clears itself.
    set StatusAfter [expr {$isError ? "" \
        : [after 4000 [list ::rcsettings::ui::app::rest]]}]
}

# ------------------------------------------------- the file's other writers --

proc ::rcsettings::ui::app::stamp {} {
    set path [::rcsettings::model::path]
    if {![file exists $path]} { return "absent" }
    return [list [file mtime $path] [file size $path]]
}

# Called by the form after every write it lands, so this window's own edit is
# not read back as somebody else's.
proc ::rcsettings::ui::app::wrote {} {
    note_stamp
    update_revert
}

# Whether the file still holds what the window opened on.
proc ::rcsettings::ui::app::as_opened {} {
    variable Snapshot
    variable Existed
    set path [::rcsettings::model::path]
    if {!$Existed} { return [expr {![file exists $path]}] }
    expr {[file exists $path] && [::tomledit::read_file $path] eq $Snapshot}
}

# Revert has something to do only once the file has moved.
proc ::rcsettings::ui::app::update_revert {} {
    if {![winfo exists .buttons.revert]} { return }
    .buttons.revert state [expr {[as_opened] ? "disabled" : "!disabled"}]
}

proc ::rcsettings::ui::app::note_stamp {} {
    variable Stamp
    set Stamp [stamp]
}

# The toplevel regaining focus. The binding fires for descendants too as focus
# moves between the rows, and re-reading the file on every combobox close
# would be work for nothing, so only the toplevel's own event counts.
proc ::rcsettings::ui::app::on_focus {w} {
    variable Stamp
    if {$w ne "."} { return }
    set now [stamp]
    if {$now eq $Stamp} { return }
    set Stamp $now
    # The model reads the file; a file that no longer parses the way this
    # tool reads it leaves the last good view standing rather than blanking
    # the form, which is the same choice the terminal makes on a bad parse.
    if {[catch {::rcsettings::model::reload} err]} {
        say "cannot read [::rcsettings::model::path]: $err" 1
        return
    }
    ::rcsettings::ui::form::refresh_all
    ::rcsettings::ui::ssh_page::refresh
    update_revert
    say "reloaded: the file changed outside this window"
}

# ---------------------------------------------------------------- the exits --

# A typed number is written on focus-out, so focus moves before the window goes.
proc ::rcsettings::ui::app::close_window {} {
    focus .
    update
    ::rcsettings::ui::form::flush_pending
    destroy .
    exit 0
}

# Put back the bytes the window opened on. A file that did not exist is
# restored by deleting it, not by writing an empty one: the contract says an
# absent file and an empty file mean the same settings, but only the absent
# one is what the user had. The directory this window may have created is
# left standing, the terminal making it itself in any case.
proc ::rcsettings::ui::app::revert {} {
    variable Snapshot
    variable Existed
    set path [::rcsettings::model::path]
    if {[catch {
        if {$Existed} {
            ::tomledit::atomic_write $path $Snapshot
        } elseif {[file exists $path]} {
            file delete -- $path
        }
        ::rcsettings::model::reload
    } err]} {
        say "cannot restore $path: $err" 1
        return
    }
    note_stamp
    ::rcsettings::ui::form::refresh_all
    ::rcsettings::ui::ssh_page::refresh
    update_revert
    say "reverted to the file as it was when this window opened"
}
