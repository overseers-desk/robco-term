//! What fills a window-host window: the wgpu surface, the rio-vt session
//! behind it, and the input path in front of it.
//!
//! Two events change the grid, and only one of them is a resize.
//! `Resized` moves the window's pixels; `ScaleFactorChanged` moves the
//! *cell* while the window's logical size stays put. Both end at
//! `sync_geometry`, which recomputes the grid from the well and
//! applies it to the session, so neither can be handled correctly and
//! the other forgotten.
//!
//! The event loop itself is [`crate::window_host`]'s, not this module's: the
//! PTY is not a winit event source, so [`TerminalSurface::tick`] asks
//! the window host to wake it again through [`Tick::wake_at`] rather than
//! spinning a loop of its own.
//!
//! Two paths through this module put several separately-tested pieces in a
//! fixed order, and neither order is a matter of taste. The first is the
//! redraw ([`Glass`]):
//!
//! 1. the settings snapshot reaches the chain, which decides for itself
//!    whether that is a uniform push or a rebuild;
//! 2. the renderer syncs from the session, which is where rio-vt's damage
//!    turns into instance-buffer writes;
//! 3. the clock ticks, once, and the degauss hook is sampled off the same
//!    instant;
//! 4. `Params::build` turns settings plus geometry plus that instant into
//!    uniforms, and the chain takes them;
//! 5. one encoder records the grid into the offscreen target, then the chain
//!    from that target into the screen well's rectangle of the swapchain view,
//!    then the bank column's casting over what the chain left of the rest;
//! 6. present.
//!
//! Nothing between steps 3 and 6 reads a clock again: a frame drawn on two
//! instants fades the burn-in ghost by one of them and animates by the other.
//!
//! The chrome comes last and not first because the chain's own last pass
//! clears the whole image before it draws its rectangle of it; [`crate::chrome`]
//! says more, and it is the reason the casting is composited over the finished
//! frame rather than run as a chain of its own into the same view.
//!
//! # Where the window ends and the well begins
//!
//! With a chassis drawn the window is two rectangles, not one
//! (`chassis::WindowLayout`): a bank column at the left and the screen well to
//! its right. Everything that used to mean "the window" means the *well* here:
//! the surface's [`Well`], the grid the session is resized to, the
//! offscreen target, the chain's geometry and every uniform normalised by
//! `normalizedScreenScale`. The window's own size survives as
//! `window_size`, and only two things read it: the swapchain, which is the
//! whole window, and the arithmetic that divides the two.
//!
//! A surface with no chassis (every headless one, and any window whose
//! profile names an OSD chassis) has a bank of no width, so the well *is* the
//! window and none of the above is visible.
//!
//! The second path is the pointer:
//!
//! 0. the seam gets first refusal: a press, a drag or a hover on the ten pixels
//!    where the bank's plastic meets the glass is the chassis's
//!    (`chassis::seam`), and never also the grid's;
//! 1. every pointer position that is the grid's is measured from the well's
//!    left edge and goes through [`term::distortion`] first: the click
//!    landed on the bent glass, so it is pushed back through the warp
//!    before it is anything else;
//! 2. the viewport maps the corrected point to an *absolute* grid
//!    cell, which is the coordinate [`term::selection`] works in;
//! 3. [`term::pointer`] decides what the event means (mark the screen,
//!    report to the program, or paste), because that depends on terminal
//!    state (mouse reporting), not on the window;
//! 4. only then does anything happen: a selection, a
//!    [`crate::mouse`]-encoded report down the PTY, or a
//!    [`crate::clipboard`] copy.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use config::{Config, CritterSettings, CritterTiming};
use critters::{Critters, Reflection};
use crt::{Chain, Degauss, Geometry, Pacing, Params};
use term::distortion;
use term::fonts::sizing::SizingRequest;
use term::hotspots::UrlFilterChain;
use term::rio_vt::clipboard::Clipboard;
use term::rio_vt::crosswords::grid::Dimensions;
use term::rio_vt::crosswords::pos::Side;
use term::rio_vt::crosswords::Mode;
use term::selection::{Gesture, Kind, MarkedRange, SelectionModel};
use ssh_link::{AskDesk, Link};
use term::{
    CellSize, ChannelSession, ControlModeTap, FontContext, FontEntry, GridRenderer,
    ResolvedFont, Scheme, Session, SessionConfig, Target,
    TermSize, Well,
};
use tmux_cc::SessionId;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{Ime, MouseButton, MouseScrollDelta};
use winit::event_loop::EventLoopProxy;
use winit::keyboard::ModifiersState;
use winit::window::{CursorIcon, Window};

use crate::bank::BankPager;
use crate::channels::{BankId, Channels, Close, Manager};
use crate::chord::ChordInput;
use crate::chrome::Chrome;
use crate::frame_stats::Mark;
use crate::gpu::Gpu;
use crate::opener::Opener;
use crate::overlay::GridSize;
use crate::settings::{self, SettingsHandle};
use crate::window_host::{WindowHostEvent, Surface, Tick};
use crate::ssh::SshRequest;
use crate::tmux::Gateway;
use crate::window::keys::{chord_key, key_text, modifiers_from};
use crate::{clipboard, paths};

mod bank;
mod keys;
mod osd;
mod picker;
mod pointer;
mod prompt;
mod seam;
mod standing;
mod ssh;
mod tmux;

/// Re-exported from where it was defined until the module split, because
/// [`TerminalSurface::ime_state`] answers with one and that is the name every
/// caller reaches it by.
pub use crate::ime::ImeState;

/// How often the loop wakes to drain the PTY when nothing else is
/// happening. ~125 Hz: comfortably below a frame at 60 Hz, so output
/// never waits a frame longer than it has to, and cheap enough to idle
/// on.
const POLL_INTERVAL: Duration = Duration::from_millis(8);

/// How long a local channel that has sent no title goes between lookups of
/// the program in its foreground when it prints nothing: `sleep 30` runs
/// silent, and its slot names it within a second.
pub(crate) const PROGRAM_IDLE: Duration = Duration::from_secs(1);

/// How soon a channel that is printing is looked up again. A program
/// starting or ending nearly always prints (a full-screen one draws, the
/// shell's prompt comes back), so output is the prompt to look; the floor
/// keeps a flood or fast typing from asking more than a few times a second.
const PROGRAM_BUSY: Duration = Duration::from_millis(250);

/// One frame at 60 Hz, the rate `general.effects_frame_skip` counts in.
///
/// Every shader in the chain reads `time`, and it is republished only every
/// `effectsFrameSkip`th frame rather than continuously, so that division is
/// what the CRT actually animates at: 20 Hz at the shipped skip of 3.
/// Nothing here is vsync-paced -- the event loop is a timer, not a frame
/// callback -- so 60 Hz is assumed and the skip multiplies it. If a real
/// display session (R2) says the assumption costs anything, the fix is to
/// measure the present interval and divide that, not to change what the
/// setting means.
pub const EFFECTS_BASE_FRAME: Duration = Duration::from_micros(16_667);

/// How long the glass goes untouched before it counts as unattended.
///
/// Not a setting: what happens either side of it is one behaviour, and a
/// knob for one behaviour is more than the behaviour is worth. Five minutes
/// because the hand leaves the keys long before the eyes leave the screen:
/// a page of output being read is a terminal in use.
const UNATTENDED_AFTER: Duration = Duration::from_secs(300);

/// Keep drawing after output or scrolling until even a white pixel left
/// behind on black has faded. Count the steps actually sent to the shader:
/// the decay clock clamps long gaps, and the freshness mask protects the
/// previous image on the frame that first replaces it.
#[derive(Default)]
struct PhosphorFade {
    view: Option<(u64, i32, i32)>,
    output: bool,
    suspended: bool,
    remaining: f32,
}

impl PhosphorFade {
    fn needs_frame(&self) -> bool {
        !self.suspended && self.remaining > 0.0
    }

    fn presented(&mut self, view: (u64, i32, i32), burn_in: f64, decay: f32) {
        let moved = self.view.replace(view).is_some_and(|old| old != view);
        self.remaining = if burn_in <= 0.0 {
            0.0
        } else if moved || self.output {
            1.0
        } else {
            (self.remaining - decay).max(0.0)
        };
        self.output = false;
        self.suspended = false;
    }
}

/// What the badge says when a PTY channel's write queue sheds: the child this
/// program spawned has stopped reading its tty and the keystrokes aimed at it
/// are being thrown away. See [`TerminalSurface::watch_the_write_queues`] for
/// why the wording is this short.
pub const SHED_PTY: &str = "input dropped";

/// The same, for the queue on the way to a tmux server: the tmux server is
/// not reading its control wire, so what is being dropped is `send-keys`.
pub const SHED_TMUX: &str = "tmux input dropped";

/// The same, for an SSH channel's wire: the network or the remote program
/// has stopped taking bytes, which is a different remedy from either of the
/// two above.
pub const SHED_SSH: &str = "ssh input dropped";
/// A key asked for a shell and none could be started; the log has the why.
pub const NO_SHELL: &str = "could not start a shell";

/// What a press on a band says: the key that lets the bank go, on a tmux bank
/// and on an SSH bank. The chord is Cmd on macOS, as for every chord key.
#[cfg(not(target_os = "macos"))]
pub const BAND_DETACH: &str = "detach: Alt+Shift+D";
#[cfg(not(target_os = "macos"))]
pub const BAND_DISCONNECT: &str = "disconnect: Alt+Shift+D";
#[cfg(target_os = "macos")]
pub const BAND_DETACH: &str = "detach: Cmd+Shift+D";
#[cfg(target_os = "macos")]
pub const BAND_DISCONNECT: &str = "disconnect: Cmd+Shift+D";

/// What stands on the glass when the air is on a bank with no open row: what
/// the dark screen is, and the one thing to do about it. No timer.
pub const NO_SIGNAL: [&str; 2] = ["no channel on this bank", "Ctrl+Shift+T starts one"];

/// The chain's geometry, from a physical render target and the window it is
/// drawn in. The arithmetic of [`Glass::geometry`], with nothing in it that
/// needs a device, so the unit conversion can be measured without one.
///
/// `drawn_height` is the height the face is drawn at, in device pixels: the
/// raster size times the magnification. Over the display's scale it is the
/// type size, which `general.font_size` is for a scalable face only.
fn chain_geometry(
    target_size: (u32, u32),
    integer_scale: u32,
    drawn_height: u32,
    cfg: &Config,
    scale_factor: f64,
) -> Geometry {
    let scale = integer_scale.max(1) as f32;
    let (width, height) = (target_size.0 as f32, target_size.1 as f32);
    let ratio = if scale_factor > 0.0 {
        scale_factor as f32
    } else {
        1.0
    };
    let font_width = cfg.screen.font_width.max(0.01) as f32;
    Geometry {
        output_width: width / ratio,
        output_height: height / ratio,
        virtual_width: (width / (scale * font_width)).floor().max(1.0),
        virtual_height: (height / scale).floor().max(1.0),
        total_font_scaling: drawn_height as f32 / ratio / crt::params::REFERENCE_FONT_SIZE,
        device_pixel_ratio: ratio,
    }
}

/// The catalogue entry `screen.font_name` names, looked up in the catalogue
/// `screen.font_source` selects, or the shipped default if it names nothing
/// there.
///
/// Two ways to name nothing, and both end here rather than in a refusal to
/// draw: a hand-edited config, and a profile still carrying a system face's
/// name after its source went back to the bundled faces. The second is the
/// migration, and it is a warning and a legible font rather than a scan --
/// the whole point of the source key is that a bundled profile does not
/// enumerate the machine to find out what it is missing.
fn font_entry(cfg: &Config) -> &'static FontEntry {
    // `--font` outranks the profile until the config's font changes. The
    // machine's catalogue is searched rather than the one the profile
    // selects, because it holds the bundled faces as well, so one flag
    // takes either kind of name. A name that is in neither falls through to
    // the profile's own answer below, with the family said out loud: a
    // misspelt flag that silently drew the default font would be a run
    // whose picture disagrees with the command that asked for it.
    if let Some(name) = font_override(cfg) {
        match term::font_by_name(name, term::FontSource::System) {
            Some(entry) => return entry,
            None => log::error!("--font {name:?}: no such family on this machine"),
        }
    }
    let source = chassis::font_source(cfg);
    if let Some(entry) = term::font_by_name(&cfg.screen.font_name, source) {
        return entry;
    }
    // The settings window lists the machine's fonts by running
    // `--list-renderable-fonts`, a process of its own, so it can offer a
    // family installed after this process read them. One more read finds it.
    if source == term::FontSource::System {
        term::fonts::rescan_system_fonts();
        if let Some(entry) = term::font_by_name(&cfg.screen.font_name, source) {
            return entry;
        }
    }
    log::warn!(
        "the font {:?} is not in the {source:?} catalogue; \
         falling back to the shipped default",
        cfg.screen.font_name,
    );
    term::font_by_name(
        &Config::default().screen.font_name,
        term::FontSource::Bundled,
    )
    .expect("the bundled catalogue always contains the default font")
}

/// The family `--font` named, and the config's own font when the process
/// started.
///
/// A `OnceLock` above the windows rather than a field on one: the flag is the
/// process's, every window this process opens draws in it, and a window
/// opened by a later `--new-window` handoff would have no argument list of
/// its own to read it from.
static FONT_OVERRIDE: std::sync::OnceLock<Option<(String, String)>> = std::sync::OnceLock::new();

/// Set once the config's font moves away from the one the process started
/// with: a font chosen later, in the settings window or the file, is the
/// latest word and stands over the flag for the rest of the run.
static FONT_OVERRIDE_RELEASED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Record what `--font` named, beside the config font it stands over. The
/// first call wins, which is the one the command line makes before any
/// window exists.
pub fn set_font_override(family: Option<String>, config_font: &str) {
    let _ = FONT_OVERRIDE.set(family.map(|f| (f, config_font.to_string())));
}

fn font_override(cfg: &Config) -> Option<&'static str> {
    use std::sync::atomic::Ordering;
    let (family, launched_with) = FONT_OVERRIDE.get()?.as_ref()?;
    if FONT_OVERRIDE_RELEASED.load(Ordering::Relaxed) {
        return None;
    }
    if cfg.screen.font_name != *launched_with {
        FONT_OVERRIDE_RELEASED.store(true, Ordering::Relaxed);
        return None;
    }
    Some(family)
}

/// What a channel slot holds in this binary: a PTY session carrying the
/// tmux-detecting tap, or a tmux pane's screen the gateway feeds.
pub type AppSession = ChannelSession<ControlModeTap>;

/// Start a channel's session, or log why not. A window that cannot start a
/// second shell keeps the first one and its picture; refusing the slot is the
/// whole of the failure, which is why [`Channels`] takes a closure that may
/// answer `None` rather than a session.
fn spawn(config: &SessionConfig, size: term::TermSize) -> Option<AppSession> {
    match Session::spawn(config, size, ControlModeTap::default()) {
        Ok(s) => Some(ChannelSession::Pty(s)),
        Err(e) => {
            log::error!("could not start a session: {e}");
            None
        }
    }
}

/// [`spawn`] for a key's answer: a refusal is noted in `refused` for the
/// caller to say on the glass ([`NO_SHELL`]) once the model has let go of
/// the closure that asked.
fn spawn_or_note(config: &SessionConfig, size: term::TermSize, refused: &mut bool) -> Option<AppSession> {
    let session = spawn(config, size);
    *refused |= session.is_none();
    session
}

/// The sizing knobs, as this window's settings and monitor set them.
fn sizing_request(cfg: &Config, scale_factor: f64) -> SizingRequest {
    SizingRequest {
        font_size: cfg.general.font_size,
        pixel_size: cfg.screen.pixel_size,
        pixel_scale: cfg.screen.pixel_scale,
        outline_only: cfg.screen.outline_only,
        line_spacing: cfg.screen.line_spacing,
        font_width: cfg.screen.font_width,
        device_pixel_ratio: scale_factor,
    }
}

