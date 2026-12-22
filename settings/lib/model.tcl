# The settings model: the schema the terminal states on one side, the
# user's config file on the other, and the resolution rule from
# docs/config.md between them. A key's value is the file's if the file
# pins it, otherwise the value its table's base gives it (the built-in
# screen `[screen] name` picks, the kit `[chassis] name` picks), otherwise
# the shipped default.
#
# The schema - defaults, built-in screens, chassis kits, enum value lists,
# the bundled font
# catalogue - is asked of the terminal when the window opens: `init` runs
# `robco-term --dump-settings` and reads what it prints, so the terminal's
# Rust source is the only place these values are stated and this window
# cannot hold a copy of them to go stale. The window therefore needs the
# binary present to open, found the way `candidates` below walks. The
# machine's installed faces are the same seam asked later, on the font
# tab, because that answer costs a walk of the platform's font
# directories.
#
# Every write here goes through the machine-write contract
# (docs/config-format.md): re-read the file, edit the one key's bytes,
# atomic_write. The re-read is what keeps the read-modify-write window
# short; there is no lock, and last writer wins.

package require Tcl 9.0

source [file join [file dirname [info script]] tomledit-1.1.tm]

namespace eval ::rcsettings::model {
    namespace export init load path set_path text reload \
        effective effective_raw base base_raw pinned screen_name \
        set_value set_values reset switch_screen chassis set_chassis default_config_path \
        ssh_default ssh_hosts row_spec set_ssh_default add_ssh_host \
        remove_ssh_host set_ssh_host \
        load_schema shipped has_default table_keys screen_names has_screen \
        screen_groups chassis_description is_drawn is_screen_font \
        kit enum enum_names fonts face_size face_kind system_fonts \
        system_fonts_text installed

    # The whole model is one document: the GUI edits a single config
    # file, so there is nothing to instantiate.
    variable Path {}
    variable Text ""

    # The ssh rows are an array of tables, `[[ssh.host]]`, and each row is
    # a diff against `[ssh_host_defaults]` the way a flat table is a diff
    # against its base. These two names are written out often enough
    # below to be worth naming once.
    variable SshRows ssh.host
    variable SshFields {host user port key}

    # ------------------------------------------------------- the schema --
    #
    # What `--dump-settings` prints, in the shapes it prints it. Values are
    # raw TOML text, quoting intact, so an edited value can be formatted
    # after its default's own spelling. `[ssh_host_defaults]` is not a
    # table of the config file: it is what one `[[ssh.host]]` row's fields
    # fall back to. Built-in screens arrive with every field resolved, one
    # row per screen in the dump's own order; the chassis kits likewise, one
    # row per chassis.

    variable Defaults [dict create]
    variable Screens [dict create]
    # The headings the built-in screens are offered under, in order, as
    # flat heading {screen ...} heading {screen ...}: the dump's `[[screen_groups]]`.
    variable Groups {}
    # screen name -> description, from each group's parallel `descriptions`.
    variable Descriptions [dict create]
    # screen name -> its file's name, from each group's parallel `files`.
    variable Files [dict create]
    variable Kits [dict create]
    # The chassis drawn around the tube, each bringing its own frame and
    # bank: the dump's `drawn_chassis`.
    variable DrawnChassis {}
    # The chassis that letter their bank in the screen's own font, with no
    # face of their own to choose: the dump's `screen_font_chassis`.
    variable ScreenFontChassis {}
    # Chassis name -> description.
    variable ChassisDescriptions [dict create]
    variable Values [dict create]
    variable Fonts {}

    # The dump is one ask per process: what the binary states cannot move
    # under a window that is already open.
    variable SchemaLoaded 0

    # The ask itself. `init` runs it, and so does any caller that reads the
    # schema without a config file to open.
    proc load_schema {} {
        variable SchemaLoaded
        if {$SchemaLoaded} { return }
        read_schema [run_dump [locate] --dump-settings]
        set SchemaLoaded 1
        return
    }