type SidebarFont = (&'static FontEntry, ResolvedFont);

fn sidebar_font(cfg: &Config, scale_factor: f64) -> Option<SidebarFont> {
    if cfg.chassis.name != config::ChassisName::Sidebar || cfg.chassis.bank_font_name == "screen" {
        return None;
    }
    let entry = term::font_by_name(&cfg.chassis.bank_font_name, chassis::font_source(cfg))?;
    Some((entry, term::resolve(entry, &sizing_request(cfg, scale_factor))))
}

fn sidebar_cell((entry, resolved): &SidebarFont) -> (u32, u32) {
    let cell = FontContext::new(entry).cell_metrics(resolved);
    (cell.width * resolved.integer_scale, cell.height * resolved.integer_scale)
}

/// The well's floor for a profile, in physical pixels: what a window drawn
/// under `cfg` at `scale_factor` will answer from
/// [`crate::window_host::Surface::well_minimum`], measured before there is a window
/// to ask.
///
/// The window host opens its first window at least this big, because a window is
/// mapped at the size it was created with: a floor found afterwards can only
/// be applied as a resize the user watches happen.
pub fn well_minimum_for(cfg: &Config, scale_factor: f64) -> (u32, u32) {
    let entry = font_entry(cfg);
    let request = sizing_request(cfg, scale_factor);
    let resolved = term::resolve(entry, &request);
    let cell = logical_cell(
        FontContext::new(entry).cell_metrics(&resolved),
        &resolved,
        scale_factor,
    );
    let mut well = Well::new(0, 0, scale_factor, cell);
    well.margin = settings::distortion_margin(cfg);
    well.aside_cols = standing::glass_columns_for(cfg);
    well.aside_cell = sidebar_font(cfg, scale_factor).as_ref().map(sidebar_cell);
    well.minimum(|at| settings::frame_size(cfg, at))
}

/// The bank a window `width` by `height` logical pixels opens with under
/// `cfg`, before there is a surface to ask: its width and its least, both
/// zero where nothing stands beside the glass.
pub fn opening_bank(cfg: &Config, width: f64, height: f64) -> (u32, u32) {
    standing::for_config(cfg, width, height).opening_bank()
}

/// The well's floor, given in physical pixels, in the logical pixels the
/// chassis is laid out in at `scale_factor`.
///
/// The floor is whole physical pixels (`Well::minimum`),
/// so the conversion rounds up: a well half a physical pixel short of the
/// grid is a well short of the grid. This is the seam's copy of the rule;
/// the window's own minimum-size hint takes the physical number as it
/// stands, through [`crate::window_host::Surface::well_minimum`].
fn logical_well_minimum((width, height): (u32, u32), scale_factor: f64) -> (i32, i32) {
    let scale = scale_factor.max(f64::EPSILON);
    (
        (f64::from(width) / scale).ceil() as i32,
        (f64::from(height) / scale).ceil() as i32,
    )
}

/// The colours the grid is drawn in, before the chain's last pass.
///
/// Ink on paper ([`chassis::furniture::ink_on_paper`]) gets the screen's own
/// ink and paper, as a light terminal draws: default text in the ink, the
/// program's colours as themselves unless one would fade into its
/// background, and the last pass passes them through.
///
/// Every other screen gets white on black, and the phosphor nowhere in it: the
/// last pass converts a grey into the profile's two colours, so a grid drawn
/// in amber here would be tinted twice. The palette rides through to that
/// pass as the colours the program asked for, and the pass weighs each into
/// one brightness. A background colour therefore lights its cell as much as
/// the colour was bright, which is what a monochrome monitor did with a
/// colour signal; flattening the palette here would light every one of them
/// fully and swallow the text.
fn grid_scheme(cfg: &Config) -> Scheme {
    if !chassis::furniture::ink_on_paper(cfg) {
        return Scheme::full_color([1.0, 1.0, 1.0, 1.0], [0.0, 0.0, 0.0, 1.0]);
    }
    let rgba = |c: chassis::color::Rgba| [c.r, c.g, c.b, 1.0];
    let mut scheme = Scheme::full_color(
        rgba(chassis::furniture::font_color(cfg)),
        rgba(chassis::furniture::background_color(cfg)),
    );
    scheme.glyph_lift = 0.0;
    scheme.min_contrast = term::color::INK_CONTRAST;
    scheme
}

/// The cell box in logical pixels, which is what [`Well`] takes.
///
/// The renderer's cell is `atlas.cell * integer_scale` *physical* pixels, and
/// `Well::physical_cell` multiplies by the DPR and rounds, so dividing
/// here and multiplying there is exact rather than approximately exact: the
/// grid the session is resized to is the grid the renderer draws.
fn logical_cell(cell: term::CellMetrics, resolved: &ResolvedFont, scale_factor: f64) -> CellSize {
    let scale = resolved.integer_scale as f64;
    CellSize {
        width: (f64::from(cell.width) * scale / scale_factor) as f32,
        height: (f64::from(cell.height) * scale / scale_factor) as f32,
    }
}

/// Everything behind the glass that needs a GPU: the grid renderer and its
/// atlas, the offscreen target the grid is drawn into, and the CRT chain that
/// takes that target to the swapchain.
///
/// It is one struct because it is one lifetime. Every field is built from the
/// same device, and the one that is not (`pacing`) is the clock that chain is
/// driven by, which has nowhere better to live: a second clock would be a
/// second answer to what time this frame is.
///
/// The degauss transient is not here: it is *triggered* by a channel change
/// and only *sampled* by the frame, so it belongs to the surface's state and
/// not the device's: a window whose chain
/// failed to load still switches channels, and a headless surface -- which is
/// where the channel state machines are tested -- has no `Glass` at all.
struct Glass {
    renderer: GridRenderer,
    /// The shaping side of the face on screen. It is kept rather than dropped
    /// after the atlas is built because a character the bundled face has no
    /// glyph for is resolved against the machine's own fonts on the frame it
    /// first appears, and that resolution needs this context.
    font: FontContext,
    /// What the atlas was built for. A settings edit that moves any of it
    /// means the atlas is the wrong size and has to be rebuilt, which is also
    /// one of the two events `crt::burn_in`'s mount contract calls a
    /// discontinuity of the ghost.
    font_name: String,
    resolved: ResolvedFont,
    /// The chain's input, sized to the screen well rather than to the grid: the
    /// grid is centred in it at a whole-pixel origin, so a glyph still lands
    /// on the pixels it was rasterised for. Sizing it to the grid instead
    /// would leave the chain stretching a slightly-off-aspect picture over the
    /// well, which is a resample of exactly the pixel font this renderer
    /// exists to keep unresampled.
    target: Target,
    chain: Chain,
    /// The bank column's casting, mounted outside the chain. `None`
    /// when its pass could not be loaded, which is a window with a bare well
    /// rather than a process that dies.
    chrome: Chrome,
    pacing: Pacing,
    fade: PhosphorFade,
    /// The settings the chain was last given, so a redraw can tell whether
    /// there is anything to apply.
    applied: Config,
    /// Target size and grid size as last logged, so the one line that says
    /// where the picture is appears when it moves and not once a frame.
    logged_geometry: Option<(u32, u32, u32, u32)>,
    /// The OSD bank's own type, built the first time the OSD bank is drawn
    /// here.
    osd_type: Option<osd::OsdType>,
    /// The grid a chassis letters on the glass beside the session's
    /// ([`standing::Chassis::glass_cells`]), built the first time one does.
    side: Option<SideGrid>,
}

/// The sidebar's own grid, drawn beside the session into the CRT chain's input.
///
/// It stands where the well sets its columns aside ([`Well::aside_left`]).
struct SideGrid {
    font: FontContext,
    renderer: GridRenderer,
    /// The cells as last given to the renderer, so a frame that changes
    /// none uploads none.
    shown: Vec<term::Cell>,
}

impl SideGrid {
    fn new(
        gpu: &Gpu,
        entry: &FontEntry,
        resolved: &ResolvedFont,
        cells: &term::CellGrid,
        scheme: Scheme,
    ) -> Self {
        let mut font = FontContext::new(entry);
        let atlas = font.build_atlas(
            &gpu.device,
            &gpu.queue,
            resolved,
            &term::ascii_charset(),
            term::Rasterization::for_face(resolved),
        );
        let mut renderer =
            GridRenderer::new(&gpu.device, &gpu.queue, atlas, cells.cols, cells.rows, scheme);
        renderer.set_scale(resolved.integer_scale);
        SideGrid { font, renderer, shown: Vec::new() }
    }

    /// Show `cells`.
    fn show(&mut self, gpu: &Gpu, cells: &term::CellGrid) {
        self.renderer.resize(&gpu.device, &gpu.queue, cells.cols, cells.rows);
        if self.shown != cells.cells {
            for row in 0..cells.rows {
                self.renderer.admit_row(&gpu.device, &gpu.queue, &mut self.font, cells.row(row));
            }
            self.renderer.set_grid(&gpu.queue, cells, None);
            self.shown.clone_from(&cells.cells);
        }
    }
}

/// What a bank runs on, outside the rows the channel model holds: the
/// transport that carries it and the question standing on it.
///
/// One record per bank, and [`TerminalSurface::sweep_bank_runtimes`] is the
/// whole of when it exists: a bank has a record exactly while
/// [`Channels::manager_of`] answers for it. Dropping the record is what the
/// disconnect and the cancel are made of -- the `Link` is the connection
/// thread's lifetime, and the `AskDesk` going releases whichever thread is
/// parked on a question -- so a bank swept out of the model takes its wire
/// and its prompt with it in one move rather than in four sweeps that could
/// disagree.
#[derive(Default)]
struct BankRuntime {
    /// A tmux attachment's client half. The write side is a second handle
    /// onto the wire's PTY (`term::Session::control_mode_writer`); the read
    /// side arrives through the wire's DCS tap on every
    /// [`TerminalSurface::pump`].
    gateway: Option<Gateway<Box<dyn std::io::Write + Send>>>,
    /// The wire of a bank raised for a session found on a local server:
    /// the tmux client this surface started, which no row carries.
    wire: Option<AppSession>,
    /// One SSH connection, whose drop is the disconnect.
    link: Option<Link>,
    /// The answering end of the connection's question channel, drained on the
    /// same pump as everything else.
    desk: Option<AskDesk>,
    /// The question standing right now and the line being typed into it. At
    /// most one: the transport asks one thing at a time, because it is
    /// blocked on the answer to the last one.
    prompt: Option<prompt::Pending>,
}

/// The surface the binary runs behind the
/// [`crate::window_host::Surface`] seam: the window host owns the event loop and the
/// window, this owns what is inside it.
pub struct TerminalSurface {
    /// `None` in a headless surface (see [`TerminalSurface::headless`]).
    /// It is read for the window's own size on a DPI change, and it is
    /// what says whether a link goes to the platform's handler.
    window: Option<Arc<Window>>,
    gpu: Option<Gpu>,
    /// This window's channels, one session each, and which of them is on the
    /// air (`crate::channels`). Empty only where the first session could not be
    /// spawned.
    channels: Channels<AppSession>,
    /// What each bank runs on: its gateway or its link, and the question
    /// standing on it ([`BankRuntime`]).
    banks: HashMap<BankId, BankRuntime>,
    /// The destination picker while it stands: the home slot its page holds,
    /// and everything the user has said to it. `Shift+Alt+T` raises it; a
    /// digit, a typed destination or `Esc` retires it.
    picker: Option<crate::picker::Picker>,
    /// The find line while it stands: the query being typed and the hit it
    /// has marked. `Ctrl+Shift+F` raises it, `Esc` takes it down, and it
    /// answers to one channel only ([`crate::find`]).
    find: Option<crate::find::Find>,
    /// Every session seen, by socket, server pid and id: banked, in flight, or
    /// owed; the model holds banks, so a listing is read against this.
    sessions: HashMap<(String, u32, SessionId), tmux::SessionSlot>,
    /// How a channel this window opens later is started: every channel gets
    /// the same configuration, so the shell a `Ctrl+Shift+T` starts is the
    /// shell the window was launched with.
    session_config: SessionConfig,
    /// Where the bank's numerals stand (`crate::bank`), which is what the
    /// chord's slots and a press on a strip are resolved against.
    pager: BankPager,
    /// The chassis this window stands in ([`standing::Chassis`]), which its
    /// profile names: [`standing::NoChassis`] on a headless surface until a
    /// test stands it in one ([`TerminalSurface::set_chassis`]).
    chassis: Box<dyn standing::Chassis>,
    /// The cell of the type a list over the glass is lettered in, and the
    /// face it was measured for ([`Self::osd_cell`]).
    osd_cell: Option<(&'static str, term::CellMetrics)>,
    side_font: Option<SidebarFont>,
    /// The digits typed against those numerals (`crate::chord`).
    chord: ChordInput,
    /// Whether the chord modifier is down, so its release can commit -- Alt
    /// everywhere but macOS, where it is Meta.
    chord_modifier: bool,
    /// The channel-change transient. Triggered here, sampled by the frame; see
    /// [`Glass`] for why it does not live there.
    degauss: Degauss,
    /// This window's critters: what walks across the glass, and when. Here
    /// beside the degauss and for its reason -- triggered here, sampled by
    /// the frame -- and per window rather than per application, so two
    /// windows keep their own company.
    critters: Critters,
    preview_requested: bool,
    /// The pair the glass was last showing, so the work that follows a switch
    /// runs on a switch and not on every pump.
    on_air: (BankId, u32),
    /// The **screen well**, not the window: its size is what the grid, the
    /// offscreen target and the chain are all measured in. See the module doc.
    well: Well,
    /// The least well this window works in, in physical pixels, as
    /// [`Self::settle_well_minimum`] last found it: the window host asks for
    /// it on every turn of the loop ([`Surface::well_minimum`]), and finding
    /// it weighs the frame's law at several sizes.
    well_floor: (u32, u32),
    /// The window's own inner size in physical pixels. The swapchain is this
    /// big; the well is this less the bank column.
    window_size: (u32, u32),
    /// The well and the window size the sessions were last fitted to, which
    /// between them place every cell under the pointer.
    synced_geometry: Option<(Well, (u32, u32))>,
    /// The last clipped-frame report, so the log carries one line per
    /// distinct disagreement rather than one per frame.
    logged_clip: Option<(u32, u32, u32, u32, u32)>,
    /// The profile the bank was last measured for, so a redraw can tell
    /// whether the lamp font or the chassis moved. Re-measuring reads a font
    /// face, which is not a per-frame cost worth paying for nothing.
    chassis_cfg: Config,
    /// The settings the well's inset was last weighed against
    /// ([`Self::inset_moved`]), so the frame's law, a search, is asked once
    /// for each change of them and not on every turn of the pump.
    inset_cfg: Option<Config>,
    /// The seam took the press that is still down, so the release and the
    /// motions between belong to it and not to the grid.
    seam_press: bool,
    /// A press on an open bank strip is still down, carrying its channel.
    strip_held: bool,
    /// The slot a drop would store the held channel on, where it would land.
    strip_target: Option<u32>,
    /// The slot whose window the pointer rests on, and since when: its title
    /// rolls from then.
    strip_hover: Option<(u32, Instant)>,
    /// The roll the last frame was asked for, so the tick asks once a step.
    strip_rolled: u32,
    /// What the drag has landed and the settings do not carry yet. The write
    /// happens once, when the button comes up: the chassis is already at the
    /// new count (`chassis::Chassis::cursor_moved` takes it on the spot), so
    /// writing per motion would be a file rewrite and a reload per pixel of
    /// travel for a value the screen already shows.
    pending_led_characters: Option<i32>,
    /// Whether the seam claims the pointer's shape: the resize arrows over
    /// the grab strip, which outrank the hand over a link
    /// (`TerminalSurface::set_pointer_shape`).
    seam_cursor: bool,
    /// The shape the window was last told to wear, so it is told only when
    /// the shape changes.
    pointer_shape: CursorIcon,
    /// How this surface reaches its window host. The bank's width sizes the window
    /// opened next and the window host opens every window, so a seam drag or a
    /// settings change has to cross back ([`WindowHostEvent::SetBankWidth`]).
    window_host_events: Option<EventLoopProxy<WindowHostEvent>>,
    /// The chords in force, and the `[bindings]` rows they were built from,
    /// so a reload that moved no row rebuilds nothing.
    bindings: crate::bindings::Bindings,
    binding_rows: Vec<config::KeyBinding>,
    /// What the input method is composing but has not committed, and whether
    /// composition is open at all.
    ///
    /// Read by every redraw, which is what puts the composition on the glass at
    /// the cursor ([`TerminalSurface::draw_frame`], and
    /// `term::render::GridRenderer::set_preedit` under it); the commit goes
    /// straight to the child and is kept nowhere. See
    /// [`TerminalSurface::ime_input`].
    ime: ImeState,
    /// What was last looked for, kept so the find line opens with it in
    /// place. One string for the window rather than one per channel: what a
    /// hand reaching for the chord again wants is what it last searched
    /// for, wherever it searched.
    last_find: String,
    eof: bool,
    selection: SelectionModel,
    /// What the last finished gesture put on PRIMARY, while its mark stands.
    marked_text: Option<String>,
    /// Where the pointer was last over the grid, in window pixels. Kept as a
    /// position and not a cell because the view and the text move under a
    /// pointer at rest: the cell under it is worked out each time a hover, a
    /// wheel report or a modifier asks ([`TerminalSurface::pointer_cell`]).
    pointer: PhysicalPosition<f64>,
    /// Whether the pointer is inside the window at all, so a modifier
    /// pressed with it over another window raises no underline here.
    pointer_present: bool,
    /// Where the pointer last was in the window, on the grid or off it, and
    /// `None` once it has left: what a turn of the wheel is read against,
    /// which over the columns a chassis set aside on the glass reaches
    /// neither the program nor the view.
    pointer_at: Option<PhysicalPosition<f64>>,
    /// The modifiers as the window host last reported them, so output or a scroll
    /// that moves a link under a resting pointer can ask whether the chord
    /// that opens one is held.
    modifiers: term::pointer::Modifiers,
    /// The URL filters, run over the viewport when the pointer asks what
    /// link it is over (`term::links::link_at`).
    links: UrlFilterChain,
    /// The link under the pointer while the chord that opens one is held:
    /// the cells it occupies, which the renderer underlines, and what
    /// opening it means.
    hover: Option<(MarkedRange, String)>,
    /// What opens a link: the platform's handler behind a window, a
    /// recording behind a headless surface (`crate::opener`).
    opener: Opener,
    /// What the pointer's gesture leaves for the events after it.
    gesture: pointer::PointerGesture,
    /// The two selections this window writes to, and the process's one
    /// clipboard behind them ([`crate::clipboard`]).
    clipboard: clipboard::Store,
    /// The watched settings file, read through [`TerminalSurface::live_config`].
    /// `None` under `--default-settings`, and in a headless surface that
    /// never attached one ([`TerminalSurface::set_settings`]); `base` then
    /// stands in for it.
    settings: Option<Arc<SettingsHandle>>,
    /// What the settings are when there is no handle to ask.
    ///
    /// `--default-settings` reads and watches no file, so no handle is built
    /// -- but `--profile <name>` still resolves a look, and that resolution
    /// is the whole config this run is meant to wear. Without somewhere to
    /// put it the surface fell back to `Config::default()` on every frame and
    /// the flag reached the log line and nothing else, which is the shape
    /// `xtask snap` screenshots by name.
    ///
    /// A plain `Config` rather than a second handle: there is no file behind
    /// it and nothing to reload, so the only thing it needs to do is be
    /// readable once a frame. Defaults until [`TerminalSurface::set_config`]
    /// says otherwise, so a headless surface's pointer un-bends the shipped
    /// curvature unless its test sets flat glass.
    base: Config,
    /// When the next effects frame is due. The CRT animates on wall time --
    /// the glowing line sweeps, the noise crawls, the ghost fades -- so a
    /// window whose child has said nothing for a minute still owes the screen
    /// a frame. Without this the picture freezes on whatever the last byte of
    /// output left behind, which is a still photograph of a CRT rather than a
    /// CRT.
    ///
    /// Unfocused windows keep this deadline only until phosphor trails fade.
    next_effects_frame: Option<Instant>,
    /// Keyboard focus and last interaction govern continuous animation.
    focused: bool,
    last_input: Instant,
    /// Nobody is at this glass, as of the last tick: the keyboard is
    /// elsewhere, or it has been untouched for [`UNATTENDED_AFTER`]. What it
    /// governs is everything the window would have drawn of its own accord.
    unattended: bool,
    /// The output governor: when child output may next ask for a frame, and
    /// whether any arrived since the last one it asked for. The PTY is
    /// polled at ~125 Hz and a flood would otherwise paint
    /// frames a 60 Hz panel never shows (measured on the Intel
    /// LNL: present-interval p50 3.3 ms during a `seq` flood). Output is
    /// therefore coalesced to [`EFFECTS_BASE_FRAME`]; a byte that arrives
    /// between frames waits for the next one, never longer.
    next_output_frame: Option<Instant>,
    output_pending: bool,
    /// Everything that needs a device: the grid renderer, the offscreen
    /// target and the CRT chain. `None` in a headless surface, and also in a
    /// windowed one whose chain failed to load, which is a window that clears
    /// rather than a process that dies.
    glass: Option<Glass>,
    /// The size badge as the window host last reported it: the text and the opacity
    /// its envelope has reached. Held rather than acted on, because it arrives
    /// from the loop's clock and is spent on the next frame
    /// ([`crate::window_host::Surface::set_size_badge`]).
    size_badge: (String, f32),
    /// The second badge in the stack: what this appliance has to say for itself
    /// right now (a write queue shedding, a look saved). Raised here and drawn
    /// by [`Self::draw_frame`]; see [`crate::overlay::Notice`] for why it is the
    /// rebuild's own and not a port.
    notice: crate::overlay::Notice,
    /// The shed counters as of the last [`Self::pump`]: the local children's
    /// input queues, and the gateways' command queues. A count that has moved is
    /// exactly "something the user typed was thrown away since we last looked",
    /// which is what [`Self::notice`] then says out loud.
    sheds_seen: (u64, u64, u64),
}

impl Glass {
    /// Build the glass for a window that has a GPU.
    ///
    /// `cfg` is the settings this window opens with; a later edit reaches the
    /// glass through [`TerminalSurface::apply_live_settings`].
    fn new(gpu: &Gpu, cfg: &Config, well: &Well, identity: &str) -> Option<Self> {
        let entry = font_entry(cfg);
        let request = sizing_request(cfg, well.scale_factor());
        let (resolved, font, atlas) = term::build_font(&gpu.device, &gpu.queue, entry, &request);

        let size = well.term_size();
        let scheme = grid_scheme(cfg);
        let mut renderer = GridRenderer::new(
            &gpu.device,
            &gpu.queue,
            atlas,
            size.cols(),
            size.rows(),
            scheme,
        );
        renderer.set_scale(resolved.integer_scale);

        // The well, not the window: the chain draws into the rectangle the bank
        // column leaves, and `Params::build` reads `normalizedScreenScale` off
        // the geometry this target's size produces.
        let target = Target::new(
            &gpu.device,
            well.width.max(1),
            well.height.max(1),
            gpu::TARGET_FORMAT,
        );

        let dir = paths::preset_dir(identity);
        let chain = match Chain::from_config(&gpu.device, &gpu.queue, &dir, cfg) {
            Ok(chain) => chain,
            Err(e) => {
                log::error!("could not load the CRT chain from {}: {e}", dir.display());
                return None;
            }
        };
        log::info!(
            "glass: {} at {}px x{} scale, {}x{} cells, preset {}",
            entry.name,
            resolved.raster_pixel_size,
            resolved.integer_scale,
            size.cols(),
            size.rows(),
            chain.preset_path().display()
        );

        Some(Self {
            renderer,
            font,
            font_name: entry.name.to_string(),
            resolved,
            target,
            chain,
            chrome: Chrome::new(&gpu.device, gpu.format()),
            // One clock per window, started here, never read anywhere else.
            pacing: Pacing::new(Instant::now()),
            applied: cfg.clone(),
            fade: PhosphorFade::default(),
            logged_geometry: None,
            osd_type: None,
            side: None,
        })
    }

    /// The frame's measurements, as `crt::Params` wants them.
    ///
    /// `output_*` is in **logical** pixels, which is what `crt::Geometry`
    /// documents: the render target is physical, so the window's scale
    /// factor is divided back out here. This is the one place in the tree
    /// that conversion happens. Left undone it halves `normalizedScreenScale`
    /// on a 2x display, and with it `ScreenCurvature` and `FrameSize` -- a
    /// flatter tube in a thinner moulding, on exactly the machines that show
    /// it most clearly.
    ///
    /// `virtual_*` is the terminal area in *unscaled* raster pixels, which is
    /// what the rasterization mask is spaced by. It is a raster count rather
    /// than a length, so it stays on the physical size over this renderer's
    /// integer scale. The width is additionally divided by the profile's
    /// `fontWidth`, and both axes are floored to whole pixels: a mask spaced
    /// by 639.4 stripes is not the mask spaced by 639.
    fn geometry(&self, scale_factor: f64) -> Geometry {
        chain_geometry(
            (self.target.width, self.target.height),
            self.resolved.integer_scale,
            self.resolved.raster_pixel_size * self.resolved.integer_scale,
            &self.applied,
            scale_factor,
        )
    }

    /// Letter `cells` in the side grid, built the first time a chassis
    /// letters on the glass here, and stand them in the columns `well` sets
    /// aside for them, whatever width the grid on the air is and wherever
    /// the scrollback's shift puts its rows.
    fn letter_side(
        &mut self,
        gpu: &Gpu,
        cells: &term::CellGrid,
        well: &Well,
        font: Option<&SidebarFont>,
    ) {
        let scheme = self.renderer.scheme().clone();
        let side = self.side.get_or_insert_with(|| {
            let (entry, resolved) = font.map_or_else(
                || (font_entry(&self.applied), &self.resolved),
                |(entry, resolved)| (*entry, resolved),
            );
            SideGrid::new(gpu, entry, resolved, cells, scheme)
        });
        side.show(gpu, cells);
        let height = side.renderer.pixel_size().1;
        side.renderer.set_origin(well.aside_left() as i32, well.grid_top(height) as i32, 0);
    }

    /// Record the side grid into the target, over what stands there or,
    /// where `load` clears, alone.
    fn draw_side(&self, gpu: &Gpu, frame: &mut crate::gpu::Frame, load: wgpu::LoadOp<wgpu::Color>) {
        if let Some(side) = self.side.as_ref() {
            side.renderer.draw(
                &gpu.queue,
                &mut frame.encoder,
                &self.target.view,
                self.target.width,
                self.target.height,
                load,
            );
        }
    }

    /// What the chain is given for the frame at `time`: the settings, the
    /// geometry and the degauss transient, under the effects' clock.
    fn chain_params(
        &self,
        scale_factor: f64,
        time: crt::FrameTime,
        degauss: crt::DegaussState,
    ) -> Params {
        let mut params = Params::build(&self.applied, &self.geometry(scale_factor), time, degauss);
        // Every shader that reads `time` sees a value held for
        // `effectsFrameSkip` frames and then jumped, not a continuous clock,
        // so the effects run at 60/skip Hz -- 20 Hz at the shipped skip of 3
        // -- and not once per frame drawn. `EFFECTS_BASE_FRAME` is the same
        // 60 Hz assumption the redraw scheduler already makes, and its doc
        // says what to do if a real display session disagrees.
        //
        // Only the `Time` uniform. `FrameTime::now` stays continuous, because
        // the burn-in decay is measured in real seconds between real frames,
        // and quantising that would fade the ghost in steps.
        let step = EFFECTS_BASE_FRAME.as_secs_f32()
            * self.applied.general.effects_frame_skip.max(1) as f32;
        params.set("Time", (time.elapsed / step).floor() * step);
        params
    }

    /// Record the chain's run for the frame at `time`: `params` to the
    /// chain, and the target through it into the well's rectangle of the
    /// swapchain image, `bank` pixels from its left. Returns the bank's
    /// width and the well's size as the image holds them.
    ///
    /// The swapchain image is the authority on what may be drawn into it,
    /// so the rectangles laid onto it are clipped to it here. They are
    /// computed from the window's division into bank and well, and a
    /// division that disagrees with the image by a pixel, left unclipped,
    /// reaches wgpu as a validation error, which is a panic and takes the
    /// process with it. Clipped, the disagreement costs a stripe of one
    /// frame and a line in the log, said once per distinct disagreement,
    /// and the terminal stays on the screen to be read.
    fn run_chain(
        &mut self,
        gpu: &Gpu,
        frame: &mut crate::gpu::Frame,
        bank: u32,
        params: &Params,
        time: crt::FrameTime,
        logged_clip: &mut Option<(u32, u32, u32, u32, u32)>,
    ) -> (u32, (u32, u32)) {
        self.chain.set_params(params);

        let (target_width, target_height) = (self.target.width, self.target.height);
        let (surface_width, surface_height) = gpu.size();
        let bank = bank.min(surface_width);
        let well = (
            target_width.min(surface_width - bank),
            target_height.min(surface_height),
        );
        if well != (target_width, target_height) {
            let clip = (bank, target_width, target_height, surface_width, surface_height);
            if *logged_clip != Some(clip) {
                *logged_clip = Some(clip);
                log::error!(
                    "the well does not fit the window it is drawn in: \
                     bank {bank} plus well {target_width}x{target_height} \
                     against a {surface_width}x{surface_height} surface; \
                     the frame is clipped to {}x{}",
                    well.0,
                    well.1,
                );
            }
        }
        if let Err(e) = self.chain.frame_at(
            &self.target.texture,
            &frame.view,
            (bank, 0),
            well,
            gpu.format(),
            &mut frame.encoder,
            time,
        ) {
            log::error!("could not record a chain frame: {e}");
        }
        (bank, well)
    }
}

/// A seed for one window's critters.
///
/// The wall clock's nanoseconds. Two windows opened in the same nanosecond
/// would keep the same company, and would deserve each other.
fn critter_seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x5EED)
}