    # The parse step alone, so a caller can feed a dump it already holds.
    proc read_schema {text} {
        variable Defaults
        variable Screens
        variable Groups
        variable Descriptions
        variable Files
        variable Kits
        variable DrawnChassis
        variable ScreenFontChassis
        variable ChassisDescriptions
        variable Values
        variable Fonts
        set parsed [::tomledit::parse $text]
        set Defaults [dict create]
        foreach table {general screen chassis ssh ssh_host_defaults critters serial} {
            dict set Defaults $table [dict get $parsed tables $table]
        }
        set Screens [dict create]
        foreach entry [dict get $parsed arrays screen_presets] {
            dict set Screens [::tomledit::plain [dict get $entry name]] $entry
        }
        set Groups {}
        set Descriptions [dict create]
        set Files [dict create]
        foreach entry [dict get $parsed arrays screen_groups] {
            set names [string_array [dict get $entry screens]]
            lappend Groups [::tomledit::plain [dict get $entry name]] $names
            if {[dict exists $entry descriptions]} {
                foreach n $names d [string_array [dict get $entry descriptions]] {
                    dict set Descriptions $n $d
                }
            }
            if {[dict exists $entry files]} {
                foreach n $names f [string_array [dict get $entry files]] {
                    dict set Files $n $f
                }
            }
        }
        set Kits [dict create]
        foreach entry [dict get $parsed arrays chassis_kits] {
            dict set Kits [::tomledit::plain [dict get $entry name]] $entry
        }
        # A dump that does not say reads every chassis as drawn.
        set DrawnChassis [dict keys $Kits]
        if {[dict exists $parsed tables {} drawn_chassis]} {
            set DrawnChassis [string_array [dict get $parsed tables {} drawn_chassis]]
        }
        # A dump that does not say reads no chassis as lettering in the
        # screen's font.
        set ScreenFontChassis {}
        if {[dict exists $parsed tables {} screen_font_chassis]} {
            set ScreenFontChassis [string_array [dict get $parsed tables {} screen_font_chassis]]
        }
        set ChassisDescriptions [dict create]
        if {[dict exists $parsed tables chassis_descriptions]} {
            dict for {name raw} [dict get $parsed tables chassis_descriptions] {
                dict set ChassisDescriptions $name [::tomledit::plain $raw]
            }
        }
        set Values [dict create]
        dict for {name raw} [dict get $parsed tables values] {
            dict set Values $name [string_array $raw]
        }
        set Fonts [font_pairs [dict get $parsed arrays fonts]]
        return
    }