/// The number the config asks for, as a duration. The file takes any number
/// where the settings window offers a slider, so this is where an unusable
/// one stops: under a second reads as a second, and one too large for a
/// `Duration` at all falls back to the shipped one, a typo being no reason to
/// lose a session.
fn critter_interval(minutes: f64) -> Duration {
    let shipped = CritterSettings::default().minutes * 60.0;
    Duration::try_from_secs_f64((minutes * 60.0).max(1.0)).unwrap_or_else(|_| {
        log::warn!("critters.minutes = {minutes} is not a usable interval; using {shipped}s");
        Duration::from_secs_f64(shipped)
    })
}

/// This window's critters as they ship, before the settings file has been
/// read. `apply_live_settings` replaces this on the first frame; it is here
/// so the shipped values have one home, which is the schema.
fn shipped_critters() -> Critters {
    let shipped = CritterSettings::default();
    Critters::new(
        critter_seed(),
        shipped.enabled,
        critter_interval(shipped.minutes),
        shipped.timing == CritterTiming::Random,
        critter_cast(&shipped),
    )
}

/// The order of the checkboxes in Settings, independent of screen and chassis.
fn reflection_choices(settings: &CritterSettings) -> impl Iterator<Item = Reflection> + Clone {
    [
        settings.new_vegas_flash.then_some(Reflection::AtomicFlash),
        settings.chiba_patrol.then_some(Reflection::PatrolLights),
        settings.robco_breach.then_some(Reflection::ContainmentBreach),
        settings.summer_thunderstorm.then_some(Reflection::SummerThunderstorm),
        settings.midnight_express.then_some(Reflection::MidnightExpress),
        settings.volcanic_tremor.then_some(Reflection::VolcanicTremor),
        settings.helicopter_searchlight.then_some(Reflection::HelicopterSearchlight),
        settings.tram_28.then_some(Reflection::Tram28),
        settings.orbital_reentry.then_some(Reflection::OrbitalReentry),
        settings.photographic_flash.then_some(Reflection::PhotographicFlash),
        settings.auroral_substorm.then_some(Reflection::AuroralSubstorm),
    ]
    .into_iter()
    .flatten()
}

/// Which pieces the config leaves switched on, in `critters::ART`'s order.
///
/// The one place the table's key names and the art's names are held against
/// each other. A piece added to the art without a key to retire it would
/// arrive here unmatched and be left off, and
/// `crates/app/tests/suite/critters.rs` is what stops that happening
/// quietly.
fn critter_cast(settings: &CritterSettings) -> [bool; critters::ART.len()] {
    let mut cast = [false; critters::ART.len()];
    for (on, art) in cast.iter_mut().zip(critters::ART.iter()) {
        *on = match art.name {
            "dolphins" => settings.dolphins,
            "ducks" => settings.ducks,
            "swan" => settings.swan,
            "whale" => settings.whale,
            "ship" => settings.ship,
            "monster" => settings.monster,
            "pacman" => settings.pacman,
            "locomotive" => settings.locomotive,
            _ => false,
        };
    }
    cast
}

impl TerminalSurface {
    /// Builds a surface for a window the window host has already created, under
    /// `settings`, or `base` where no file is watched
    /// ([`Self::set_config`]). Both are in place before channel 1 is spawned
    /// or the connection dialled, since the spawn and the dial both read them.
    /// Failure to get a GPU or a PTY is logged and leaves an empty
    /// surface: a window that shows nothing beats a process that dies
    /// with no window at all, which is what the contract harness would
    /// see.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        instance: &wgpu::Instance,
        clipboard: Rc<RefCell<Clipboard>>,
        window: &Arc<Window>,
        identity: &str,
        session: &SessionConfig,
        frame_stats_enabled: bool,
        ssh: Option<&SshRequest>,
        base: Config,
        settings: Option<Arc<SettingsHandle>>,
    ) -> Self {
        let window = Arc::clone(window);
        let physical = window.inner_size();
        let cfg = settings
            .as_ref()
            .map_or_else(|| base.clone(), |handle| handle.current());

        // The cell comes from the font, and the font's metrics need no GPU:
        // the grid the session is spawned with is therefore the real grid on
        // the first frame, not a guess corrected on the second.
        let entry = font_entry(&cfg);
        let scale_factor = window.scale_factor();
        let request = sizing_request(&cfg, scale_factor);
        let resolved = term::resolve(entry, &request);
        let cell = logical_cell(
            FontContext::new(entry).cell_metrics(&resolved),
            &resolved,
            scale_factor,
        );

        // A window stands in a chassis, and the chassis is what says how much
        // of it is glass. The well is settled in `relayout`'s order: the
        // columns set aside and the margin, the floor, the bank the floor
        // allows, the width the bank leaves, and the frame for that width.
        let window_size = (physical.width.max(1), physical.height.max(1));
        let mut chassis = standing::for_config(
            &cfg,
            f64::from(window_size.0) / scale_factor.max(f64::EPSILON),
            f64::from(window_size.1) / scale_factor.max(f64::EPSILON),
        );
        let mut well = Well::new(window_size.0, window_size.1, scale_factor, cell);
        well.margin = settings::distortion_margin(&cfg);
        well.aside_cols = chassis.glass_columns();
        let side_font = sidebar_font(&cfg, scale_factor);
        well.aside_cell = side_font.as_ref().map(sidebar_cell);
        let well_floor = well.minimum(|at| settings::frame_size(&cfg, at));
        let (floor_w, floor_h) = logical_well_minimum(well_floor, scale_factor);
        chassis.set_well_minimum(floor_w, floor_h);
        let bank = chassis.bank_column_width(scale_factor, window_size.0);
        well.width = window_size.0.saturating_sub(bank).max(1);
        well.frame_size = settings::frame_size(&cfg, &well);

        let gpu = match Gpu::new(instance, Arc::clone(&window), frame_stats_enabled) {
            Ok(g) => {
                log::info!("wgpu adapter {} on {}", g.adapter_name, g.backend);
                Some(g)
            }
            Err(e) => {
                log::error!("{e}");
                None
            }
        };
        let glass = gpu
            .as_ref()
            .and_then(|gpu| Glass::new(gpu, &cfg, &well, identity));

        let mut surface = Self::assemble(
            Some(window),
            Some(clipboard),
            gpu,
            session,
            (well, well_floor),
            window_size,
            chassis,
        );
        surface.glass = glass;
        surface.side_font = side_font;
        surface.set_config(base);
        if let Some(handle) = settings {
            surface.set_settings(handle);
        }
        match ssh {
            // The set comes up on the connection instead of a shell; the tube
            // arms after it, the law `Channels::start` applies to channel 1.
            // The air has moved off the empty home bank, so the switch's work
            // runs, the pager turning to the connection's bank with it.
            Some(req) => {
                surface.connect_ssh(req);
                surface.channels.started();
                surface.channel_changed();
            }
            None => {
                let (session, size) = (surface.session_now(), surface.well.term_size());
                surface.channels.start(|| spawn(&session, size));
            }
        }
        surface
    }

    /// A surface with no window and no GPU: a session, a geometry, and
    /// everything the pointer path touches.
    ///
    /// The pointer path reads the terminal and the grid arithmetic and
    /// nothing else: the window only ever tells it how big it is. So
    /// this is what lets a press-drag-release be an ordinary `cargo
    /// test`, the same way a scripted PTY transcript already is one crate
    /// down.
    ///
    /// It stands in no chassis: the well it is given is the whole of its
    /// window. [`TerminalSurface::set_chassis`] is how a test
    /// that wants one asks, and it is the only way a headless surface gets one.
    pub fn headless(session: &SessionConfig, well: Well) -> Self {
        let window_size = (well.width, well.height);
        // The floor of the well as it was handed over, under the frame it
        // carries, until a relayout weighs the settings' own.
        let floor = well.minimum(|_| well.frame_size);
        let mut surface = Self::assemble(
            None,
            None,
            None,
            session,
            (well, floor),
            window_size,
            Box::new(standing::NoChassis),
        );
        let size = surface.well.term_size();
        surface.channels.start(|| spawn(session, size));
        // Its pages are measured now, as a surface standing in a chassis has
        // its measured when the chassis is set.
        surface.settle_rows();
        surface
    }

    /// Everything but channel 1, which each constructor starts once the
    /// surface holds what its session reads. The set comes up on channel 1
    /// and the tube is armed only after it, so the first channel is not a
    /// channel change and nothing flinches. `well` comes with its floor.
    fn assemble(
        window: Option<Arc<Window>>,
        clipboard: Option<Rc<RefCell<Clipboard>>>,
        gpu: Option<Gpu>,
        session: &SessionConfig,
        (well, well_floor): (Well, (u32, u32)),
        window_size: (u32, u32),
        chassis: Box<dyn standing::Chassis>,
    ) -> Self {
        let columns = well.term_size().cols();
        let window_has_display = window.is_some();
        let channels = Channels::new();
        let on_air = channels.on_air();
        Self {
            window,
            gpu,
            channels,
            logged_clip: None,
            banks: HashMap::new(),
            picker: None,
            find: None,
            sessions: HashMap::new(),
            on_air,
            session_config: session.clone(),
            pager: BankPager::new(),
            chassis,
            osd_cell: None,
            side_font: None,
            chord: ChordInput::new(),
            chord_modifier: false,
            degauss: Degauss::new(),
            critters: shipped_critters(),
            preview_requested: false,
            well,
            well_floor,
            window_size,
            synced_geometry: None,
            chassis_cfg: Config::default(),
            inset_cfg: None,
            seam_press: false,
            strip_held: false,
            strip_target: None,
            strip_hover: None,
            strip_rolled: 0,
            pending_led_characters: None,
            seam_cursor: false,
            pointer_shape: CursorIcon::Default,
            window_host_events: None,
            bindings: crate::bindings::Bindings::shipped(),
            binding_rows: Vec::new(),
            ime: ImeState::default(),
            last_find: String::new(),
            eof: false,
            // The default model until a press reads the settings: the
            // settings handle is attached after this returns, and nothing is
            // on the glass to mark yet.
            selection: SelectionModel::new(Kind::Konsole, columns),
            marked_text: None,
            pointer: PhysicalPosition::new(0.0, 0.0),
            pointer_present: false,
            pointer_at: None,
            modifiers: term::pointer::Modifiers::NONE,
            links: UrlFilterChain::with_url_filter(),
            hover: None,
            opener: if window_has_display {
                Opener::platform()
            } else {
                Opener::recording()
            },
            gesture: pointer::PointerGesture::default(),
            clipboard: clipboard.map_or_else(clipboard::Store::memory, clipboard::Store::platform),
            settings: None,
            base: Config::default(),
            next_effects_frame: None,
            focused: true,
            last_input: Instant::now(),
            unattended: false,
            next_output_frame: None,
            output_pending: false,
            glass: None,
            size_badge: (String::new(), 0.0),
            notice: crate::overlay::Notice::default(),
            sheds_seen: (0, 0, 0),
        }
    }

    /// Drain every channel's PTY once. The window host calls [`Surface::tick`] for
    /// this; a test with no event loop calls it directly.
    ///
    /// Every channel and not only the one on the air: every channel keeps
    /// running while only one of them is shown, so a shell that prints while
    /// another channel is up has printed by the time you turn the knob back.
    /// Answers how many bytes the *visible* channel produced, since that is
    /// the one a redraw would show, counting one more when this pump ends, at
    /// its deadline, a synchronized update that held the visible channel's
    /// output off the glass ([`term::Pumped::released`]): the window wakes for
    /// that deadline, and with nothing new read the expiry is the whole of
    /// what changed.
    pub fn pump(&mut self) -> usize {
        // What the connections said and asked before their shells started,
        // first: a channel's wire carries only what came after. The line said
        // last before a shell lands above the shell's first byte because the
        // round trips that start the shell put a pump between them, not by
        // any guarantee this order gives.
        self.pump_asks();
        let current = self.channels.on_air();
        let mut visible_bytes = 0;
        let mut died: Vec<(BankId, u32)> = Vec::new();
        let mut titles = Vec::new();
        let now = Instant::now();
        for row in self.channels.rows_mut() {
            let pumped = row.session.pump();
            let pair = (row.bank(), row.channel());
            if pair == current {
                visible_bytes = pumped.bytes + usize::from(pumped.released);
            }
            if pumped.eof {
                died.push(pair);
            }
            let since = row.program_asked.map(|at| now.saturating_duration_since(at));
            let due = since.is_none_or(|since| {
                since >= PROGRAM_IDLE || (pumped.bytes > 0 && since >= PROGRAM_BUSY)
            });
            titles.push((pair, row.session.term().title.clone(), due && !pumped.eof));
        }
        // On a bank this program manages, a shell's title is its own and
        // rio-vt keeps whatever the OSC set; on an attachment the title is
        // tmux's to give, and on a connection the destination is.
        //
        // A local shell that has sent no title reads the program in its
        // foreground instead (`Row::program`), looked up only for such a
        // channel and only when it is due: a process lookup per channel per
        // poll would be a few hundred a second for a name that changes when
        // the user runs something.
        for ((bank, channel), title, due) in titles {
            if self.channels.manager_of(bank) != Some(&Manager::Home) {
                continue;
            }
            self.channels.set_title(bank, channel, &title);
            if !due || !title.trim().is_empty() {
                continue;
            }
            let Some(row) = self.channels.row_mut(bank, channel) else {
                continue;
            };
            let program = row.session.foreground_program();
            if self.channels.set_program(bank, channel, program.as_deref(), now) {
                // A new name with no output behind it (`sleep 30` started
                // silent) still has to reach the strip and the window title.
                self.output_pending = true;
            }
        }
        // A channel whose session finished tells the model, and the model
        // decides whether that ends the appliance.
        for (bank, channel) in died {
            log::info!("channel {channel} on bank {bank} exited");
            if let Some(carried) = self.channels.carried_bank(bank, channel) {
                self.collapse_bank(carried, true, None);
            }
            let rows = self.rows_on_show();
            if self.channels.session_died(bank, channel, rows) == Close::CloseWindow {
                self.eof = true;
            }
        }
        self.pump_wires();
        // A dead row may have been an SSH bank's last: the model swept the
        // bank, and what the bank ran on follows it here.
        self.sweep_bank_runtimes();
        for why in self.opener.reap() {
            self.notice.raise(why, Instant::now());
            self.output_pending = true;
        }
        // A pane row's own `pump` above read nothing and could not: its bytes
        // arrive off the gateway's wire, drained here, after the loop that
        // counted. Counted only there, a tmux window on the air never asked for
        // a redraw at all, and a window whose effects are not running would
        // have shown nothing.
        visible_bytes += self.pump_gateways();
        if visible_bytes > 0 {
            self.unmark_if_rewritten();
        }
        self.channel_changed();
        self.watch_the_write_queues();
        // The grid's inset follows the live settings here as well as in
        // `apply_live_settings`, because a surface with no window never
        // redraws and would otherwise count its columns against a margin or
        // a frame the settings have moved off. A surface that attached no
        // handle has nothing to follow here; its base config's inset is
        // taken at its next relayout.
        if let Some(handle) = self.settings.as_ref() {
            let cfg = handle.current();
            if self.inset_moved(&cfg) {
                self.relayout();
            }
        }
        visible_bytes
    }

    /// One record per bank the model still holds, and none for any it does
    /// not. The rule is the whole of when a [`BankRuntime`] exists, so it is
    /// stated once and applied in one place.
    ///
    /// Dropping the record hangs up the connection and cancels whatever
    /// question was standing on it, which is what releases the thread parked
    /// on the far side of it.
    fn sweep_bank_runtimes(&mut self) {
        self.banks
            .retain(|bank, _| self.channels.manager_of(*bank).is_some());
    }

    /// What the glass paints as marked: the find line's hit while it has
    /// one, and the pointer's selection otherwise.
    ///
    /// The find line wins because it is the thing the user is looking at:
    /// a search raised over an old selection is a new question, and two
    /// highlights at once would leave the answer to it unreadable.
    pub fn marked_range(&self) -> Option<term::MarkedRange> {
        let on = self.channels.on_air();
        let term = self.channels.session()?.term();
        self.find
            .as_ref()
            .filter(|find| find.on == on)
            .and_then(|find| find.mark(term))
            .or_else(|| self.selection.range(term))
    }

    pub fn find_query(&self) -> Option<&str> {
        self.find.as_ref().map(crate::find::Find::query)
    }

    /// Put a shed write queue on the glass.
    ///
    /// Every write queue is capped (`term::session::INPUT_CAP`,
    /// `crate::tmux::PENDING_CAP`, the SSH link's own), and a cap that bites
    /// throws away what the user just typed. So the counters are read once
    /// per pump and a rise raises a badge naming the wire, because the remedy
    /// differs: an unread tty is a shell this program spawned, a full gateway
    /// queue is the tmux server, a full SSH queue is the connection. Several
    /// at once are one event, "your typing is being thrown away", and raise
    /// one badge, the first named above, that wire being the nearest the
    /// user's hand; the log line beside it carries the byte counts.
    fn watch_the_write_queues(&mut self) {
        let mut pty: u64 = 0;
        let mut ssh: u64 = 0;
        for row in self.channels.rows_mut() {
            match &row.session {
                ChannelSession::Ssh(_) => ssh += row.session.sheds(),
                _ => pty += row.session.sheds(),
            }
        }
        let tmux: u64 = self
            .banks
            .values()
            .filter_map(|runtime| runtime.gateway.as_ref())
            .map(Gateway::sheds)
            .sum();
        let seen = self.sheds_seen;
        self.sheds_seen = (pty, tmux, ssh);
        if pty > seen.0 {
            self.notice.raise(SHED_PTY, Instant::now());
        } else if tmux > seen.1 {
            self.notice.raise(SHED_TMUX, Instant::now());
        } else if ssh > seen.2 {
            self.notice.raise(SHED_SSH, Instant::now());
        }
    }

    /// What the user is looking at, one row per entry.
    ///
    /// The viewport and not the live screen: scrolled back, these differ,
    /// and this is the one a renderer (or a test asking whether the
    /// screen is ready yet) wants.
    pub fn viewport_text(&self) -> Vec<String> {
        let Some(row) = self.channels.current() else {
            return Vec::new();
        };
        let term = row.session.term();
        (0..row.scroll.visible_rows(term))
            .filter_map(|at| row.scroll.line(term, at))
            .map(|line| term::row_text(term, line.0))
            .collect()
    }

    /// The text of the last completed selection, if there was one: the
    /// primary selection's slot, which is where selecting puts it.
    pub fn last_selection(&self) -> Option<&str> {
        self.clipboard.last(clipboard::Target::Primary)
    }

    /// The link the pointer opened last, as the window's opener recorded it.
    pub fn last_opened(&self) -> Option<&str> {
        self.opener.last_opened()
    }

    /// The link under the pointer right now, the one underlined on the glass.
    pub fn hovered_link(&self) -> Option<&str> {
        self.hover.as_ref().map(|(_, url)| url.as_str())
    }

    /// This window's clipboard store, for a caller that wants to see which
    /// of the two selections a gesture wrote. A headless surface's store is
    /// the whole of what it has.
    pub fn clipboard_store(&self) -> &clipboard::Store {
        &self.clipboard
    }

    /// Lines the view is scrolled back above the bottom of the history.
    pub fn scroll_offset(&self) -> usize {
        self.channels.current().map_or(0, |row| row.scroll.offset())
    }

    /// A wheel notch's glide is under way: the view is on its way to the
    /// offset the notch asked for and moves on every frame until it arrives.
    pub fn is_gliding(&self) -> bool {
        self.channels.current().is_some_and(|row| row.scroll.is_gliding())
    }

    /// One thing the input method said, applied. The state is
    /// [`ImeState::apply`]'s; what a commit produced is typed at the child
    /// here, because only the surface has one.
    ///
    /// Public for the reason `key_input` is: winit's `KeyEvent` cannot be
    /// built outside winit, but `Ime` can, so this is the seam a test drives
    /// without a display server. [`Surface::ime`] is one line calling it.
    pub fn ime_input(&mut self, event: &Ime) {
        if let Some(bytes) = self.ime.apply(event) {
            self.type_bytes(&bytes);
        }
    }

    /// What the input method is composing. [`Self::draw_frame`] hands it to the
    /// glyph renderer every redraw; see [`TerminalSurface::ime_input`].
    pub fn ime_state(&self) -> &ImeState {
        &self.ime
    }

    /// Where the caret is, in this window's own physical pixels: the
    /// cursor's cell, mapped from grid coordinates into the window's own.
    ///
    /// The window shows the bent picture directly rather than a flat
    /// rendered image, so the cell is pushed through
    /// `term::distortion::forward_distort`, the pointer's warp run the other
    /// way, and the bank column's width is added, because the well starts
    /// where the casting stops. The candidate window is told about the
    /// caret the user can see at every curvature, since that map is the
    /// exact inverse of the pointer's.
    ///
    /// `None` when there is no channel, or when the cursor is not on the visible
    /// screen at all (scrolled back into history): there is no caret on the
    /// glass to point at, and a rectangle from the wrong row would move the
    /// candidate window somewhere the user is not looking.
    pub fn ime_cursor_area(&self) -> Option<(PhysicalPosition<f64>, PhysicalSize<f64>)> {
        let on_air = self.channels.current()?;
        let cursor = on_air.session.term().cursor();
        // The caret's row on the viewport, where the renderer draws it.
        let (row, col) = (on_air.scroll.row_of(cursor.pos.row)?, cursor.pos.col.0);
        let size = self.on_air_size()?;
        if row >= on_air.scroll.visible_rows(on_air.session.term()) || col >= size.cols() {
            return None;
        }
        let (cell_w, cell_h) = (f64::from(size.cell_width), f64::from(size.cell_height));
        // The cell's rectangle in grid-texture pixels -- `cell_at`'s output
        // space -- forward through the warp into well pixels. The picture
        // is drawn shifted up by the position's fraction of a row, and so
        // is the caret.
        let params = self.distortion_params(size);
        let x = col as f64 * cell_w;
        let (y, cell_h) = match on_air.scroll.row_bounds(row) {
            Some((start, end)) => {
                let scale = self.raster_scale();
                (f64::from(start * scale), f64::from((end - start) * scale))
            }
            None => (row as f64 * cell_h - f64::from(self.shift_physical()), cell_h),
        };
        let top_left = distortion::forward_distort(x, y, &params);
        let bottom_right = distortion::forward_distort(x + cell_w, y + cell_h, &params);
        let bank = f64::from(self.bank_physical());
        Some((
            PhysicalPosition::new(top_left.x + bank, top_left.y),
            PhysicalSize::new(
                (bottom_right.x - top_left.x).max(1.0),
                (bottom_right.y - top_left.y).max(1.0),
            ),
        ))
    }

    /// Tell the platform where the caret is, so the candidate window follows
    /// it. [`ImeState::publish`] does the telling; the rectangle is this
    /// surface's, off [`Self::ime_cursor_area`].
    ///
    /// Called once per turn of the loop rather than from [`Self::ime_input`],
    /// because the caret moves for reasons the input method never hears
    /// about: the shell echoing a character, a program repainting, a resize.
    ///
    /// Only while an input method has the keyboard, because only then is
    /// anyone reading the answer, and deriving the rectangle costs a settings
    /// snapshot. The first composition after the method takes the keyboard is
    /// one loop turn away, which is under ten milliseconds and before any
    /// candidate window is up.
    fn publish_ime_cursor(&mut self) {
        if !self.ime.enabled {
            return;
        }
        let Some(window) = self.window.clone() else {
            return;
        };
        let Some(area) = self.ime_cursor_area() else {
            return;
        };
        self.ime.publish(&window, area);
    }

    /// What the appliance is saying on its own behalf right now, if anything.
    ///
    /// Drawing the badge needs a device and a frame; this is the state under
    /// it, so a test with neither can read what the user would have seen.
    pub fn notice(&self) -> &crate::overlay::Notice {
        &self.notice
    }

    /// [`NO_SIGNAL`] while the air stands on a bank with nothing to put on the
    /// glass. The frame draws what this says, so a test with no device can ask.
    pub fn no_signal(&self) -> Option<[&'static str; 2]> {
        self.channels.session().is_none().then_some(NO_SIGNAL)
    }

    /// What the glass holds over a carrier on the air: the attachment it
    /// carries and the key that lets it go, or why the one it carried ended.
    /// Badges below the stack's own, held while the air stays and with no
    /// timer, never cells: a copy of the carrier's screen still yields only
    /// what its session sent (INVARIANTS.md). Each line is cut to the grid's
    /// width, which is what the glass can show of it.
    pub fn carrier_plate(&self) -> Vec<String> {
        let (bank, channel) = self.channels.on_air();
        let ended = self.channels.current().is_some_and(|r| r.attachment_ended.is_some());
        let mut lines = Vec::new();
        if let Some(title) = self.channels.current_title() {
            if self.channels.is_carrier(bank, channel) {
                lines = vec![title.into_owned(), BAND_DETACH.to_string()];
            } else if ended {
                lines = vec![title.into_owned()];
            }
        }
        let columns = self.well.term_size().cols();
        for line in &mut lines {
            if let Some((cut, _)) = line.char_indices().nth(columns) {
                line.truncate(cut);
            }
        }
        lines
    }

    /// The channel state itself, for a test or for whoever mounts the bank.
    pub fn channels(&self) -> &Channels<AppSession> {
        &self.channels
    }

    /// What the degauss transient is doing at `now`. The frame samples this
    /// itself; this is how a surface with no GPU can be asked.
    pub fn degauss_state(&mut self, now: Instant) -> crt::DegaussState {
        self.degauss.sample(now)
    }

    /// The settings this frame is drawn from.
    ///
    /// The handle if there is one, because a watched file outranks anything
    /// resolved once at startup; otherwise the config the run was launched
    /// with ([`TerminalSurface::set_config`]), which under
    /// `--default-settings --profile <name>` is the named look.
    fn live_config(&self) -> Config {
        match self.settings.as_ref() {
            Some(handle) => handle.current(),
            None => self.base.clone(),
        }
    }

    /// The config this run resolved before any window existed: the CLI's
    /// `--profile` overlay on whatever the flags left standing.
    ///
    /// Only consulted when no settings handle is attached. With one, the
    /// watched file is the authority and this is never read, so it can be
    /// set either way without knowing which `main` built.
    pub fn set_config(&mut self, config: Config) {
        self.base = config;
        let cfg = self.live_config();
        self.refresh_bindings(&cfg);
        self.refresh_picker(&cfg);
    }

    /// Rebuild the chords when the `[bindings]` rows moved, and only then:
    /// the lookup runs on every keystroke and the build on a change.
    fn refresh_bindings(&mut self, cfg: &Config) {
        if cfg.bindings.keys != self.binding_rows {
            self.bindings = crate::bindings::Bindings::build(&cfg.bindings.keys);
            self.binding_rows = cfg.bindings.keys.clone();
        }
    }

    /// Whether a channel opened now measures text by grapheme cluster
    /// (mode 2027), as the settings stand at this moment.
    ///
    /// Read here rather than carried from startup, so an edit in the
    /// settings window reaches the next channel opened without a restart.
    /// A channel already on the air keeps the policy it was built with,
    /// because its screen was drawn under that policy and the program
    /// filling it counted columns the same way.
    fn grapheme_clustering(&self) -> bool {
        self.live_config().general.grapheme_clustering
    }

    /// The speed a local shell's output is taken at, as the settings stand.
    /// `None` is as fast as the child writes, which is the shipped state.
    fn serial_rate(&self) -> Option<u32> {
        self.live_config().serial.rate()
    }

    /// Which selection model the pointer follows, as the settings stand at
    /// this moment. Read at the start of a gesture rather than carried from
    /// startup, so an edit in the settings window reaches the next drag.
    fn selection_kind(&self) -> Kind {
        match self.live_config().general.selection_model {
            config::schema::SelectionModel::Konsole => Kind::Konsole,
            config::schema::SelectionModel::Rio => Kind::Rio,
        }
    }

    /// Put the model the settings now name in place. The two models hold
    /// their state in different shapes and in different coordinates, so the
    /// one going out takes its marks with it and the gesture about to start
    /// begins on empty glass.
    fn retarget_selection(&mut self, kind: Kind) {
        if self.selection.kind() == kind {
            return;
        }
        let columns = self.selection.columns();
        self.selection.clear();
        self.selection = SelectionModel::new(kind, columns);
    }

    /// The session a channel opened now should run: this process's, with
    /// the width policy taken from the settings as they stand.
    fn session_now(&self) -> SessionConfig {
        SessionConfig {
            grapheme_clustering: self.grapheme_clustering(),
            rate: self.serial_rate(),
            ..self.session_config.clone()
        }
    }

    /// Attach the live settings handle the pointer's curvature
    /// map reads on every press/release/move.
    /// `SettingsHandle` is a thin, cheaply-`Arc`-cloned wrapper over
    /// `config::watch::ConfigWatcher`, so `handle.current()` always
    /// answers with whatever the watcher's last successful reload
    /// published -- a settings edit therefore changes the pointer mapping
    /// without restarting the process, with no polling or callback wiring
    /// needed here.
    pub fn set_settings(&mut self, settings: Arc<SettingsHandle>) {
        let cfg = settings.current();
        self.settings = Some(settings);
        // A chassis measured for another profile takes this one now rather
        // than on the first redraw, so the first frame is already the right
        // shape.
        self.apply_chassis_settings(&cfg);
        self.refresh_bindings(&cfg);
    }

    /// The programmatic accessor: the live-preview throughput
    /// instrument's rolling p50/p99s, or `None` on a surface with no GPU
    /// (headless, or one whose `Gpu::new` failed). Reads `--frame-stats`'s
    /// same numbers the periodic log line prints, without scraping a log.
    pub fn frame_stats(&self) -> Option<crate::frame_stats::Stats> {
        self.gpu.as_ref().map(Gpu::frame_stats)
    }

    /// How this surface reaches its window host.
    ///
    /// Among what travels this way: the bank's width, which sizes the window
    /// opened next and is therefore the window host's to keep. A surface with no
    /// proxy (every headless one) still drags its seam; a next window is
    /// simply not a thing it has.
    pub fn set_window_host_events(&mut self, proxy: EventLoopProxy<WindowHostEvent>) {
        self.window_host_events = Some(proxy);
    }

    /// Stand this surface in a chassis: `chassis` as
    /// [`chassis::Chassis::from_config`] gives it, and for `None` the chassis the
    /// profile the surface holds names where none is drawn
    /// ([`standing::undrawn_for`]).
    ///
    /// [`TerminalSurface::new`] builds one from the profile; this is for a
    /// headless surface, which otherwise stands in none at all and has no
    /// OSD bank. Either way the surface then follows the chassis its
    /// settings name, the well is re-divided on the spot and the window host
    /// is told the new bank width.
    pub fn set_chassis(&mut self, chassis: Option<chassis::Chassis>) {
        self.chassis = match chassis {
            Some(drawn) => Box::new(drawn),
            None => standing::undrawn_for(&self.live_config()),
        };
        self.relayout();
        self.announce_bank_width();
    }

    /// The chassis, for a test measuring what a drag landed.
    pub fn chassis(&self) -> Option<&chassis::Chassis> {
        self.chassis.drawn()
    }

    // ---- the window's division ---------------------------------------

    /// The bank column's width in physical pixels: zero with nothing beside
    /// the glass, and never so wide that the well has no pixels left (a
    /// window manager is free to ignore the minimum-size hint).
    fn bank_physical(&self) -> u32 {
        self.chassis.bank_column_width(self.well.scale_factor(), self.window_size.0)
    }

    /// Re-divide the window into the bank column and the screen well, and
    /// carry the well's new size through to the session, the surface and the
    /// chain's target.
    fn relayout(&mut self) {
        let scale = self.well.scale_factor().max(f64::EPSILON);
        let (window_w, window_h) = self.window_size;
        self.chassis.resized(f64::from(window_w) / scale, f64::from(window_h) / scale);
        self.well.aside_cols = self.chassis.glass_columns();
        self.well.height = window_h.max(1);
        // Whichever event re-divides the window, it is divided with the
        // margin and the frame the live settings give now.
        let cfg = self.live_config();
        let face = sidebar_font(&cfg, scale);
        let unchanged = match (&self.side_font, &face) {
            (Some((before, before_size)), Some((after, after_size))) => {
                before.name == after.name && before_size == after_size
            }
            (None, None) => true,
            _ => false,
        };
        if !unchanged {
            self.well.aside_cell = face.as_ref().map(sidebar_cell);
            self.side_font = face;
            if let Some(glass) = self.glass.as_mut() {
                glass.side = None;
            }
        }
        self.well.margin = settings::distortion_margin(&cfg);
        // Floor before boundary: the bank's width is a function of the floor
        // (`apply_live_settings` says why). Ordered so this reads only the
        // cell, the columns set aside and the margin, settled above, and
        // nothing it is about to write.
        self.settle_well_minimum(&cfg);
        let bank = self.bank_physical();
        self.well.width = window_w.saturating_sub(bank).max(1);
        // The frame last, because it follows the size just settled.
        self.well.frame_size = settings::frame_size(&cfg, &self.well);
        self.sync_geometry();
        self.settle_rows();
    }

    /// Find the well's floor as this window's font and `cfg`'s frame now
    /// measure it, and hand it to the bank, so the seam drag stops where the
    /// window's own hint stops.
    fn settle_well_minimum(&mut self, cfg: &Config) {
        self.well_floor = self.well.minimum(|at| settings::frame_size(cfg, at));
        let (width, height) = logical_well_minimum(self.well_floor, self.well.scale_factor());
        self.chassis.set_well_minimum(width, height);
    }

    /// How many rows the bank shows and how they are numbered, as the
    /// chassis says ([`standing::Chassis::rows`]): a drawn bank's count off
    /// the window it now stands in, under its engraved numerals, and the OSD
    /// bank's off the glass, each row numbered as its slot, whether the OSD
    /// bank is up or not, so raising and lowering it re-settle nothing.
    ///
    /// This runs on every resize with no debounce: it is arithmetic over a
    /// `Vec`, and running it on the spot costs nothing. The height the
    /// chassis divides is the window's, in logical pixels, because that is
    /// what the bank column actually stands in.
    fn settle_rows(&mut self) {
        let height = (f64::from(self.window_size.1) / self.well.scale_factor().max(f64::EPSILON))
            .round() as i32;
        let osd = self.osd_cell().map(|cell| (self.osd_glass(), cell));
        let osd = osd.as_ref().map(|(glass, cell)| (glass, *cell));
        let glass_rows = self.well.aside_rows();
        let (rows, numbering) = self.chassis.rows(height, glass_rows, osd);
        if !self.chassis.bank_stands() {
            // What belonged to a bank beside the glass goes with it: the
            // cursor the seam claimed, and the strip hovered or held.
            self.set_seam_cursor(false);
            self.strip_hover = None;
            self.drop_strip();
        }
        self.pager.settle(rows, numbering, &self.channels);
        self.settle_bank();
    }

    /// Tell the window host the bank a window opened next stands with: its width,
    /// which sizes that window, and its least, which floors it. This window's
    /// fold is not in it; its own hint the window host asks it for
    /// ([`Surface::bank_minimum`]). With nothing beside the glass a window
    /// opens with no bank, and both are zero.
    fn announce_bank_width(&self) {
        let Some(proxy) = self.window_host_events.as_ref() else {
            return;
        };
        let (width, minimum) = self.chassis.opening_bank();
        if proxy
            .send_event(WindowHostEvent::SetBankWidth { width, minimum })
            .is_err()
        {
            log::debug!("the window host is gone; the bank width has nowhere to go");
        }
    }

    /// Take a profile the bank has not seen. Re-measuring reads the lamp
    /// font, so it happens on a change and not on a frame. A profile that
    /// names another chassis than the one standing has that one built, at
    /// this window's size, in its place.
    fn apply_chassis_settings(&mut self, cfg: &Config) {
        if *cfg == self.chassis_cfg {
            return;
        }
        match self.chassis.apply_config(cfg) {
            standing::Applied::Ignored => return,
            standing::Applied::Taken => {}
            standing::Applied::Another => {
                let scale = self.well.scale_factor().max(f64::EPSILON);
                let (window_w, window_h) = self.window_size;
                self.chassis = standing::for_config(
                    cfg,
                    f64::from(window_w) / scale,
                    f64::from(window_h) / scale,
                );
            }
        }
        self.chassis_cfg = cfg.clone();
        self.relayout();
        self.announce_bank_width();
    }

    // ---- the redraw path --------------------------------------------

    /// Take whatever the settings say now, before anything is recorded.
    ///
    /// Two things can move, and they are not the same thing:
    ///
    /// * the *font*, which resizes the cell and therefore the grid, so the
    ///   atlas is rebuilt and the session resized;
    /// * everything else, which the chain takes itself, deciding between a
    ///   uniform push and a rebuild by comparing the `Structure` it derives
    ///   from each `Config` (`crt::chain`). `app::settings::classify` names
    ///   the same split but is informational only.
    ///
    /// This is a poll of the handle rather than the settings *callback* an
    /// earlier sketch named, and deliberately: the callback runs on the
    /// watcher's own thread, and the chain, the device and the atlas are the
    /// event loop's. `SettingsHandle::current()` is the published snapshot,
    /// so polling it once per frame sees every edit exactly as the callback
    /// would, on the thread that is allowed to act on it.
    fn apply_live_settings(&mut self) {
        let cfg = self.live_config();
        self.refresh_bindings(&cfg);
        self.refresh_picker(&cfg);
        self.critters.set_reflections(reflection_choices(&cfg.critters));
        self.critters.configure(
            cfg.critters.enabled,
            critter_interval(cfg.critters.minutes),
            cfg.critters.timing == CritterTiming::Random,
            critter_cast(&cfg.critters),
        );

        // Every channel and not only the one on the air: an unattended
        // channel is still reading its shell, and a rate that reached only
        // the visible one would be a different terminal depending on which
        // knob position it was left at.
        let rate = cfg.serial.rate();
        for row in self.channels.rows_mut() {
            row.session.set_rate(rate);
        }

        // The chassis first: it decides how much of the window is glass, and
        // the font sizing below is measured against the glass.
        self.apply_chassis_settings(&cfg);

        let refonted = self.ensure_font(&cfg);
        if refonted || self.inset_moved(&cfg) {
            // Each of them moves the floor: the cell is what the eighty
            // columns are counted in, and the margin and the frame are what
            // is taken off the well before they are counted.
            // `relayout` rather than the floor and the geometry alone: the
            // bank's width is a function of the well's floor, so a font that
            // moves the floor moves the boundary the well is measured from.
            // Settling the floor without re-dividing the window leaves the
            // well the width it had against the old boundary, and the chain
            // then draws a picture of that width at the new boundary's
            // offset, off the right edge of the swapchain.
            self.relayout();
        }

        let well = (self.well.width.max(1), self.well.height.max(1));
        if let (Some(gpu), Some(glass)) = (self.gpu.as_ref(), self.glass.as_mut()) {
            if cfg != glass.applied {
                match glass.chain.apply_settings(&gpu.device, &gpu.queue, &cfg) {
                    Ok(applied) => log::debug!("settings reached the chain: {applied:?}"),
                    Err(e) => log::error!("could not apply settings to the chain: {e}"),
                }
                glass.renderer.set_scheme(grid_scheme(&cfg));
                glass.applied = cfg;
            }

            // The target is the *well*, so a seam drag resizes it too: the
            // glass really is narrower afterwards, and a target still sized to
            // the old well would stretch the picture into the new one. The
            // chain restarts the burn-in itself when its input changes size.
            let (width, height) = well;
            if (glass.target.width, glass.target.height) != (width, height) {
                log::debug!(
                    "target {}x{} -> {width}x{height}",
                    glass.target.width,
                    glass.target.height
                );
                glass.target = Target::new(&gpu.device, width, height, gpu::TARGET_FORMAT);
            }
            // The one discontinuity the chain cannot see: a rebuilt atlas
            // redraws the picture at the same size, and a ghost of the old
            // one would otherwise decay in place over it.
            if refonted {
                glass.chain.burn_in().restart();
            }
        }
    }

    /// Whether `cfg` gives a well of this size another margin or another
    /// frame than the well was divided with, so the window wants dividing
    /// again ([`Self::relayout`], which writes both). The grid and the
    /// pointer pick the two up from [`Well::margin`] and
    /// [`Well::frame_size`], by way of [`Well::term_size`].
    ///
    /// Settings it has weighed once are not weighed again: under them the
    /// inset moves only with the well's size, and every change of that is a
    /// `relayout` of its own.
    fn inset_moved(&mut self, cfg: &Config) -> bool {
        if self.inset_cfg.as_ref() == Some(cfg) {
            return false;
        }
        let moved = (settings::distortion_margin(cfg) - self.well.margin).abs() > f64::EPSILON
            || (settings::frame_size(cfg, &self.well) - self.well.frame_size).abs() > f64::EPSILON;
        self.inset_cfg = Some(cfg.clone());
        moved
    }

    /// Rebuild the atlas if the font the settings ask for is not the font the
    /// atlas holds. Returns whether anything moved.
    ///
    /// The comparison is on the *resolved* font and not on the setting: two
    /// type sizes that round to the same magnification of a pixel face
    /// rasterise the same atlas, and rebuilding it for them would throw the
    /// burn-in ghost away for no visible reason.
    fn ensure_font(&mut self, cfg: &Config) -> bool {
        let entry = font_entry(cfg);
        let request = sizing_request(cfg, self.well.scale_factor());
        let resolved = term::resolve(entry, &request);

        match self.glass.as_ref() {
            Some(glass) if glass.font_name == entry.name && glass.resolved == resolved => {
                return false
            }
            // No glass means no atlas to rebuild and no cell to move: a
            // headless surface takes its well from whoever built it.
            None => return false,
            Some(_) => {}
        }

        self.well.cell = logical_cell(
            FontContext::new(entry).cell_metrics(&resolved),
            &resolved,
            self.well.scale_factor(),
        );
        if let (Some(gpu), Some(glass)) = (self.gpu.as_ref(), self.glass.as_mut()) {
            let (_, font, atlas) = term::build_font(&gpu.device, &gpu.queue, entry, &request);
            glass.renderer.set_scale(resolved.integer_scale);
            glass.renderer.set_atlas(&gpu.device, &gpu.queue, atlas);
            if self.side_font.is_none() {
                glass.side = None;
            }
            glass.font = font;
            glass.font_name = entry.name.to_string();
            glass.resolved = resolved;
            log::info!(
                "font changed to {} at {}px x{}",
                glass.font_name,
                glass.resolved.raster_pixel_size,
                glass.resolved.integer_scale
            );
        }
        true
    }

    /// Record and present one frame.
    fn draw_frame(&mut self) {
        // The window's division, taken before the glass is borrowed: the well
        // is where the chain's picture goes and the column is what the casting
        // is drawn into, and with no bank standing the second of them is empty.
        let bank = self.bank_physical();
        // What stands on the casting: the real rows of the real channel model,
        // exactly what `bank_strips` hands the keyboard and the hit test.
        let strips = self.bank_strips();
        let (column_params, column_pieces) = self.chassis.casting(&strips).unzip();
        let column_pieces = column_pieces.unwrap_or_default();
        // What the chassis letters on the glass beside the session, off the
        // same page and in the screen's own scheme.
        let side_cells = self.glass.as_ref().and_then(|glass| {
            let page = self.pager.page(&self.channels);
            let rows = self.well.aside_rows();
            self.chassis.glass_cells(&page, rows, glass.renderer.scheme())
        });
        // What the pointer has marked, taken before the glass is borrowed
        // for the same reason the division above is. A selection that has
        // been cleared, or was never made, leaves this `None` and the glass
        // shows no highlight at all.
        let no_signal = self.no_signal();
        let plate = self.carrier_plate();
        let marked = self.marked_range();
        // And the link under the pointer, on the same terms.
        let link = self.hover.as_ref().map(|(range, _)| *range);
        // The OSD bank's picture off the model as this frame finds it, laid
        // out in its type's cell, which is measured before the atlas is.
        let osd_type = self.osd_face().zip(self.osd_cell());
        let osd = osd_type.and_then(|(_, cell)| self.osd_picture(Instant::now(), cell));
        let osd_chars: Vec<char> = osd.iter().flat_map(crate::osd::Picture::chars).collect();

        // If acquisition fails (e.g. occlusion) or there is no channel,
        // wait for an external redraw before requesting another fade frame.
        if let Some(glass) = self.glass.as_mut() {
            glass.fade.suspended = true;
        }
        let Some(gpu) = self.gpu.as_mut() else { return };
        let Some(mut frame) = gpu.acquire() else {
            return;
        };

        let (glass, on_air) = match (self.glass.as_mut(), self.channels.current_mut()) {
            (Some(glass), Some(on_air)) => (glass, on_air),
            // A window with no chain or no child still has to put something on
            // the screen, or the compositor shows whatever was there before.
            (glass, _) => {
                // No glass means no marks reach the query set, so timing
                // this frame is withdrawn rather than resolved half-written.
                frame.discard_timing();
                frame.clear();
                // The bank the user paged to is still theirs to look at, so the
                // casting and the message go on through the badge pass.
                if let (Some(glass), Some(message)) = (glass, no_signal) {
                    let (width, height) = (glass.target.width, glass.target.height);
                    let entries = message.map(|text| crate::chrome::Entry {
                        text,
                        opacity: crate::overlay::NOTICE_OPACITY,
                    });
                    for c in entries.iter().flat_map(|e| e.text.chars()) {
                        glass.renderer.admit_glyph(&gpu.device, &gpu.queue, &mut glass.font, c, false);
                    }
                    // The list a chassis letters on the glass goes through
                    // the chain with no session beside it, standing where it
                    // stands beside a full grid.
                    if let Some(cells) = side_cells.as_ref() {
                        glass.letter_side(gpu, cells, &self.well, self.side_font.as_ref());
                        glass.draw_side(gpu, &mut frame, wgpu::LoadOp::Clear(wgpu::Color::BLACK));
                        let now = Instant::now();
                        let time = glass.pacing.tick(now);
                        let params = glass.chain_params(
                            self.well.scale_factor(),
                            time,
                            self.degauss.sample(now),
                        );
                        glass.run_chain(gpu, &mut frame, bank, &params, time, &mut self.logged_clip);
                    }
                    let osd_draw = osd.as_ref().and_then(|picture| {
                        let (osd_face, osd_cell) = osd_type?;
                        let held = osd::OsdType::ready(
                            &mut glass.osd_type,
                            &gpu.device,
                            &gpu.queue,
                            osd_face,
                            osd_cell,
                            &osd_chars,
                        )?;
                        Some(crate::chrome::OsdDraw { picture, atlas: &held.atlas })
                    });
                    glass.chrome.render(
                        &gpu.device,
                        &gpu.queue,
                        &mut frame.encoder,
                        &frame.view,
                        (bank + width, height),
                        (bank, height),
                        (width, height),
                        self.well.scale_factor(),
                        column_params.as_ref(),
                        &column_pieces,
                        Some(crate::chrome::Badges {
                            atlas: glass.renderer.atlas(),
                            scale: glass.resolved.integer_scale,
                            entries: &entries,
                            osd: osd_draw,
                        }),
                    );
                }
                gpu.present(frame);
                return;
            }
        };

        let scale_factor = self.well.scale_factor();

        // One instant for the whole frame: the chain's clock and the degauss
        // transient are two readings of the same moment.
        let now = Instant::now();
        let time = glass.pacing.tick(now);
        let degauss = self.degauss.sample(now);

        glass.renderer.sync(
            &gpu.device,
            &gpu.queue,
            &mut glass.font,
            on_air.session.term_mut(),
            &mut on_air.scroll,
            marked.as_ref(),
            link.as_ref(),
        );
        // What the input method is composing goes into the grid, at the
        // cursor, before the grid is drawn, so it runs through the CRT chain
        // with the rest of the tube rather than floating flat over it
        // (`term::render::GridRenderer::set_preedit`).
        glass.renderer.set_preedit(
            &gpu.device,
            &gpu.queue,
            &mut glass.font,
            &self.ime.preedit,
        );

        // The critter, off the same instant as the chain's clock above, and
        // painted into the cells for the reason the pre-edit just was: in the
        // grid it wears the phosphor and bends with the tube. The renderer
        // rebuilds only the rows it arrived on or left, so the frames where
        // it has not moved, which is most of them, cost nothing.
        let (cols, rows) = (glass.renderer.cols(), glass.renderer.rows());
        let preview = std::mem::take(&mut self.preview_requested);
        if self.unattended {
            self.critters.withdraw();
        } else {
            if preview {
                self.critters.preview(now, rows);
            }
            self.critters.tick(now, cols, rows);
        }
        glass.renderer.set_critter(
            &gpu.device,
            &gpu.queue,
            &mut glass.font,
            self.critters.cells(),
        );

        // The grid stands in the target where the well puts it
        // (`Well::grid_left`, `Well::grid_top`): what the frame covers, the
        // margin and the remainder of dividing the glass by the cell stand
        // around it.
        let (target_width, target_height) = (glass.target.width, glass.target.height);
        let (grid_width, grid_height) = glass.renderer.pixel_size();
        let geometry = (target_width, target_height, grid_width, grid_height);
        if glass.logged_geometry != Some(geometry) {
            glass.logged_geometry = Some(geometry);
            log::debug!(
                "frame {}: {}x{} cells, grid {grid_width}x{grid_height} centred in \
                 target {target_width}x{target_height}",
                time.index,
                glass.renderer.cols(),
                glass.renderer.rows(),
            );
        }
        if let Some(cells) = side_cells.as_ref() {
            glass.letter_side(gpu, cells, &self.well, self.side_font.as_ref());
        }
        // A position between two lines draws the picture that fraction of a
        // row up from there (`term::viewport`), in whole raster pixels.
        let shift = on_air.scroll.raster_shift(glass.renderer.atlas().cell.height as f32);
        glass.renderer.set_origin(
            self.well.grid_left(grid_width) as i32,
            self.well.grid_top(grid_height) as i32,
            shift,
        );

        // One encoder, three recordings: the grid into the offscreen target,
        // the chain from that target into the well's rectangle of the swapchain
        // image, and the bank column's casting over the rest. The clear
        // is opaque black because the bloom pass reads the alpha of what it
        // blurs as its own mask, and a transparent surround would mask the
        // glow away at the edges.
        //
        // The frame-stats timing marks straddle each recording plus the
        // frame as a whole; `Frame::mark` is a no-op when this frame is not being
        // GPU-timed, so every call site here is unconditional. The column's
        // marks bracket its `if` rather than sitting inside it, so the query
        // set is always eight-for-eight written even with the chassis
        // hidden -- a hidden-column frame legitimately measures ~0 there.
        frame.mark(Mark::FrameStart);
        frame.mark(Mark::GridStart);
        glass.renderer.draw(
            &gpu.queue,
            &mut frame.encoder,
            &glass.target.view,
            target_width,
            target_height,
            wgpu::LoadOp::Clear(wgpu::Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            }),
        );
        if side_cells.is_some() {
            glass.draw_side(gpu, &mut frame, wgpu::LoadOp::Load);
        }
        frame.mark(Mark::GridEnd);
        frame.mark(Mark::ChainStart);
        let mut params = glass.chain_params(scale_factor, time, degauss);
        if let Some((scene, elapsed)) = self.critters.reflection_at(now) {
            params.set("ReflectionRoom", f32::from(scene as u8));
            params.set("ReflectionSeconds", elapsed.as_secs_f32());
        }
        let (bank, well) =
            glass.run_chain(gpu, &mut frame, bank, &params, time, &mut self.logged_clip);
        frame.mark(Mark::ChainEnd);
        // The casting is chrome, so it goes on afterwards rather than
        // through. It also has to: the chain's last pass cleared this whole
        // image before drawing its rectangle of it, so what stands to the left
        // of the well right now is transparent black.
        //
        // The two rectangles the chrome takes are in different rulers on
        // purpose: the column is physical because it is a scissor, and the
        // well reaches the chrome physical and is put on the casting's
        // logical ruler there.
        //
        // The size badge rides along, over the glass and over the casting
        // both, drawn topmost. It is centred in the *well*, so it starts
        // where the column stops. `opacity` gates it: the window host's overlay
        // reports zero whenever the badge is not up, and the mount draws
        // nothing rather than a transparent quad.
        //
        // `showTerminalSize` is gated here and not at the state machine,
        // because it is live-reloadable and this is the side of the seam that
        // holds live settings: `glass.applied` is whatever the last config
        // edit said, and the window host holds no settings. This stops the drawing
        // itself rather than the timer that drives it.
        //
        // Below it, in the stack's second slot, whatever the appliance itself
        // has to say this moment (`crate::overlay::Notice`): a write queue
        // that shed, a look that was saved. This is not gated by
        // `showTerminalSize` either -- the setting is about the resize
        // badge, and hiding a loss behind a cosmetic switch would be a
        // second way to lose the news. Under both, held, the carrier's plate
        // (`Self::carrier_plate`).
        frame.mark(Mark::ChromeStart);
        let window = (bank + well.0, well.1);
        let badge_opacity = if glass.applied.general.show_terminal_size {
            self.size_badge.1
        } else {
            0.0
        };
        let mut entries = vec![
            crate::chrome::Entry {
                text: &self.size_badge.0,
                opacity: badge_opacity,
            },
            crate::chrome::Entry {
                text: self.notice.text(),
                opacity: self.notice.opacity_at(now),
            },
        ];
        entries.extend(plate.iter().map(|text| crate::chrome::Entry {
            text,
            opacity: crate::overlay::NOTICE_OPACITY,
        }));
        // The badges strike their words from the terminal's atlas, which
        // holds only what the grid has drawn: a letter no screen has shown
        // yet is brought in here, or the badge would draw a gap for it.
        for c in entries.iter().filter(|e| e.opacity > 0.0).flat_map(|e| e.text.chars()) {
            glass.renderer.admit_glyph(&gpu.device, &gpu.queue, &mut glass.font, c, false);
        }
        // The OSD bank's picture is struck from its own type's atlas, which
        // takes what it does not hold the same way.
        let osd_draw = osd.as_ref().and_then(|picture| {
            let (osd_face, osd_cell) = osd_type?;
            let held = osd::OsdType::ready(
                &mut glass.osd_type,
                &gpu.device,
                &gpu.queue,
                osd_face,
                osd_cell,
                &osd_chars,
            )?;
            Some(crate::chrome::OsdDraw { picture, atlas: &held.atlas })
        });
        glass.chrome.render(
            &gpu.device,
            &gpu.queue,
            &mut frame.encoder,
            &frame.view,
            window,
            (bank, well.1),
            well,
            scale_factor,
            column_params.as_ref(),
            &column_pieces,
            Some(crate::chrome::Badges {
                atlas: glass.renderer.atlas(),
                scale: glass.resolved.integer_scale,
                entries: &entries,
                osd: osd_draw,
            }),
        );
        frame.mark(Mark::ChromeEnd);
        frame.mark(Mark::FrameEnd);
        gpu.present(frame);
        glass.fade.presented(
            (on_air.scroll.screen(), on_air.scroll.top(), shift),
            params.burn_in(),
            glass.chain.last_burn_in_decay().unwrap_or(1.0),
        );
    }

    /// Bring the scroll position of the channel on the air up to its
    /// terminal and to the rows the glass shows: after output, on arrival,
    /// and at a new geometry.
    pub(super) fn sync_scroll(&mut self) {
        let size = self.well.term_size();
        let compact = self.settings.as_ref().map_or(self.base.general.compact_rows, |handle| {
            handle.with(|cfg| cfg.general.compact_rows)
        });
        let height = u32::from(size.cell_height) / self.raster_scale() as u32;
        if let Some(row) = self.channels.current_mut() {
            row.scroll.set_compact_rows(compact.then_some(height));
            row.scroll.sync(row.session.term(), size.rows());
        }
    }

    fn sync_geometry(&mut self) {
        let size = self.well.term_size();
        // Every channel, not only the one on the air. There is one rectangle
        // of glass in the appliance and every channel is laid into it, so a
        // channel resized only when it came back to the screen would redraw
        // its whole screen at the moment it was looked at -- resizing every
        // channel up front avoids exactly that flicker.
        let tall = self.channels.rows_mut().map(|r| (&mut r.session, r.height));
        let wires = self.banks.values_mut().filter_map(|r| r.wire.as_mut()).map(|w| (w, 1));
        for (session, height) in tall.chain(wires) {
            if let Err(e) = session.well_resized(size.taller(height)) {
                log::error!("could not resize the pty: {e}");
                self.notice.raise("could not resize the pty", Instant::now());
            }
        }
        // The picker's page is bytes already parsed, so a reflow leaves it
        // ragged: paint it again at the new geometry.
        self.paint_picker();
        self.sync_scroll();
        self.settle_selection_columns();
        // At a new geometry the cells under the pointer are other cells: a
        // gesture made over the old ones ends. A sync at the geometry already
        // fitted (a settings reload, a configure at the same size) leaves a
        // drag standing. The link under the pointer is asked again either way.
        let geometry = (self.well, self.window_size);
        if self.synced_geometry.replace(geometry) != Some(geometry) {
            self.end_gesture();
        }
        self.refresh_hover();
        // The client-size law's resize half: the glass's grid to every
        // gateway, debounced by the gateway itself against the drag's burst.
        self.set_client_size();
        if let Some(gpu) = self.gpu.as_mut() {
            // The swapchain is the whole window; only the chain's picture is
            // the well.
            gpu.resize(self.window_size.0, self.window_size.1);
        }
    }

    /// The grid on the air, as the pointer, the selection and the caret
    /// measure it: the grid's own columns, which a tmux pane takes from tmux
    /// and not from the glass, and the rows of it the glass shows, in the
    /// glass's cell. `None` with no channel on the air.
    pub(super) fn on_air_size(&self) -> Option<TermSize> {
        let row = self.channels.current()?;
        let term = row.session.term();
        let (width, height) = self.well.physical_cell();
        Some(TermSize::new(term.grid.columns(), row.scroll.glass_rows(term), width, height))
    }

    /// A selection is a linear index over a grid of a given width, so it
    /// means something else at a new one. Konsole cleared it on resize for
    /// exactly that reason, and `set_columns` does. The width is the grid's
    /// on the air, which a channel switch or tmux's report can change with
    /// the glass standing still.
    pub(super) fn settle_selection_columns(&mut self) {
        let Some(cols) = self.on_air_size().map(|size| size.cols()) else {
            return;
        };
        if self.selection.columns() != cols {
            if self.gesture.dragging {
                log::debug!("{cols} columns mid-drag: the drag marks nothing more");
            }
            self.selection.set_columns(cols);
            if let Some(find) = self.find.as_mut() {
                find.clear_mark();
            }
        }
    }

    /// Send bytes to the channel on the air. Public because a paste, a mouse
    /// report and a test's scripted input all mean the same thing to the child.
    pub fn write(&mut self, bytes: &[u8]) {
        if let Some(session) = self.channels.session_mut() {
            if let Err(e) = session.write(bytes) {
                log::error!("could not write to the pty: {e}");
                self.notice.raise("could not write to the pty", Instant::now());
            }
        }
    }

    /// The [`selection::Gesture`] is assembled at each call site rather than
    /// held, because the window is read off `self` and the grid is borrowed
    /// out of the channel model.
    fn begin_selection(&mut self, cell: (usize, usize), side: Side, mods: term::pointer::Modifiers) {
        let Some(win) = self.selection_window() else {
            return;
        };
        let Some(session) = self.channels.session_mut() else {
            return;
        };
        let gesture = Gesture {
            term: session.term_mut(),
            win,
            side,
        };
        self.selection.press(gesture, cell, mods);
    }

    fn drag_selection_to(&mut self, cell: (usize, usize), side: Side) {
        let Some(win) = self.selection_window() else {
            return;
        };
        let Some(session) = self.channels.session_mut() else {
            return;
        };
        let gesture = Gesture {
            term: session.term_mut(),
            win,
            side,
        };
        self.selection.drag_to(gesture, cell);
    }

    fn select_word_at(&mut self, cell: (usize, usize), side: Side) -> Option<String> {
        let win = self.selection_window()?;
        let session = self.channels.session_mut()?;
        let gesture = Gesture {
            term: session.term_mut(),
            win,
            side,
        };
        self.selection.double_click(gesture, cell)
    }

    fn select_line_at(&mut self, cell: (usize, usize), side: Side) -> Option<String> {
        let win = self.selection_window()?;
        let session = self.channels.session_mut()?;
        let gesture = Gesture {
            term: session.term_mut(),
            win,
            side,
        };
        self.selection.triple_click(gesture, cell)
    }

    fn end_selection(&mut self, side: Side) -> Option<String> {
        let win = self.selection_window()?;
        let session = self.channels.session_mut()?;
        let gesture = Gesture {
            term: session.term_mut(),
            win,
            side,
        };
        self.selection.release(gesture)
    }

    /// Selecting writes the primary selection and nothing else, which is
    /// what the middle button pastes. The clipboard is left where the user
    /// put it: a run marked to paste two lines down must not cost them what
    /// they copied ten minutes ago.
    fn copy_on_select(&mut self, text: Option<String>) {
        self.marked_text = text.clone();
        let Some(text) = text.filter(|t| !t.is_empty()) else {
            return;
        };
        self.clipboard.set(clipboard::Target::Primary, &text);
    }

    /// A mark left on the glass covers what a copy yields. Once the session
    /// has rewritten the cells under it (a redraw in place, a switch to the
    /// other screen), the mark goes; PRIMARY keeps what was selected.
    fn unmark_if_rewritten(&mut self) {
        if self.gesture.dragging || self.marked_text.is_none() {
            return;
        }
        let Some(win) = self.selection_window() else {
            return;
        };
        let Some(session) = self.channels.session_mut() else {
            return;
        };
        let gesture = Gesture {
            term: session.term_mut(),
            win,
            side: Side::Left,
        };
        if self.selection.selected_text(gesture) != self.marked_text {
            self.selection.clear();
            self.marked_text = None;
        }
    }

    /// `Ctrl+Shift+C`. The selection is on the primary selection already;
    /// this is what puts it on the clipboard, where a browser or an editor
    /// will look for it.
    fn copy_selection(&mut self) {
        let Some(text) = self
            .clipboard
            .last(clipboard::Target::Primary)
            .map(str::to_owned)
        else {
            return;
        };
        self.clipboard.set(clipboard::Target::Clipboard, &text);
    }

    /// `force_bracketed` is the pointer's Ctrl asking for brackets the
    /// terminal's own mode did not.
    fn paste_from(&mut self, target: clipboard::Target, force_bracketed: bool) {
        // The OSD bank holds a paste as it holds the keys, a question's line
        // included.
        if self.chassis.takes_keys() {
            return;
        }
        let text = self.clipboard.get(target);
        // An empty selection is nothing to type, and typing it would still
        // send a pair of paste brackets to a program waiting for a command.
        // A question standing on the air takes the paste instead of the wire.
        if text.is_empty() || self.paste_into_prompt(&text) {
            return;
        }
        // The terminal's own DECSET 2004 decides bracketing; the routing
        // table asks for it too when Ctrl was held.
        let bracketed = force_bracketed || self.mode_contains(Mode::BRACKETED_PASTE);
        let bytes = clipboard::bracket_paste(&text, bracketed);
        self.type_bytes(&bytes);
    }
}