    # The elements of a TOML array of strings, whose raw text the parser
    # has already joined onto one line. Only string arrays appear in
    # `[values]`.
    proc string_array {raw} {
        set out {}
        foreach {- item} [regexp -all -inline {"((?:[^"\\]|\\.)*)"} $raw] {
            lappend out [::tomledit::plain "\"$item\""]
        }
        return $out
    }

    # {catalogue_key display_name pixel_size low_resolution pixel_sizes} per
    # parsed `[[fonts]]` row, for the bundled catalogue and the machine's
    # faces alike. `pixel_sizes`, the sizes a pixel face is drawn at, arrives
    # as the raw text of an integer array.
    proc font_pairs {entries} {
        return [lmap entry $entries {
            list [::tomledit::plain [dict get $entry name]] \
                [::tomledit::plain [dict get $entry text]] \
                [dict get $entry pixel_size] [dict get $entry low_resolution] \
                [expr {[dict exists $entry pixel_sizes]
                    ? [regexp -all -inline {\d+} [dict get $entry pixel_sizes]]
                    : {}}]
        }]
    }

    # The shipped default of table.key, raw. Asking for a key the schema
    # does not carry is a caller's bug and errors by name.
    proc shipped {table key} {
        variable Defaults
        if {![dict exists $Defaults $table $key]} {
            error "no default for $table.$key in the schema"
        }
        return [dict get $Defaults $table $key]
    }

    proc has_default {table key} {
        variable Defaults
        return [dict exists $Defaults $table $key]
    }

    # Declaration order.
    proc table_keys {table} {
        variable Defaults
        if {![dict exists $Defaults $table]} {
            error "no table \"$table\" in the schema"
        }
        return [dict keys [dict get $Defaults $table]]
    }

    # Dump order, which is the order the screen picker offers.
    proc screen_names {} {
        variable Screens
        return [dict keys $Screens]
    }

    # {heading {screen ...}} pairs, in the order the picker offers them.
    proc screen_groups {} {
        variable Groups
        return $Groups
    }

    # What the dump says of a screen, or "" for a name it says nothing of
    # (an older binary's dump carries no descriptions).
    proc screen_description {name} {
        variable Descriptions
        if {[dict exists $Descriptions $name]} { return [dict get $Descriptions $name] }
        return ""
    }

    # The name of the file a screen comes from, which its picture shares,
    # or "" for a name the dump gives none (an older binary's dump).
    proc screen_file {name} {
        variable Files
        if {[dict exists $Files $name]} { return [dict get $Files $name] }
        return ""
    }

    # What the dump says of a Chassis row entry, or "" for one it says nothing
    # of (an older binary's dump carries no descriptions).
    proc chassis_description {name} {
        variable ChassisDescriptions
        if {[dict exists $ChassisDescriptions $name]} {
            return [dict get $ChassisDescriptions $name]
        }
        return ""
    }

    # Whether the chassis `name` letters its bank in the screen's own font,
    # so that the face a kit names is read by nothing.
    proc is_screen_font {name} {
        variable ScreenFontChassis
        return [expr {$name in $ScreenFontChassis}]
    }

    # Whether the chassis `name` is drawn around the tube, with a frame and
    # a bank of its own. One that is not leaves the tube in its own moulding
    # and stands no bank. A name with no kit is read as the terminal reads
    # it, as the default chassis.
    proc is_drawn {name} {
        variable DrawnChassis
        variable Kits
        if {![dict exists $Kits $name]} {
            set name [::tomledit::plain [shipped chassis name]]
        }
        return [expr {$name in $DrawnChassis}]
    }

    proc has_screen {name} {
        variable Screens
        return [dict exists $Screens $name]
    }

    # The chassis table a kit comes with, every key resolved.
    proc kit {name} {
        variable Kits
        if {![dict exists $Kits $name]} {
            error "no chassis kit for \"$name\""
        }
        return [dict get $Kits $name]
    }

    # The bundled catalogue: {catalogue_key display_name pixel_size
    # low_resolution pixel_sizes} per face.
    proc fonts {} {
        variable Fonts
        return $Fonts
    }

    # {pixel_size low_resolution pixel_sizes}. A system face is scalable and
    # drawn at any size; its pixel_sizes are the sizes its bitmap strikes
    # draw it at, known once the machine's faces have been read, and empty
    # before that or for a name nothing lists.
    proc face_size {name} {
        variable Fonts
        variable Installed
        foreach list [list $Fonts $Installed] {
            set f [lsearch -inline -index 0 -exact $list $name]
            if {$f ne ""} { return [lrange $f 2 4] }
        }
        return {32 false {}}
    }

    # Which of the Font row's three lists a face is offered in: `bitmap` for
    # a bundled pixel face, `outline` for a bundled scalable one, `system`
    # for any other name, which is a family off the machine.
    proc face_kind {name} {
        variable Fonts
        set f [lsearch -inline -index 0 -exact $Fonts $name]
        if {$f eq ""} { return system }
        expr {[lindex $f 3] eq "true" ? "bitmap" : "outline"}
    }

    proc enum_names {} {
        variable Values
        return [dict keys $Values]
    }

    proc enum {name} {
        variable Values
        if {![dict exists $Values $name]} {
            error "no value list named \"$name\""
        }
        return [dict get $Values $name]
    }

    # ------------------------------------------- the machine's own faces --
    #
    # The installed system faces are asked of the same binary the schema
    # is, under a flag of their own, because that answer costs a walk of
    # the platform's font directories: the font tab asks for it, and a
    # window the user never takes there does not pay for it. The terminal
    # names itself in ROBCO_SETTINGS_TERMINAL when it opens this window; a
    # hand launch falls back to the sibling binary and then PATH.

    # A binary the suites point this namespace at, so a test can run the
    # real dump and font walk against a build tree. Nothing user-facing
    # sets it.
    variable ForcedBinary ""

    # Windows resolves an executable by extension, so the sibling looked
    # for there is robco-term.exe; nowhere else carries a suffix.
    proc exe_suffix {} {
        return [expr {$::tcl_platform(platform) eq "windows" ? ".exe" : ""}]
    }

    proc candidates {} {
        variable ForcedBinary
        global env
        set out {}
        if {$ForcedBinary ne ""} { lappend out $ForcedBinary }
        if {[info exists ::rcsettings::embedded(terminal)]
            && $::rcsettings::embedded(terminal) ne ""} {
            lappend out $::rcsettings::embedded(terminal)
        }
        if {[info exists env(ROBCO_SETTINGS_TERMINAL)]
            && $env(ROBCO_SETTINGS_TERMINAL) ne ""} {
            lappend out $env(ROBCO_SETTINGS_TERMINAL)
        }
        set exe [info nameofexecutable]
        if {$exe ne ""} {
            lappend out [file join [file dirname $exe] robco-term[exe_suffix]]
        }
        set found [auto_execok robco-term]
        if {$found ne ""} { lappend out [lindex $found 0] }
        return $out
    }

    proc locate {} {
        foreach path [candidates] {
            if {[file executable $path] && ![file isdirectory $path]} {
                return $path
            }
        }
        error [describe_search]
    }

    # The message locate fails with: each arm it names is an arm
    # candidates actually walks, and the tests hold the two together.
    proc describe_search {} {
        return "cannot find the robco-term binary: not named in\
            ROBCO_SETTINGS_TERMINAL, not beside this program\
            (robco-term[exe_suffix]), not on PATH"
    }

    # Run the binary under one flag and hand back its raw stdout. The
    # binary logs to stderr and a log line is not a failure, so stderr
    # goes to a file; only a non-zero exit fails, and then what the
    # binary said is the useful half of the message.
    proc run_dump {path flag} {
        set ch [file tempfile errpath]
        close $ch
        set failed [catch {exec -- $path $flag 2> $errpath} out]
        set said [string trim [::tomledit::read_file $errpath]]
        file delete -- $errpath
        if {$failed} {
            error "running \"$path $flag\" failed: $out\
                [expr {$said eq "" ? "" : "\n$said"}]"
        }
        return $out
    }

    # The machine's faces once read, in the shape `fonts` gives the bundled
    # ones; empty until system_fonts has run.
    variable Installed {}

    # The installed system faces, read off the binary and kept for
    # face_size. An empty machine is a legal answer, not a broken one.
    proc system_fonts {{path ""}} {
        variable Installed
        if {$path eq ""} { set path [locate] }
        set Installed [system_fonts_text [run_dump $path --list-renderable-fonts]]
        return $Installed
    }

    proc installed {} {
        variable Installed
        return $Installed
    }

    # The parse step alone, so tests can feed a canned dump. {name text}
    # pairs, same shape as `fonts`, and an empty list when the array is
    # absent altogether.
    proc system_fonts_text {text} {
        set parsed [::tomledit::parse $text]
        if {![dict exists $parsed arrays fonts]} { return {} }
        return [font_pairs [dict get $parsed arrays fonts]]
    }

    # ------------------------------------------------- the config file --

    proc default_config_path {} {
        global env tcl_platform
        if {$tcl_platform(platform) eq "windows"} {
            if {![info exists env(APPDATA)]} {
                error "APPDATA is not set; cannot locate the config file"
            }
            return [file join $env(APPDATA) robco-term config.toml]
        }
        if {$tcl_platform(os) eq "Darwin"} {
            return [file join $env(HOME) Library "Application Support" \
                robco-term config.toml]
        }
        if {[info exists env(XDG_CONFIG_HOME)] && $env(XDG_CONFIG_HOME) ne ""} {
            return [file join $env(XDG_CONFIG_HOME) robco-term config.toml]
        }
        return [file join $env(HOME) .config robco-term config.toml]
    }

    # An empty $path takes the platform's default location. The schema
    # comes first: without it a window has nothing to resolve the file
    # against, so the binary being absent is a failure to open, not a
    # window with empty pages.
    proc init {{path ""}} {
        variable Path
        load_schema
        if {$path eq ""} { set path [default_config_path] }
        set Path $path
        reload
        return
    }

    proc load {path} {
        variable Path
        set Path $path
        reload
    }

    proc path {} {
        variable Path
        return $Path
    }

    proc set_path {path} {
        variable Path
        set Path $path
        reload
    }

    proc text {} {
        variable Text
        return $Text
    }

    # A missing file is the empty document, per the contract, so this
    # never fails on a fresh install.
    proc reload {} {
        variable Path
        variable Text
        set Text [::tomledit::read_file $Path]
        return $Text
    }

    # What every mutating operation starts from: the file as it stands,
    # refused whole when it carries TOML outside the surgeon's subset
    # (tomledit's unsafe). Reading stays open to any file; only editing
    # is gated, and the refusal names the line so the user can hand-edit.
    proc edit_base {} {
        set text [reload]
        set what [::tomledit::unsafe $text]
        if {$what ne ""} {
            error "this file uses TOML the settings window cannot edit safely ($what); edit it by hand instead"
        }
        return $text
    }

    proc parsed_tables {text} {
        return [dict get [::tomledit::parse $text] tables]
    }

    proc raw_in {text table key} {
        set tables [parsed_tables $text]
        if {[dict exists $tables $table $key]} {
            return [dict get $tables $table $key]
        }
        return {}
    }

    proc pinned {table key} {
        variable Text
        set tables [parsed_tables $Text]
        return [dict exists $tables $table $key]
    }

    # What a table's selector key holds: the file's value if it pins one,
    # else the shipped default's.
    proc selected {table key} {
        variable Text
        set tables [parsed_tables $Text]
        if {[dict exists $tables $table $key]} {
            return [::tomledit::plain [dict get $tables $table $key]]
        }
        return [::tomledit::plain [shipped $table $key]]
    }

    # The built-in screen the `[screen]` table stands on.
    proc screen_name {} {
        return [selected screen name]
    }

    # The raw value a key falls back to when the file does not pin it. A
    # screen key falls back to the named screen's, a chassis key to the
    # kit of the named chassis, and the two never reach into each other. A
    # selector matching nothing built in falls back to the shipped default,
    # which is what the loader does with a name the user made up.
    proc base_raw {table key} {
        variable Screens
        variable Kits
        if {$table eq "screen" && $key ne "name"} {
            set name [screen_name]
            if {[dict exists $Screens $name $key]} {
                return [dict get $Screens $name $key]
            }
        } elseif {$table eq "chassis" && $key ne "name"} {
            set name [selected chassis name]
            if {[dict exists $Kits $name $key]} {
                return [dict get $Kits $name $key]
            }
        }
        return [shipped $table $key]
    }

    proc base {table key} {
        return [::tomledit::plain [base_raw $table $key]]
    }

    proc effective_raw {table key} {
        variable Text
        set tables [parsed_tables $Text]
        if {[dict exists $tables $table $key]} {
            return [dict get $tables $table $key]
        }
        return [base_raw $table $key]
    }

    proc effective {table key} {
        return [::tomledit::plain [effective_raw $table $key]]
    }

    # Two raw values meaning the same setting. Numbers are compared as
    # numbers because the file's spelling of one ("0.90", "1") is the
    # user's and need not match the schema's.
    proc same_value {type a b} {
        if {$type in {int float}} {
            if {[string is double -strict $a] && [string is double -strict $b]} {
                return [expr {double($a) == double($b)}]
            }
        }
        return [string equal $a $b]
    }

    # The minimal edit for setting a key: when the new value is what the
    # key would fall back to anyway, the edit is to remove the key, not to
    # write the value out. $value is a plain Tcl value; it is formatted
    # after the type of the shipped default, which is the only place the
    # key's type is stated.
    proc set_value {table key value} {
        return [set_values $table $key $value]
    }

    # set_value for several keys of one table, landing in one write, so a
    # choice that spans keys reaches the watching terminal whole rather than
    # key by key.
    proc set_values {table args} {
        set text [edit_base]
        foreach {key value} $args {
            set type [::tomledit::type_of [shipped $table $key]]
            set raw [::tomledit::format_value $type $value]
            if {[same_value $type $raw [base_raw $table $key]]} {
                set text [::tomledit::del $text $table.$key]
            } else {
                set text [::tomledit::put $text $table.$key $raw]
            }
        }
        return [commit $text]
    }

    # Unpin a key, letting it fall back to its base. Note that its base is
    # the named screen's or kit's value, not necessarily the shipped default.
    proc reset {table key} {
        set text [::tomledit::del [edit_base] $table.$key]
        return [commit $text]
    }

    # Choosing a screen shows it whole: `[screen]` loses every key this
    # tool knows and the name moves, in one write. The chassis is another
    # choice and is left as it stands.
    proc switch_screen {name} {
        set text [edit_base]
        foreach key [table_keys screen] {
            if {$key eq "name"} { continue }
            set text [::tomledit::del $text screen.$key]
        }
        # The name is edited where it stands. Naming the shipped default is
        # what an absent name already means.
        if {$name eq [::tomledit::plain [shipped screen name]]} {
            set text [::tomledit::del $text screen.name]
        } else {
            set text [::tomledit::put $text screen.name \
                [::tomledit::format_value string $name]]
        }
        return [commit $text]
    }

    # The Chassis row's value: the chassis.
    proc chassis {} {
        return [effective chassis name]
    }

    # Choosing a chassis shows its kit whole: `[chassis]` loses every key
    # this tool knows and the name moves, in one write.
    proc set_chassis {name} {
        set text [edit_base]
        kit $name
        foreach key [table_keys chassis] {
            set text [::tomledit::del $text chassis.$key]
        }
        if {$name ne [::tomledit::plain [shipped chassis name]]} {
            set text [::tomledit::put $text chassis.name \
                [::tomledit::format_value string $name]]
        }
        return [commit $text]
    }

    # ------------------------------------------------------ the ssh rows --
    #
    # Same discipline as the flat tables: read through the file with the
    # schema behind it, write by re-reading and editing the one row's
    # bytes. What differs is that a row can be created and destroyed, and
    # that the `default` key names a row by its destination rather than by
    # position, so the two move together or the check detaches.

    proc default_in {text} {
        set raw [raw_in $text ssh default]
        if {$raw eq ""} {
            set raw [shipped ssh default]
        }
        return [::tomledit::plain $raw]
    }

    # The name of the row a new session starts on, empty for localhost.
    proc ssh_default {} {
        variable Text
        return [default_in $Text]
    }

    proc ssh_field_default {key} {
        return [shipped ssh_host_defaults $key]
    }

    proc hosts_in {text} {
        variable SshRows
        variable SshFields
        set arrays [dict get [::tomledit::parse $text] arrays]
        if {![dict exists $arrays $SshRows]} { return {} }
        set rows {}
        foreach entry [dict get $arrays $SshRows] {
            set row [dict create]
            foreach key $SshFields {
                # A field the row does not carry is not a hole: it is what
                # `[ssh_host_defaults]` gives it, the file being a diff.
                set raw [expr {[dict exists $entry $key]
                    ? [dict get $entry $key] : [ssh_field_default $key]}]
                dict set row $key [::tomledit::plain $raw]
            }
            lappend rows $row
        }
        return $rows
    }

    # Every row in file order, each field resolved. The list's positions
    # are the indices every ssh write below takes.
    proc ssh_hosts {} {
        variable Text
        return [hosts_in $Text]
    }

    # The name `default` gives a resolved row: its destination as `--ssh`
    # spells one, `user@` only where the row names a user and `:port` only
    # where its port is not 22, an address of colons bracketed when a port
    # follows it. The terminal names rows by the same rule (`row_spec` in
    # crates/app/src/ssh.rs), so a check drawn here is the row it dials.
    # A row with no host has no name.
    proc row_spec {row} {
        set host [dict get $row host]
        if {$host eq ""} { return "" }
        set spec ""
        set user [dict get $row user]
        if {$user ne ""} { append spec $user @ }
        set port [dict get $row port]
        if {[string is integer -strict $port] && $port != 22} {
            if {[string first : $host] >= 0} {
                append spec "\[$host\]:$port"
            } else {
                append spec $host:$port
            }
        } else {
            append spec $host
        }
        return $spec
    }

    # Empty means localhost, and the minimal edit for it is to remove the
    # key rather than to write the empty string the key already defaults to.
    proc write_ssh_default {text value} {
        variable SshRows
        if {$value eq ""} {
            return [::tomledit::del $text ssh.default]
        }
        set text [::tomledit::ensure_table $text ssh $SshRows]
        return [::tomledit::put $text ssh.default \
            [::tomledit::format_value string $value]]
    }

    proc set_ssh_default {value} {
        return [commit [write_ssh_default [edit_base] $value]]
    }

    # A new row is written with its `host` alone. Every other field is what
    # `[ssh_host_defaults]` gives it, and a writer does not fill in keys at
    # their default.
    proc add_ssh_host {} {
        variable SshRows
        set text [::tomledit::add [edit_base] $SshRows \
            [list host [::tomledit::format_value string ""]]]
        return [commit $text]
    }

    # The row goes, and the check goes with it when nothing left answers to
    # its name: a `default` naming no row reads as localhost anyway, and
    # leaving it would put the check back on a row the user deleted the
    # moment another row took that name.
    proc remove_ssh_host {index} {
        variable SshRows
        set text [edit_base]
        set gone [lindex [hosts_in $text] $index]
        set text [::tomledit::del $text "$SshRows\[$index\]"]
        set name [expr {$gone eq "" ? "" : [row_spec $gone]}]
        if {$name ne "" && $name eq [default_in $text]} {
            set survives 0
            foreach row [hosts_in $text] {
                if {[row_spec $row] eq $name} { set survives 1 }
            }
            if {!$survives} { set text [write_ssh_default $text ""] }
        }
        return [commit $text]
    }

    # One field of one row. $value is a plain Tcl value, formatted after
    # the type `[ssh_host_defaults]` gives the key.
    proc set_ssh_host {index key value} {
        variable SshRows
        set text [edit_base]
        set rows [hosts_in $text]
        if {![string is integer -strict $index] || $index < 0
            || $index >= [llength $rows]} {
            error "no ssh host row at index $index"
        }
        set was [row_spec [lindex $rows $index]]
        set fallback [ssh_field_default $key]
        set type [::tomledit::type_of $fallback]
        set raw [::tomledit::format_value $type $value]
        # A row has no name without its `host`, so it is written even when
        # it holds the default's own empty value.
        # Every other field equal to the default is removed instead, which
        # is the minimal edit for it.
        if {$key ne "host" && [same_value $type $raw $fallback]} {
            set text [::tomledit::del $text "$SshRows\[$index\].$key"]
        } else {
            set text [::tomledit::put $text "$SshRows\[$index\].$key" $raw]
        }
        # Editing the checked row's host, user or port renames it, and the
        # check moves in the same act. A `default` left naming the old
        # destination would silently detach.
        if {$was ne "" && $was eq [default_in $text]} {
            set now [row_spec [lindex [hosts_in $text] $index]]
            if {$now ne $was} { set text [write_ssh_default $text $now] }
        }
        return [commit $text]
    }

    proc commit {text} {
        variable Path
        variable Text
        ::tomledit::atomic_write $Path $text
        set Text $text
        return $text
    }
}