impl Surface for TerminalSurface {
    fn resized(&mut self, size: winit::dpi::PhysicalSize<u32>) {
        log::debug!("resized: {}x{}", size.width, size.height);
        self.window_size = (size.width.max(1), size.height.max(1));
        self.relayout();
    }

    fn scale_factor_changed(&mut self, scale_factor: f64) {
        self.well.set_scale_factor(scale_factor);
        if let Some(window) = self.window.as_ref() {
            let physical = window.inner_size();
            self.window_size = (physical.width.max(1), physical.height.max(1));
        }
        // The face is resolved at the new density before the grid is
        // refitted, so the session sees one resize rather than two. A face
        // that resolves the same keeps the cell `set_scale_factor` left.
        let cfg = self.live_config();
        self.ensure_font(&cfg);
        self.relayout();
    }

    fn redraw(&mut self) {
        self.apply_live_settings();
        self.sync_scroll();
        self.draw_frame();
    }

    fn set_size_badge(&mut self, text: &str, opacity: f32) {
        if self.size_badge.0 != text {
            self.size_badge.0.clear();
            self.size_badge.0.push_str(text);
        }
        self.size_badge.1 = opacity;
    }

    fn cell_size(&self) -> winit::dpi::PhysicalSize<u32> {
        // The same arithmetic the grid is divided by.
        let (width, height) = self.well.physical_cell();
        winit::dpi::PhysicalSize::new(u32::from(width).max(1), u32::from(height).max(1))
    }

    fn grid_size(&self, _window: winit::dpi::PhysicalSize<u32>) -> GridSize {
        // The well's grid, which `resized` has just divided off the window:
        // the bank's column, the frame and the margin are not the grid's,
        // and this is the size every session is given (`sync_geometry`).
        let size = self.well.term_size();
        GridSize {
            columns: u32::try_from(size.cols()).unwrap_or(u32::MAX),
            rows: u32::try_from(size.rows()).unwrap_or(u32::MAX),
        }
    }

    fn bank_minimum(&self) -> u32 {
        self.chassis.bank_minimum()
    }

    fn well_minimum(&self) -> winit::dpi::PhysicalSize<u32> {
        let (width, height) = self.well_floor;
        winit::dpi::PhysicalSize::new(width, height)
    }

    fn key_pressed(&mut self, event: &winit::event::KeyEvent, modifiers: ModifiersState) {
        self.attended();
        let chord_key = chord_key(event, modifiers);
        if event.repeat {
            use crate::bindings::{Action, Bound};
            match self.binding(&chord_key, &event.logical_key, modifiers) {
                Some((_, Bound::Action(Action::PreviewReflection | Action::ToggleFontMenu))) => return,
                Some((_, Bound::Action(Action::SelectChannel | Action::StoreChannel)))
                    if self.chassis.digit_opens_slot() => return,
                _ => {}
            }
        }
        self.key_input_as(&chord_key, &event.logical_key, key_text(event), modifiers);
    }

    fn ime(&mut self, event: &Ime) {
        self.ime_input(event);
    }

    // The five pointer events, each one line: what they mean is
    // [`super::pointer`]'s, and the trait's names are winit's.
    fn mouse_pressed(
        &mut self,
        button: MouseButton,
        position: PhysicalPosition<f64>,
        modifiers: ModifiersState,
    ) {
        self.on_mouse_pressed(button, position, modifiers);
    }

    fn mouse_released(
        &mut self,
        button: MouseButton,
        position: PhysicalPosition<f64>,
        modifiers: ModifiersState,
    ) {
        self.on_mouse_released(button, position, modifiers);
    }

    fn cursor_moved(&mut self, position: PhysicalPosition<f64>, modifiers: ModifiersState) {
        self.on_cursor_moved(position, modifiers);
    }

    fn cursor_left(&mut self) {
        self.on_cursor_left();
    }

    fn mouse_wheel(&mut self, delta: MouseScrollDelta, modifiers: ModifiersState) {
        self.on_mouse_wheel(delta, modifiers);
    }

    fn focus_changed(&mut self, focused: bool) {
        self.on_focus_changed(focused);
    }

    fn tick(&mut self) -> Tick {
        if self.channels.is_empty() {
            return Tick::default();
        }
        if self.eof {
            return Tick {
                finished: true,
                ..Tick::default()
            };
        }
        let bytes = self.pump();
        // Output written while the view is scrolled up moves the offset,
        // because the history under the view grew; the terminal is the
        // authority and this is where the scroll position hears about it.
        self.sync_scroll();
        // A wheel glide moves the picture on every frame until it arrives.
        // Its frames are the output governor's: a picture that moved is
        // output as far as the screen is concerned, and the governor already
        // paces that to the frame rate and wakes the loop for it.
        let gliding = self.is_gliding();
        if gliding {
            if let Some(row) = self.channels.current_mut() {
                row.scroll.advance(row.session.term_mut(), Instant::now());
            }
            self.output_pending = true;
        }
        // Either moves the text under a pointer at rest, and the link under
        // it with the text.
        if bytes > 0 || gliding {
            self.refresh_hover();
        }
        // Where the caret is, for the input method's candidate window.
        self.publish_ime_cursor();
        if self.eof {
            log::info!("the last channel is gone; closing");
            return Tick {
                finished: true,
                ..Tick::default()
            };
        }
        let now = Instant::now();
        let poll = now + POLL_INTERVAL;
        // The soonest sync deadline of any channel, not only the visible one:
        // an unattended channel's synchronised update has to end on time too,
        // or its screen is half-applied when the knob turns back to it.
        let mut wake_at = self
            .channels
            .rows_mut()
            .filter_map(|row| row.session.sync_deadline())
            .fold(poll, Instant::min);
        if let Some(deadline) = self.chord_wake(now) {
            wake_at = wake_at.min(deadline);
        }

        // Losing focus stops continuous animation, but a visible window
        // still needs to finish fading the last scroll or burst of output.
        self.unattended = !self.focused || now.duration_since(self.last_input) >= UNATTENDED_AFTER;
        let mut effects_due = false;
        let animate = self.glass.as_mut().is_some_and(|glass| {
            glass.fade.output |= bytes > 0;
            !self.unattended || glass.fade.needs_frame()
        });
        if animate {
            let cfg = self.live_config().general;
            let interval = EFFECTS_BASE_FRAME * cfg.effects_frame_skip.max(1) as u32;
            match self.next_effects_frame {
                Some(at) if at > now => wake_at = wake_at.min(at),
                _ => {
                    effects_due = true;
                    self.next_effects_frame = Some(now + interval);
                    wake_at = wake_at.min(now + interval);
                }
            }
        } else {
            // Nothing owed while the picture is held, and the first frame
            // after somebody comes back is owed at once rather than an
            // interval later.
            self.next_effects_frame = None;
        }

        // The critters' own deadline: the next column of a crossing in hand,
        // or the instant the next one is due. A deadline in the future is
        // something to sleep until; a deadline already past is a frame owed
        // now, and it has to be *asked for*, because `draw_frame` is the only
        // thing that advances a crossing. A wake that draws nothing would
        // leave the step where it was and the deadline where it was, and the
        // loop would spin on a `WaitUntil` in the past for as long as the
        // critter was on screen.
        //
        // Gated on the glass for the reason the effects clock above is: a
        // window with nothing to draw on owes the critters no frames.
        // A hovered title's roll: a frame each step until the last letter is
        // in the window, and a wake for the next one.
        let (rolled, next_step) = self.strip_roll(now);
        let roll_due = rolled != self.strip_rolled;
        self.strip_rolled = rolled;
        if let Some(at) = next_step {
            wake_at = wake_at.min(at);
        }

        let mut critter_due = false;
        if self.glass.is_some() {
            if self.unattended {
                // A crossing in hand when the chair empties comes off, and
                // the frame that takes it off is owed here. INVARIANTS.md
                // has the critters gone once they have stopped drawing, and
                // a held picture with one frozen into it is not gone. The
                // arrival due is forfeited, not banked for the return.
                critter_due = self.critters.withdraw();
            } else {
                match self.critters.wake_at(now) {
                    Some(at) if at > now => wake_at = wake_at.min(at),
                    Some(_) => critter_due = true,
                    None => {}
                }
            }
        }

        if let Some(at) = self.osd_wake(now) {
            wake_at = wake_at.min(at);
        }

        // The output governor (see [`Self::next_output_frame`]): output asks
        // for a frame at most once per [`EFFECTS_BASE_FRAME`], and output
        // that arrived between frames is carried as pending, so the frame it
        // waits for is always asked for. An effects frame paints everything
        // anyway, so it discharges the pending output with it.
        if bytes > 0 {
            self.output_pending = true;
        }
        let mut output_due = false;
        if self.output_pending {
            match self.next_output_frame {
                Some(at) if at > now && !effects_due => wake_at = wake_at.min(at),
                _ => {
                    output_due = true;
                    self.output_pending = false;
                    self.next_output_frame = Some(now + EFFECTS_BASE_FRAME);
                }
            }
        }

        Tick {
            redraw: output_due || effects_due || critter_due || roll_due,
            wake_at: Some(wake_at),
            finished: false,
        }
    }

    /// The window's title tracks the current channel's title. `None` falls
    /// back to the application's name, which the window host already holds as its
    /// identity.
    fn title(&self) -> Option<String> {
        self.channels.current_title().map(String::from)
    }

    /// The release of the chord modifier commits whatever digits are
    /// waiting. winit has no key-release filter of its own, so the edge is
    /// taken off the modifier state the window host already tracks: the modifier
    /// was down, and now it is not.
    fn modifiers_changed(&mut self, modifiers: ModifiersState) {
        let down = crate::chord::modifier_down(modifiers);
        let released = self.chord_modifier && !down;
        self.chord_modifier = down;
        if released {
            self.commit_chord();
        }
        // The chord that opens a link, pressed or let go with the pointer
        // resting on one, is the other edge a surface reads here.
        self.modifiers = modifiers_from(modifiers);
        self.refresh_hover();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crt::{DegaussState, Geometry, Params};

    #[test]
    fn checked_reflections_follow_the_settings_order() {
        let mut settings = CritterSettings::default();
        assert_eq!(reflection_choices(&settings).count(), 0);
        settings.new_vegas_flash = true;
        settings.robco_breach = true;
        assert_eq!(
            reflection_choices(&settings).collect::<Vec<_>>(),
            [Reflection::AtomicFlash, Reflection::ContainmentBreach]
        );
        settings.chiba_patrol = true;
        settings.summer_thunderstorm = true;
        settings.midnight_express = true;
        settings.volcanic_tremor = true;
        settings.helicopter_searchlight = true;
        settings.tram_28 = true;
        settings.orbital_reentry = true;
        settings.photographic_flash = true;
        settings.auroral_substorm = true;
        let ids: Vec<_> = reflection_choices(&settings).map(|scene| scene as u8).collect();
        assert_eq!(ids, (1..=11).collect::<Vec<_>>());
    }

    #[test]
    fn phosphor_fade_finishes_after_the_last_scroll_or_output_frame() {
        let mut fade = PhosphorFade::default();
        let view = (1, 0, 0);
        fade.presented(view, 0.05, 0.0);
        assert_eq!(fade.remaining, 0.0);
        fade.presented((1, -1, 0), 0.05, 1.0);
        assert_eq!(fade.remaining, 1.0);
        fade.presented((1, -1, 0), 0.05, 0.75);
        assert_eq!(fade.remaining, 0.25);
        assert!(fade.needs_frame());
        fade.suspended = true;
        assert!(!fade.needs_frame());
        let shifted = (1, -1, 3);
        fade.presented(shifted, 0.05, 0.5);
        assert_eq!(fade.remaining, 1.0);
        assert!(fade.needs_frame());
        for _ in 0..5 {
            fade.presented(shifted, 0.05, 0.25);
        }
        assert_eq!(fade.remaining, 0.0);
        fade.output = true;
        fade.presented(shifted, 0.05, 1.0);
        assert_eq!(fade.remaining, 1.0);
        fade.presented(view, 0.0, 1.0);
        assert_eq!(fade.remaining, 0.0);
    }

    /// One frame's uniforms from a geometry, with the clock and the transient
    /// held still.
    fn params(cfg: &Config, geom: &Geometry) -> Params {
        Params::build(
            cfg,
            geom,
            crt::FrameTime {
                elapsed: 0.0,
                now: 0.0,
                delta: 0.0,
                index: 0,
            },
            DegaussState::IDLE,
        )
    }

    /// `crt::Geometry`'s `output_*` is in logical pixels, and the render
    /// target is physical. On an ordinary display the two are the same number
    /// and nothing shows; at scale factor 2 the difference is the whole of
    /// `normalizedScreenScale`, and with it the curvature and the moulding.
    #[test]
    fn the_chain_is_measured_in_logical_pixels_on_a_2x_display() {
        let cfg = Config::default();

        // The same window, twice: 1024x768 logical on a 1x display, and the
        // same 1024x768 logical on a 2x one, where the target is 2048x1536.
        // The font is twice the raster scale on the 2x display for the same
        // reason the target is twice the size.
        let one = chain_geometry((1024, 768), 1, 24, &cfg, 1.0);
        let two = chain_geometry((2048, 1536), 2, 48, &cfg, 2.0);

        assert_eq!((one.output_width, one.output_height), (1024.0, 768.0));
        assert_eq!(
            (two.output_width, two.output_height),
            (1024.0, 768.0),
            "the same window is the same size in logical pixels whatever the \
             display's scale factor"
        );

        // Which is the point: every uniform measured in logical pixels,
        // directly or through the screen scale, is the same on both, rather
        // than half on the 2x display.
        let (a, b) = (params(&cfg, &one), params(&cfg, &two));
        for name in ["ScreenCurvature", "FrameSize", "screenRadius"] {
            let (x, y) = (a.get(name).unwrap(), b.get(name).unwrap());
            assert!(
                (x - y).abs() < 1e-6,
                "{name} is {x} at 1x and {y} at 2x; the window is the same size"
            );
        }

        // The raster grid is not a length, so it is *not* logical: it is a
        // count of unscaled font pixels, and the 2x display fits the same
        // number of them across because its font is scaled up to match.
        assert_eq!(one.virtual_width, two.virtual_width);
        assert_eq!(one.virtual_height, two.virtual_height);

        // And the rasterization fade still measures device pixels per raster
        // pixel, which is where the ratio comes back in: a 2x display at
        // twice the integer scale is the same density.
        assert!(
            (a.get("RasterizationIntensity").unwrap() - b.get("RasterizationIntensity").unwrap())
                .abs()
                < 1e-6
        );
    }

    /// The virtual width is `floor(width / (scale * font_width))` and the
    /// virtual height is `floor(height / scale)`. Both terms of the width
    /// matter -- a narrowed font packs more columns of raster into the same
    /// glass, and the mask is spaced by the count.
    #[test]
    fn the_virtual_resolution_takes_the_font_width_and_floors() {
        let mut cfg = Config::default();
        assert_eq!(cfg.screen.font_width, 1.0);
        let wide = chain_geometry((1000, 750), 3, 24, &cfg, 1.0);
        // floor(1000/3) = 333, not 333.33; floor(750/3) = 250 exactly.
        assert_eq!(wide.virtual_width, 333.0);
        assert_eq!(wide.virtual_height, 250.0);

        cfg.screen.font_width = 0.5;
        let narrow = chain_geometry((1000, 750), 3, 24, &cfg, 1.0);
        assert_eq!(narrow.virtual_width, 666.0);
        assert_eq!(
            narrow.virtual_height, 250.0,
            "font width narrows the columns and leaves the rows alone"
        );
    }

    /// A display-scale change the face resolves the same at, a bitmap face's
    /// integer magnification rounding to 1 at both 1.0 and 1.25, leaves the
    /// well dividing by the cell the face draws at the new scale.
    #[test]
    fn a_scale_change_the_face_rounds_the_same_at_divides_by_the_drawn_cell() {
        let mut cfg = Config::default();
        cfg.screen.font_name = "IBM_VGA_8x16".into();
        cfg.screen.pixel_scale = 1;
        let entry = font_entry(&cfg);
        let at = |scale_factor: f64| {
            let resolved = term::resolve(entry, &sizing_request(&cfg, scale_factor));
            let metrics = FontContext::new(entry).cell_metrics(&resolved);
            let cell = logical_cell(metrics, &resolved, scale_factor);
            (resolved, Well::new(1600, 1000, scale_factor, cell))
        };
        let (before, mut well) = at(1.0);
        let (after, drawn) = at(1.25);
        assert_eq!(before, after, "the face resolves the same at both scales");

        well.set_scale_factor(1.25);
        assert_eq!(well.physical_cell(), drawn.physical_cell());
        assert_eq!(well.term_size(), drawn.term_size());
    }

    /// Done-test: the well's grid is inset by `settings::distortion_margin`
    /// on every edge before its own column/row count is taken -- the space
    /// the grid is sized from shrinks by twice the margin on each axis,
    /// `margin` itself being a lerp between two configured bounds plus a
    /// curvature term ([`settings::distortion_margin`], the same derivation
    /// [`TerminalSurface::relayout`] sets [`Well::margin`] by).
    #[test]
    fn the_grid_is_inset_by_the_distortion_margin_before_dividing_by_the_cell() {
        let mut cfg = Config::default();
        cfg.chassis = config::presets::chassis_kit(config::ChassisName::Multisync);
        cfg.screen.margin = 0.4;
        cfg.screen.screen_radius = 0.7;

        // The formula, spelled out independently of
        // `settings::distortion_margin` so this test would notice either
        // side drifting from the other.
        let lint = |a: f64, b: f64, t: f64| a + (b - a) * t;
        let screen_radius = lint(4.0, 120.0, 0.7);
        let expected_margin_logical =
            lint(1.0, 40.0, 0.4) + (1.0 - std::f64::consts::FRAC_1_SQRT_2) * screen_radius;
        let margin_logical = settings::distortion_margin(&cfg);
        assert!(
            (margin_logical - expected_margin_logical).abs() < 1e-9,
            "{margin_logical} != {expected_margin_logical}"
        );

        // A sampled well size and DPR, not defaults, so the inset is a real
        // number of pixels rather than an edge case.
        let scale_factor = 1.5;
        let mut well = Well::new(1000, 820, scale_factor, CellSize::new(9.0, 18.0));
        well.margin = margin_logical;

        let size = well.term_size();
        assert_eq!(
            (size.cols(), size.rows()),
            (62, 25),
            "875x695 physical pixels left after a 125px (round(2 * 41.55.. * 1.5)) \
             inset, divided by the 14x27 physical cell"
        );

        // Positioning: the well centres the grid at a whole-pixel origin
        // (`Well::grid_left`, `Well::grid_top`), which `draw_frame` draws it
        // from; the grid being smaller by the margin on every edge, that
        // centring seats it inset by (roughly) the margin rather than flush
        // against the well's own edge.
        let (grid_w, grid_h) = size.pixel_size();
        let origin = (well.grid_left(u32::from(grid_w)), well.grid_top(u32::from(grid_h)));
        assert_eq!(origin, (66, 72));
    }
}
